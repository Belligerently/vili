//! Random program generator for differential testing (official vs native vs interpreter).
//!
//! Programs stress the semantics M1 must reproduce exactly: wrapping arithmetic at every
//! integer width, signed/unsigned division and remainder (including `MIN / -1`), shifts by
//! amounts at and beyond the bit width, conversions, comparisons, short-circuit operators,
//! ternaries, compound assignment and left-to-right evaluation order (observed through a
//! side-effecting `tick` procedure that hashes every value it sees into a global).
//!
//! All operands are runtime values (procedure parameters), so the official compiler cannot
//! fold them away; constants appear only next to a runtime operand. Divisors are forced
//! non-zero with `| 1`, so no program traps.
//!
//! M2 additions (backend stress): float comparisons; exceptional float values made at run
//! time (inf, NaN, -0 from runtime zeros and huge values, never converted to integers,
//! whose out-of-range conversion is unspecified); nested loops with labelled
//! `break`/`continue`; calls to generated procedures with 10–20 mixed integer/float
//! parameters (register and stack arguments) whose arguments have observable evaluation
//! order; recursion; globals of several types; register pressure (24 simultaneously live
//! values); values live across calls; a large-frame procedure (> 4 KiB of locals).

use crate::{Env, compare_three};
use std::fmt::Write;
use std::path::PathBuf;

pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}

#[derive(Clone, Copy, PartialEq)]
struct IntT {
    name: &'static str,
    bits: u32,
    signed: bool,
}

const INTS: &[IntT] = &[
    IntT { name: "i8", bits: 8, signed: true },
    IntT { name: "i16", bits: 16, signed: true },
    IntT { name: "i32", bits: 32, signed: true },
    IntT { name: "i64", bits: 64, signed: true },
    IntT { name: "int", bits: 64, signed: true },
    IntT { name: "u8", bits: 8, signed: false },
    IntT { name: "u16", bits: 16, signed: false },
    IntT { name: "u32", bits: 32, signed: false },
    IntT { name: "u64", bits: 64, signed: false },
    IntT { name: "uint", bits: 64, signed: false },
];
const FLOATS: &[&str] = &["f32", "f64"];
const VARS_PER_TYPE: usize = 2;

impl IntT {
    fn min(self) -> i128 {
        if self.signed { -(1i128 << (self.bits - 1)) } else { 0 }
    }
    fn max(self) -> i128 {
        if self.signed { (1i128 << (self.bits - 1)) - 1 } else { (1i128 << self.bits) - 1 }
    }
    fn var(self, i: usize) -> String {
        format!("v_{}_{i}", self.name)
    }
}

struct Gen {
    rng: Rng,
    out: String,
    indent: usize,
    loop_depth: usize,
    labels: usize,
    /// Signatures of the generated many-parameter procedures (`mp_K`).
    mps: Vec<Vec<Param>>,
}

#[derive(Clone, Copy)]
enum Param {
    Int(IntT),
    Float(&'static str),
}

/// Globals read and written by generated statements.
const GLOBALS: &[IntT] = &[
    IntT { name: "i8", bits: 8, signed: true },
    IntT { name: "u16", bits: 16, signed: false },
    IntT { name: "i32", bits: 32, signed: true },
    IntT { name: "u64", bits: 64, signed: false },
];

impl Gen {
    /// An interesting constant of type `t`, always written so it is representable.
    fn constant(&mut self, t: IntT) -> String {
        let v: i128 = match self.rng.below(8) {
            0 => t.min(),
            1 => t.max(),
            2 => 0,
            3 => 1,
            4 if t.signed => -1,
            5 => t.bits as i128 - 1,
            6 => t.bits as i128,
            _ => {
                let span = (t.max() - t.min()) as u128 + 1;
                t.min() + (self.rng.next() as u128 % span) as i128
            }
        };
        // Negative literals need parentheses inside larger expressions.
        if v < 0 { format!("({v})") } else { v.to_string() }
    }

    fn leaf(&mut self, t: IntT, allow_const: bool) -> String {
        let r = self.rng.below(100);
        if allow_const && r < 15 {
            return self.constant(t);
        }
        let v = t.var(self.rng.below(VARS_PER_TYPE as u64) as usize);
        if r < 20 {
            return format!("tick_{}({v})", t.name);
        }
        if r < 30 {
            let g = *self.rng.pick(GLOBALS);
            return format!("{}(gl_{})", t.name, g.name);
        }
        if r < 45 {
            let from = *self.rng.pick(INTS);
            let fv = from.var(self.rng.below(VARS_PER_TYPE as u64) as usize);
            return format!("{}({fv})", t.name);
        }
        v
    }

    /// A shift amount: an unsigned runtime value in 0..=127 (often >= the bit width).
    fn amount(&mut self) -> String {
        let from = *self.rng.pick(INTS);
        let v = from.var(self.rng.below(VARS_PER_TYPE as u64) as usize);
        match self.rng.below(3) {
            0 => format!("(u8({v}) & 127)"),
            1 => format!("(uint({v}) & 63)"),
            _ => format!("(u32({v}) % 70)"),
        }
    }

    fn int_expr(&mut self, t: IntT, depth: u32, allow_const: bool) -> String {
        if depth == 0 || self.rng.chance(25) {
            return self.leaf(t, allow_const);
        }
        let d = depth - 1;
        match self.rng.below(20) {
            0 => format!("-{}", self.paren(t, d)),
            1 => format!("~{}", self.paren(t, d)),
            2..=11 => {
                let op = *self.rng.pick(&["+", "-", "*", "&", "|", "~", "&~", "+", "-", "*"]);
                let a = self.int_expr(t, d, false);
                let b = self.int_expr(t, d, true);
                format!("({a} {op} {b})")
            }
            12..=14 => {
                let op = *self.rng.pick(&["/", "%", "%%"]);
                let a = self.int_expr(t, d, false);
                let b = self.int_expr(t, d, true);
                format!("({a} {op} ({b} | 1))")
            }
            15..=16 => {
                let op = *self.rng.pick(&["<<", ">>"]);
                let a = self.int_expr(t, d, false);
                let n = self.amount();
                format!("({a} {op} {n})")
            }
            17 => {
                let c = self.cond(d);
                let a = self.int_expr(t, d, false);
                let b = self.int_expr(t, d, true);
                format!("({a} if {c} else {b})")
            }
            _ => {
                let from = *self.rng.pick(INTS);
                let x = self.int_expr(from, d, false);
                format!("{}({x})", t.name)
            }
        }
    }

    fn paren(&mut self, t: IntT, d: u32) -> String {
        let e = self.int_expr(t, d, false);
        if e.starts_with('(') { e } else { format!("({e})") }
    }

    fn cond(&mut self, depth: u32) -> String {
        let d = depth.min(2);
        match self.rng.below(6) {
            0 => {
                let a = self.cond(d.saturating_sub(1));
                let b = self.cond(d.saturating_sub(1));
                let op = *self.rng.pick(&["&&", "||"]);
                format!("({a} {op} {b})")
            }
            1 => format!("!{}", self.cmp(d)),
            2 => {
                let f = *self.rng.pick(FLOATS);
                let a = self.float_expr(f, d.min(1));
                let b = self.float_expr(f, d.min(1));
                let op = *self.rng.pick(&["==", "!=", "<", "<=", ">", ">="]);
                format!("({a} {op} {b})")
            }
            _ => self.cmp(d),
        }
    }

    fn cmp(&mut self, d: u32) -> String {
        let t = *self.rng.pick(INTS);
        let a = self.int_expr(t, d, false);
        let b = self.int_expr(t, d, true);
        let op = *self.rng.pick(&["==", "!=", "<", "<=", ">", ">="]);
        format!("({a} {op} {b})")
    }

    fn float_expr(&mut self, f: &str, depth: u32) -> String {
        if depth == 0 || self.rng.chance(30) {
            return match self.rng.below(4) {
                0 => {
                    let t = *self.rng.pick(INTS);
                    format!("{f}({})", t.var(self.rng.below(VARS_PER_TYPE as u64) as usize))
                }
                1 => format!("{f}({})", self.rng.pick(&["0.1", "1.5", "-2.25", "1e10", "3.0e-5", "0.3"])),
                2 if self.rng.chance(30) => {
                    // Exceptional values computed at run time: inf, -inf, NaN, -0.
                    let s = if f == "f32" { "32" } else { "64" };
                    self.rng
                        .pick(&[
                            format!("(fbig{s} * fbig{s})"),
                            format!("(-fbig{s} * fbig{s})"),
                            format!("(fzero{s} / fzero{s})"),
                            format!("(-fzero{s})"),
                            format!("(v_{f}_0 / fzero{s})"),
                        ])
                        .clone()
                }
                _ => format!("v_{f}_{}", self.rng.below(VARS_PER_TYPE as u64)),
            };
        }
        let d = depth - 1;
        match self.rng.below(10) {
            0 => format!("-({})", self.float_expr(f, d)),
            1 => {
                let other = if f == "f32" { "f64" } else { "f32" };
                format!("{f}({})", self.float_expr(other, d))
            }
            2 => {
                let c = self.cond(d);
                format!("({} if {c} else {})", self.float_expr(f, d), self.float_expr(f, d))
            }
            _ => {
                let op = *self.rng.pick(&["+", "-", "*", "/"]);
                let (a, b) = (self.float_expr(f, d), self.float_expr(f, d));
                // Odin rejects a constant divided by a constant zero at compile time
                // ("Division by zero not allowed"), and a constant divisor such as
                // `f64(3.0e-5) - f64(3.0e-5)` can fold to zero: keep the dividend run-time.
                let a = if op == "/" && is_const_expr(&a) && is_const_expr(&b) { format!("({a} + fzero{})", &f[1..]) } else { a };
                format!("({a} {op} {b})")
            }
        }
    }

    fn line(&mut self, s: &str) {
        for _ in 0..self.indent {
            self.out.push('\t');
        }
        self.out += s;
        self.out.push('\n');
    }

    fn print_int(&mut self, t: IntT, e: &str) {
        let (fmt, conv) = if t.signed { ("%lld", "i64") } else { ("%llu", "u64") };
        self.line(&format!("printf(\"{} {fmt}\\n\", {conv}({e}))", t.name));
    }

    fn arg_for(&mut self, p: Param) -> String {
        match p {
            Param::Int(t) => self.int_expr(t, 2, true),
            Param::Float(f) => self.float_expr(f, 1),
        }
    }

    fn stmt(&mut self, depth: u32) {
        if self.rng.chance(30) {
            return self.stmt_m2(depth);
        }
        match self.rng.below(16) {
            0..=6 => {
                let t = *self.rng.pick(INTS);
                let v = t.var(self.rng.below(VARS_PER_TYPE as u64) as usize);
                let e = self.int_expr(t, 3, false);
                let op = *self.rng.pick(&["=", "=", "=", "+=", "-=", "*=", "~=", "|=", "&="]);
                self.line(&format!("{v} {op} {e}"));
                self.print_int(t, &v);
            }
            7 => {
                let t = *self.rng.pick(INTS);
                let v = t.var(self.rng.below(VARS_PER_TYPE as u64) as usize);
                let op = *self.rng.pick(&["/=", "%=", "%%="]);
                let e = self.int_expr(t, 2, true);
                self.line(&format!("{v} {op} ({e} | 1)"));
                self.print_int(t, &v);
            }
            8 => {
                let t = *self.rng.pick(INTS);
                let v = t.var(self.rng.below(VARS_PER_TYPE as u64) as usize);
                let op = *self.rng.pick(&["<<=", ">>="]);
                let n = self.amount();
                self.line(&format!("{v} {op} {n}"));
                self.print_int(t, &v);
            }
            9 => {
                let f = *self.rng.pick(FLOATS);
                let v = format!("v_{f}_{}", self.rng.below(VARS_PER_TYPE as u64));
                let e = self.float_expr(f, 3);
                self.line(&format!("{v} = {e}"));
                self.line(&format!("printf(\"{f} %.17g\\n\", f64({v}))"));
            }
            10 => {
                let c = self.cond(2);
                self.line(&format!("printf(\"cond %d\\n\", i32({c}))"));
            }
            11 if depth > 0 => {
                let c = self.cond(2);
                self.line(&format!("if {c} {{"));
                self.block(depth - 1, 3);
                self.line("} else {");
                self.block(depth - 1, 2);
                self.line("}");
            }
            12 if depth > 0 && self.loop_depth < 2 => {
                let n = self.rng.below(4) + 1;
                let i = format!("i{}", self.loop_depth);
                self.line(&format!("for {i} in 0..<{n} {{"));
                self.loop_depth += 1;
                self.block(depth - 1, 3);
                self.loop_depth -= 1;
                self.line("}");
            }
            13 if depth > 0 => {
                let t = *self.rng.pick(INTS);
                let e = self.int_expr(t, 2, false);
                self.line(&format!("switch {e} & 3 {{"));
                for (label, n) in [("case 0:", 2), ("case 1, 2:", 1), ("case:", 1)] {
                    self.line(label);
                    self.block(depth - 1, n);
                }
                self.line("}");
            }
            _ => {
                let t = *self.rng.pick(INTS);
                let e = self.int_expr(t, 4, false);
                self.print_int(t, &e);
            }
        }
    }

    /// Statements added for M2 (backend stress).
    fn stmt_m2(&mut self, depth: u32) {
        match self.rng.below(8) {
            0 if depth > 0 && self.loop_depth == 0 => {
                // Nested loops with labelled break/continue.
                self.labels += 1;
                let l = format!("outer{}", self.labels);
                let (n, m) = (self.rng.below(4) + 1, self.rng.below(4) + 1);
                self.line(&format!("{l}: for i0 in 0..<{n} {{"));
                self.indent += 1;
                self.line(&format!("for i1 in 0..<{m} {{"));
                self.loop_depth = 2;
                self.indent += 1;
                for (kw, p) in [("continue", 25), (&format!("continue {l}") as &str, 20), ("break", 15), (&format!("break {l}") as &str, 10)] {
                    if self.rng.chance(p + 40) {
                        let c = self.cond(1);
                        self.line(&format!("if {c} {{ {kw} }}"));
                    }
                    self.stmt(0);
                }
                self.indent -= 1;
                self.loop_depth = 0;
                self.line("}");
                self.indent -= 1;
                self.line("}");
            }
            1 | 2 => {
                // Many mixed parameters; arguments evaluated left to right (observable via tick).
                let k = self.rng.below(self.mps.len() as u64) as usize;
                let ps = self.mps[k].clone();
                let args: Vec<String> = ps.iter().map(|&p| self.arg_for(p)).collect();
                self.line(&format!("printf(\"mp{k} %llu\\n\", mp_{k}({}))", args.join(", ")));
            }
            3 => {
                let t = *self.rng.pick(INTS);
                let n = self.int_expr(t, 1, false);
                let at = *self.rng.pick(INTS);
                let a = self.int_expr(at, 2, false);
                let f = self.float_expr("f64", 1);
                self.line(&format!("printf(\"rec %lld\\n\", rec(i32(u8({n}) & 15), i64({a}), {f}))"));
            }
            4 => {
                // Register pressure: 24 values live at once.
                self.line("{");
                self.indent += 1;
                for j in 0..24 {
                    let e = self.int_expr(INTS[3], 1, false);
                    self.line(&format!("t{j} := {e}"));
                }
                let all: Vec<String> = (0..24).map(|j| format!("u64(t{j}) * {}", 2 * j + 1)).collect();
                self.line(&format!("printf(\"rp %llu\\n\", {})", all.join(" ~ ")));
                self.indent -= 1;
                self.line("}");
            }
            5 => {
                // Values live across calls.
                self.line("{");
                self.indent += 1;
                let a = self.int_expr(INTS[3], 2, false);
                let f = self.float_expr("f64", 2);
                self.line(&format!("la := {a}"));
                self.line(&format!("lf := {f}"));
                let k = self.rng.below(self.mps.len() as u64) as usize;
                let ps = self.mps[k].clone();
                let args: Vec<String> = ps.iter().map(|&p| self.arg_for(p)).collect();
                self.line(&format!("lc := mp_{k}({})", args.join(", ")));
                self.line("ld := big_frame(la)");
                self.line("printf(\"live %lld %.17g %llu %lld\\n\", la, lf, lc, ld)");
                self.indent -= 1;
                self.line("}");
            }
            _ => {
                let g = *self.rng.pick(GLOBALS);
                let e = self.int_expr(g, 2, false);
                let op = *self.rng.pick(&["=", "+=", "~=", "*="]);
                self.line(&format!("gl_{} {op} {e}", g.name));
                self.print_int(g, &format!("gl_{}", g.name));
            }
        }
    }

    fn block(&mut self, depth: u32, n: usize) {
        self.indent += 1;
        for _ in 0..n {
            self.stmt(depth);
        }
        self.indent -= 1;
    }
}

fn arg(rng: &mut Rng, t: IntT) -> String {
    let v: i128 = match rng.below(6) {
        0 => t.min(),
        1 => t.max(),
        2 if t.signed => rng.below(7) as i128 - 3,
        2 => rng.below(4) as i128,
        _ => {
            let span = (t.max() - t.min()) as u128 + 1;
            t.min() + (rng.next() as u128 % span) as i128
        }
    };
    v.to_string()
}

pub fn program(seed: u64, stmts: usize) -> String {
    let mut g = Gen { rng: Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1), out: String::new(), indent: 0, loop_depth: 0, labels: 0, mps: Vec::new() };
    let mut s = String::new();
    writeln!(s, "// Generated by `difftest gen` (seed {seed}).").unwrap();
    s +=
        "package main\n\nforeign import libc \"system:System\"\nforeign libc {\n\tprintf :: proc \"c\" (fmt: cstring, #c_vararg args: ..any) -> i32 ---\n}\n\n";
    s += "g: u64 = 1469598103934665603\n\n";
    for t in INTS {
        writeln!(s, "tick_{0} :: proc(x: {0}) -> {0} {{\n\tg = (g ~ u64(x)) * 1099511628211\n\treturn x\n}}", t.name).unwrap();
    }
    for gl in GLOBALS {
        let v = arg(&mut g.rng, *gl);
        writeln!(s, "gl_{}: {} = {v}", gl.name, gl.name).unwrap();
    }
    s += "fzero32: f32 = 0\nfbig32: f32 = 3.0e38\nfzero64: f64 = 0\nfbig64: f64 = 1.0e300\n";
    // Procedures with many mixed parameters (beyond the 8 + 8 argument registers).
    for k in 0..3 {
        let n = 10 + g.rng.below(11) as usize;
        let ps: Vec<Param> = (0..n).map(|_| if g.rng.chance(35) { Param::Float(g.rng.pick(FLOATS)) } else { Param::Int(*g.rng.pick(INTS)) }).collect();
        let decl: Vec<String> = ps
            .iter()
            .enumerate()
            .map(|(i, p)| match p {
                Param::Int(t) => format!("a{i}: {}", t.name),
                Param::Float(f) => format!("a{i}: {f}"),
            })
            .collect();
        writeln!(s, "mp_{k} :: proc({}) -> u64 {{\n\th: u64 = 1469598103934665603\n\tfs: f64 = 0", decl.join(", ")).unwrap();
        for (i, p) in ps.iter().enumerate() {
            match p {
                Param::Int(_) => writeln!(s, "\th = (h ~ u64(a{i})) * 1099511628211").unwrap(),
                Param::Float(_) => writeln!(s, "\tfs = fs * 0.5 + f64(a{i})\n\th = h * 31 + (1 if a{i} > 0.5 else 2)").unwrap(),
            }
        }
        writeln!(s, "\tprintf(\"mp{k} fs %.17g\\n\", fs)\n\treturn h\n}}").unwrap();
        g.mps.push(ps);
    }
    s += "rec :: proc(n: i32, a: i64, f: f64) -> i64 {\n\tif n <= 0 { return a ~ i64(g & 255) }\n\tr := rec(n - 1, a * 3 + i64(n), f * 0.5 + 1.0)\n\tif f > 2.0 { return r + 1 }\n\treturn r ~ i64(n)\n}\n";
    // A frame larger than 4 KiB: 520 locals.
    s += "big_frame :: proc(x: i64) -> i64 {\n\tb0 := x\n";
    for j in 1..520 {
        writeln!(s, "\tb{j} := b{} * {} + {j}", j - 1, 3 + (j % 5)).unwrap();
    }
    s += "\treturn b519 ~ b260 ~ b7\n}\n";
    let mut params = Vec::new();
    let mut args = Vec::new();
    for t in INTS {
        for i in 0..VARS_PER_TYPE {
            params.push(format!("p_{}_{i}: {}", t.name, t.name));
            args.push(arg(&mut g.rng, *t));
        }
    }
    for f in FLOATS {
        for i in 0..VARS_PER_TYPE {
            params.push(format!("p_{f}_{i}: {f}"));
            args.push(g.rng.pick(&["0.5", "-1.25", "3.0e5", "1e-3", "7.0"]).to_string());
        }
    }
    writeln!(s, "\nrun :: proc({}) {{", params.join(", ")).unwrap();
    for t in INTS {
        for i in 0..VARS_PER_TYPE {
            writeln!(s, "\t{} := p_{}_{i}", t.var(i), t.name).unwrap();
        }
    }
    for f in FLOATS {
        for i in 0..VARS_PER_TYPE {
            writeln!(s, "\tv_{f}_{i} := p_{f}_{i}").unwrap();
        }
    }
    g.indent = 1;
    for _ in 0..stmts {
        g.stmt(2);
    }
    s += &g.out;
    s += "\tprintf(\"g %llu\\n\", g)\n}\n\n";
    writeln!(s, "main :: proc() {{\n\trun({})\n}}", args.join(", ")).unwrap();
    s
}

pub fn run(env: &Env, n: usize, seed: u64) -> bool {
    let dir = env.work.join("gen");
    std::fs::create_dir_all(&dir).unwrap();
    let items: Vec<(u64, PathBuf)> = (0..n as u64)
        .map(|i| {
            let s = seed.wrapping_mul(1_000_003).wrapping_add(i);
            let path = dir.join(format!("gen_{s}.odin"));
            std::fs::write(&path, program(s, 40)).unwrap();
            (s, path)
        })
        .collect();
    let t = crate::parallel(
        &items,
        |(s, _)| format!("seed {s}"),
        |(s, p)| compare_three(env, p, &format!("gen_{s}"), None).map_err(|e| format!("{} ({})", e, p.display())),
    );
    println!("== gen ({n} programs, 40 statements each): {} passed, {} failed", t.pass, t.fail.len());
    for f in &t.fail {
        println!("FAIL {f}");
    }
    t.fail.is_empty()
}

/// True if a generated expression references no variable (so Odin may fold it to a constant).
fn is_const_expr(e: &str) -> bool {
    !e.contains("v_") && !e.contains("fzero") && !e.contains("fbig")
}
