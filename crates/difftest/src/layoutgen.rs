//! Randomized layout probes (`difftest layout N [SEED]`, M3B-I).
//!
//! Every program declares about 24 random named types: structs (`#packed`, `#align(N)`,
//! `#raw_union`, nested records, arrays, pointers, slices, strings), unions (`#no_nil`,
//! `#shared_nil`, `#align`), enums with explicit backing types and values, bit_sets (enum
//! and range elements, with and without an underlying type) and distinct types. It prints
//! `size_of` and `align_of` of each type and `offset_of` of every struct field (the
//! probes), then builds values of the plain (numeric) struct and array types, passes them
//! by value through Odin procedures (single results and multiple results) and prints a
//! position-weighted checksum of every leaf before and after. The official compiler's
//! output is the oracle; every vili backend and the interpreter must reproduce it
//! (`compare_three`). Reproducers stay in work/difftest/layout/.

use crate::progen::Rng;
use crate::{Env, compare_three};
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq)]
enum Leaf {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    Int,
    Uint,
    Uintptr,
    Rune,
    F32,
    F64,
    Bool,
}

const LEAVES: [Leaf; 15] = [
    Leaf::I8,
    Leaf::U8,
    Leaf::I16,
    Leaf::U16,
    Leaf::I32,
    Leaf::U32,
    Leaf::I64,
    Leaf::U64,
    Leaf::Int,
    Leaf::Uint,
    Leaf::Uintptr,
    Leaf::Rune,
    Leaf::F32,
    Leaf::F64,
    Leaf::Bool,
];

impl Leaf {
    fn name(self) -> &'static str {
        ["i8", "u8", "i16", "u16", "i32", "u32", "i64", "u64", "int", "uint", "uintptr", "rune", "f32", "f64", "bool"][self as usize]
    }
    fn is_float(self) -> bool {
        matches!(self, Leaf::F32 | Leaf::F64)
    }
    /// A literal of this type (floats: exact quarters, so printing is exact).
    fn literal(self, rng: &mut Rng) -> String {
        match self {
            Leaf::Bool => (if rng.chance(50) { "true" } else { "false" }).into(),
            Leaf::F32 | Leaf::F64 => format!("{}.{}", rng.below(200) as i64 - 100, ["0", "25", "5", "75"][rng.below(4) as usize]),
            Leaf::I8 => format!("{}", rng.below(256) as i64 - 128),
            Leaf::U8 => format!("{}", rng.below(256)),
            Leaf::I16 => format!("{}", rng.below(65536) as i64 - 32768),
            Leaf::U16 => format!("{}", rng.below(65536)),
            Leaf::I32 | Leaf::Rune => format!("{}", rng.below(1 << 32) as i64 - (1 << 31)),
            Leaf::U32 => format!("{}", rng.below(1 << 32)),
            Leaf::U64 | Leaf::Uint | Leaf::Uintptr => format!("{}", rng.below(1 << 50)),
            _ => format!("{}", rng.below(1 << 50) as i64 - (1 << 49)),
        }
    }
}

/// A type expression usable as a field, element or variant type.
#[derive(Clone)]
enum TExpr {
    Leaf(Leaf),
    Named(usize),
    Array(u32, Box<TExpr>),
    Pointer(usize),
    Slice(Box<TExpr>),
    String,
    Rawptr,
}

impl TExpr {
    fn text(&self) -> String {
        match self {
            TExpr::Leaf(l) => l.name().into(),
            TExpr::Named(i) => format!("T{i}"),
            TExpr::Array(n, e) => format!("[{n}]{}", e.text()),
            TExpr::Pointer(i) => format!("^T{i}"),
            TExpr::Slice(e) => format!("[]{}", e.text()),
            TExpr::String => "string".into(),
            TExpr::Rawptr => "rawptr".into(),
        }
    }
}

fn refers_to(t: &TExpr, i: usize) -> bool {
    match t {
        TExpr::Pointer(j) => *j == i,
        TExpr::Array(_, e) | TExpr::Slice(e) => refers_to(e, i),
        _ => false,
    }
}

enum Def {
    Struct { fields: Vec<TExpr>, raw_union: bool },
    Union,
    Enum { values: Vec<i64> },
    BitSet,
    Distinct(TExpr),
}

struct Gen {
    rng: Rng,
    defs: Vec<Def>,
    /// Types whose values can be built and checksummed (numeric leaves only).
    plain: Vec<bool>,
}

impl Gen {
    fn is_plain(&self, t: &TExpr) -> bool {
        match t {
            TExpr::Leaf(_) => true,
            TExpr::Named(i) => self.plain[*i],
            TExpr::Array(_, e) => self.is_plain(e),
            _ => false,
        }
    }

    fn field_type(&mut self, i: usize, depth: u32) -> TExpr {
        let r = self.rng.below(100);
        let named: Vec<usize> =
            (0..i).filter(|&j| matches!(self.defs[j], Def::Struct { .. } | Def::Union | Def::Enum { .. } | Def::BitSet | Def::Distinct(_))).collect();
        if r < 50 || depth > 2 {
            TExpr::Leaf(*self.rng.pick(&LEAVES))
        } else if r < 75 && !named.is_empty() {
            TExpr::Named(*self.rng.pick(&named))
        } else if r < 85 {
            let n = self.rng.below(5) as u32;
            TExpr::Array(n, Box::new(self.field_type(i, depth + 1)))
        } else if r < 90 {
            // A pointer to an earlier type or to the struct being declared.
            TExpr::Pointer(self.rng.below(i as u64 + 1) as usize)
        } else if r < 94 {
            TExpr::Slice(Box::new(self.field_type(i, depth + 1)))
        } else if r < 97 {
            TExpr::String
        } else {
            TExpr::Rawptr
        }
    }

    fn def(&mut self, i: usize) -> (Def, String) {
        let r = self.rng.below(100);
        let enums: Vec<usize> = (0..i).filter(|&j| matches!(self.defs[j], Def::Enum { .. })).collect();
        if r < 55 {
            let n = self.rng.below(7) as usize;
            let fields: Vec<TExpr> = (0..n).map(|_| self.field_type(i, 0)).collect();
            let mode = self.rng.below(10);
            let packed = mode == 0 || mode == 1;
            let raw_union = mode == 2;
            let align = if mode == 3 || mode == 4 { Some(1u32 << self.rng.below(5)) } else { None };
            let mut s = String::from("struct");
            if packed {
                s += " #packed";
            }
            if raw_union {
                s += " #raw_union";
            }
            if let Some(a) = align {
                let _ = write!(s, " #align({a})");
            }
            s += " {";
            for (k, f) in fields.iter().enumerate() {
                let _ = write!(s, "{}f{k}: {}", if k == 0 { " " } else { ", " }, f.text());
            }
            s += if fields.is_empty() { "}" } else { " }" };
            (Def::Struct { fields, raw_union }, s)
        } else if r < 70 {
            // Variants: distinct leaves and earlier named types (never duplicated).
            let mut variants: Vec<TExpr> = Vec::new();
            let mut seen: Vec<String> = Vec::new();
            let shared_nil = self.rng.chance(10) && i > 0;
            let n = 1 + self.rng.below(4) as usize;
            for _ in 0..n * 3 {
                if variants.len() == n {
                    break;
                }
                let t = if shared_nil { TExpr::Pointer(self.rng.below(i as u64) as usize) } else { self.field_type(i, 1) };
                let t = match t {
                    TExpr::Pointer(j) if j == i => continue,
                    TExpr::Named(j) if matches!(self.defs[j], Def::Union) => continue,
                    t => t,
                };
                let txt = t.text();
                if !seen.contains(&txt) {
                    seen.push(txt);
                    variants.push(t);
                }
            }
            let no_nil = !shared_nil && variants.len() >= 2 && self.rng.chance(20);
            let align = if self.rng.chance(10) { Some(1u32 << self.rng.below(5)) } else { None };
            let mut s = String::from("union");
            if no_nil {
                s += " #no_nil";
            }
            if shared_nil {
                s += " #shared_nil";
            }
            if let Some(a) = align {
                let _ = write!(s, " #align({a})");
            }
            s += " { ";
            s += &variants.iter().map(TExpr::text).collect::<Vec<_>>().join(", ");
            s += " }";
            (Def::Union, s)
        } else if r < 80 {
            let backing = if self.rng.chance(70) {
                Some(*self.rng.pick(&[Leaf::U8, Leaf::I8, Leaf::U16, Leaf::I16, Leaf::U32, Leaf::I32, Leaf::I64, Leaf::U64]))
            } else {
                None
            };
            let signed = !matches!(backing, Some(Leaf::U8 | Leaf::U16 | Leaf::U32 | Leaf::U64));
            let n = 1 + self.rng.below(6) as usize;
            let mut v: i64 = if signed && self.rng.chance(30) { -(self.rng.below(5) as i64) } else { self.rng.below(4) as i64 };
            let mut values = Vec::new();
            let mut s = String::from("enum");
            if let Some(b) = backing {
                let _ = write!(s, " {}", b.name());
            }
            s += " {";
            for k in 0..n {
                values.push(v);
                let explicit = k == 0 || self.rng.chance(30);
                if explicit {
                    let _ = write!(s, "{}E{k} = {v}", if k == 0 { " " } else { ", " });
                } else {
                    let _ = write!(s, ", E{k}");
                }
                v += if self.rng.chance(30) { 1 + self.rng.below(5) as i64 } else { 1 };
                // Keep the next explicit value representable in the smallest backing type.
                if v > 60 {
                    v = 60;
                }
                if explicit && k + 1 < n && self.rng.chance(0) {
                    v += 1;
                }
            }
            // Implicit members continue from the previous value (+1): track that exactly.
            let mut real = Vec::new();
            let mut cur = 0i64;
            for (k, part) in s.split_once('{').unwrap().1.split(',').enumerate() {
                let part = part.trim().trim_end_matches('}').trim();
                cur = match part.split_once('=') {
                    Some((_, val)) => val.trim().parse().unwrap(),
                    None if k == 0 => 0,
                    None => cur + 1,
                };
                real.push(cur);
            }
            s += " }";
            (Def::Enum { values: real }, s)
        } else if r < 88 {
            // A bit_set over an enum without negative members (lower bound forced to 0 with an
            // underlying type) or over a small range.
            let good: Vec<usize> = enums
                .iter()
                .copied()
                .filter(|&j| match &self.defs[j] {
                    Def::Enum { values, .. } => values.iter().all(|&v| (0..60).contains(&v)),
                    _ => false,
                })
                .collect();
            let s = if !good.is_empty() && self.rng.chance(60) {
                let j = *self.rng.pick(&good);
                let max = match &self.defs[j] {
                    Def::Enum { values, .. } => *values.iter().max().unwrap(),
                    _ => unreachable!(),
                };
                let under = [("u8", 8), ("u16", 16), ("u32", 32), ("u64", 64)].into_iter().filter(|&(_, b)| max < b).map(|(n, _)| n).collect::<Vec<_>>();
                if self.rng.chance(50) { format!("bit_set[T{j}; {}]", self.rng.pick(&under)) } else { format!("bit_set[T{j}]") }
            } else {
                let lo = self.rng.below(20) as i64;
                let span = self.rng.below(40) as i64;
                let inclusive = self.rng.chance(50);
                let hi = lo + span + if inclusive { 0 } else { 1 };
                let range = if inclusive { format!("{lo}..={hi}") } else { format!("{lo}..<{hi}") };
                let bits_needed = span + 1;
                let under =
                    [("u8", 8), ("u16", 16), ("u32", 32), ("u64", 64)].into_iter().filter(|&(_, b)| bits_needed <= b).map(|(n, _)| n).collect::<Vec<_>>();
                if self.rng.chance(40) { format!("bit_set[{range}; {}]", self.rng.pick(&under)) } else { format!("bit_set[{range}]") }
            };
            (Def::BitSet, s)
        } else {
            let t = self.field_type(i, 1);
            // A distinct type may not refer to itself (upstream: "Invalid type usage", or
            // accepted through slices only; see docs/M3-REPORT.md, known divergences).
            let t = match t {
                TExpr::Named(j) if matches!(self.defs[j], Def::Distinct(_)) => TExpr::Leaf(Leaf::I32),
                t if refers_to(&t, i) => TExpr::Rawptr,
                t => t,
            };
            let s = format!("distinct {}", t.text());
            (Def::Distinct(t), s)
        }
    }

    /// A literal of type `t` (plain types only).
    fn value(&mut self, t: &TExpr) -> String {
        match t {
            TExpr::Leaf(l) => l.literal(&mut self.rng),
            TExpr::Array(n, e) => {
                let items: Vec<String> = (0..*n).map(|_| self.value(e)).collect();
                format!("{}{{{}}}", t.text(), items.join(", "))
            }
            TExpr::Named(i) => match &self.defs[*i] {
                Def::Struct { fields, .. } => {
                    let fields = fields.clone();
                    let items: Vec<String> = fields.iter().map(|f| self.value(f)).collect();
                    format!("T{i}{{{}}}", items.join(", "))
                }
                Def::Enum { values, .. } => {
                    let k = self.rng.below(values.len() as u64);
                    format!("T{i}.E{k}")
                }
                Def::Distinct(inner) => {
                    let inner = inner.clone();
                    format!("T{i}({})", self.value(&inner))
                }
                _ => unreachable!("not plain"),
            },
            _ => unreachable!("not plain"),
        }
    }

    /// A checksum expression (i64) over every leaf of the value at `path`.
    fn checksum(&self, t: &TExpr, path: &str, weight: &mut i64, out: &mut Vec<String>) {
        match t {
            TExpr::Leaf(l) => {
                *weight += 1;
                let w = *weight;
                out.push(match l {
                    Leaf::Bool => format!("({path} ? i64({w}) : i64(0))"),
                    l if l.is_float() => format!("i64({path} * 4) * {w}"),
                    _ => format!("i64({path}) * {w}"),
                });
            }
            TExpr::Array(n, e) => {
                for k in 0..*n {
                    self.checksum(e, &format!("{path}[{k}]"), weight, out);
                }
            }
            TExpr::Named(i) => match &self.defs[*i] {
                Def::Struct { fields, .. } => {
                    for (k, f) in fields.iter().enumerate() {
                        self.checksum(f, &format!("{path}.f{k}"), weight, out);
                    }
                }
                Def::Enum { .. } => {
                    *weight += 1;
                    out.push(format!("i64({path}) * {}", *weight));
                }
                Def::Distinct(inner) => {
                    // Through the base type (arithmetic on the distinct type stays distinct).
                    let base = match inner {
                        TExpr::Leaf(l) => l.name().to_string(),
                        other => other.text(),
                    };
                    self.checksum(inner, &format!("({base}({path}))"), weight, out);
                }
                _ => unreachable!(),
            },
            _ => unreachable!(),
        }
    }
}

pub fn program(seed: u64) -> (String, usize) {
    let mut g = Gen { rng: Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1), defs: Vec::new(), plain: Vec::new() };
    let n = 20 + g.rng.below(10) as usize;
    let mut decls = String::new();
    for i in 0..n {
        let (d, text) = g.def(i);
        let plain = match &d {
            Def::Struct { fields, raw_union, .. } => !raw_union && fields.iter().all(|f| g.is_plain(f)),
            Def::Enum { .. } => true,
            Def::Distinct(t) => matches!(t, TExpr::Leaf(_)),
            _ => false,
        };
        let _ = writeln!(decls, "T{i} :: {text}");
        g.defs.push(d);
        g.plain.push(plain);
    }
    let mut main = String::new();
    let mut procs = String::new();
    let mut probes = 0;
    for (i, d) in g.defs.iter().enumerate() {
        let _ = writeln!(main, "\tprintf(\"T{i} %lld %lld\\n\", size_of(T{i}), align_of(T{i}))");
        probes += 2;
        if let Def::Struct { fields, .. } = d
            && !fields.is_empty()
        {
            let offs: Vec<String> = (0..fields.len()).map(|k| format!("offset_of(T{i}, f{k})")).collect();
            let fmt = vec!["%lld"; fields.len()].join(" ");
            let _ = writeln!(main, "\tprintf(\"  off {fmt}\\n\", {})", offs.join(", "));
            probes += fields.len();
        }
    }
    // Value round trips through procedures (Odin calling convention).
    let plain_structs: Vec<usize> = (0..n).filter(|&i| g.plain[i] && matches!(g.defs[i], Def::Struct { .. })).collect();
    for (k, &i) in plain_structs.iter().enumerate() {
        let t = TExpr::Named(i);
        let mut parts = Vec::new();
        g.checksum(&t, "x", &mut 0, &mut parts);
        let sum = if parts.is_empty() { "i64(0)".into() } else { parts.join(" + ") };
        let _ = writeln!(procs, "cs{i} :: proc(x: T{i}) -> i64 {{ return {sum} }}");
        let _ = writeln!(procs, "id{i} :: proc(x: T{i}) -> T{i} {{\n\ty := x\n\treturn y\n}}");
        let v = g.value(&t);
        let w = g.value(&t);
        let _ = writeln!(main, "\tv{k} := {v}\n\tw{k} := {w}\n\tprintf(\"rt{i} %lld %lld\\n\", cs{i}(v{k}), cs{i}(id{i}(v{k})))");
        if k > 0 {
            let j = plain_structs[k - 1];
            // Two results of different types, swapped, through the multiple-result paths.
            let _ = writeln!(procs, "sw{i} :: proc(a: T{i}, b: T{j}) -> (T{j}, T{i}, int) {{ return b, a, {k} }}");
            let _ = writeln!(main, "\tb{k}, a{k}, n{k} := sw{i}(w{k}, v{})\n\tprintf(\"sw{i} %lld %lld %lld\\n\", cs{j}(b{k}), cs{i}(a{k}), n{k})", k - 1);
        }
    }
    let src = format!(
        "// Generated by `difftest layout` (seed {seed}): {probes} layout probes and value round trips.\npackage main\n\nforeign import libc \"system:System\"\nforeign libc {{\n\tprintf :: proc \"c\" (fmt: cstring, #c_vararg args: ..any) -> i32 ---\n}}\n\n{decls}\n{procs}\nmain :: proc() {{\n{main}}}\n"
    );
    (src, probes)
}

pub fn run(env: &Env, n: usize, seed: u64) -> bool {
    let dir = env.work.join("layout");
    std::fs::create_dir_all(&dir).unwrap();
    let seeds: Vec<u64> = (0..n as u64).map(|i| seed.wrapping_mul(1_000_003).wrapping_add(i)).collect();
    let probes = std::sync::atomic::AtomicUsize::new(0);
    let t = crate::parallel(
        &seeds,
        |s| format!("seed {s}"),
        |&s| {
            let (src, p) = program(s);
            let path = dir.join(format!("layout_{s}.odin"));
            std::fs::write(&path, &src).unwrap();
            compare_three(env, &path, &format!("layout_{s}"), None).map_err(|e| format!("{e} (reproducer: {})", path.display()))?;
            probes.fetch_add(p, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        },
    );
    println!(
        "== layout probes ({n} programs, {} probes in passing programs; backends: {} + interpreter): {} passed, {} failed",
        probes.into_inner(),
        env.backends.join(", "),
        t.pass,
        t.fail.len()
    );
    for f in &t.fail {
        println!("FAIL {f}");
    }
    t.fail.is_empty()
}
