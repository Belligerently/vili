//! Randomized C <-> Odin ABI matrix (`difftest abi N [SEED]`).
//!
//! Every program pairs an Odin file with a C file compiled independently by clang. The
//! oracle does not compare two implementations: each value is generated here and embedded
//! as a literal on *both* sides, so a callee checks every argument it receives (C by exact
//! bit pattern, Odin with `!=`) and a caller checks every result. A program prints
//! `BAD ...` lines for mismatches and ends with `abi done o_bad=0 c_bad=0`. Additionally,
//! every backend's output must equal the official compiler's.
//!
//! Coverage per program: Odin -> C calls (all scalar widths, signed/unsigned, f32/f64,
//! bool; up to 24 arguments, so more than 8 integer and more than 8 float arguments, stack
//! arguments with Apple's natural-alignment packing, narrow-integer extension, narrow
//! returns); C -> Odin calls of `@(export) proc "c"` procedures from C code that keeps
//! values live in callee-saved registers across the call (forced with empty inline-asm
//! barriers) and verifies them afterwards; variadic C callees reading promoted arguments
//! with `va_arg` after fixed register and stack arguments; values live across calls on the
//! Odin side; and a mutually recursive C <-> Odin chain with mixed argument classes.
//! M3B adds aggregates: random structs (mixed scalars, arrays, nested records, homogeneous
//! float aggregates, `#packed`, `#align(16)`) declared identically on both sides, whose
//! `size_of`/`align_of`/`offset_of` are checked against clang's, passed by value in both
//! directions among scalars and returned; every leaf is checked, C callees overwrite their
//! aggregate parameters and the Odin caller checks its own values survived. The C side is
//! compiled at -O0, -O1, -O2 or -Os (by seed).
//! Reproducers stay in work/difftest/abi/<seed>/.

use crate::progen::Rng;
use crate::{Env, official_build, run_exe, show, vili};
use std::fmt::Write;
use std::path::Path;
use std::process::Command;

#[derive(Clone, Copy, PartialEq, Debug)]
enum T {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
    Bool,
}

const ALL: [T; 11] = [T::I8, T::U8, T::I16, T::U16, T::I32, T::U32, T::I64, T::U64, T::F32, T::F64, T::Bool];
const VARARG: [T; 10] = [T::I8, T::U8, T::I16, T::U16, T::I32, T::U32, T::I64, T::U64, T::F32, T::F64];

impl T {
    fn odin(self) -> &'static str {
        ["i8", "u8", "i16", "u16", "i32", "u32", "i64", "u64", "f32", "f64", "bool"][self as usize]
    }
    fn c(self) -> &'static str {
        ["int8_t", "uint8_t", "int16_t", "uint16_t", "int32_t", "uint32_t", "int64_t", "uint64_t", "float", "double", "bool"][self as usize]
    }
    /// C type `va_arg` must use after the default argument promotions.
    fn promoted_c(self) -> &'static str {
        match self {
            T::I8 | T::I16 | T::I32 => "int",
            T::U8 | T::U16 | T::U32 => "unsigned",
            T::I64 => "long long",
            T::U64 => "unsigned long long",
            T::F32 | T::F64 => "double",
            T::Bool => "int",
        }
    }
    fn bits(self) -> u32 {
        match self {
            T::I8 | T::U8 | T::Bool => 8,
            T::I16 | T::U16 => 16,
            T::I32 | T::U32 | T::F32 => 32,
            T::I64 | T::U64 | T::F64 => 64,
        }
    }
    fn signed(self) -> bool {
        matches!(self, T::I8 | T::I16 | T::I32 | T::I64)
    }
}

/// A value of type `t` as its bit pattern (integers truncated to the width).
#[derive(Clone, Copy)]
struct V {
    t: T,
    bits: u64,
}

impl V {
    fn mask(t: T) -> u64 {
        if t.bits() == 64 { u64::MAX } else { (1u64 << t.bits()) - 1 }
    }
    /// Sign-extended value of a signed integer.
    fn sval(self) -> i64 {
        let sh = 64 - self.t.bits();
        ((self.bits << sh) as i64) >> sh
    }

    /// `nan_ok`: NaNs are only generated where the check compares bit patterns (C side).
    fn make(rng: &mut Rng, t: T, nan_ok: bool) -> V {
        let bits = match t {
            T::Bool => rng.below(2),
            T::F32 => {
                let specials = [0x8000_0000u64, 0, 0x7f80_0000, 0xff80_0000, 0x0000_0001, 0x807f_ffff, 0x7f7f_ffff, 0x3f80_0000, 0x7fc0_0001];
                if rng.chance(35) {
                    let n = if nan_ok { specials.len() } else { specials.len() - 1 };
                    specials[rng.below(n as u64) as usize]
                } else {
                    let e = 1 + rng.below(254);
                    (rng.below(2) << 31) | (e << 23) | (rng.next() & 0x7f_ffff)
                }
            }
            T::F64 => {
                let specials = [
                    0x8000_0000_0000_0000u64,
                    0,
                    0x7ff0_0000_0000_0000,
                    0xfff0_0000_0000_0000,
                    1,
                    0x7fef_ffff_ffff_ffff,
                    0x3ff0_0000_0000_0000,
                    0x7ff8_0000_0000_0042,
                ];
                if rng.chance(35) {
                    let n = if nan_ok { specials.len() } else { specials.len() - 1 };
                    specials[rng.below(n as u64) as usize]
                } else {
                    let e = 1 + rng.below(2046);
                    (rng.below(2) << 63) | (e << 52) | (rng.next() & 0xf_ffff_ffff_ffff)
                }
            }
            _ => {
                let m = Self::mask(t);
                let (min, max) = if t.signed() { (1u64 << (t.bits() - 1), m >> 1) } else { (0, m) };
                match rng.below(7) {
                    0 => min,
                    1 => max,
                    2 => 0,
                    3 => 1,
                    4 => m, // -1 for signed types
                    5 => min.wrapping_add(1) & m,
                    _ => rng.next() & m,
                }
            }
        };
        V { t, bits }
    }

    fn is_nan(self) -> bool {
        match self.t {
            T::F32 => f32::from_bits(self.bits as u32).is_nan(),
            T::F64 => f64::from_bits(self.bits).is_nan(),
            _ => false,
        }
    }

    fn odin_lit(self) -> String {
        match self.t {
            T::Bool => (if self.bits != 0 { "true" } else { "false" }).into(),
            T::F32 => format!("0h{:08x}", self.bits),
            T::F64 => format!("0h{:016x}", self.bits),
            t if t.signed() => {
                let v = self.sval();
                if v < 0 { format!("({v})") } else { v.to_string() }
            }
            _ => self.bits.to_string(),
        }
    }

    fn c_lit(self) -> String {
        match self.t {
            T::Bool => (if self.bits != 0 { "true" } else { "false" }).into(),
            T::F32 => format!("f32b(0x{:08x}u)", self.bits),
            T::F64 => format!("f64b(0x{:016x}ull)", self.bits),
            t if t.signed() => {
                let v = self.sval();
                if v == i64::MIN { "(-9223372036854775807LL - 1)".into() } else { format!("(({}){v}LL)", t.c()) }
            }
            t => format!("(({}){}ULL)", t.c(), self.bits),
        }
    }

    /// C condition that is true when `e` does not hold exactly this value.
    fn c_differs(self, e: &str) -> String {
        match self.t {
            T::F32 => format!("bits32({e}) != 0x{:08x}u", self.bits),
            T::F64 => format!("bits64({e}) != 0x{:016x}ull", self.bits),
            _ => format!("({e}) != {}", self.c_lit()),
        }
    }

    /// Odin condition that is true when `e` differs (never used with NaN values).
    fn odin_differs(self, e: &str) -> String {
        format!("{e} != {}", self.odin_lit())
    }
}

fn params_odin(ps: &[V]) -> String {
    ps.iter().enumerate().map(|(i, p)| format!("a{i}: {}", p.t.odin())).collect::<Vec<_>>().join(", ")
}
fn params_c(ps: &[V]) -> String {
    if ps.is_empty() { "void".into() } else { ps.iter().enumerate().map(|(i, p)| format!("{} a{i}", p.t.c())).collect::<Vec<_>>().join(", ") }
}
fn ret_odin(r: &Option<V>) -> String {
    r.map_or(String::new(), |r| format!(" -> {}", r.t.odin()))
}
fn ret_c(r: &Option<V>) -> &'static str {
    r.map_or("void", |r| r.t.c())
}

/// Argument count: mostly small, often past the 8 register arguments of each class.
fn arg_count(rng: &mut Rng) -> usize {
    match rng.below(4) {
        0 => rng.below(4) as usize,
        1 => 4 + rng.below(6) as usize,
        _ => 9 + rng.below(16) as usize,
    }
}

struct Prog {
    rng: Rng,
    tag: String,
    odin_decls: String,
    odin_types: String,
    odin_procs: String,
    odin_main: String,
    c: String,
    checks: u32,
    aggs: Vec<Agg>,
    /// Checks the official compiler is known to fail (see `KNOWN_OFFICIAL_DEVIATION`).
    official_known_bad: Vec<u32>,
}

/// Checks the official compiler is known to fail; both deviations were found by this matrix.
///
/// 1. (M2) Official dev-2026-12 returns a `u8`/`u16` constant with its top bit set from an
///    `@(export) proc "c"` procedure without zero-extending it (e.g. `mov w0, #-1` for 255),
///    while clang callers rely on the Apple arm64 convention that the callee extends narrow
///    return values. Recorded in docs/M2-PROGRESS.md. vili extends.
/// 2. (M3B) It lowers a non-HFA aggregate of at most 8 bytes in a `proc "c"` signature to an
///    integer of its size (`i8`/`i16`/`i32`/...), where clang uses `i64`. In registers the two
///    agree; on the stack the official compiler gives it 1-4 bytes instead of an 8-byte slot,
///    shifting it and every later stack argument. Evidence in m3/abi-probes/small-agg-stack,
///    recorded in docs/ABI.md. vili follows clang. `Prog::stack_suspects` marks the affected
///    checks.
pub const KNOWN_OFFICIAL_DEVIATION: &str =
    "official: narrow unsigned return from exported proc \"c\" not zero-extended; small aggregates on the stack in proc \"c\" calls placed as iN";

impl Prog {
    fn id(&mut self) -> u32 {
        self.checks += 1;
        self.checks
    }

    fn types(&mut self, n: usize, from: &[T]) -> Vec<T> {
        (0..n).map(|_| *self.rng.pick(from)).collect()
    }

    /// Odin calls a C function; Odin keeps runtime values live across the call.
    fn odin_to_c(&mut self, k: usize) {
        let n = arg_count(&mut self.rng);
        let ts = self.types(n, &ALL);
        let ps: Vec<V> = ts.iter().map(|&t| V::make(&mut self.rng, t, true)).collect();
        let ret = if self.rng.chance(80) {
            let t = *self.rng.pick(&ALL);
            Some(V::make(&mut self.rng, t, false))
        } else {
            None
        };
        let name = format!("c_{}_{k}", self.tag);
        writeln!(self.odin_decls, "\t{name} :: proc \"c\" ({}){} ---", params_odin(&ps), ret_odin(&ret)).unwrap();
        // C callee: check every argument bit-exactly, return a literal.
        writeln!(self.c, "{} {name}({}) {{", ret_c(&ret), params_c(&ps)).unwrap();
        for (i, p) in ps.iter().enumerate() {
            let id = self.id();
            writeln!(self.c, "\tif ({}) cbad({id});", p.c_differs(&format!("a{i}"))).unwrap();
        }
        if let Some(r) = ret {
            writeln!(self.c, "\treturn {};", r.c_lit()).unwrap();
        }
        self.c += "}\n";
        // Odin caller: some arguments through locals, some as literals.
        let mut body = String::new();
        let lives = self.rng.below(12) as usize;
        for j in 0..lives {
            writeln!(body, "\tk{j} := g_seed * {} + {j}\n\tq{j} := f64(g_seed) * 0.5 + {j}.25", j + 3).unwrap();
        }
        let mut args = Vec::new();
        for (i, p) in ps.iter().enumerate() {
            if self.rng.chance(50) {
                writeln!(body, "\tl{i}: {} = {}", p.t.odin(), p.odin_lit()).unwrap();
                args.push(format!("l{i}"));
            } else {
                args.push(p.odin_lit());
            }
        }
        let call = format!("{name}({})", args.join(", "));
        match ret {
            Some(r) => {
                let id = self.id();
                writeln!(body, "\tr := {call}\n\tif {} {{ obad({id}) }}", r.odin_differs("r")).unwrap();
            }
            None => writeln!(body, "\t{call}").unwrap(),
        }
        for j in 0..lives {
            let (a, b) = (self.id(), self.id());
            let expect_k = 12345i64 * (j as i64 + 3) + j as i64;
            let expect_q = 12345f64 * 0.5 + j as f64 + 0.25;
            writeln!(body, "\tif k{j} != {expect_k} {{ obad({a}) }}\n\tif q{j} != 0h{:016x} {{ obad({b}) }}", expect_q.to_bits()).unwrap();
        }
        writeln!(self.odin_procs, "t_{k} :: proc() {{\n{body}}}\n").unwrap();
        writeln!(self.odin_main, "\tt_{k}()").unwrap();
    }

    /// C calls an exported Odin procedure while holding values in callee-saved registers.
    fn c_to_odin(&mut self, k: usize) {
        let n = arg_count(&mut self.rng);
        let ts = self.types(n, &ALL);
        let ps: Vec<V> = ts.iter().map(|&t| V::make(&mut self.rng, t, false)).collect();
        let ret = if self.rng.chance(85) {
            let t = *self.rng.pick(&ALL);
            Some(V::make(&mut self.rng, t, true))
        } else {
            None
        };
        let name = format!("o_{}_{k}", self.tag);
        let mut body = String::new();
        for (i, p) in ps.iter().enumerate() {
            let id = self.id();
            writeln!(body, "\tif {} {{ obad({id}) }}", p.odin_differs(&format!("a{i}"))).unwrap();
        }
        if let Some(r) = ret {
            writeln!(body, "\treturn {}", r.odin_lit()).unwrap();
        }
        writeln!(self.odin_procs, "@(export)\n{name} :: proc \"c\" ({}){} {{\n{body}}}\n", params_odin(&ps), ret_odin(&ret)).unwrap();
        // C driver: 10 integer and 6 float values made opaque by asm barriers must survive.
        let drv = format!("d_{}_{k}", self.tag);
        writeln!(self.c, "extern {} {name}({});", ret_c(&ret), params_c(&ps)).unwrap();
        writeln!(self.c, "void {drv}(uint64_t seed) {{").unwrap();
        for j in 0..10 {
            writeln!(self.c, "\tuint64_t k{j} = seed * {}ull + {j};", 2 * j + 7).unwrap();
        }
        for j in 0..6 {
            writeln!(self.c, "\tdouble e{j} = (double)seed * {}.5;", j + 1).unwrap();
        }
        self.c += "\t__asm__ volatile(\"\" : \"+r\"(k0), \"+r\"(k1), \"+r\"(k2), \"+r\"(k3), \"+r\"(k4), \"+r\"(k5), \"+r\"(k6), \"+r\"(k7), \"+r\"(k8), \"+r\"(k9));\n";
        self.c += "\t__asm__ volatile(\"\" : \"+w\"(e0), \"+w\"(e1), \"+w\"(e2), \"+w\"(e3), \"+w\"(e4), \"+w\"(e5));\n";
        self.c += "\tsink_k = k0 ^ k1 ^ k2 ^ k3 ^ k4 ^ k5 ^ k6 ^ k7 ^ k8 ^ k9;\n\tsink_e = e0 + e1 + e2 + e3 + e4 + e5;\n";
        let args: Vec<String> = ps.iter().map(|p| p.c_lit()).collect();
        let call = format!("{name}({})", args.join(", "));
        match ret {
            Some(r) => {
                let id = self.id();
                if matches!(r.t, T::U8 | T::U16) && r.bits >> (r.t.bits() - 1) == 1 {
                    self.official_known_bad.push(id);
                }
                writeln!(self.c, "\t{} r = {call};\n\tif ({}) cbad({id});", r.t.c(), r.c_differs("r")).unwrap();
            }
            None => writeln!(self.c, "\t{call};").unwrap(),
        }
        let (a, b) = (self.id(), self.id());
        writeln!(self.c, "\tif ((k0 ^ k1 ^ k2 ^ k3 ^ k4 ^ k5 ^ k6 ^ k7 ^ k8 ^ k9) != sink_k) cbad({a});").unwrap();
        writeln!(self.c, "\tif ((e0 + e1 + e2 + e3 + e4 + e5) != sink_e) cbad({b});\n}}").unwrap();
        writeln!(self.odin_decls, "\t{drv} :: proc \"c\" (seed: u64) ---").unwrap();
        writeln!(self.odin_main, "\t{drv}(u64(g_seed))").unwrap();
    }

    /// Variadic C callee reading promoted arguments with `va_arg`.
    fn variadic(&mut self, k: usize) {
        let nf = self.rng.below(11) as usize;
        let ts = self.types(nf, &ALL);
        let fixed: Vec<V> = ts.iter().map(|&t| V::make(&mut self.rng, t, true)).collect();
        let nv = 1 + self.rng.below(14) as usize;
        let ts = self.types(nv, &VARARG);
        let var: Vec<V> = ts.iter().map(|&t| V::make(&mut self.rng, t, true)).collect();
        let name = format!("v_{}_{k}", self.tag);
        // With no generated fixed parameters, C still needs one named parameter before `...`;
        // both sides declare it as a fixed `count`.
        let odin_fixed = if fixed.is_empty() { "count: i32".to_string() } else { params_odin(&fixed) };
        writeln!(self.odin_decls, "\t{name} :: proc \"c\" ({odin_fixed}, #c_vararg args: ..any) -> i32 ---").unwrap();
        let cfixed = if fixed.is_empty() { "int32_t count".to_string() } else { params_c(&fixed) };
        writeln!(self.c, "int32_t {name}({cfixed}, ...) {{\n\tva_list ap;").unwrap();
        let last = if fixed.is_empty() { "count".to_string() } else { format!("a{}", fixed.len() - 1) };
        writeln!(self.c, "\tva_start(ap, {last});").unwrap();
        for (i, p) in fixed.iter().enumerate() {
            let id = self.id();
            writeln!(self.c, "\tif ({}) cbad({id});", p.c_differs(&format!("a{i}"))).unwrap();
        }
        for (i, v) in var.iter().enumerate() {
            let id = self.id();
            writeln!(self.c, "\t{} x{i} = ({})va_arg(ap, {});\n\tif ({}) cbad({id});", v.t.c(), v.t.c(), v.t.promoted_c(), v.c_differs(&format!("x{i}")))
                .unwrap();
        }
        writeln!(self.c, "\tva_end(ap);\n\treturn {};\n}}", nv).unwrap();
        let mut args: Vec<String> = Vec::new();
        let mut body = String::new();
        if fixed.is_empty() {
            args.push(format!("i32({nv})"));
        }
        for (i, p) in fixed.iter().chain(var.iter()).enumerate() {
            // Typed operands, so each vararg has exactly the generated type.
            if self.rng.chance(50) {
                writeln!(body, "\tw{i}: {} = {}", p.t.odin(), p.odin_lit()).unwrap();
                args.push(format!("w{i}"));
            } else {
                args.push(format!("{}({})", p.t.odin(), p.odin_lit()));
            }
        }
        let id = self.id();
        writeln!(body, "\tif {name}({}) != {nv} {{ obad({id}) }}", args.join(", ")).unwrap();
        writeln!(self.odin_procs, "tv_{k} :: proc() {{\n{body}}}\n").unwrap();
        writeln!(self.odin_main, "\ttv_{k}()").unwrap();
    }

    /// Mutual recursion C <-> Odin with mixed argument classes; result computed here.
    fn recursion(&mut self) {
        let depth = 5 + self.rng.below(40) as i32;
        let (a0, d0, s0) = (self.rng.below(1000) as i64, (self.rng.below(1000) as f64) * 0.25, (self.rng.below(100) as i64 - 50) as i8);
        // Reference semantics, mirroring the two procedures below exactly.
        fn c_rec(n: i32, a: i64, d: f64, s: i8) -> i64 {
            if n <= 0 { a + d as i64 + s as i64 } else { o_rec(n - 1, a + 1, d * 0.5, s ^ 1) + n as i64 }
        }
        fn o_rec(n: i32, a: i64, d: f64, s: i8) -> i64 {
            if n <= 0 { a + d as i64 + s as i64 } else { c_rec(n - 1, (a * 3) % 1000, d + 1.0, s.wrapping_neg()) + 2 * n as i64 }
        }
        let expect = o_rec(depth, a0, d0, s0);
        let t = self.tag.clone();
        writeln!(self.c, "extern int64_t orec_{t}(int32_t n, int64_t a, double d, int8_t s);").unwrap();
        writeln!(self.c, "int64_t crec_{t}(int32_t n, int64_t a, double d, int8_t s) {{\n\tif (n <= 0) return a + (int64_t)d + s;\n\treturn orec_{t}(n - 1, a + 1, d * 0.5, (int8_t)(s ^ 1)) + n;\n}}").unwrap();
        writeln!(self.odin_decls, "\tcrec_{t} :: proc \"c\" (n: i32, a: i64, d: f64, s: i8) -> i64 ---").unwrap();
        writeln!(
            self.odin_procs,
            "@(export)\norec_{t} :: proc \"c\" (n: i32, a: i64, d: f64, s: i8) -> i64 {{\n\tif n <= 0 {{ return a + i64(d) + i64(s) }}\n\treturn crec_{t}(n - 1, (a * 3) % 1000, d + 1.0, -s) + 2 * i64(n)\n}}\n"
        )
        .unwrap();
        let id = self.id();
        writeln!(self.odin_main, "\tif orec_{t}({depth}, {a0}, 0h{:016x}, {s0}) != {expect} {{ obad({id}) }}", d0.to_bits()).unwrap();
    }
}

/// A generated struct type, declared identically on both sides (M3B).
struct Agg {
    fields: Vec<Field>,
    packed: bool,
    align16: bool,
}

#[derive(Clone, Copy)]
enum Field {
    S(T),
    Arr(T, u32),
    Nest(usize),
}

impl Prog {
    /// Leaf paths (`.f0`, `.f1[2].f0`, ...) of aggregate `a`, valid in both languages.
    fn leaves(&self, a: usize, path: &str, out: &mut Vec<(String, T)>) {
        for (k, f) in self.aggs[a].fields.iter().enumerate() {
            match *f {
                Field::S(t) => out.push((format!("{path}.f{k}"), t)),
                Field::Arr(t, n) => {
                    for j in 0..n {
                        out.push((format!("{path}.f{k}[{j}]"), t));
                    }
                }
                Field::Nest(b) => self.leaves(b, &format!("{path}.f{k}"), out),
            }
        }
    }

    /// Declare a new struct type: mostly mixed fields, sometimes a homogeneous float
    /// aggregate (1-4 members, possibly arrays), sometimes `#packed` or `#align(16)`.
    fn new_agg(&mut self) -> usize {
        let id = self.aggs.len();
        let mut fields = Vec::new();
        let hfa = self.rng.chance(30);
        if hfa {
            let t = if self.rng.chance(50) { T::F32 } else { T::F64 };
            let mut left = 1 + self.rng.below(4) as u32;
            while left > 0 {
                if left > 1 && self.rng.chance(40) {
                    let n = 2 + self.rng.below(left as u64 - 1) as u32;
                    fields.push(Field::Arr(t, n));
                    left -= n;
                } else {
                    fields.push(Field::S(t));
                    left -= 1;
                }
            }
        } else {
            let n = 1 + self.rng.below(7) as usize;
            for _ in 0..n {
                let r = self.rng.below(10);
                let nest: Vec<usize> = (0..id).filter(|&b| !self.aggs[b].align16).collect();
                fields.push(if r < 6 || (r == 9 && nest.is_empty()) {
                    Field::S(*self.rng.pick(&ALL))
                } else if r < 9 {
                    Field::Arr(*self.rng.pick(&ALL), 1 + self.rng.below(4) as u32)
                } else {
                    Field::Nest(*self.rng.pick(&nest))
                });
            }
        }
        let mode = self.rng.below(10);
        let packed = !hfa && mode == 0;
        let align16 = mode == 1;
        let name = format!("A{}_{id}", self.tag);
        let mut od = String::new();
        let mut cd = String::new();
        for (k, f) in fields.iter().enumerate() {
            match *f {
                Field::S(t) => {
                    write!(od, "f{k}: {}, ", t.odin()).unwrap();
                    write!(cd, "{} f{k}; ", t.c()).unwrap();
                }
                Field::Arr(t, n) => {
                    write!(od, "f{k}: [{n}]{}, ", t.odin()).unwrap();
                    write!(cd, "{} f{k}[{n}]; ", t.c()).unwrap();
                }
                Field::Nest(b) => {
                    write!(od, "f{k}: A{}_{b}, ", self.tag).unwrap();
                    write!(cd, "A{}_{b} f{k}; ", self.tag).unwrap();
                }
            }
        }
        let odir = if packed {
            " #packed"
        } else if align16 {
            " #align(16)"
        } else {
            ""
        };
        let cattr = if packed {
            "__attribute__((packed)) "
        } else if align16 {
            "__attribute__((aligned(16))) "
        } else {
            ""
        };
        writeln!(self.odin_types, "{name} :: struct{odir} {{ {} }}", od.trim_end_matches(", ")).unwrap();
        writeln!(self.c, "typedef struct {cattr}{{ {cd}}} {name};").unwrap();
        // Layout: C's sizeof/alignof/offsetof against Odin's size_of/align_of/offset_of.
        writeln!(self.c, "int64_t lay_{name}(int32_t q) {{\n\tswitch (q) {{\n\tcase -1: return sizeof({name});\n\tcase -2: return _Alignof({name});").unwrap();
        for k in 0..fields.len() {
            writeln!(self.c, "\tcase {k}: return __builtin_offsetof({name}, f{k});").unwrap();
        }
        self.c += "\t}\n\treturn -100;\n}\n";
        writeln!(self.odin_decls, "\tlay_{name} :: proc \"c\" (q: i32) -> i64 ---").unwrap();
        let mut body = String::new();
        let (a, b) = (self.id(), self.id());
        writeln!(body, "\tif lay_{name}(-1) != i64(size_of({name})) {{ obad({a}) }}\n\tif lay_{name}(-2) != i64(align_of({name})) {{ obad({b}) }}").unwrap();
        for k in 0..fields.len() {
            let c = self.id();
            writeln!(body, "\tif lay_{name}({k}) != i64(offset_of({name}, f{k})) {{ obad({c}) }}").unwrap();
        }
        writeln!(self.odin_procs, "lay_t_{id} :: proc() {{\n{body}}}\n").unwrap();
        writeln!(self.odin_main, "\tlay_t_{id}()").unwrap();
        self.aggs.push(Agg { fields, packed, align16 });
        id
    }

    /// C layout (size, alignment) of aggregate `a`: natural, `packed` or `aligned(16)`.
    fn agg_layout(&self, a: usize) -> (u64, u64) {
        let ag = &self.aggs[a];
        let (mut off, mut align) = (0u64, 1u64);
        for f in &ag.fields {
            let (sz, al) = match *f {
                Field::S(t) => ((t.bits() / 8) as u64, (t.bits() / 8) as u64),
                Field::Arr(t, n) => ((t.bits() / 8) as u64 * n as u64, (t.bits() / 8) as u64),
                Field::Nest(b) => self.agg_layout(b),
            };
            let al = if ag.packed { 1 } else { al };
            off = off.next_multiple_of(al) + sz;
            align = align.max(al);
        }
        if ag.align16 {
            align = align.max(16);
        }
        (off.next_multiple_of(align), align)
    }

    /// Number of members if `a` is a homogeneous floating-point aggregate.
    fn hfa(&self, a: usize) -> Option<u64> {
        let mut ls = Vec::new();
        self.leaves(a, "", &mut ls);
        let t = ls.first()?.1;
        let n = ls.len() as u64;
        let ok = matches!(t, T::F32 | T::F64) && ls.iter().all(|l| l.1 == t) && n <= 4 && self.agg_layout(a).0 == n * (t.bits() / 8) as u64;
        ok.then_some(n)
    }

    /// For each argument: whether the official compiler places it differently from clang
    /// because it is on the stack at or after a small (at most 8-byte) non-HFA aggregate
    /// that went on the stack (the second deviation in `KNOWN_OFFICIAL_DEVIATION`).
    fn stack_suspects(&self, ps: &[AV]) -> Vec<bool> {
        let (mut ngrn, mut nsrn, mut bad) = (0u64, 0u64, false);
        ps.iter()
            .map(|p| {
                let on_stack = match p {
                    AV::S(v) if matches!(v.t, T::F32 | T::F64) => {
                        nsrn += 1;
                        nsrn > 8
                    }
                    AV::S(_) => {
                        ngrn += 1;
                        ngrn > 8
                    }
                    AV::Agg(a, _) => match (self.hfa(*a), self.agg_layout(*a).0) {
                        (_, 0) => false,
                        (Some(n), _) if nsrn + n <= 8 => {
                            nsrn += n;
                            false
                        }
                        (Some(_), _) => {
                            nsrn = 8;
                            true
                        }
                        (None, size) if size > 16 => {
                            ngrn += 1;
                            ngrn > 8
                        }
                        (None, size) => {
                            let words = size.div_ceil(8);
                            if ngrn + words <= 8 {
                                ngrn += words;
                                false
                            } else {
                                ngrn = 8;
                                bad |= size <= 8;
                                true
                            }
                        }
                    },
                };
                on_stack && bad
            })
            .collect()
    }

    /// A parameter or result: an aggregate (new or earlier) or a scalar.
    fn agg_or_scalar(&mut self, nan_ok: bool) -> AV {
        if self.rng.chance(65) {
            let a = if self.aggs.is_empty() || self.rng.chance(40) { self.new_agg() } else { self.rng.below(self.aggs.len() as u64) as usize };
            let mut ls = Vec::new();
            self.leaves(a, "", &mut ls);
            let vals = ls.into_iter().map(|(p, t)| (p, V::make(&mut self.rng, t, nan_ok))).collect();
            AV::Agg(a, vals)
        } else {
            let t = *self.rng.pick(&ALL);
            AV::S(V::make(&mut self.rng, t, nan_ok))
        }
    }

    fn av_odin_ty(&self, v: &AV) -> String {
        match v {
            AV::S(s) => s.t.odin().into(),
            AV::Agg(a, _) => format!("A{}_{a}", self.tag),
        }
    }
    fn av_c_ty(&self, v: &AV) -> String {
        match v {
            AV::S(s) => s.t.c().into(),
            AV::Agg(a, _) => format!("A{}_{a}", self.tag),
        }
    }

    /// Odin calls C with aggregate arguments and results; the C callee checks every leaf,
    /// then overwrites its copies (the caller's values must survive: indirect arguments are
    /// copied by the caller).
    fn odin_to_c_agg(&mut self, k: usize) {
        let n = 1 + self.rng.below(10) as usize;
        let ps: Vec<AV> = (0..n).map(|_| self.agg_or_scalar(true)).collect();
        let ret = if self.rng.chance(85) { Some(self.agg_or_scalar(false)) } else { None };
        let name = format!("ca_{}_{k}", self.tag);
        let op: Vec<String> = ps.iter().enumerate().map(|(i, p)| format!("a{i}: {}", self.av_odin_ty(p))).collect();
        let cp: Vec<String> = ps.iter().enumerate().map(|(i, p)| format!("{} a{i}", self.av_c_ty(p))).collect();
        let oret = ret.as_ref().map_or(String::new(), |r| format!(" -> {}", self.av_odin_ty(r)));
        let cret = ret.as_ref().map_or("void".to_string(), |r| self.av_c_ty(r));
        writeln!(self.odin_decls, "\t{name} :: proc \"c\" ({}){oret} ---", op.join(", ")).unwrap();
        writeln!(self.c, "{cret} {name}({}) {{", cp.join(", ")).unwrap();
        let sus = self.stack_suspects(&ps);
        for (i, p) in ps.iter().enumerate() {
            match p {
                AV::S(v) => {
                    let id = self.id();
                    if sus[i] {
                        self.official_known_bad.push(id);
                    }
                    writeln!(self.c, "\tif ({}) cbad({id});", v.c_differs(&format!("a{i}"))).unwrap();
                }
                AV::Agg(_, ls) => {
                    for (path, v) in ls {
                        let id = self.id();
                        if sus[i] {
                            self.official_known_bad.push(id);
                        }
                        writeln!(self.c, "\tif ({}) cbad({id});", v.c_differs(&format!("a{i}{path}"))).unwrap();
                    }
                    writeln!(self.c, "\tmemset(&a{i}, 0xa5, sizeof a{i});").unwrap();
                }
            }
        }
        match &ret {
            Some(AV::S(v)) => writeln!(self.c, "\treturn {};", v.c_lit()).unwrap(),
            Some(AV::Agg(_, ls)) => {
                writeln!(self.c, "\t{cret} r;\n\tmemset(&r, 0, sizeof r);").unwrap();
                for (path, v) in ls {
                    writeln!(self.c, "\tr{path} = {};", v.c_lit()).unwrap();
                }
                self.c += "\treturn r;\n";
            }
            None => {}
        }
        self.c += "}\n";
        let mut body = String::new();
        let mut args = Vec::new();
        for (i, p) in ps.iter().enumerate() {
            match p {
                AV::S(v) => args.push(format!("{}({})", v.t.odin(), v.odin_lit())),
                AV::Agg(_, ls) => {
                    writeln!(body, "\tl{i}: {}", self.av_odin_ty(p)).unwrap();
                    for (path, v) in ls {
                        writeln!(body, "\tl{i}{path} = {}", v.odin_lit()).unwrap();
                    }
                    args.push(format!("l{i}"));
                }
            }
        }
        let call = format!("{name}({})", args.join(", "));
        match &ret {
            Some(r) => {
                writeln!(body, "\tr := {call}").unwrap();
                match r {
                    AV::S(v) => {
                        let id = self.id();
                        writeln!(body, "\tif {} {{ obad({id}) }}", v.odin_differs("r")).unwrap();
                    }
                    AV::Agg(_, ls) => {
                        for (path, v) in ls.clone() {
                            let id = self.id();
                            writeln!(body, "\tif {} {{ obad({id}) }}", v.odin_differs(&format!("r{path}"))).unwrap();
                        }
                    }
                }
            }
            None => writeln!(body, "\t{call}").unwrap(),
        }
        // The caller's aggregates are unchanged (NaN-free leaves only: Odin compares with !=).
        for (i, p) in ps.iter().enumerate() {
            if let AV::Agg(_, ls) = p {
                for (path, v) in ls {
                    if !v.is_nan() {
                        let id = self.id();
                        writeln!(body, "\tif {} {{ obad({id}) }}", v.odin_differs(&format!("l{i}{path}"))).unwrap();
                    }
                }
            }
        }
        writeln!(self.odin_procs, "ta_{k} :: proc() {{\n{body}}}\n").unwrap();
        writeln!(self.odin_main, "\tta_{k}()").unwrap();
    }

    /// C calls an exported Odin procedure with aggregate arguments and results.
    fn c_to_odin_agg(&mut self, k: usize) {
        let n = 1 + self.rng.below(10) as usize;
        let ps: Vec<AV> = (0..n).map(|_| self.agg_or_scalar(false)).collect();
        let ret = if self.rng.chance(85) { Some(self.agg_or_scalar(true)) } else { None };
        let name = format!("oa_{}_{k}", self.tag);
        let op: Vec<String> = ps.iter().enumerate().map(|(i, p)| format!("a{i}: {}", self.av_odin_ty(p))).collect();
        let cp: Vec<String> = ps.iter().enumerate().map(|(i, p)| format!("{} a{i}", self.av_c_ty(p))).collect();
        let oret = ret.as_ref().map_or(String::new(), |r| format!(" -> {}", self.av_odin_ty(r)));
        let cret = ret.as_ref().map_or("void".to_string(), |r| self.av_c_ty(r));
        let mut body = String::new();
        let sus = self.stack_suspects(&ps);
        for (i, p) in ps.iter().enumerate() {
            match p {
                AV::S(v) => {
                    let id = self.id();
                    if sus[i] {
                        self.official_known_bad.push(id);
                    }
                    writeln!(body, "\tif {} {{ obad({id}) }}", v.odin_differs(&format!("a{i}"))).unwrap();
                }
                AV::Agg(_, ls) => {
                    for (path, v) in ls.clone() {
                        let id = self.id();
                        if sus[i] {
                            self.official_known_bad.push(id);
                        }
                        writeln!(body, "\tif {} {{ obad({id}) }}", v.odin_differs(&format!("a{i}{path}"))).unwrap();
                    }
                }
            }
        }
        match &ret {
            Some(AV::S(v)) => writeln!(body, "\treturn {}", v.odin_lit()).unwrap(),
            Some(r @ AV::Agg(_, ls)) => {
                writeln!(body, "\tr: {}", self.av_odin_ty(r)).unwrap();
                for (path, v) in ls {
                    writeln!(body, "\tr{path} = {}", v.odin_lit()).unwrap();
                }
                body += "\treturn r\n";
            }
            None => {}
        }
        writeln!(self.odin_procs, "@(export)\n{name} :: proc \"c\" ({}){oret} {{\n{body}}}\n", op.join(", ")).unwrap();
        let drv = format!("da_{}_{k}", self.tag);
        writeln!(self.c, "extern {cret} {name}({});", cp.join(", ")).unwrap();
        writeln!(self.c, "void {drv}(uint64_t seed) {{").unwrap();
        for j in 0..6 {
            writeln!(self.c, "\tuint64_t k{j} = seed * {}ull + {j};\n\tdouble e{j} = (double)seed * {}.5;", 2 * j + 7, j + 1).unwrap();
        }
        self.c += "\t__asm__ volatile(\"\" : \"+r\"(k0), \"+r\"(k1), \"+r\"(k2), \"+r\"(k3), \"+r\"(k4), \"+r\"(k5));\n";
        self.c += "\t__asm__ volatile(\"\" : \"+w\"(e0), \"+w\"(e1), \"+w\"(e2), \"+w\"(e3), \"+w\"(e4), \"+w\"(e5));\n";
        self.c += "\tsink_k = k0 ^ k1 ^ k2 ^ k3 ^ k4 ^ k5;\n\tsink_e = e0 + e1 + e2 + e3 + e4 + e5;\n";
        let mut args = Vec::new();
        for (i, p) in ps.iter().enumerate() {
            match p {
                AV::S(v) => args.push(v.c_lit()),
                AV::Agg(_, ls) => {
                    writeln!(self.c, "\t{} l{i};\n\tmemset(&l{i}, 0, sizeof l{i});", self.av_c_ty(p)).unwrap();
                    for (path, v) in ls {
                        writeln!(self.c, "\tl{i}{path} = {};", v.c_lit()).unwrap();
                    }
                    args.push(format!("l{i}"));
                }
            }
        }
        let call = format!("{name}({})", args.join(", "));
        match &ret {
            Some(AV::S(v)) => {
                let id = self.id();
                if matches!(v.t, T::U8 | T::U16) && v.bits >> (v.t.bits() - 1) == 1 {
                    self.official_known_bad.push(id);
                }
                writeln!(self.c, "\t{} r = {call};\n\tif ({}) cbad({id});", v.t.c(), v.c_differs("r")).unwrap();
            }
            Some(AV::Agg(_, ls)) => {
                writeln!(self.c, "\t{cret} r = {call};").unwrap();
                for (path, v) in ls.clone() {
                    let id = self.id();
                    writeln!(self.c, "\tif ({}) cbad({id});", v.c_differs(&format!("r{path}"))).unwrap();
                }
            }
            None => writeln!(self.c, "\t{call};").unwrap(),
        }
        let (a, b) = (self.id(), self.id());
        writeln!(self.c, "\tif ((k0 ^ k1 ^ k2 ^ k3 ^ k4 ^ k5) != sink_k) cbad({a});\n\tif ((e0 + e1 + e2 + e3 + e4 + e5) != sink_e) cbad({b});\n}}").unwrap();
        writeln!(self.odin_decls, "\t{drv} :: proc \"c\" (seed: u64) ---").unwrap();
        writeln!(self.odin_main, "\t{drv}(u64(g_seed))").unwrap();
    }
}

/// An aggregate argument/result value (leaf paths with values) or a scalar.
#[derive(Clone)]
enum AV {
    S(V),
    Agg(usize, Vec<(String, V)>),
}

/// Generate one program pair; returns (odin source, c source, check ids the official
/// compiler is known to fail).
pub fn program(seed: u64) -> (String, String, Vec<u32>) {
    let tag = format!("s{seed}");
    let mut p = Prog {
        rng: Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1),
        tag: tag.clone(),
        odin_decls: String::new(),
        odin_types: String::new(),
        odin_procs: String::new(),
        odin_main: String::new(),
        c: String::new(),
        checks: 0,
        aggs: Vec::new(),
        official_known_bad: Vec::new(),
    };
    for k in 0..5 {
        p.odin_to_c(k);
    }
    for k in 0..3 {
        p.c_to_odin(k);
    }
    for k in 0..2 {
        p.variadic(k);
    }
    p.recursion();
    for k in 0..4 {
        p.odin_to_c_agg(k);
    }
    for k in 0..3 {
        p.c_to_odin_agg(k);
    }
    let odin = format!(
        "// Generated by `difftest abi` (seed {seed}). Every argument and result is checked against literals embedded on both sides.\npackage main\n\nforeign import libc \"system:System\"\nforeign import abi \"abi_{seed}.o\"\n\nforeign libc {{\n\tprintf :: proc \"c\" (fmt: cstring, #c_vararg args: ..any) -> i32 ---\n}}\n\nforeign abi {{\n\tc_bad_count :: proc \"c\" () -> i32 ---\n{}}}\n\ng_seed: i64 = 12345\no_bad: i64 = 0\n\nobad :: proc \"c\" (id: i64) {{\n\to_bad += 1\n\tprintf(\"BAD odin check %lld\\n\", id)\n}}\n\n{}\n{}main :: proc() {{\n{}\tprintf(\"abi done o_bad=%lld c_bad=%d\\n\", o_bad, c_bad_count())\n}}\n",
        p.odin_decls, p.odin_types, p.odin_procs, p.odin_main
    );
    let c = format!(
        "// Generated by `difftest abi` (seed {seed}); C side, compiled independently by clang.\n#include <stdarg.h>\n#include <stdbool.h>\n#include <stdint.h>\n#include <stdio.h>\n#include <string.h>\n\nstatic int c_bad;\nstatic volatile uint64_t sink_k;\nstatic volatile double sink_e;\nint32_t c_bad_count(void) {{ return c_bad; }}\nstatic void cbad(int id) {{ c_bad++; printf(\"BAD c check %d\\n\", id); }}\nstatic uint32_t bits32(float f) {{ uint32_t u; memcpy(&u, &f, 4); return u; }}\nstatic uint64_t bits64(double f) {{ uint64_t u; memcpy(&u, &f, 8); return u; }}\nstatic float f32b(uint32_t u) {{ float f; memcpy(&f, &u, 4); return f; }}\nstatic double f64b(uint64_t u) {{ double f; memcpy(&f, &u, 8); return f; }}\n\n{}",
        p.c
    );
    (odin, c, p.official_known_bad)
}

/// Build `src` with vili using `backend`; returns the executable path.
pub fn vili_build(env: &Env, src: &Path, exe: &Path, backend: &str) -> Result<(), String> {
    let b = vili(env, &["build", src.to_str().unwrap(), "-o", exe.to_str().unwrap(), "--backend", backend]);
    if !b.status.success() {
        return Err(format!("vili build ({backend}) failed: {}", String::from_utf8_lossy(&b.stderr).trim()));
    }
    Ok(())
}

/// Ok(true) if the official run failed only checks in `known` (C or Odin side; check ids
/// are unique across both).
fn official_ok(b: &crate::Behaviour, known: &[u32]) -> Result<bool, ()> {
    let text = String::from_utf8_lossy(&b.stdout);
    if b.status != "exit 0" || !text.contains("abi done o_bad=") {
        return Err(());
    }
    let bad: Vec<u32> =
        text.lines().filter_map(|l| l.strip_prefix("BAD c check ").or_else(|| l.strip_prefix("BAD odin check "))).filter_map(|n| n.parse().ok()).collect();
    if bad.iter().any(|id| !known.contains(id)) {
        return Err(());
    }
    Ok(!bad.is_empty())
}

fn check_one(env: &Env, seed: u64) -> Result<bool, String> {
    let dir = env.work.join("abi").join(seed.to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let (odin, c, known) = program(seed);
    let src = dir.join(format!("abi_{seed}.odin"));
    let csrc = dir.join(format!("abi_{seed}.c"));
    let obj = dir.join(format!("abi_{seed}.o"));
    std::fs::write(&src, &odin).unwrap();
    std::fs::write(&csrc, &c).unwrap();
    // Rotate optimisation levels (M3B: four levels; -O2 keeps values in callee-saved
    // registers, -Os and -O1 change how C reads aggregate arguments).
    let opt = ["-O0", "-O1", "-O2", "-Os"][(seed % 4) as usize];
    let out = Command::new("clang").args(["-c", opt, "-arch", "arm64", "-Wno-everything"]).arg(&csrc).arg("-o").arg(&obj).output().unwrap();
    if !out.status.success() {
        return Err(format!("clang failed: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let key = [c.as_bytes(), opt.as_bytes()].concat();
    let ref_exe = official_build(env, &src, &key).map_err(|e| format!("official build failed: {e}"))?;
    let expect = run_exe(&ref_exe, &[]);
    let good = |b: &crate::Behaviour| b.status == "exit 0" && String::from_utf8_lossy(&b.stdout).ends_with("abi done o_bad=0 c_bad=0\n");
    let mut errs = Vec::new();
    let official_deviates = match official_ok(&expect, &known) {
        Ok(d) => d,
        Err(()) => {
            errs.push(format!("official compiler fails the embedded ABI oracle: {}", show(&expect)));
            false
        }
    };
    for backend in &env.backends {
        let exe = dir.join(format!("abi_{seed}.{backend}"));
        vili_build(env, &src, &exe, backend)?;
        let got = run_exe(&exe, &[]);
        if !good(&got) {
            errs.push(format!("{backend} fails the embedded ABI oracle: {}", show(&got)));
        } else if got != expect && !official_deviates {
            errs.push(format!("{backend} differs from official\n  official: {}\n  {backend}: {}", show(&expect), show(&got)));
        }
    }
    if errs.is_empty() { Ok(official_deviates) } else { Err(format!("{} (reproducer: {})", errs.join("\n"), dir.display())) }
}

pub fn run(env: &Env, n: usize, seed: u64) -> bool {
    let seeds: Vec<u64> = (0..n as u64).map(|i| seed.wrapping_mul(1_000_003).wrapping_add(i)).collect();
    let deviations = std::sync::atomic::AtomicUsize::new(0);
    let t = crate::parallel(
        &seeds,
        |s| format!("seed {s}"),
        |&s| {
            if check_one(env, s)? {
                deviations.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            Ok(())
        },
    );
    println!("== abi matrix ({n} programs; backends: {}): {} passed, {} failed", env.backends.join(", "), t.pass, t.fail.len());
    println!("   programs where only the official compiler failed checks ({KNOWN_OFFICIAL_DEVIATION}): {}", deviations.into_inner());
    for f in &t.fail {
        println!("FAIL {f}");
    }
    t.fail.is_empty()
}
