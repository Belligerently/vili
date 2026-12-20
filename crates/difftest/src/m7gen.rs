//! Structure-aware differential fuzzing for M7 (`difftest m7fuzz N [SEED] [--invalid]`).
//!
//! Each program is a list of independent snippets. A snippet is a procedure called from
//! `main` that hashes what it computes and prints one line. The snippet kinds follow the
//! M7 addendum's priorities:
//! * polymorphism: `$T` slices, `[$N]$T` arrays, parametric structs;
//! * aggregates: structs with mixed fields copied, swapped and passed by value;
//! * aliasing: pointers into arrays and fields, overlapping multiple assignment,
//!   self-referencing compound literals;
//! * control flow: labelled loops, `defer`, `fallthrough`, `or_return`, ranges;
//! * conversions: every integer width, endian types, floats, `transmute`;
//! * dynamic arrays and maps: append, removal, insertion, lookups;
//! * atomics: every read-modify-write intrinsic with explicit orderings;
//! * foreign calls: libc procedures returning structs, out-pointers, float varargs;
//! * compile-time evaluation: big untyped constants, `when`, `size_of`/`offset_of`;
//! * register pressure: many parameters and values live across calls;
//! * M7 types: `bit_field`, `#soa` arrays, array arithmetic, `swizzle`;
//! * M7.5 (`m75types`): `#simd` vectors of every integer lane type and of floats through
//!   their operators and the `simd_*` intrinsics (saturating arithmetic, per-lane shifts,
//!   comparisons and `select`, shuffles, lane rotation, extract/replace, reductions); bit_sets
//!   wider than 64 bits; `#soa` pointers, `for &v in` over `#soa` arrays and
//!   `#soa[dynamic; N]`; elements of constant aggregates, union elements included.
//!
//! Programs use `base:runtime` (Vili's `--runtime` mode) and print through libc `printf`.
//! Every value is defined: indices are reduced modulo lengths at run time, divisors are
//! non-zero, floats stay finite and are hashed by their bits. The official compiler
//! (`-o:none`) is the oracle; every Vili backend must reproduce its output and exit status.
//! Agreement between Vili's backends alone proves nothing about the frontend, so it is
//! never counted.
//!
//! `--invalid` adds one error to each program, drawn from a list of mistakes. Both
//! compilers must then reject it, at the same line and column.
//!
//! A failing program is minimized by deleting snippets while the failure persists. The
//! original and the minimized program, and the seed, go to work/difftest/m7fuzz/.

use crate::fuzz::Rng;
use crate::{Env, official_build, run_exe_full, show, vili};
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

const INTS: &[&str] = &["u8", "i8", "u16", "i16", "u32", "i32", "u64", "i64", "int", "uint"];

fn pick<'a>(r: &mut Rng, xs: &[&'a str]) -> &'a str {
    xs[r.below(xs.len())]
}

fn bits(t: &str) -> u32 {
    match t {
        "u8" | "i8" => 8,
        "u16" | "i16" | "u16be" | "i16be" | "u16le" => 16,
        "u32" | "i32" | "u32be" | "i32be" | "u32le" | "f32" => 32,
        _ => 64,
    }
}

/// A literal of integer type `t` (any value of it).
fn lit(r: &mut Rng, t: &str) -> String {
    let b = bits(t);
    let signed = t.starts_with('i');
    let v = r.next();
    let small = r.below(3) == 0;
    if signed {
        let v = if small { (v % 41) as i64 - 20 } else { (v as i64) >> (64 - b) };
        format!("{v}")
    } else {
        let v = if small {
            v % 41
        } else if b == 64 {
            v
        } else {
            v & ((1u64 << b) - 1)
        };
        format!("{v}")
    }
}

const PRELUDE: &str = r#"package main

import "base:intrinsics"

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (f: cstring, #c_vararg args: ..any) -> i32 ---
	div :: proc "c" (a, b: i32) -> Div_T ---
	ldexp :: proc "c" (x: f64, e: i32) -> f64 ---
	frexp :: proc "c" (x: f64, e: ^i32) -> f64 ---
	strlen :: proc "c" (s: cstring) -> uint ---
}
Div_T :: struct { quot, rem: i32 }

mix :: proc "contextless" (acc: ^u64, v: u64) { acc^ = (acc^ ~ v) * 0x100000001b3 }
report :: proc "contextless" (name: cstring, acc: u64) { printf("%s %llx\n", name, acc) }
"#;

struct Snippet {
    text: String,
}

fn snippet(r: &mut Rng, i: usize) -> Snippet {
    let kinds: &[fn(&mut Rng, usize) -> String] =
        &[poly, aggregate, aliasing, control, conversions, dynamic, atomics, ffi, consts, pressure, m7types, m75types];
    let k = r.below(kinds.len());
    Snippet { text: kinds[k](r, i) }
}

fn poly(r: &mut Rng, i: usize) -> String {
    let t = pick(r, INTS);
    let n = 2 + r.below(6);
    let cap = 1 + r.below(8);
    let vals: Vec<String> = (0..n).map(|_| lit(r, t)).collect();
    let (m, c, seed) = (1 + r.below(9), lit(r, t), r.next());
    format!(
        "poly_fold_{i} :: proc(xs: []$T, seed: T) -> T {{
	r := seed
	for x, k in xs {{ r = r * T({m}) + x ~ T(k) }}
	return r
}}
poly_arr_{i} :: proc(a: [$N]$T) -> (s: T, n: int) {{
	for x in a {{ s += x }}
	return s, N
}}
Box_{i} :: struct($T: typeid, $N: int) {{ items: [N]T, count: int }}
box_push_{i} :: proc(b: ^Box_{i}($T, $N), v: T) {{
	if b.count < N {{ b.items[b.count] = v; b.count += 1 }}
}}
snip_{i} :: proc() {{
	acc: u64 = {seed}
	a := [{n}]{t}{{{vals}}}
	mix(&acc, u64(poly_fold_{i}(a[:], {t}({c}))))
	s, n := poly_arr_{i}(a)
	mix(&acc, u64(s)); mix(&acc, u64(n))
	b: Box_{i}({t}, {cap})
	for x in a {{ box_push_{i}(&b, x) }}
	mix(&acc, u64(b.count))
	for k in 0..<b.count {{ mix(&acc, u64(b.items[k])) }}
	report(\"snip_{i}\", acc)
}}
",
        vals = vals.join(", ")
    )
}

fn aggregate(r: &mut Rng, i: usize) -> String {
    let pool: &[(&str, &str)] = &[
        ("u8", "u64(v.F)"),
        ("i16", "u64(v.F)"),
        ("[3]u16", "u64(v.F[0]) + u64(v.F[2]) << 16"),
        ("f32", "u64(transmute(u32)v.F)"),
        ("i64", "u64(v.F)"),
        ("struct { x: i8, y: u32 }", "u64(v.F.x) ~ u64(v.F.y) << 8"),
        ("bool", "u64(v.F)"),
        ("f64", "transmute(u64)v.F"),
        ("[2]i32", "u64(v.F[0]) ~ u64(v.F[1]) << 3"),
    ];
    let nf = 2 + r.below(5);
    let fields: Vec<(String, &str, &str)> = (0..nf)
        .map(|k| {
            let (t, h) = pool[r.below(pool.len())];
            (format!("f{k}"), t, h)
        })
        .collect();
    let mut def = format!("S_{i} :: struct {{");
    let mut hash = String::new();
    let mut bump = String::new();
    for (name, t, h) in &fields {
        let _ = write!(def, " {name}: {t},");
        let _ = writeln!(hash, "\tmix(acc, {})", h.replace(".F", &format!(".{name}")));
        let delta = 1 + r.below(5);
        let line = match *t {
            "u8" | "i16" | "i64" => format!("v.{name} += {delta}"),
            "[3]u16" => format!("v.{name}[1] = v.{name}[0] + {delta}; v.{name}[2] ~= {delta}"),
            "f32" | "f64" => format!("v.{name} = v.{name} * 0.5 + {delta}"),
            "bool" => format!("v.{name} = !v.{name}"),
            "[2]i32" => format!("v.{name}[0], v.{name}[1] = v.{name}[1], v.{name}[0] + {delta}"),
            _ => format!("v.{name}.x -= {delta}; v.{name}.y = u32(v.{name}.x) * 3"),
        };
        let _ = writeln!(bump, "\t{line}");
    }
    def.push_str(" }\n");
    let n = 2 + r.below(4);
    let seed = r.next();
    let rounds = 1 + r.below(3);
    let (j, k) = (r.below(n), r.below(n));
    format!(
        "{def}hash_{i} :: proc(acc: ^u64, v: S_{i}) {{
{hash}}}
bump_{i} :: proc(v: S_{i}) -> S_{i} {{
	v := v
{bump}	return v
}}
snip_{i} :: proc() {{
	acc: u64 = {seed}
	arr: [{n}]S_{i}
	for k in 0..<{n} {{
		arr[k] = bump_{i}(k > 0 ? arr[k-1] : S_{i}{{}})
	}}
	c := arr[{j}]
	for _ in 0..<{rounds} {{ c = bump_{i}(c) }}
	arr[{j}], arr[{k}] = arr[{k}], c
	p := &arr[{k}]
	p^ = bump_{i}(p^)
	for v in arr {{ hash_{i}(&acc, v) }}
	hash_{i}(&acc, c)
	report(\"snip_{i}\", acc)
}}
"
    )
}

fn aliasing(r: &mut Rng, i: usize) -> String {
    let n = 3 + r.below(6);
    let vals: Vec<String> = (0..n).map(|_| format!("{}", r.below(200) as i64 - 100)).collect();
    let (j, k) = (r.below(n), r.below(n));
    let (lo, hi) = {
        let a = r.below(n);
        let b = a + 1 + r.below(n - a);
        (a, b)
    };
    let (v1, v2, v3) = (r.below(50), 1 + r.below(7), r.below(50));
    let seed = r.next();
    format!(
        "Pair_{i} :: struct {{ a, b: i32, arr: [3]i32 }}
swap_{i} :: proc(x, y: ^i32) {{ x^, y^ = y^, x^ }}
snip_{i} :: proc() {{
	acc: u64 = {seed}
	arr := [{n}]i32{{{vals}}}
	p := &arr[{j}]
	q := &arr[{k}]
	p^ += {v1}
	q^ *= {v2}
	p^ = q^ - p^
	s := arr[{lo}:{hi}]
	s[0] = s[len(s)-1] + {v3}
	swap_{i}(&arr[{j}], &arr[{k}])
	arr[{j}], arr[{k}] = arr[{k}] + 1, arr[{j}] - 1
	st := Pair_{i}{{a = arr[0], b = arr[{n}-1], arr = {{1, 2, 3}}}}
	pa := &st.a
	st2 := st
	pa^ = 9
	st = {{st.b, st.a, {{st.arr[2], st.arr[0], st.arr[1]}}}}
	st.arr = {{st.arr[1], st.arr[2], st.arr[0]}}
	pb := &st.arr[{k} % 3]
	pb^ += st.arr[({k} + 1) % 3]
	for v in arr {{ mix(&acc, u64(v)) }}
	mix(&acc, u64(st.a)); mix(&acc, u64(st.b)); mix(&acc, u64(st2.a))
	for v in st.arr {{ mix(&acc, u64(v)) }}
	report(\"snip_{i}\", acc)
}}
",
        vals = vals.join(", ")
    )
}

fn control(r: &mut Rng, i: usize) -> String {
    let (n, m) = (2 + r.below(6), 2 + r.below(6));
    let (brk, cnt) = (r.below(7), r.below(5));
    let sw = 4 + r.below(2);
    let seed = r.next();
    let lim = r.below(40);
    format!(
        "trail_{i}: u64
note_{i} :: proc(v: u64) {{ trail_{i} = trail_{i} * 31 + v }}
maybe_{i} :: proc(x: int) -> (int, bool) {{ return x * 2, x % 3 != 0 }}
chain_{i} :: proc(x: int) -> (r: int, ok: bool) {{
	defer note_{i}(u64(r) + 7)
	a := maybe_{i}(x) or_return
	b := maybe_{i}(a + 1) or_return
	return a + b, true
}}
snip_{i} :: proc() {{
	acc: u64 = {seed}
	trail_{i} = 0
	outer: for a in 0..<{n} {{
		defer note_{i}(u64(a))
		for b := {m}; b > 0; b -= 1 {{
			if a * b == {brk} {{ break outer }}
			if (a + b) % 4 == {cnt} {{ continue outer }}
			switch (a ~ b) % 6 {{
			case 0, {sw}: note_{i}(100)
				fallthrough
			case 1: note_{i}(200)
			case 2..=3: note_{i}(u64(a) * 3)
			case: note_{i}(u64(b))
			}}
		}}
	}}
	for x in 0..={lim} {{
		v, ok := chain_{i}(x)
		mix(&acc, u64(v)); mix(&acc, u64(ok))
	}}
	#reverse for x in ([4]int{{1, 2, 3, 4}}) {{ note_{i}(u64(x)) }}
	y := {lim} > 20 ? 1 : 2
	{{
		defer note_{i}(u64(y))
		y += 5
	}}
	mix(&acc, trail_{i}); mix(&acc, u64(y))
	report(\"snip_{i}\", acc)
}}
"
    )
}

fn conversions(r: &mut Rng, i: usize) -> String {
    let seed = r.next();
    let mut body = String::new();
    let nv = 4 + r.below(6);
    let raw: Vec<String> = (0..nv).map(|_| format!("{}", r.next())).collect();
    for k in 0..nv {
        let a = pick(r, INTS);
        let b = pick(r, &["u8", "i8", "u16", "i16", "u32", "i32", "u64", "i64", "int", "uint", "u16be", "i32be", "u32le", "f32", "f64", "bool"]);
        let line = match b {
            "f32" => format!("x{k} := {a}(src[{k}]); y{k} := f32(i16(x{k})); mix(&acc, u64(transmute(u32)y{k}))"),
            "f64" => format!("x{k} := {a}(src[{k}]); y{k} := f64(i32(x{k})); mix(&acc, transmute(u64)y{k}); mix(&acc, u64(i64(y{k} * 0.25)))"),
            "bool" => format!("x{k} := {a}(src[{k}]); mix(&acc, u64(x{k} != 0))"),
            _ => format!(
                "x{k} := {a}(src[{k}]); y{k} := {b}(x{k}); mix(&acc, u64(y{k})); mix(&acc, u64(y{k} >> {s})); mix(&acc, u64(transmute({raw_t})y{k}))",
                s = r.below(bits(b) as usize),
                raw_t = match bits(b) {
                    8 => "u8",
                    16 => "u16",
                    32 => "u32",
                    _ => "u64",
                }
            ),
        };
        let _ = writeln!(body, "\t{line}");
    }
    format!(
        "snip_{i} :: proc() {{
	acc: u64 = {seed}
	src := [{nv}]u64{{{raw}}}
{body}	report(\"snip_{i}\", acc)
}}
",
        raw = raw.join(", ")
    )
}

fn dynamic(r: &mut Rng, i: usize) -> String {
    let seed = r.next();
    let n = 3 + r.below(20);
    let (mul, add) = (1 + r.below(13), r.below(50));
    let mut ops = String::new();
    for _ in 0..3 + r.below(6) {
        let c = r.below(100);
        let line = match r.below(7) {
            0 => format!("if len(d) > 0 {{ ordered_remove(&d, {c} % len(d)) }}"),
            1 => format!("if len(d) > 0 {{ unordered_remove(&d, {c} % len(d)) }}"),
            2 => format!("inject_at(&d, {c} % (len(d) + 1), {c})"),
            3 => "if len(d) > 0 { mix(&acc, u64(pop(&d))) }".to_string(),
            4 => "resize(&d, len(d) / 2)".to_string(),
            5 => format!("append(&d, ..extra[:{}])", c % 4),
            _ => format!("append(&d, {c}, {})", c + 1),
        };
        let _ = writeln!(ops, "\t{line}");
    }
    let md = 3 + r.below(9);
    format!(
        "snip_{i} :: proc() {{
	acc: u64 = {seed}
	d: [dynamic]i32
	defer delete(d)
	extra := [4]i32{{-1, -2, -3, -4}}
	for k in 0..<{n} {{ append(&d, i32(k * {mul} + {add})) }}
{ops}	m: map[i32]i32
	defer delete(m)
	for x in d {{ m[x % {md}] += x }}
	delete_key(&m, 2)
	for k in i32(-{md})..<{md} {{
		v, ok := m[k]
		mix(&acc, u64(v)); mix(&acc, u64(ok))
	}}
	mix(&acc, u64(len(d))); mix(&acc, u64(len(m)))
	for x in d {{ mix(&acc, u64(x)) }}
	report(\"snip_{i}\", acc)
}}
"
    )
}

fn atomics(r: &mut Rng, i: usize) -> String {
    let t = pick(r, &["u8", "i16", "u32", "i32", "i64", "u64", "uint"]);
    let seed = r.next();
    let ords = ["Relaxed", "Acquire", "Release", "Acq_Rel", "Seq_Cst"];
    let mut body = String::new();
    for _ in 0..4 + r.below(6) {
        let v = lit(r, t);
        let o = ords[r.below(5)];
        let line = match r.below(9) {
            0 => format!("mix(&acc, u64(intrinsics.atomic_add(&x, {v})))"),
            1 => format!("mix(&acc, u64(intrinsics.atomic_sub_explicit(&x, {v}, .{o})))"),
            2 => format!("mix(&acc, u64(intrinsics.atomic_and(&x, {v})))"),
            3 => format!("mix(&acc, u64(intrinsics.atomic_or_explicit(&x, {v}, .{o})))"),
            4 => format!("mix(&acc, u64(intrinsics.atomic_xor(&x, {v})))"),
            5 => format!("mix(&acc, u64(intrinsics.atomic_nand(&x, {v})))"),
            6 => format!("mix(&acc, u64(intrinsics.atomic_exchange(&x, {v})))"),
            7 => format!(
                "{{ old, ok := intrinsics.atomic_compare_exchange_strong(&x, {e}, {v}); mix(&acc, u64(old)); mix(&acc, u64(ok)) }}",
                e = if r.below(2) == 0 { "intrinsics.atomic_load(&x)".to_string() } else { lit(r, t) }
            ),
            _ => format!("intrinsics.atomic_store_explicit(&x, {v}, .{})", ["Relaxed", "Release", "Seq_Cst"][r.below(3)]),
        };
        let _ = writeln!(body, "\t{line}");
    }
    let init = lit(r, t);
    format!(
        "snip_{i} :: proc() {{
	acc: u64 = {seed}
	x: {t} = {init}
{body}	mix(&acc, u64(intrinsics.atomic_load_explicit(&x, .Acquire)))
	report(\"snip_{i}\", acc)
}}
"
    )
}

fn ffi(r: &mut Rng, i: usize) -> String {
    let seed = r.next();
    let a = r.below(2000) as i64 - 1000;
    let b = {
        let b = r.below(60) as i64 - 30;
        if b == 0 { 7 } else { b }
    };
    let f = (r.below(100_000) as f64 - 50_000.0) / 64.0;
    let e = r.below(20) as i64 - 10;
    let s: String = (0..r.below(12)).map(|_| (b'a' + r.below(26) as u8) as char).collect();
    let (ia, ib) = (r.below(1000), r.below(1000));
    format!(
        "snip_{i} :: proc() {{
	acc: u64 = {seed}
	src := [2]i32{{{a}, {b}}}
	q := div(src[0], src[1])
	mix(&acc, u64(q.quot)); mix(&acc, u64(q.rem))
	ex: i32
	fr := frexp({f:?}, &ex)
	mix(&acc, transmute(u64)fr); mix(&acc, u64(ex))
	mix(&acc, transmute(u64)ldexp(fr, ex + {e}))
	mix(&acc, u64(strlen(\"{s}\")))
	printf(\"snip_{i} %d %.3f %s %lld\\n\", i32({ia}), f64({ia}) / {ib}.5, cstring(\"{s}\"), i64({ib}) - 500)
	report(\"snip_{i}\", acc)
}}
"
    )
}

fn consts(r: &mut Rng, i: usize) -> String {
    let seed = r.next();
    let (a, b, c, sh) = (r.below(1 << 20), r.below(1 << 20), r.below(1000), r.below(50));
    let k = r.below(4);
    let s: String = (0..r.below(20)).map(|_| (b'A' + r.below(26) as u8) as char).collect();
    let fl = r.below(1000);
    format!(
        "K1_{i} :: {a} * {b} + ({c} << {sh})
K2_{i} :: K1_{i} % 1000
KA_{i} :: [4]int{{K2_{i}, K1_{i} & 0xff, (1 << 70) >> 60, len(\"{s}\")}}
KS_{i} :: \"{s}\"
KF_{i} :: 1.5 * {fl} / 7
KR_{i} :: struct {{ a: u8, b: i64, c: [3]u16, d: bool }}
snip_{i} :: proc() {{
	acc: u64 = {seed}
	when K2_{i} > 500 {{ W :: 1 }} else {{ W :: 2 }}
	mix(&acc, u64(K1_{i} & 0xffff_ffff_ffff)); mix(&acc, u64(K2_{i})); mix(&acc, u64(W))
	mix(&acc, u64(KA_{i}[{k}])); mix(&acc, u64(len(KS_{i})))
	mix(&acc, transmute(u64)f64(KF_{i})); mix(&acc, u64(transmute(u32)f32(KF_{i})))
	mix(&acc, u64(size_of(KR_{i}))); mix(&acc, u64(offset_of(KR_{i}, c))); mix(&acc, u64(align_of(KR_{i})))
	mix(&acc, u64(K1_{i} > K2_{i} ? 1 : 0))
	report(\"snip_{i}\", acc)
}}
"
    )
}

fn pressure(r: &mut Rng, i: usize) -> String {
    let seed = r.next();
    let np = 10 + r.below(10);
    let mut params = Vec::new();
    let mut args = Vec::new();
    for k in 0..np {
        if r.below(3) == 0 {
            params.push(format!("f{k}: f64"));
            args.push(format!("{}.25", r.below(100)));
        } else {
            params.push(format!("a{k}: i64"));
            args.push(format!("{}", r.below(1000) as i64 - 500));
        }
    }
    let mut body = String::new();
    let nv = 16 + r.below(12);
    let names: Vec<String> = params.iter().map(|p| p.split(':').next().unwrap().to_string()).collect();
    for v in 0..nv {
        let x = &names[r.below(names.len())];
        let y = if v > 0 { format!("v{}", r.below(v)) } else { "i64(1)".to_string() };
        let xi = if x.starts_with('f') { format!("i64({x})") } else { x.clone() };
        let op = ["+", "-", "~", "*"][r.below(4)];
        let _ = writeln!(body, "\tv{v} := {xi} {op} {y} + {}", r.below(9));
        if v == nv / 2 {
            let _ = writeln!(body, "\tmid := helper_{i}(v{}, v{v})", r.below(v + 1));
        }
    }
    let mut sum = String::from("mid");
    for v in 0..nv {
        let _ = write!(sum, " ~ (v{v} << {})", r.below(13));
    }
    let fsum: Vec<String> = names.iter().filter(|n| n.starts_with('f')).cloned().collect();
    let fsum = if fsum.is_empty() { "0".to_string() } else { fsum.join(" + ") };
    format!(
        "helper_{i} :: proc(a, b: i64) -> i64 {{ return a * 7 - b }}
rp_{i} :: proc({params}) -> (i64, f64) {{
{body}	return {sum}, {fsum}
}}
snip_{i} :: proc() {{
	acc: u64 = {seed}
	x, y := rp_{i}({args})
	mix(&acc, u64(x)); mix(&acc, transmute(u64)y)
	report(\"snip_{i}\", acc)
}}
",
        params = params.join(", "),
        args = args.join(", ")
    )
}

fn m7types(r: &mut Rng, i: usize) -> String {
    let seed = r.next();
    let (wa, wb) = (1 + r.below(8), 2 + r.below(14));
    let wd = 1 + r.below(31 - wa - wb);
    let (xa, xb, xd) = (r.below(1000), r.below(100_000) as i64 - 50_000, r.below(100_000));
    let av: Vec<String> = (0..4).map(|_| format!("{}", r.below(200) as i64 - 100)).collect();
    let bv: Vec<String> = (0..4).map(|_| format!("{}", r.below(200) as i64 - 100)).collect();
    let (s0, s1, s2) = (r.below(4), r.below(4), r.below(4));
    let n = 2 + r.below(5);
    format!(
        "BF_{i} :: bit_field u32 {{ a: u8 | {wa}, b: i16 | {wb}, c: bool | 1, d: u32 | {wd} }}
P_{i} :: struct {{ x: i32, y: f32, z: u8 }}
snip_{i} :: proc() {{
	acc: u64 = {seed}
	src := [3]i64{{{xa}, {xb}, {xd}}}
	b: BF_{i}
	b.a = u8(src[0])
	b.b = i16(src[1])
	b.c = src[2] % 2 == 0
	b.d = u32(src[2])
	mix(&acc, u64(transmute(u32)b)); mix(&acc, u64(b.a)); mix(&acc, u64(b.b)); mix(&acc, u64(b.c)); mix(&acc, u64(b.d))
	soa: #soa[{n}]P_{i}
	for k in 0..<{n} {{
		soa[k].x = i32(k) * 3 - 1
		soa[k].y = f32(k) * 0.5
		soa[k].z = u8(k + 1)
	}}
	soa[1].x += soa[0].x
	for e in soa {{ mix(&acc, u64(e.x)); mix(&acc, u64(transmute(u32)e.y)); mix(&acc, u64(e.z)) }}
	mix(&acc, u64(len(soa.x)))
	va := [4]i32{{{av}}}
	vb := [4]i32{{{bv}}}
	vc := va * vb + va - (vb & 7)
	vd := swizzle(vc, {s0}, {s1}, {s2})
	for v in vc {{ mix(&acc, u64(v)) }}
	for v in vd {{ mix(&acc, u64(v)) }}
	report(\"snip_{i}\", acc)
}}
",
        av = av.join(", "),
        bv = bv.join(", ")
    )
}

/// M7.5 constructs (module docs). Integer lanes fill 8 or 16 bytes; shift counts are
/// below the lane width and shuffle indices are in range, so every value is defined.
fn m75types(r: &mut Rng, i: usize) -> String {
    let seed = r.next();
    let lanes: &[(&str, &str)] = &[("i8", "u8"), ("u8", "u8"), ("i16", "u16"), ("u16", "u16"), ("i32", "u32"), ("u32", "u32"), ("i64", "u64"), ("u64", "u64")];
    let (t, ut) = lanes[r.below(lanes.len())];
    let b = bits(t) as usize;
    let n = if r.below(2) == 0 && b < 64 { 64 / b } else { 128 / b };
    let a: Vec<String> = (0..n).map(|_| lit(r, t)).collect();
    let bv: Vec<String> = (0..n).map(|_| lit(r, t)).collect();
    let sh: Vec<String> = (0..n).map(|_| format!("{}", r.below(b))).collect();
    let mask = lit(r, t);
    let shuf: Vec<String> = (0..n).map(|_| format!("{}", r.below(2 * n))).collect();
    let (x, rot) = (r.below(n), 1 + r.below(n - 1));
    let rep = lit(r, t);
    let fl: Vec<String> = (0..4).map(|_| format!("{}.{}", r.below(200) as i64 - 100, r.below(100))).collect();
    let fm: Vec<String> = (0..4).map(|_| format!("{}.{}", r.below(9) + 1, r.below(100))).collect();
    let bits_set: Vec<String> = (0..1 + r.below(6)).map(|_| format!("{}", r.below(200))).collect();
    let m = 2 + r.below(5);
    let cv: Vec<String> = (0..4).map(|_| format!("{}", r.below(1000))).collect();
    let (ci, cu) = (r.below(4), r.below(3));
    format!(
        "V_{i} :: #simd[{n}]{t}
U_{i} :: #simd[{n}]{ut}
Q_{i} :: struct {{ k: i32, w: f32 }}
W_{i} :: union {{ int, f32 }}
CA_{i} :: [4]int{{{cv}}}
CU_{i} :: [3]W_{i}{{1, f32(2.5), 3}}
snip_{i} :: proc() {{
	acc: u64 = {seed}
	a := V_{i}{{{a}}}
	b := V_{i}{{{bv}}}
	sh := U_{i}{{{sh}}}
	vs := [?]V_{i}{{
		intrinsics.simd_saturating_add(a, b),
		intrinsics.simd_saturating_sub(a, b),
		intrinsics.simd_shl(a, sh),
		intrinsics.simd_shr(b, sh),
		intrinsics.simd_min(a, b),
		intrinsics.simd_max(a, b),
		intrinsics.simd_select(intrinsics.simd_lanes_lt(a, b), a, b),
		a * b + a - (b & {mask}),
		intrinsics.simd_shuffle(a, b, {shuf}),
		intrinsics.simd_lanes_rotate_left(a, {rot}),
		intrinsics.simd_lanes_reverse(b),
		intrinsics.simd_replace(a, {x}, {rep}),
		intrinsics.simd_bit_and_not(a, b) ~ (a | b),
	}}
	for v in vs {{
		for e in transmute([{n}]{t})v {{ mix(&acc, u64(e)) }}
	}}
	mix(&acc, u64(intrinsics.simd_extract(b, {x})))
	mix(&acc, u64(intrinsics.simd_reduce_xor(a * b)))
	mix(&acc, u64(intrinsics.simd_reduce_add_ordered(a)))
	mix(&acc, u64(intrinsics.simd_reduce_max(b)))
	fa := #simd[4]f32{{{fl}}}
	fb := #simd[4]f32{{{fm}}}
	fs := [?]#simd[4]f32{{fa + fb, fa * fb, fa / fb, intrinsics.simd_min(fa, fb), intrinsics.simd_abs(fa), intrinsics.simd_neg(fb)}}
	for v in fs {{
		for e in transmute([4]u32)v {{ mix(&acc, u64(e)) }}
	}}
	big: bit_set[0..<256; [4]u64]
	for k in ([?]int{{{bits_set}}}) {{ big += {{k}} }}
	big2 := big ~ {{3, 130, 255}}
	mix(&acc, u64(card(big))); mix(&acc, u64(card(big2))); mix(&acc, u64(130 in big2))
	for k in 0..<256 {{ if k in big2 {{ mix(&acc, u64(k)) }} }}
	soa: #soa[{m}]Q_{i}
	for &q, k in soa {{ q.k = i32(k) * 7 - 3; q.w = f32(k) * 1.5 }}
	sp := &soa[{m} - 1]
	sp.k += 100
	for q in soa {{ mix(&acc, u64(q.k)); mix(&acc, u64(transmute(u32)q.w)) }}
	fd: [dynamic; {m}]int
	for k in 0..<{m} + 3 {{ if len(fd) < cap(fd) {{ append(&fd, k * k) }} }}
	for v in fd {{ mix(&acc, u64(v)) }}
	mix(&acc, u64(CA_{i}[{ci}])); mix(&acc, u64(len(CA_{i})))
	switch w in CU_{i}[{cu}] {{
	case int: mix(&acc, u64(w))
	case f32: mix(&acc, u64(transmute(u32)w))
	}}
	report(\"snip_{i}\", acc)
}}
",
        a = a.join(", "),
        bv = bv.join(", "),
        sh = sh.join(", "),
        shuf = shuf.join(", "),
        fl = fl.join(", "),
        fm = fm.join(", "),
        bits_set = bits_set.join(", "),
        cv = cv.join(", "),
    )
}

/// One error, as a procedure (with the error at a known place) for `--invalid`.
fn invalid(r: &mut Rng) -> String {
    let n = r.below(1000);
    let body = match r.below(30) {
        26 => format!("\tA :: struct {{ x: int }}\n\tB :: struct {{ x: f32, y: int }}\n\tS :: struct {{ using a: A, using b: B }}\n\ts: S\n\t_ = s.y + {n}"),
        27 => format!("\tU :: union {{ int, f32 }}\n\tUA :: [2]U{{{n}, f32(1)}}\n\t_ = UA[0].(int)"),
        28 => format!("\tv: #simd[{}]i32\n\t_ = v", 3 + 2 * (n % 2)),
        29 => format!("\tv: #simd[4]u128\n\t_ = v[{}]", n % 4),
        14 => format!("\tlim :: proc(x: $T) -> T where size_of(T) < 4 {{ return x }}\n\t_ = lim(i64({n}))"),
        15 => format!("\tv := [4]i32{{1, 2, 3, {n}}}\n\t_ = swizzle(v, 0, {})", 4 + n % 3),
        16 => "\tE :: enum { A, B, C }\n\te := [E]int{.A = 1, .C = 2}\n\t_ = e".to_string(),
        17 => format!("\tx: i32 = {n}\n\t_ = intrinsics.atomic_load_explicit(&x, .Release)"),
        18 => format!("\tS :: struct {{ a: int, a: f32 }}\n\ts: S\n\t_ = s.a + {n}"),
        19 => format!("\tfor x in {n}.5 {{ _ = x }}"),
        20 => format!("\tq := {n}\n\tq()"),
        21 => format!("\tu := {n}\n\t_ = u.(int)"),
        22 => format!("\tf :: proc() -> int {{ if {n} > 3 {{ return 1 }} }}\n\t_ = f()"),
        23 => format!("\tbf :: bit_field u16 {{ a: u8 | 8, b: u16 | {} }}\n\tx: bf\n\t_ = x", 9 + n % 4),
        24 => format!("\ts: #soa[{}]int\n\t_ = s", 1 + n % 4),
        25 => format!("\td: [dynamic; {}]int\n\tappend(&d, \"x\")", 1 + n % 8),
        0 => format!("\tx: i8 = {}\n\t_ = x", 200 + n),
        1 => format!("\tx := undeclared_{n} + 1\n\t_ = x"),
        2 => format!("\ty: string = {n}\n\t_ = y"),
        3 => format!("\tmix(nil, {n}, 2)"),
        4 => "\tbreak".to_string(),
        5 => format!("\tC :: {n}\n\tC = 2"),
        6 => format!("\tz := {n}\n\tz := 2\n\t_ = z"),
        7 => format!("\tif {n} {{ }}"),
        8 => format!("\tw := \"a\" * {n}\n\t_ = w"),
        9 => "\tbad :: bit_field u8 { a: u8 | 9 }\n\tb: bad\n\t_ = b".to_string(),
        10 => format!("\tv := {n}\n\tintrinsics.atomic_add(v, 1)"),
        11 => format!("\tarr := [3]int{{1, 2, 3}}\n\t_ = arr[{}]", 3 + n % 5),
        12 => format!("\tp: ^int = {n}\n\t_ = p"),
        _ => format!("\tm: map[int]int\n\tm[{n}] += \"x\""),
    };
    format!("bad_proc :: proc() {{\n{body}\n}}\n")
}

fn assemble(snips: &[&Snippet], bad: Option<&str>) -> String {
    let mut s = String::from(PRELUDE);
    for sn in snips {
        s.push('\n');
        s.push_str(&sn.text);
    }
    if let Some(b) = bad {
        s.push('\n');
        s.push_str(b);
    }
    s.push_str("\nmain :: proc() {\n");
    for sn in snips {
        let name = sn.text.lines().find_map(|l| l.strip_suffix(" :: proc() {").filter(|n| n.starts_with("snip_"))).unwrap();
        let _ = writeln!(s, "\t{name}()");
    }
    if bad.is_some() {
        s.push_str("\tbad_proc()\n");
    }
    s.push_str("}\n");
    s
}

enum Outcome {
    Ok,
    /// Vili refuses a feature it does not implement (counted apart).
    Unsupported(String),
    /// The generator produced a program the official compiler rejects (a generator bug).
    OfficialRejects(String),
    Fail(String),
}

fn check_valid(env: &Env, path: &Path, name: &str) -> Outcome {
    let ref_exe = match official_build(env, path, b"m7fuzz") {
        Ok(e) => e,
        Err(e) => {
            let errs: Vec<&str> = e.lines().filter(|l| l.contains(" Error:") || l.contains("Syntax Error")).take(2).collect();
            return Outcome::OfficialRejects(if errs.is_empty() { e.lines().take(3).collect::<Vec<_>>().join(" | ") } else { errs.join(" | ") });
        }
    };
    let expect = run_exe_full(&ref_exe, &[]);
    let mut errs = Vec::new();
    for backend in &env.backends {
        let exe = env.work.join("out").join(format!("m7f_{name}.{backend}"));
        let b = vili(env, &["build", path.to_str().unwrap(), "--runtime", "-o", exe.to_str().unwrap(), "--backend", backend]);
        if !b.status.success() {
            let msg = String::from_utf8_lossy(&b.stderr).trim().to_string();
            if msg.contains("[unsupported]") {
                return Outcome::Unsupported(msg.lines().next().unwrap_or("").to_string());
            }
            errs.push(format!("vili build ({backend}) failed: {msg}"));
            continue;
        }
        let got = run_exe_full(&exe, &[]);
        if got != expect {
            errs.push(format!("{backend} differs\n  official: {}\n  {backend}: {}", show(&expect.0), show(&got.0)));
        }
    }
    if errs.is_empty() { Outcome::Ok } else { Outcome::Fail(errs.join("\n")) }
}

/// `path(line:col)` of the first diagnostic.
fn first_pos(text: &str) -> Option<(u32, u32)> {
    crate::first_diag(text).map(|(l, c, _)| (l, c))
}

fn check_invalid(env: &Env, path: &Path) -> Outcome {
    let off = Command::new(&env.odin).arg("check").arg(path).arg("-file").output().unwrap();
    let off_text = String::from_utf8_lossy(&off.stderr).to_string() + &String::from_utf8_lossy(&off.stdout);
    let ours = vili(env, &["check", path.to_str().unwrap(), "--runtime"]);
    let our_text = String::from_utf8_lossy(&ours.stderr).to_string();
    match (off.status.success(), ours.status.success()) {
        (true, true) => Outcome::OfficialRejects("both compilers accept the injected error".into()),
        (true, false) => Outcome::Fail(format!("official accepts, vili rejects: {}", our_text.trim())),
        (false, true) => Outcome::Fail(format!("official rejects, vili accepts: {}", off_text.lines().next().unwrap_or(""))),
        (false, false) => {
            if our_text.contains("[unsupported]") {
                return Outcome::Unsupported(our_text.lines().next().unwrap_or("").to_string());
            }
            let (a, b) = (first_pos(&off_text), first_pos(&our_text));
            if a == b {
                Outcome::Ok
            } else {
                Outcome::Fail(format!(
                    "first error differs: official {a:?} {} / vili {b:?} {}",
                    off_text.lines().next().unwrap_or(""),
                    our_text.lines().next().unwrap_or("")
                ))
            }
        }
    }
}

fn outcome(env: &Env, src: &str, path: &Path, name: &str, invalid: bool) -> Outcome {
    std::fs::write(path, src).unwrap();
    if invalid { check_invalid(env, path) } else { check_valid(env, path, name) }
}

/// Delete snippets while the program still fails (keeps at least one).
fn minimize(env: &Env, snips: &[Snippet], bad: Option<&str>, dir: &Path, name: &str) -> String {
    let mut keep: Vec<&Snippet> = snips.iter().collect();
    let path = dir.join(format!("{name}_min.odin"));
    let mut k = 0;
    while k < keep.len() && keep.len() > 1 {
        let mut trial = keep.clone();
        trial.remove(k);
        let src = assemble(&trial, bad);
        if matches!(outcome(env, &src, &path, &format!("{name}_min"), bad.is_some()), Outcome::Fail(_)) {
            keep = trial;
        } else {
            k += 1;
        }
    }
    let src = assemble(&keep, bad);
    std::fs::write(&path, &src).unwrap();
    src
}

pub fn run(env: &Env, n: usize, seed: u64, invalid_mode: bool) -> bool {
    let dir = env.work.join("m7fuzz");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(env.work.join("out")).unwrap();
    let (mut ok, mut unsup, mut gen_bug, mut fails) = (0, 0, 0, Vec::new());
    let mut unsup_kinds: Vec<String> = Vec::new();
    let next = std::sync::Mutex::new(0usize);
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let p = {
                        let mut g = next.lock().unwrap();
                        *g += 1;
                        *g - 1
                    };
                    if p >= n {
                        break;
                    }
                    let pseed = seed.wrapping_mul(1_000_003).wrapping_add(p as u64);
                    let mut r = Rng(pseed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
                    let count = 2 + r.below(6);
                    let snips: Vec<Snippet> = (0..count).map(|k| snippet(&mut r, k)).collect();
                    let bad = invalid_mode.then(|| invalid(&mut r));
                    let name = format!("{}{pseed}", if invalid_mode { "inv" } else { "val" });
                    let path = dir.join(format!("{name}.odin"));
                    let src = assemble(&snips.iter().collect::<Vec<_>>(), bad.as_deref());
                    let o = outcome(env, &src, &path, &name, invalid_mode);
                    let o = match o {
                        Outcome::Fail(msg) => {
                            let min = minimize(env, &snips, bad.as_deref(), &dir, &name);
                            Outcome::Fail(format!(
                                "seed {pseed}: {msg}\n  minimized: {} lines, {}",
                                min.lines().count(),
                                dir.join(format!("{name}_min.odin")).display()
                            ))
                        }
                        Outcome::OfficialRejects(m) => Outcome::OfficialRejects(format!("seed {pseed}: {m}")),
                        other => {
                            std::fs::remove_file(&path).ok();
                            other
                        }
                    };
                    results.lock().unwrap().push(o);
                }
            });
        }
    });
    for o in results.into_inner().unwrap() {
        match o {
            Outcome::Ok => ok += 1,
            Outcome::Unsupported(m) => {
                unsup += 1;
                unsup_kinds.push(m);
            }
            Outcome::OfficialRejects(m) => {
                gen_bug += 1;
                println!("GENERATOR: {m}");
            }
            Outcome::Fail(m) => fails.push(m),
        }
    }
    unsup_kinds.sort();
    unsup_kinds.dedup();
    for u in &unsup_kinds {
        println!("UNSUPPORTED: {u}");
    }
    for f in &fails {
        println!("FAIL {f}");
    }
    println!(
        "== m7fuzz ({}): {n} programs, {ok} agree, {} fail, {unsup} unsupported in vili, {gen_bug} rejected by official (generator)",
        if invalid_mode { "invalid" } else { "valid" },
        fails.len()
    );
    fails.is_empty()
}
