//! Semantic source generator for the M3B language features (`difftest sem N [SEED]`).
//!
//! Every program is a list of randomly parameterized snippets, each a procedure called from
//! `main` that prints what it computes:
//!
//! * pointer aliasing: two pointers into one array (possibly the same element), writes
//!   through either, pointers passed to procedures, pointers to struct fields;
//! * slices: slicing arrays and slices, writes through slices aliasing the array, `len`,
//!   `for v, i in s`, sub-slices of sub-slices;
//! * strings: indexing, slicing, `len`, comparison operators, `switch` on strings;
//! * procedure groups: overloads chosen by argument type (integers, floats, structs,
//!   pointers);
//! * multiple results: named results, early returns, `_`;
//! * `defer`: LIFO order across early `return`, `break` and `continue`, nested blocks;
//! * evaluation order: side-effecting calls as binary operands, call arguments, compound
//!   literal elements and multiple assignment (each call appends a digit to a global);
//! * addressable globals: global arrays and structs modified through pointers;
//! * struct and array copies: value semantics, copies modified independently;
//! * conversions between integer types and in-range float/integer conversions;
//! * enums and bit_sets: iteration, `in`, set operations, `card`.
//!
//! Every index is in range by construction and every value is defined, so the programs have
//! one meaning. The official compiler's output is the oracle; every vili backend and the
//! interpreter must reproduce it (`compare_three`). Reproducers stay in work/difftest/sem/.

use crate::progen::Rng;
use crate::{Env, compare_three};
use std::fmt::Write;

const INTS: [(&str, u32, bool); 10] = [
    ("i8", 8, true),
    ("i16", 16, true),
    ("i32", 32, true),
    ("i64", 64, true),
    ("int", 64, true),
    ("u8", 8, false),
    ("u16", 16, false),
    ("u32", 32, false),
    ("u64", 64, false),
    ("uint", 64, false),
];

struct Gen {
    rng: Rng,
    decls: String,
    procs: String,
    main: String,
}

impl Gen {
    fn int_ty(&mut self) -> (&'static str, u32, bool) {
        *self.rng.pick(&INTS)
    }

    /// A literal that fits in the type (small, so arithmetic stays readable; wrapping is
    /// still exercised by the multiplications).
    fn lit(&mut self, t: (&str, u32, bool)) -> i64 {
        let (_, bits, signed) = t;
        let span = if bits == 8 { 100 } else { 30000 };
        let v = self.rng.below(span) as i64;
        if signed && self.rng.chance(40) { -v } else { v }
    }

    fn lits(&mut self, t: (&str, u32, bool), n: usize) -> String {
        (0..n).map(|_| format!("{}", self.lit(t))).collect::<Vec<_>>().join(", ")
    }

    fn print_sum(arr: &str, n: usize) -> String {
        format!("\tsum := i64(0)\n\tfor i in 0 ..< {n} {{ sum = sum * 31 + i64({arr}[i]) }}\n\tprintf(\"%lld\\n\", sum)\n")
    }

    fn alias_ptr(&mut self, k: usize) {
        let t = self.int_ty();
        let n = 2 + self.rng.below(7) as usize;
        let (i, j) = (self.rng.below(n as u64), self.rng.below(n as u64));
        let lits = self.lits(t, n);
        let (a, b) = (self.lit(t), self.lit(t));
        let tn = t.0;
        writeln!(self.procs, "bump{k} :: proc(x: ^{tn}, d: {tn}) {{ x^ += d }}").unwrap();
        let mut body = format!("\tarr := [{n}]{tn}{{{lits}}}\n\tp := &arr[{i}]\n\tq := &arr[{j}]\n");
        writeln!(body, "\tp^ = p^ * 3 + {tn}({a})\n\tq^ = q^ - p^\n\tbump{k}(p, {tn}({b}))\n\tbump{k}(&arr[{j}], q^)").unwrap();
        writeln!(body, "\tprintf(\"%lld %lld\\n\", i64(p^), i64(q^))").unwrap();
        body += &Self::print_sum("arr", n);
        writeln!(self.procs, "s{k} :: proc() {{\n{body}}}").unwrap();
    }

    fn slices(&mut self, k: usize) {
        let t = self.int_ty();
        let tn = t.0;
        let n = 3 + self.rng.below(10) as usize;
        let lo = self.rng.below(n as u64 / 2) as usize;
        let hi = lo + 1 + self.rng.below((n - lo - 1) as u64 + 1) as usize;
        let len = hi - lo;
        let a = self.rng.below(len as u64) as usize;
        let b = a + self.rng.below((len - a) as u64 + 1) as usize;
        let m = self.lit(t);
        let lits = self.lits(t, n);
        let mut body = format!("\tarr := [{n}]{tn}{{{lits}}}\n\ts := arr[{lo}:{hi}]\n");
        writeln!(body, "\tfor i in 0 ..< len(s) {{ s[i] = s[i] * {tn}({m}) + {tn}(i) }}").unwrap();
        writeln!(body, "\tt := s[{a}:{b}]").unwrap();
        if b > a {
            writeln!(body, "\tt[0] += 1").unwrap();
        }
        writeln!(body, "\tacc := i64(0)\n\tfor v, i in s {{ acc += i64(v) * i64(i + 1) }}").unwrap();
        writeln!(body, "\tprintf(\"%lld %lld %lld\\n\", i64(len(s)), i64(len(t)), acc)").unwrap();
        if self.rng.chance(50) {
            writeln!(body, "\tw := arr[:]\n\tw2 := w[{lo}:]\n\tprintf(\"%lld %lld\\n\", i64(len(w2)), i64(w2[0]))").unwrap();
        }
        body += &Self::print_sum("arr", n);
        writeln!(self.procs, "s{k} :: proc() {{\n{body}}}").unwrap();
    }

    fn word(&mut self) -> String {
        let n = 1 + self.rng.below(8) as usize;
        (0..n).map(|_| (b'a' + self.rng.below(5) as u8) as char).collect()
    }

    fn strings(&mut self, k: usize) {
        let s = self.word() + &self.word();
        let len = s.len();
        let a = self.rng.below(len as u64) as usize;
        let b = a + self.rng.below((len - a) as u64 + 1) as usize;
        let other = if self.rng.chance(40) { s[a..b].to_string() } else { self.word() };
        let cases: Vec<String> = (0..3).map(|_| self.word()).collect();
        let mut body = format!("\tst := \"{s}\"\n\tsub := st[{a}:{b}]\n");
        writeln!(body, "\th := 0\n\tfor i in 0 ..< len(sub) {{ h = h * 31 + int(sub[i]) }}").unwrap();
        writeln!(body, "\to := \"{other}\"").unwrap();
        writeln!(
            body,
            "\tprintf(\"%lld %lld %d %d %d %d\\n\", i64(len(sub)), i64(h), sub == o ? 1 : 0, sub < o ? 1 : 0, sub >= o ? 1 : 0, sub != \"\" ? 1 : 0)"
        )
        .unwrap();
        writeln!(body, "\tswitch sub {{").unwrap();
        let mut seen = Vec::new();
        for (i, c) in cases.iter().chain(std::iter::once(&s[a..b].to_string())).enumerate() {
            if seen.contains(c) || c.is_empty() {
                continue;
            }
            seen.push(c.clone());
            writeln!(body, "\tcase \"{c}\": printf(\"case {i}\\n\")").unwrap();
        }
        writeln!(body, "\tcase: printf(\"default\\n\")\n\t}}").unwrap();
        writeln!(self.procs, "s{k} :: proc() {{\n{body}}}").unwrap();
    }

    fn groups(&mut self, k: usize) {
        let t = self.int_ty();
        let tn = t.0;
        let (x, y) = (self.lit(t), self.lit(t));
        writeln!(self.decls, "G{k} :: struct {{ a: {tn}, b: f64 }}").unwrap();
        writeln!(self.procs, "gi{k} :: proc(x: {tn}) -> i64 {{ return i64(x) * 2 }}").unwrap();
        writeln!(self.procs, "gf{k} :: proc(x: f64) -> i64 {{ return i64(x * 4) + 1 }}").unwrap();
        writeln!(self.procs, "gs{k} :: proc(x: G{k}) -> i64 {{ return i64(x.a) + i64(x.b) }}").unwrap();
        writeln!(self.procs, "gp{k} :: proc(x: ^{tn}) -> i64 {{ x^ += 1; return i64(x^) }}").unwrap();
        writeln!(self.procs, "g2{k} :: proc(x: {tn}, y: {tn}) -> i64 {{ return i64(x) - i64(y) }}").unwrap();
        writeln!(self.procs, "grp{k} :: proc{{gi{k}, gf{k}, gs{k}, gp{k}, g2{k}}}").unwrap();
        let q = self.rng.below(40) as f64 * 0.25;
        let body = format!(
            "\tv: {tn} = {x}\n\tprintf(\"%lld %lld %lld %lld %lld\\n\", grp{k}(v), grp{k}(f64({q})), grp{k}(G{k}{{v, {q}}}), grp{k}(&v), grp{k}(v, {tn}({y})))\n"
        );
        writeln!(self.procs, "s{k} :: proc() {{\n{body}}}").unwrap();
    }

    fn multi(&mut self, k: usize) {
        let t = self.int_ty();
        let tn = t.0;
        let (c, d) = (self.lit(t), self.lit(t));
        let lim = self.lit(t);
        writeln!(
            self.procs,
            "m{k} :: proc(x: {tn}) -> (lo: {tn}, hi: {tn}, ok: bool) {{\n\tlo = x\n\thi = x + {tn}({c})\n\tif x < {tn}({lim}) {{\n\t\treturn {tn}({d}), lo, false\n\t}}\n\tok = true\n\treturn\n}}"
        )
        .unwrap();
        let args: Vec<i64> = (0..3).map(|_| self.lit(t)).collect();
        let mut body = String::new();
        for (i, a) in args.iter().enumerate() {
            writeln!(body, "\ta{i}, b{i}, ok{i} := m{k}({tn}({a}))\n\tprintf(\"%lld %lld %d\\n\", i64(a{i}), i64(b{i}), ok{i} ? 1 : 0)").unwrap();
        }
        writeln!(body, "\t_, only, _ := m{k}({tn}({}))\n\tprintf(\"%lld\\n\", i64(only))", args[0]).unwrap();
        writeln!(self.procs, "s{k} :: proc() {{\n{body}}}").unwrap();
    }

    fn defers(&mut self, k: usize) {
        let n = 2 + self.rng.below(5);
        let stop = self.rng.below(n + 1);
        let skip = self.rng.below(n);
        let early = self.rng.below(n + 2);
        let body = format!(
            "\tdefer printf(\"d{k} end\\n\")\n\tfor i in 0 ..< {n} {{\n\t\tdefer printf(\"d{k} iter %d\\n\", i32(i))\n\t\tif i == {skip} {{\n\t\t\tdefer printf(\"d{k} skip\\n\")\n\t\t\tcontinue\n\t\t}}\n\t\tif i == {stop} {{ break }}\n\t\t{{\n\t\t\tdefer printf(\"d{k} inner %d\\n\", i32(i))\n\t\t\tif i == {early} {{ return }}\n\t\t}}\n\t}}\n\tprintf(\"d{k} after\\n\")\n"
        );
        writeln!(self.procs, "s{k} :: proc() {{\n{body}}}").unwrap();
    }

    fn eval_order(&mut self, k: usize) {
        writeln!(self.decls, "ord{k}: i64").unwrap();
        writeln!(self.decls, "EP{k} :: struct {{ a, b, c: i64 }}").unwrap();
        writeln!(self.procs, "nx{k} :: proc(tag: i64) -> i64 {{ ord{k} = ord{k} * 10 + tag; return tag }}").unwrap();
        writeln!(self.procs, "three{k} :: proc(a, b, c: i64) -> i64 {{ return a * 100 + b * 10 + c }}").unwrap();
        let mut tags: Vec<i64> = (1..10).collect();
        for i in (1..tags.len()).rev() {
            let j = self.rng.below(i as u64 + 1) as usize;
            tags.swap(i, j);
        }
        let t = &tags;
        let op = *self.rng.pick(&["+", "-", "*", "~"]);
        let body = format!(
            "\tord{k} = 0\n\tr := nx{k}({}) {op} nx{k}({}) * nx{k}({})\n\tprintf(\"%lld %lld\\n\", r, ord{k})\n\tord{k} = 0\n\tc := three{k}(nx{k}({}), nx{k}({}), nx{k}({}))\n\tprintf(\"%lld %lld\\n\", c, ord{k})\n\tord{k} = 0\n\tp := EP{k}{{nx{k}({}), nx{k}({}), nx{k}({})}}\n\tprintf(\"%lld %lld\\n\", p.a + p.b + p.c, ord{k})\n\tord{k} = 0\n\tx, y := nx{k}({}), nx{k}({})\n\tprintf(\"%lld %lld %lld\\n\", x, y, ord{k})\n",
            t[0], t[1], t[2], t[3], t[4], t[5], t[6], t[7], t[8], t[0], t[1]
        );
        writeln!(self.procs, "s{k} :: proc() {{\n{body}}}").unwrap();
    }

    fn globals(&mut self, k: usize) {
        let t = self.int_ty();
        let tn = t.0;
        let n = 1 + self.rng.below(6) as usize;
        let lits = self.lits(t, n);
        writeln!(self.decls, "GS{k} :: struct {{ x: {tn}, arr: [{n}]{tn} }}").unwrap();
        // Compound-literal global initializers are not supported by Vili yet (docs: known
        // limitations), so the global array is zero-initialized and filled at run time.
        writeln!(self.decls, "gs{k}: GS{k}\ngarr{k}: [{n}]{tn}").unwrap();
        writeln!(self.procs, "gset{k} :: proc(p: ^GS{k}, d: {tn}) {{\n\tp.x += d\n\tfor i in 0 ..< {n} {{ p.arr[i] = garr{k}[i] + p.x }}\n}}").unwrap();
        let (d1, d2) = (self.lit(t), self.lit(t));
        let i = self.rng.below(n as u64);
        let mut body =
            format!("\tgarr{k} = {{{lits}}}\n\tgset{k}(&gs{k}, {tn}({d1}))\n\tq := &garr{k}[{i}]\n\tq^ = gs{k}.arr[{i}] * 2\n\tgset{k}(&gs{k}, {tn}({d2}))\n");
        writeln!(body, "\tprintf(\"%lld\\n\", i64(gs{k}.x))").unwrap();
        body += &Self::print_sum(&format!("gs{k}.arr"), n);
        body += &Self::print_sum(&format!("garr{k}"), n).replace("sum", "sum2");
        writeln!(self.procs, "s{k} :: proc() {{\n{body}}}").unwrap();
    }

    fn copies(&mut self, k: usize) {
        let t = self.int_ty();
        let tn = t.0;
        let n = 1 + self.rng.below(5) as usize;
        let lits = self.lits(t, n);
        let (a, b) = (self.lit(t), self.lit(t));
        let fi = self.rng.below(n as u64);
        writeln!(self.decls, "CS{k} :: struct {{ tag: {tn}, arr: [{n}]{tn}, inner: struct {{ v: {tn} }} }}").unwrap();
        writeln!(self.procs, "cmod{k} :: proc(c: CS{k}) -> CS{k} {{\n\tr := c\n\tr.arr[{fi}] += {tn}({b})\n\tr.inner.v = r.tag\n\treturn r\n}}").unwrap();
        let mut body =
            format!("\tx := CS{k}{{tag = {tn}({a}), arr = {{{lits}}}}}\n\ty := x\n\ty.tag += 1\n\tz := cmod{k}(y)\n\tpf := &z.arr[{fi}]\n\tpf^ *= 3\n");
        writeln!(body, "\tw := x.arr\n\tw[0] = 7").unwrap();
        writeln!(body, "\tprintf(\"%lld %lld %lld %lld %lld %lld\\n\", i64(x.tag), i64(y.tag), i64(z.inner.v), i64(x.arr[{fi}]), i64(z.arr[{fi}]), i64(w[0]))")
            .unwrap();
        writeln!(self.procs, "s{k} :: proc() {{\n{body}}}").unwrap();
    }

    fn conversions(&mut self, k: usize) {
        let mut body = String::new();
        for _ in 0..4 {
            let from = self.int_ty();
            let to = self.int_ty();
            let v = self.lit(from);
            writeln!(body, "\t{{\n\t\tv: {} = {v}\n\t\tprintf(\"%lld\\n\", i64({}(v)))\n\t}}", from.0, to.0).unwrap();
        }
        // Float <-> integer within range.
        let q = (self.rng.below(400) as f64 - 200.0) * 0.25;
        let ft = *self.rng.pick(&["f32", "f64"]);
        writeln!(body, "\t{{\n\t\tf: {ft} = {q}\n\t\ti := i32(f)\n\t\tg := f64(i) + f64(f)\n\t\tprintf(\"%d %.3f\\n\", i, g)\n\t}}").unwrap();
        writeln!(self.decls, "DI{k} :: distinct i32").unwrap();
        let d = self.rng.below(1000) as i32 - 500;
        writeln!(body, "\t{{\n\t\td := DI{k}({d})\n\t\td = d * 3 + 1\n\t\tprintf(\"%d\\n\", i32(d))\n\t}}").unwrap();
        writeln!(self.procs, "s{k} :: proc() {{\n{body}}}").unwrap();
    }

    fn enums(&mut self, k: usize) {
        let n = 2 + self.rng.below(6) as usize;
        let base = self.rng.below(3);
        let members: Vec<String> = (0..n).map(|i| format!("M{i}")).collect();
        writeln!(self.decls, "EN{k} :: enum u8 {{ {} = {base}, {} }}", members[0], members[1..].join(", ")).unwrap();
        writeln!(self.decls, "BS{k} :: bit_set[EN{k}; u16]").unwrap();
        let pick = |rng: &mut Rng| -> String {
            let mut v: Vec<String> = members.iter().filter(|_| rng.chance(50)).map(|m| format!(".{m}")).collect();
            if v.is_empty() {
                v.push(format!(".{}", members[0]));
            }
            v.join(", ")
        };
        let (a, b) = (pick(&mut self.rng), pick(&mut self.rng));
        let probe = self.rng.below(n as u64);
        let body = format!(
            "\ta := BS{k}{{{a}}}\n\tb := BS{k}{{{b}}}\n\tu := a | b\n\tx := a & b\n\td := a - b\n\tprintf(\"%lld %lld %lld %d %d %d\\n\", i64(card(u)), i64(card(x)), i64(card(d)), .M{probe} in a ? 1 : 0, a <= u ? 1 : 0, x == a ? 1 : 0)\n\tt := 0\n\tfor i in {base} ..= {last} {{ if EN{k}(i) in u {{ t = t * 10 + i + 1 }} }}\n\tprintf(\"%lld %d\\n\", i64(t), i32(EN{k}.M{}))\n",
            n - 1,
            last = base as usize + n - 1
        );
        writeln!(self.procs, "s{k} :: proc() {{\n{body}}}").unwrap();
    }
}

pub fn program(seed: u64) -> String {
    sized(seed, None)
}

/// A program of `snippets` snippets (`None`: 8-15, the differential-test size). Large
/// sizes are the M3B aggregate-heavy benchmark workloads (`difftest sem-emit`).
pub fn sized(seed: u64, snippets: Option<usize>) -> String {
    let mut g = Gen { rng: Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1), decls: String::new(), procs: String::new(), main: String::new() };
    let n = match snippets {
        Some(n) => n,
        None => 8 + g.rng.below(8) as usize,
    };
    for k in 0..n {
        match g.rng.below(11) {
            0 => g.alias_ptr(k),
            1 => g.slices(k),
            2 => g.strings(k),
            3 => g.groups(k),
            4 => g.multi(k),
            5 => g.defers(k),
            6 => g.eval_order(k),
            7 => g.globals(k),
            8 => g.copies(k),
            9 => g.conversions(k),
            _ => g.enums(k),
        }
        writeln!(g.main, "\ts{k}()").unwrap();
    }
    format!(
        "// Generated by `difftest sem` (seed {seed}).\npackage main\n\nforeign import libc \"system:System\"\nforeign libc {{\n\tprintf :: proc \"c\" (fmt: cstring, #c_vararg args: ..any) -> i32 ---\n}}\n\n{}\n{}\nmain :: proc() {{\n{}}}\n",
        g.decls, g.procs, g.main
    )
}

pub fn run(env: &Env, n: usize, seed: u64) -> bool {
    let dir = env.work.join("sem");
    std::fs::create_dir_all(&dir).unwrap();
    let seeds: Vec<u64> = (0..n as u64).map(|i| seed.wrapping_mul(1_000_003).wrapping_add(i)).collect();
    let t = crate::parallel(
        &seeds,
        |s| format!("seed {s}"),
        |&s| {
            let path = dir.join(format!("sem_{s}.odin"));
            std::fs::write(&path, program(s)).unwrap();
            compare_three(env, &path, &format!("sem_{s}"), None).map_err(|e| format!("{e} (reproducer: {})", path.display()))
        },
    );
    println!("== sem ({n} programs; official vs {} + interpreter): {} passed, {} failed", env.backends.join(", "), t.pass, t.fail.len());
    for f in &t.fail {
        println!("FAIL {f}");
    }
    t.fail.is_empty()
}
