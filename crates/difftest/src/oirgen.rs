//! `difftest oir N [SEED]`: random OIR modules, independent of the Odin frontend, run by
//! the OIR interpreter and compiled by every code generator linked into difftest; every
//! output must match the interpreter's.
//!
//! The generator reaches shapes the frontend never produces: shift amounts of any integer
//! type and size, every cast pair, narrow parameters and results with every ABI extension
//! (including none), up to 14 parameters per function (stack arguments of every width),
//! values live across calls, deep expression trees, nested loops with early exits, and C
//! variadic calls mixing i32/i64/f64.
//!
//! Programs are kept as structured statements so that any statement can be deleted while
//! the module stays valid: a failing module is minimized by repeated single-statement
//! deletion (and call-argument simplification) until no deletion still fails, then written
//! to `work/difftest/oir/<seed>/` as OIR text plus the C helper.
//!
//! `difftest oirmem N [SEED]` (M3B) adds memory: stack slots in every function, statics
//! (partly initialized, some large enough for the copy loops), read-only data, a pointer
//! table slot and a static of pointer relocations (with addends) that are dereferenced,
//! loads and stores of every scalar type at constant, negative and variable (range-limited
//! `urem`) offsets, copies (disjoint or identical ranges) and zeroing of 1..400 bytes, and
//! bounds/slice checks on in-range values. Every access is valid by construction, so the
//! interpreter's invalid-access detection doubles as a generator check. Functions may also
//! return several results (`Sig::rets`, `Term::RetN`, read with `CallResult`) or write an
//! indirect result buffer (`Sig::sret`, a zeroed slot of the caller whose every word is
//! checked after the call). The plain `oir`
//! mode draws exactly the random numbers it drew before M3B, so its seeds still reproduce.

use crate::Env;
use crate::progen::Rng;
use oir::interp::{Bits, Host, Memory, Stop};
use oir::{
    AbiParam, AddrOf, BinOp, CallConv, CastOp, Data, DataId, Ext, Extern, ExternId, FloatCC, FuncBuilder, FuncId, Global, GlobalId, InstKind, IntCC, Linkage,
    LocalId, Module, Sig, SlotId, Static, StaticId, Term, Ty, UnOp, ValueId,
};
use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;

pub(crate) const C_HELPER: &str = r#"#include <stdio.h>
#include <stdarg.h>
#include <string.h>
static void fbits(double d) { if (d != d) { printf(" nan"); } else { unsigned long b; memcpy(&b, &d, 8); printf(" %lx", b); } }
void oir_ck(long t, long v) { printf("%ld %lx\n", t, v); }
void oir_ckf(long t, double d) { printf("%ld", t); fbits(d); printf("\n"); }
void oir_va(long t, const char *types, ...) {
    va_list ap; va_start(ap, types); printf("%ld va", t);
    for (const char *p = types; *p; p++) {
        if (*p == 'i') printf(" %x", (unsigned)va_arg(ap, int));
        else if (*p == 'l') printf(" %lx", va_arg(ap, long));
        else fbits(va_arg(ap, double));
    }
    printf("\n"); va_end(ap);
}
"#;

const INT_TYS: [Ty; 4] = [Ty::I8, Ty::I16, Ty::I32, Ty::I64];
const ALL_TYS: [Ty; 6] = [Ty::I8, Ty::I16, Ty::I32, Ty::I64, Ty::F32, Ty::F64];

#[derive(Clone, Debug)]
enum E {
    I(Ty, u64),
    F(Ty, f64),
    Local(u32),
    Global(u32),
    Bin(BinOp, Ty, Box<E>, Box<E>),
    Un(UnOp, Ty, Box<E>),
    Icmp(IntCC, Ty, Box<E>, Box<E>),
    Fcmp(FloatCC, Ty, Box<E>, Box<E>),
    Cast(CastOp, Ty, Ty, Box<E>),
    Call(u32, Vec<E>),
    /// Load of a type at an address plus a constant offset (mem mode).
    Load(Ty, Box<A>, i32),
}

/// An address expression (mem mode). Which object it points into, and at which offsets,
/// is decided when it is generated, so every access is in bounds.
#[derive(Clone, Debug)]
enum A {
    Slot(u32),
    Static(u32),
    Data(u32),
    /// The address of slot `s`, loaded from the function's pointer table.
    Via(u32),
    /// Entry `j` of the pointer static (a relocation with an addend).
    ViaPs(u32),
    /// `ptr.add base, idx*scale, off`.
    Add(Box<A>, Option<Box<E>>, u32, i32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Obj {
    Slot(u32),
    Static(u32),
    Data(u32),
}

#[derive(Clone, Debug)]
enum S {
    Set(u32, E),
    GSet(u32, E),
    Check(E),
    If(E, Vec<S>, Vec<S>),
    /// counter local, iterations, body, optional early-exit condition (checked at the end of each iteration)
    Loop(u32, u32, Vec<S>, Option<E>),
    Va(Vec<E>),
    CallVoid(u32, Vec<E>),
    Store(Ty, A, i32, E),
    Copy(A, A, u32),
    Zero(A, u32),
    Bounds(E, E),
    Slice(E, E, E),
    /// Call of a function with several results; every result is checked (M3B).
    CallMulti(u32, Vec<E>),
    /// Call of an `sret` function with the address of the caller's slot as the result
    /// buffer (the arguments exclude it); every word of the buffer is checked (M3B).
    CallSret(u32, Vec<E>, u32),
    /// In an `sret` function: store an `I64` at an offset of the result buffer (M3B).
    SretStore(i32, E),
}

/// How a slot is initialized at function entry (mem mode).
#[derive(Clone, Copy, Debug)]
enum Init {
    Zero,
    /// Copied from the start of a static at least as large.
    FromStatic(u32),
}

#[derive(Clone, Debug)]
struct F {
    sig: Sig,
    locals: Vec<Ty>,
    body: Vec<S>,
    ret: Option<E>,
    /// Stack slots (size, align, init); with any slots there is also a pointer table slot.
    slots: Vec<(u32, u32, Init)>,
    /// Further results (`Sig::rets`), returned with `Term::RetN` (mem mode).
    rets: Vec<E>,
    /// Size of the `sret` result buffer (`params[0]`), 0 without one (mem mode).
    sret: u32,
}

/// Module memory (mem mode).
#[derive(Clone, Debug, Default)]
struct MemSpec {
    /// Writable statics: (size, align, init bytes).
    statics: Vec<(u32, u32, Vec<u8>)>,
    data: Vec<Vec<u8>>,
    /// Pointer static entries: target object and addend.
    ps: Vec<(Obj, u32)>,
}

#[derive(Clone, Debug)]
struct Prog {
    globals: Vec<(Ty, u64)>,
    funcs: Vec<F>,
    main: Vec<S>,
    mem: MemSpec,
}

fn ty_of(p: &Prog, f: &F, e: &E) -> Ty {
    match e {
        E::I(t, _) | E::F(t, _) | E::Bin(_, t, ..) | E::Un(_, t, _) => *t,
        E::Local(l) => f.locals[*l as usize],
        E::Global(g) => p.globals[*g as usize].0,
        E::Icmp(..) | E::Fcmp(..) => Ty::I8,
        E::Cast(_, _, to, _) => *to,
        E::Call(j, _) => p.funcs[*j as usize].sig.ret.expect("value call").ty,
        E::Load(t, ..) => *t,
    }
}

struct G<'a> {
    rng: &'a mut Rng,
    funcs: Vec<F>,
    globals: Vec<(Ty, u64)>,
    /// estimated dynamic cost (OIR instructions) of each finished function
    cost: Vec<u64>,
    mem: Option<MemSpec>,
}

fn int_const(rng: &mut Rng, t: Ty) -> u64 {
    let bits = t.bits();
    let m = if bits == 64 { u64::MAX } else { (1u64 << bits) - 1 };
    let v = match rng.below(9) {
        0 => 0,
        1 => 1,
        2 => m,                          // -1
        3 => 1u64 << (bits - 1),         // MIN
        4 => (1u64 << (bits - 1)) - 1,   // MAX
        5 => rng.below(bits as u64 * 2), // shift-amount-sized
        6 => rng.below(4096),
        _ => rng.next(),
    };
    v & m
}

fn float_const(rng: &mut Rng, t: Ty) -> f64 {
    let v = match rng.below(14) {
        0 => 0.0,
        1 => -0.0,
        2 => 1.5,
        3 => f64::NAN,
        4 => f64::INFINITY,
        5 => f64::NEG_INFINITY,
        6 => 2147483648.0,
        7 => -2147483649.0,
        8 => 9.3e18,
        9 => -9.3e18,
        10 => 1e-310,
        11 => 4294967295.75,
        12 => (rng.next() as i64 as f64) / 1e6,
        _ => f64::from_bits(rng.next()),
    };
    if t == Ty::F32 { (v as f32) as f64 } else { v }
}

impl G<'_> {
    fn pick_ty(&mut self) -> Ty {
        *self.rng.pick(&ALL_TYS)
    }

    /// A random expression of type `t`.
    fn expr(&mut self, f: &F, t: Ty, depth: u32, budget: &mut u64) -> E {
        let leaf = depth == 0 || self.rng.chance(25);
        if self.mem.is_some() && self.rng.chance(if leaf { 30 } else { 10 }) {
            let w = t.bytes();
            if let Some(o) = self.pick_obj(f, w, false) {
                let (a, off) = self.addr(f, o, w, depth.saturating_sub(1), budget);
                return E::Load(t, Box::new(a), off);
            }
        }
        if leaf {
            let locals: Vec<u32> = (0..f.locals.len() as u32).filter(|&l| f.locals[l as usize] == t).collect();
            let globals: Vec<u32> = (0..self.globals.len() as u32).filter(|&g| self.globals[g as usize].0 == t).collect();
            return match self.rng.below(10) {
                0..=4 if !locals.is_empty() => E::Local(*self.rng.pick(&locals)),
                5 if !globals.is_empty() => E::Global(*self.rng.pick(&globals)),
                _ if t.is_float() => E::F(t, float_const(self.rng, t)),
                _ => E::I(t, int_const(self.rng, t)),
            };
        }
        let d = depth - 1;
        // Calls to earlier functions returning `t`, within the cost budget.
        if self.rng.chance(12) {
            let cands: Vec<u32> = (0..self.funcs.len() as u32)
                .filter(|&j| {
                    self.funcs[j as usize].sig.ret.map(|r| r.ty) == Some(t) && self.funcs[j as usize].sig.rets.is_empty() && self.cost[j as usize] < *budget
                })
                .collect();
            if !cands.is_empty() {
                let j = *self.rng.pick(&cands);
                *budget -= self.cost[j as usize];
                let args = self.args(f, j, d, budget);
                return E::Call(j, args);
            }
        }
        if t.is_float() {
            match self.rng.below(10) {
                0..=4 => {
                    let op = *self.rng.pick(&[BinOp::FAdd, BinOp::FSub, BinOp::FMul, BinOp::FDiv]);
                    E::Bin(op, t, Box::new(self.expr(f, t, d, budget)), Box::new(self.expr(f, t, d, budget)))
                }
                5 => E::Un(UnOp::FNeg, t, Box::new(self.expr(f, t, d, budget))),
                6 | 7 => {
                    let from = *self.rng.pick(&INT_TYS);
                    let op = if self.rng.chance(50) { CastOp::SIntToF } else { CastOp::UIntToF };
                    E::Cast(op, from, t, Box::new(self.expr(f, from, d, budget)))
                }
                _ => {
                    let from = if t == Ty::F32 { Ty::F64 } else { Ty::F32 };
                    let op = if t == Ty::F32 { CastOp::FDemote } else { CastOp::FPromote };
                    E::Cast(op, from, t, Box::new(self.expr(f, from, d, budget)))
                }
            }
        } else {
            match self.rng.below(16) {
                0..=6 => {
                    let op = *self.rng.pick(&[
                        BinOp::Add,
                        BinOp::Sub,
                        BinOp::Mul,
                        BinOp::And,
                        BinOp::Or,
                        BinOp::Xor,
                        BinOp::UMulHi,
                        BinOp::SDiv,
                        BinOp::UDiv,
                        BinOp::SRem,
                        BinOp::URem,
                        BinOp::Shl,
                        BinOp::LShr,
                        BinOp::AShr,
                    ]);
                    let a = self.expr(f, t, d, budget);
                    let b = if op.is_shift() {
                        // Amount of any integer type; values around the bit width.
                        let at = *self.rng.pick(&INT_TYS);
                        if self.rng.chance(50) {
                            let m = if at.bits() == 64 { u64::MAX } else { (1u64 << at.bits()) - 1 };
                            E::I(at, self.rng.below(t.bits() as u64 + 3) & m)
                        } else {
                            return E::Bin(op, t, Box::new(a), Box::new(self.expr(f, at, d, budget)));
                        }
                    } else if matches!(op, BinOp::SDiv | BinOp::UDiv | BinOp::SRem | BinOp::URem) {
                        // Divisor | 1: never zero (MIN / -1 stays reachable).
                        E::Bin(BinOp::Or, t, Box::new(self.expr(f, t, d, budget)), Box::new(E::I(t, 1)))
                    } else {
                        self.expr(f, t, d, budget)
                    };
                    E::Bin(op, t, Box::new(a), Box::new(b))
                }
                7 => {
                    let op = if self.rng.chance(50) { UnOp::Neg } else { UnOp::Not };
                    E::Un(op, t, Box::new(self.expr(f, t, d, budget)))
                }
                8..=10 => {
                    let from = *self.rng.pick(&INT_TYS);
                    let op = if from.bits() < t.bits() {
                        if self.rng.chance(50) { CastOp::Sext } else { CastOp::Zext }
                    } else if from.bits() > t.bits() {
                        CastOp::Trunc
                    } else {
                        return self.expr(f, t, d, budget);
                    };
                    E::Cast(op, from, t, Box::new(self.expr(f, from, d, budget)))
                }
                11 | 12 => {
                    let from = if self.rng.chance(50) { Ty::F32 } else { Ty::F64 };
                    let op = if self.rng.chance(50) { CastOp::FToSInt } else { CastOp::FToUInt };
                    E::Cast(op, from, t, Box::new(self.expr(f, from, d, budget)))
                }
                13 | 14 => {
                    // A comparison result (i8 0/1), widened if needed.
                    let ct = self.pick_ty();
                    let c = if ct.is_float() {
                        let cc = *self.rng.pick(&[FloatCC::Eq, FloatCC::Ne, FloatCC::Lt, FloatCC::Le, FloatCC::Gt, FloatCC::Ge]);
                        E::Fcmp(cc, ct, Box::new(self.expr(f, ct, d, budget)), Box::new(self.expr(f, ct, d, budget)))
                    } else {
                        let cc = *self.rng.pick(&[
                            IntCC::Eq,
                            IntCC::Ne,
                            IntCC::Slt,
                            IntCC::Sle,
                            IntCC::Sgt,
                            IntCC::Sge,
                            IntCC::Ult,
                            IntCC::Ule,
                            IntCC::Ugt,
                            IntCC::Uge,
                        ]);
                        E::Icmp(cc, ct, Box::new(self.expr(f, ct, d, budget)), Box::new(self.expr(f, ct, d, budget)))
                    };
                    if t == Ty::I8 { c } else { E::Cast(CastOp::Zext, Ty::I8, t, Box::new(c)) }
                }
                _ => self.expr(f, t, d, budget),
            }
        }
    }

    fn args(&mut self, f: &F, j: u32, depth: u32, budget: &mut u64) -> Vec<E> {
        let skip = self.funcs[j as usize].sig.sret as usize; // the caller supplies the buffer
        let params: Vec<Ty> = self.funcs[j as usize].sig.params[skip..].iter().map(|p| p.ty).collect();
        let odin = self.funcs[j as usize].sig.cc == CallConv::Odin;
        params.iter().enumerate().map(|(k, &t)| if odin && k + 1 == params.len() { E::I(Ty::Ptr, 0) } else { self.expr(f, t, depth.min(2), budget) }).collect()
    }

    fn cond(&mut self, f: &F, budget: &mut u64) -> E {
        let t = self.pick_ty();
        if t.is_float() {
            let cc = *self.rng.pick(&[FloatCC::Eq, FloatCC::Ne, FloatCC::Lt, FloatCC::Le, FloatCC::Gt, FloatCC::Ge]);
            E::Fcmp(cc, t, Box::new(self.expr(f, t, 2, budget)), Box::new(self.expr(f, t, 2, budget)))
        } else if self.rng.chance(15) {
            self.expr(f, Ty::I8, 2, budget)
        } else {
            let cc = *self.rng.pick(&[IntCC::Eq, IntCC::Ne, IntCC::Slt, IntCC::Sle, IntCC::Sgt, IntCC::Sge, IntCC::Ult, IntCC::Ule, IntCC::Ugt, IntCC::Uge]);
            E::Icmp(cc, t, Box::new(self.expr(f, t, 2, budget)), Box::new(self.expr(f, t, 2, budget)))
        }
    }

    /// Writable locals: not loop counters (`counters`) and not the Odin context parameter.
    fn stmts(&mut self, f: &mut F, n: usize, depth: u32, counters: &[u32], mult: u64, budget: &mut u64) -> Vec<S> {
        let mut out = Vec::new();
        let ctx = if f.sig.cc == CallConv::Odin { Some(f.sig.params.len() as u32 - 1) } else { None };
        let sret_ptr = if f.sig.sret { Some(0) } else { None };
        for _ in 0..n {
            let writable: Vec<u32> = (0..f.locals.len() as u32).filter(|l| !counters.contains(l) && Some(*l) != ctx && Some(*l) != sret_ptr).collect();
            let roll = if self.mem.is_some() { self.rng.below(27) } else { self.rng.below(20) };
            if roll >= 20 {
                let mut b = *budget / mult.max(1);
                let s = self.mem_stmt(f, roll, &mut b);
                *budget = b * mult.max(1);
                if let Some(s) = s {
                    out.push(s);
                }
                continue;
            }
            let s = match roll {
                0..=7 if !writable.is_empty() => {
                    let l = *self.rng.pick(&writable);
                    let t = f.locals[l as usize];
                    let mut b = *budget / mult.max(1);
                    let e = self.expr(f, t, 4, &mut b);
                    *budget = b * mult.max(1);
                    S::Set(l, e)
                }
                8 | 9 => {
                    let t = self.pick_ty();
                    let mut b = *budget / mult.max(1);
                    let e = self.expr(f, t, 3, &mut b);
                    *budget = b * mult.max(1);
                    S::Check(e)
                }
                10 if !self.globals.is_empty() => {
                    let g = self.rng.below(self.globals.len() as u64) as u32;
                    let t = self.globals[g as usize].0;
                    let mut b = *budget / mult.max(1);
                    let e = self.expr(f, t, 3, &mut b);
                    *budget = b * mult.max(1);
                    S::GSet(g, e)
                }
                11 | 12 if depth < 3 => {
                    let mut b = *budget / mult.max(1);
                    let c = self.cond(f, &mut b);
                    *budget = b * mult.max(1);
                    let na = 1 + self.rng.below(3) as usize;
                    let a = self.stmts(f, na, depth + 1, counters, mult, budget);
                    let ne = if self.rng.chance(60) { 1 + self.rng.below(3) as usize } else { 0 };
                    let e = self.stmts(f, ne, depth + 1, counters, mult, budget);
                    S::If(c, a, e)
                }
                13 if depth < 2 => {
                    let iters = 1 + self.rng.below(4) as u32;
                    let c = f.locals.len() as u32;
                    f.locals.push(Ty::I32);
                    let mut cs = counters.to_vec();
                    cs.push(c);
                    let nb = 1 + self.rng.below(4) as usize;
                    let body = self.stmts(f, nb, depth + 1, &cs, mult * iters as u64, budget);
                    let brk = if self.rng.chance(40) {
                        let mut b = *budget / (mult * iters as u64);
                        let e = self.cond(f, &mut b);
                        Some(e)
                    } else {
                        None
                    };
                    S::Loop(c, iters, body, brk)
                }
                14 => {
                    let k = 1 + self.rng.below(12) as usize;
                    let mut b = *budget / mult.max(1);
                    let args = (0..k)
                        .map(|_| {
                            let t = *self.rng.pick(&[Ty::I32, Ty::I64, Ty::F64]);
                            self.expr(f, t, 2, &mut b)
                        })
                        .collect();
                    *budget = b * mult.max(1);
                    S::Va(args)
                }
                15 => {
                    let cands: Vec<u32> = (0..self.funcs.len() as u32)
                        .filter(|&j| {
                            (self.funcs[j as usize].sig.ret.is_none() || !self.funcs[j as usize].sig.rets.is_empty()) && self.cost[j as usize] * mult < *budget
                        })
                        .collect();
                    if cands.is_empty() {
                        continue;
                    }
                    let j = *self.rng.pick(&cands);
                    *budget = budget.saturating_sub(self.cost[j as usize] * mult);
                    let mut b = *budget / mult.max(1);
                    let args = self.args(f, j, 2, &mut b);
                    self.call_stmt(f, j, args)
                }
                _ => continue,
            };
            out.push(s);
        }
        out
    }
}

impl G<'_> {
    /// The statement calling function `j` with `args`: a checked value call, a void call,
    /// a multi-result call or an `sret` call into a new zeroed slot of `f`.
    fn call_stmt(&mut self, f: &mut F, j: u32, args: Vec<E>) -> S {
        let sig = &self.funcs[j as usize].sig;
        if sig.sret {
            let size = self.funcs[j as usize].sret;
            f.slots.push((size, 8, Init::Zero));
            S::CallSret(j, args, f.slots.len() as u32 - 1)
        } else if !sig.rets.is_empty() {
            S::CallMulti(j, args)
        } else if sig.ret.is_some() {
            S::Check(E::Call(j, args))
        } else {
            S::CallVoid(j, args)
        }
    }

    fn obj_size(&self, f: &F, o: Obj) -> u32 {
        let m = self.mem.as_ref().expect("mem mode");
        match o {
            Obj::Slot(s) => f.slots[s as usize].0,
            Obj::Static(k) => m.statics[k as usize].0,
            Obj::Data(d) => m.data[d as usize].len() as u32,
        }
    }

    /// A random object of at least `need` bytes (writable ones only if `write`).
    fn pick_obj(&mut self, f: &F, need: u32, write: bool) -> Option<Obj> {
        let m = self.mem.as_ref()?;
        let mut c: Vec<Obj> = (0..f.slots.len() as u32).filter(|&s| f.slots[s as usize].0 >= need).map(Obj::Slot).collect();
        c.extend((0..m.statics.len() as u32).filter(|&k| m.statics[k as usize].0 >= need).map(Obj::Static));
        if !write {
            c.extend((0..m.data.len() as u32).filter(|&d| m.data[d as usize].len() as u32 >= need).map(Obj::Data));
        }
        if c.is_empty() { None } else { Some(*self.rng.pick(&c)) }
    }

    /// The start of `o` as an address expression, and the offset that expression has.
    fn base(&mut self, f: &F, o: Obj) -> (A, i64) {
        let ps: Vec<u32> = self.mem.as_ref().map_or(vec![], |m| (0..m.ps.len() as u32).filter(|&j| m.ps[j as usize].0 == o).collect());
        if !ps.is_empty() && self.rng.chance(35) {
            let j = *self.rng.pick(&ps);
            let add = self.mem.as_ref().expect("mem").ps[j as usize].1;
            return (A::ViaPs(j), add as i64);
        }
        match o {
            Obj::Slot(s) if !f.slots.is_empty() && self.rng.chance(30) => (A::Via(s), 0),
            Obj::Slot(s) => (A::Slot(s), 0),
            Obj::Static(k) => (A::Static(k), 0),
            Obj::Data(d) => (A::Data(d), 0),
        }
    }

    /// An address into `o` and a constant offset such that every value the address can
    /// take, plus the offset, leaves `need` bytes inside `o`.
    fn addr(&mut self, f: &F, o: Obj, need: u32, depth: u32, budget: &mut u64) -> (A, i32) {
        let size = self.obj_size(f, o) as i64;
        let room = size - need as i64;
        let (base, b) = self.base(f, o);
        match self.rng.below(10) {
            0..=3 => {
                let scale = *self.rng.pick(&[1u32, 2, 4, 8, 3, 16, 24]);
                let off0 = self.rng.below(room as u64 + 1) as i64;
                let n = (room - off0) / scale as i64 + 1;
                let idx = if self.rng.chance(25) {
                    E::I(Ty::I64, self.rng.below(n as u64))
                } else {
                    let t = *self.rng.pick(&INT_TYS);
                    let e = self.expr(f, t, depth.min(2), budget);
                    let e = if t == Ty::I64 { e } else { E::Cast(CastOp::Zext, t, Ty::I64, Box::new(e)) };
                    E::Bin(BinOp::URem, Ty::I64, Box::new(e), Box::new(E::I(Ty::I64, n as u64)))
                };
                (A::Add(Box::new(base), Some(Box::new(idx)), scale, (off0 - b) as i32), 0)
            }
            4 | 5 => {
                let at = self.rng.below(room as u64 + 1) as i64;
                let k = self.rng.below(size as u64 + 1) as i64;
                (A::Add(Box::new(base), None, 1, (k - b) as i32), (at - k) as i32)
            }
            _ => {
                let at = self.rng.below(room as u64 + 1) as i64;
                (base, (at - b) as i32)
            }
        }
    }

    /// `addr` folded into a single address (for copies and zeroing, which have no offset).
    fn addr0(&mut self, f: &F, o: Obj, need: u32, budget: &mut u64) -> A {
        let (a, off) = self.addr(f, o, need, 2, budget);
        if off == 0 { a } else { A::Add(Box::new(a), None, 1, off) }
    }

    fn mem_stmt(&mut self, f: &F, roll: u64, budget: &mut u64) -> Option<S> {
        match roll {
            20..=22 => {
                let t = self.pick_ty();
                let o = self.pick_obj(f, t.bytes(), true)?;
                let (a, off) = self.addr(f, o, t.bytes(), 2, budget);
                let v = self.expr(f, t, 3, budget);
                Some(S::Store(t, a, off, v))
            }
            23 => {
                let dst = self.pick_obj(f, 1, true)?;
                let same = self.rng.chance(15);
                let src = if same { dst } else { self.pick_obj(f, 1, false)? };
                if src == dst && !same {
                    return None;
                }
                let max = self.obj_size(f, dst).min(self.obj_size(f, src));
                let n = if max > 128 && self.rng.chance(40) {
                    129 + self.rng.below((max - 128) as u64) as u32
                } else {
                    1 + self.rng.below(max.min(40) as u64) as u32
                };
                let d = self.addr0(f, dst, n, budget);
                let sa = if same { d.clone() } else { self.addr0(f, src, n, budget) };
                Some(S::Copy(d, sa, n))
            }
            24 => {
                let dst = self.pick_obj(f, 1, true)?;
                let max = self.obj_size(f, dst);
                let n = if max > 128 && self.rng.chance(40) {
                    129 + self.rng.below((max - 128) as u64) as u32
                } else {
                    1 + self.rng.below(max.min(40) as u64) as u32
                };
                Some(S::Zero(self.addr0(f, dst, n, budget), n))
            }
            25 => {
                let len = self.check_len(f);
                let e = self.expr(f, Ty::I64, 2, budget);
                Some(S::Bounds(E::Bin(BinOp::URem, Ty::I64, Box::new(e), Box::new(len.clone())), len))
            }
            _ => {
                let len = self.check_len(f);
                let e1 = self.expr(f, Ty::I64, 2, budget);
                let e2 = self.expr(f, Ty::I64, 2, budget);
                let hi = E::Bin(BinOp::URem, Ty::I64, Box::new(e1), Box::new(len.clone()));
                let hi1 = E::Bin(BinOp::Add, Ty::I64, Box::new(hi.clone()), Box::new(E::I(Ty::I64, 1)));
                let lo = E::Bin(BinOp::URem, Ty::I64, Box::new(e2), Box::new(hi1));
                Some(S::Slice(lo, hi, len))
            }
        }
    }

    /// A nonzero length below 2^32 that evaluates to the same value every time (a constant
    /// or a function of an i64 local, which no expression can modify).
    fn check_len(&mut self, f: &F) -> E {
        let locals: Vec<u32> = (0..f.locals.len() as u32).filter(|&l| f.locals[l as usize] == Ty::I64).collect();
        let x = if !locals.is_empty() && self.rng.chance(50) { E::Local(*self.rng.pick(&locals)) } else { E::I(Ty::I64, int_const(self.rng, Ty::I64)) };
        let x = E::Bin(BinOp::And, Ty::I64, Box::new(x), Box::new(E::I(Ty::I64, 0xffff_ffff)));
        E::Bin(BinOp::Or, Ty::I64, Box::new(x), Box::new(E::I(Ty::I64, 1)))
    }

    /// Slots of a new function (mem mode).
    fn gen_slots(&mut self) -> Vec<(u32, u32, Init)> {
        let Some(m) = self.mem.as_ref() else { return vec![] };
        let statics: Vec<(u32, u32)> = m.statics.iter().enumerate().map(|(k, s)| (k as u32, s.0)).collect();
        (0..self.rng.below(4))
            .map(|_| {
                let size = if self.rng.chance(15) { 129 + self.rng.below(272) as u32 } else { 1 + self.rng.below(96) as u32 };
                let align = *self.rng.pick(&[1u32, 2, 4, 8, 16]);
                let big: Vec<u32> = statics.iter().filter(|s| s.1 >= size).map(|s| s.0).collect();
                let init = if !big.is_empty() && self.rng.chance(50) { Init::FromStatic(*self.rng.pick(&big)) } else { Init::Zero };
                (size, align, init)
            })
            .collect()
    }
}

fn gen_mem(rng: &mut Rng) -> MemSpec {
    let statics: Vec<(u32, u32, Vec<u8>)> = (0..1 + rng.below(4))
        .map(|_| {
            let size = if rng.chance(25) { 200 + rng.below(201) as u32 } else { 1 + rng.below(96) as u32 };
            let align = *rng.pick(&[1u32, 2, 4, 8, 16]);
            let n = rng.below(size as u64 + 1) as usize;
            let init = (0..n).map(|_| rng.next() as u8).collect();
            (size, align, init)
        })
        .collect();
    let data: Vec<Vec<u8>> = (0..rng.below(3)).map(|_| (0..1 + rng.below(64)).map(|_| rng.next() as u8).collect()).collect();
    let mut ps = Vec::new();
    for _ in 0..rng.below(4) {
        let nd = data.len() as u64;
        let k = rng.below(statics.len() as u64 + nd);
        let (o, size) = if k < statics.len() as u64 {
            (Obj::Static(k as u32), statics[k as usize].0)
        } else {
            (Obj::Data((k - statics.len() as u64) as u32), data[(k - statics.len() as u64) as usize].len() as u32)
        };
        ps.push((o, rng.below(size as u64 + 1) as u32));
    }
    MemSpec { statics, data, ps }
}

fn gen_prog_mode(seed: u64, mem: bool) -> Prog {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let globals: Vec<(Ty, u64)> = (0..rng.below(4))
        .map(|_| {
            let t = *rng.pick(&ALL_TYS);
            let init = if t.is_float() {
                let v = float_const(&mut rng, t);
                if t == Ty::F32 { (v as f32).to_bits() as u64 } else { v.to_bits() }
            } else {
                int_const(&mut rng, t)
            };
            (t, init)
        })
        .collect();
    let memspec = if mem { Some(gen_mem(&mut rng)) } else { None };
    let mut g = G { rng: &mut rng, funcs: Vec::new(), globals, cost: Vec::new(), mem: memspec };
    let nf = 2 + g.rng.below(5) as usize;
    for _ in 0..nf {
        let cc = if g.rng.chance(50) { CallConv::Odin } else { CallConv::C };
        let wide = g.rng.chance(20);
        let np = g.rng.below(if wide { 15 } else { 5 }) as usize;
        let mut params: Vec<AbiParam> = (0..np)
            .map(|_| {
                let ty = *g.rng.pick(&ALL_TYS);
                let ext = if ty.is_int() && ty.bits() < 32 { *g.rng.pick(&[Ext::None, Ext::Sext, Ext::Zext]) } else { Ext::None };
                AbiParam { ty, ext }
            })
            .collect();
        if cc == CallConv::Odin {
            params.push(AbiParam::new(Ty::Ptr));
        }
        let ret = if g.rng.chance(80) {
            let ty = *g.rng.pick(&ALL_TYS);
            let ext = if ty.is_int() && ty.bits() < 32 { *g.rng.pick(&[Ext::None, Ext::Sext, Ext::Zext]) } else { Ext::None };
            Some(AbiParam { ty, ext })
        } else {
            None
        };
        let mut sig = Sig::simple(params.clone(), ret, cc);
        // Mem mode (M3B): several results, or an indirect result buffer (`sret`).
        let mut sret = 0;
        if mem && ret.is_some() && g.rng.chance(25) {
            sig.rets = (0..1 + g.rng.below(3))
                .map(|_| {
                    let ty = *g.rng.pick(&ALL_TYS);
                    let ext = if ty.is_int() && ty.bits() < 32 { *g.rng.pick(&[Ext::None, Ext::Sext, Ext::Zext]) } else { Ext::None };
                    AbiParam { ty, ext }
                })
                .collect();
        } else if mem && ret.is_none() && g.rng.chance(35) {
            sig.sret = true;
            params.insert(0, AbiParam::new(Ty::Ptr));
            sig.params = params.clone();
            sret = 8 * (1 + g.rng.below(8) as u32);
        }
        let mut f = F { sig, locals: params.iter().map(|p| p.ty).collect(), body: Vec::new(), ret: None, slots: Vec::new(), rets: Vec::new(), sret };
        for _ in 0..g.rng.below(6) {
            let t = *g.rng.pick(&ALL_TYS);
            f.locals.push(t);
        }
        f.slots = g.gen_slots();
        let mut budget = 4000u64;
        let n = 2 + g.rng.below(10) as usize;
        f.body = g.stmts(&mut f, n, 0, &[], 1, &mut budget);
        if let Some(r) = ret {
            let mut b = budget;
            f.ret = Some(g.expr(&f, r.ty, 4, &mut b));
            let rets: Vec<Ty> = f.sig.rets.iter().map(|r| r.ty).collect();
            f.rets = rets.into_iter().map(|t| g.expr(&f, t, 3, &mut b)).collect();
        }
        for w in 0..f.sret / 8 {
            let mut b = budget;
            let e = g.expr(&f, Ty::I64, 3, &mut b);
            f.body.push(S::SretStore(8 * w as i32, e));
        }
        g.cost.push(4000 - budget.min(4000) + 50);
        g.funcs.push(f);
    }
    // main: no locals of its own beyond scratch; calls and checks.
    let mut mf = F {
        sig: Sig::simple(vec![], Some(AbiParam::new(Ty::I32)), CallConv::C),
        locals: Vec::new(),
        body: Vec::new(),
        ret: None,
        slots: Vec::new(),
        rets: Vec::new(),
        sret: 0,
    };
    for _ in 0..4 {
        let t = *g.rng.pick(&ALL_TYS);
        mf.locals.push(t);
    }
    mf.slots = g.gen_slots();
    let mut main = Vec::new();
    let mut budget = 200_000u64;
    for j in 0..nf as u32 {
        for _ in 0..1 + g.rng.below(3) {
            let args = g.args(&mf, j, 2, &mut budget);
            let s = g.call_stmt(&mut mf, j, args);
            main.push(s);
        }
    }
    main.extend(g.stmts(&mut mf, 6, 0, &[], 1, &mut budget));
    for k in 0..g.globals.len() as u32 {
        main.push(S::Check(E::Global(k)));
    }
    // Final contents of every static.
    if let Some(m) = &g.mem {
        for (k, st) in m.statics.iter().enumerate() {
            let mut o = 0;
            while o < st.0 {
                let t = if st.0 - o >= 8 { Ty::I64 } else { Ty::I8 };
                main.push(S::Check(E::Load(t, Box::new(A::Static(k as u32)), o as i32)));
                o += t.bytes();
            }
        }
    }
    let main_locals = mf.locals.clone();
    let mem = g.mem.take().unwrap_or_default();
    let mut prog = Prog { globals: g.globals, funcs: g.funcs, main, mem };
    prog.funcs.push(F { sig: mf.sig, locals: main_locals, body: Vec::new(), ret: Some(E::I(Ty::I32, 0)), slots: mf.slots, rets: Vec::new(), sret: 0 });
    prog
}

// ------------------------------------------------------------------ lowering to OIR

struct Lower<'a> {
    p: &'a Prog,
    f: &'a F,
    b: FuncBuilder,
    tag: u64,
    va_types: &'a mut Vec<Data>,
}

const X_CK: ExternId = ExternId(0);
const X_CKF: ExternId = ExternId(1);
const X_VA: ExternId = ExternId(2);

impl Lower<'_> {
    fn e(&mut self, e: &E) -> oir::ValueId {
        match e {
            E::I(t, v) => self.b.ins(InstKind::Iconst { ty: *t, imm: *v }, *t),
            E::F(t, v) => self.b.ins(InstKind::Fconst { ty: *t, value: *v }, *t),
            E::Local(l) => self.b.ins(InstKind::LocalGet(LocalId(*l)), self.f.locals[*l as usize]),
            E::Global(g) => self.b.ins(InstKind::GlobalGet(GlobalId(*g)), self.p.globals[*g as usize].0),
            E::Bin(op, t, a, b) => {
                let (a, b) = (self.e(a), self.e(b));
                self.b.ins(InstKind::Bin { op: *op, ty: *t, a, b }, *t)
            }
            E::Un(op, t, a) => {
                let a = self.e(a);
                self.b.ins(InstKind::Un { op: *op, ty: *t, a }, *t)
            }
            E::Icmp(cc, t, a, b) => {
                let (a, b) = (self.e(a), self.e(b));
                self.b.ins(InstKind::Icmp { cc: *cc, ty: *t, a, b }, Ty::I8)
            }
            E::Fcmp(cc, t, a, b) => {
                let (a, b) = (self.e(a), self.e(b));
                self.b.ins(InstKind::Fcmp { cc: *cc, ty: *t, a, b }, Ty::I8)
            }
            E::Cast(op, from, to, a) => {
                let a = self.e(a);
                self.b.ins(InstKind::Cast { op: *op, from: *from, to: *to, a }, *to)
            }
            E::Call(j, args) => {
                let args: Vec<_> = args.iter().map(|a| self.e(a)).collect();
                let rt = self.p.funcs[*j as usize].sig.ret.map(|r| r.ty);
                self.b.call_func(FuncId(*j), &args, rt).expect("value call")
            }
            E::Load(t, a, off) => {
                let ptr = self.a(a);
                self.b.ins(InstKind::Load { ty: *t, ptr, off: *off }, *t)
            }
        }
    }

    fn a(&mut self, a: &A) -> ValueId {
        let nslots = self.f.slots.len() as u32;
        match a {
            A::Slot(s) => self.b.ins(InstKind::SlotAddr(SlotId(*s)), Ty::Ptr),
            A::Static(k) => self.b.ins(InstKind::StaticAddr(StaticId(*k)), Ty::Ptr),
            A::Data(d) => self.b.ins(InstKind::DataAddr(DataId(*d)), Ty::Ptr),
            A::Via(s) => {
                let t = self.b.ins(InstKind::SlotAddr(SlotId(nslots)), Ty::Ptr);
                self.b.ins(InstKind::Load { ty: Ty::Ptr, ptr: t, off: 8 * *s as i32 }, Ty::Ptr)
            }
            A::ViaPs(j) => {
                let t = self.b.ins(InstKind::StaticAddr(StaticId(self.p.mem.statics.len() as u32)), Ty::Ptr);
                self.b.ins(InstKind::Load { ty: Ty::Ptr, ptr: t, off: 8 * *j as i32 }, Ty::Ptr)
            }
            A::Add(base, idx, scale, off) => {
                let ptr = self.a(base);
                let idx = idx.as_ref().map(|e| self.e(e));
                self.b.ins(InstKind::PtrAdd { ptr, idx, scale: *scale, off: *off }, Ty::Ptr)
            }
        }
    }

    fn check(&mut self, v: oir::ValueId, t: Ty) {
        self.tag += 1;
        let tag = self.b.ins(InstKind::Iconst { ty: Ty::I64, imm: self.tag }, Ty::I64);
        if t.is_float() {
            let v = if t == Ty::F32 { self.b.ins(InstKind::Cast { op: CastOp::FPromote, from: Ty::F32, to: Ty::F64, a: v }, Ty::F64) } else { v };
            self.b.call_extern(X_CKF, &[tag, v], 2, None);
        } else {
            let v = if t != Ty::I64 { self.b.ins(InstKind::Cast { op: CastOp::Zext, from: t, to: Ty::I64, a: v }, Ty::I64) } else { v };
            self.b.call_extern(X_CK, &[tag, v], 2, None);
        }
    }

    fn s(&mut self, s: &S) {
        if !self.b.is_open() {
            return;
        }
        match s {
            S::Set(l, e) => {
                let v = self.e(e);
                self.b.ins_void(InstKind::LocalSet(LocalId(*l), v));
            }
            S::GSet(g, e) => {
                let v = self.e(e);
                self.b.ins_void(InstKind::GlobalSet(GlobalId(*g), v));
            }
            S::Check(e) => {
                let t = ty_of(self.p, self.f, e);
                let v = self.e(e);
                self.check(v, t);
            }
            S::If(c, a, e) => {
                let c = self.e(c);
                let (bt, be, bj) = (self.b.new_block(), self.b.new_block(), self.b.new_block());
                self.b.terminate(Term::Br { cond: c, then_: bt, else_: be });
                self.b.switch_to(bt);
                a.iter().for_each(|s| self.s(s));
                if self.b.is_open() {
                    self.b.terminate(Term::Jump(bj));
                }
                self.b.switch_to(be);
                e.iter().for_each(|s| self.s(s));
                if self.b.is_open() {
                    self.b.terminate(Term::Jump(bj));
                }
                self.b.switch_to(bj);
            }
            S::Loop(c, iters, body, brk) => {
                let z = self.b.ins(InstKind::Iconst { ty: Ty::I32, imm: 0 }, Ty::I32);
                self.b.ins_void(InstKind::LocalSet(LocalId(*c), z));
                let (head, bb, exit) = (self.b.new_block(), self.b.new_block(), self.b.new_block());
                self.b.terminate(Term::Jump(head));
                self.b.switch_to(head);
                let cv = self.b.ins(InstKind::LocalGet(LocalId(*c)), Ty::I32);
                let n = self.b.ins(InstKind::Iconst { ty: Ty::I32, imm: *iters as u64 }, Ty::I32);
                let lt = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I32, a: cv, b: n }, Ty::I8);
                self.b.terminate(Term::Br { cond: lt, then_: bb, else_: exit });
                self.b.switch_to(bb);
                body.iter().for_each(|s| self.s(s));
                if let Some(e) = brk {
                    let cond = self.e(e);
                    let cont = self.b.new_block();
                    self.b.terminate(Term::Br { cond, then_: exit, else_: cont });
                    self.b.switch_to(cont);
                }
                let cv = self.b.ins(InstKind::LocalGet(LocalId(*c)), Ty::I32);
                let one = self.b.ins(InstKind::Iconst { ty: Ty::I32, imm: 1 }, Ty::I32);
                let nx = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I32, a: cv, b: one }, Ty::I32);
                self.b.ins_void(InstKind::LocalSet(LocalId(*c), nx));
                self.b.terminate(Term::Jump(head));
                self.b.switch_to(exit);
            }
            S::Va(args) => {
                self.tag += 1;
                let tag = self.b.ins(InstKind::Iconst { ty: Ty::I64, imm: self.tag }, Ty::I64);
                let mut types = Vec::new();
                let mut vals = vec![tag];
                for a in args {
                    let t = ty_of(self.p, self.f, a);
                    types.push(match t {
                        Ty::I32 => b'i',
                        Ty::I64 => b'l',
                        _ => b'd',
                    });
                    vals.push(self.e(a));
                }
                types.push(0);
                let d = DataId(self.va_types.len() as u32);
                self.va_types.push(Data { name: format!("va_types{}", d.0), bytes: types, align: 1 });
                let p = self.b.ins(InstKind::DataAddr(d), Ty::Ptr);
                vals.insert(1, p);
                self.b.call_extern(X_VA, &vals, 2, None);
            }
            S::CallVoid(j, args) => {
                let args: Vec<_> = args.iter().map(|a| self.e(a)).collect();
                self.b.call_func(FuncId(*j), &args, None);
            }
            S::Store(t, a, off, e) => {
                let ptr = self.a(a);
                let val = self.e(e);
                self.b.ins_void(InstKind::Store { ty: *t, ptr, off: *off, val });
            }
            S::Copy(d, sa, n) => {
                let dst = self.a(d);
                let src = self.a(sa);
                self.b.ins_void(InstKind::MemCopy { dst, src, size: *n });
            }
            S::Zero(d, n) => {
                let dst = self.a(d);
                self.b.ins_void(InstKind::MemZero { dst, size: *n });
            }
            S::Bounds(i, l) => {
                let idx = self.e(i);
                let len = self.e(l);
                self.b.ins_void(InstKind::BoundsCheck { idx, len });
            }
            S::Slice(lo, hi, l) => {
                let lo = self.e(lo);
                let hi = self.e(hi);
                let len = self.e(l);
                self.b.ins_void(InstKind::SliceCheck { lo, hi, len });
            }
            S::CallMulti(j, args) => {
                let args: Vec<_> = args.iter().map(|a| self.e(a)).collect();
                let sig = &self.p.funcs[*j as usize].sig;
                let tys: Vec<Ty> = sig.results().map(|r| r.ty).collect();
                // The further results directly after the call, then the checks.
                let mut vals = vec![self.b.call_func(FuncId(*j), &args, Some(tys[0])).expect("value call")];
                for (k, &t) in tys.iter().enumerate().skip(1) {
                    vals.push(self.b.ins(InstKind::CallResult { idx: k as u32 }, t));
                }
                for (v, t) in vals.into_iter().zip(tys) {
                    self.check(v, t);
                }
            }
            S::CallSret(j, args, slot) => {
                let mut vals = vec![self.b.ins(InstKind::SlotAddr(SlotId(*slot)), Ty::Ptr)];
                vals.extend(args.iter().map(|a| self.e(a)));
                self.b.call_func(FuncId(*j), &vals, None);
                for w in 0..self.p.funcs[*j as usize].sret / 8 {
                    let ptr = self.b.ins(InstKind::SlotAddr(SlotId(*slot)), Ty::Ptr);
                    let v = self.b.ins(InstKind::Load { ty: Ty::I64, ptr, off: 8 * w as i32 }, Ty::I64);
                    self.check(v, Ty::I64);
                }
            }
            S::SretStore(off, e) => {
                let ptr = self.b.ins(InstKind::LocalGet(LocalId(0)), Ty::Ptr);
                let val = self.e(e);
                self.b.ins_void(InstKind::Store { ty: Ty::I64, ptr, off: *off, val });
            }
        }
    }

    /// Slot initialization and the pointer table, at function entry.
    fn init_slots(&mut self) {
        let f = self.f;
        if f.slots.is_empty() {
            return;
        }
        for (s, &(size, align, _)) in f.slots.iter().enumerate() {
            let id = self.b.new_slot(size, align);
            debug_assert_eq!(id.0 as usize, s);
        }
        let tab = self.b.new_slot(8 * f.slots.len() as u32, 8);
        for (s, &(size, _, init)) in f.slots.iter().enumerate() {
            let dst = self.b.ins(InstKind::SlotAddr(SlotId(s as u32)), Ty::Ptr);
            match init {
                Init::Zero => self.b.ins_void(InstKind::MemZero { dst, size }),
                Init::FromStatic(k) => {
                    let src = self.b.ins(InstKind::StaticAddr(StaticId(k)), Ty::Ptr);
                    self.b.ins_void(InstKind::MemCopy { dst, src, size });
                }
            }
        }
        for s in 0..f.slots.len() as u32 {
            let t = self.b.ins(InstKind::SlotAddr(tab), Ty::Ptr);
            let v = self.b.ins(InstKind::SlotAddr(SlotId(s)), Ty::Ptr);
            self.b.ins_void(InstKind::Store { ty: Ty::Ptr, ptr: t, off: 8 * s as i32, val: v });
        }
    }
}

/// The checking externs implemented by [`C_HELPER`] and the interpreter host, in the
/// order of `X_CK`, `X_CKF` and `X_VA`.
pub(crate) fn ck_externs() -> Vec<Extern> {
    let ck = |name: &str, params: Vec<Ty>, variadic: bool| Extern {
        name: name.into(),
        sig: Sig::simple(params.into_iter().map(AbiParam::new).collect(), None, CallConv::C),
        variadic,
    };
    vec![ck("oir_ck", vec![Ty::I64, Ty::I64], false), ck("oir_ckf", vec![Ty::I64, Ty::F64], false), ck("oir_va", vec![Ty::I64, Ty::Ptr], true)]
}

fn lower(p: &Prog) -> Module {
    let mut m = Module { name: "oirgen".into(), ..Default::default() };
    m.externs = ck_externs();
    m.globals = p.globals.iter().enumerate().map(|(i, (t, init))| Global { name: format!("g{i}"), ty: *t, init: *init }).collect();
    let mut data: Vec<Data> = p.mem.data.iter().enumerate().map(|(i, b)| Data { name: format!("md{i}"), bytes: b.clone(), align: 1 }).collect();
    m.statics = p
        .mem
        .statics
        .iter()
        .enumerate()
        .map(|(k, (size, align, init))| Static { name: format!("ms{k}"), size: *size, align: *align, init: init.clone(), relocs: vec![], thread_local: false })
        .collect();
    if !p.mem.ps.is_empty() {
        let relocs = p
            .mem
            .ps
            .iter()
            .enumerate()
            .map(|(j, &(o, add))| {
                let t = match o {
                    Obj::Static(k) => AddrOf::Static(StaticId(k), add),
                    Obj::Data(d) => AddrOf::Data(DataId(d), add),
                    Obj::Slot(_) => unreachable!("pointer static entries never name slots"),
                };
                (8 * j as u32, t)
            })
            .collect();
        m.statics.push(Static { name: "mps".into(), size: 8 * p.mem.ps.len() as u32, align: 8, init: vec![], relocs, thread_local: false });
    }
    let mut tag = 0u64;
    let last = p.funcs.len() - 1;
    for (j, f) in p.funcs.iter().enumerate() {
        let (name, linkage) = if j == last { ("main".to_string(), Linkage::Export) } else { (format!("f{j}"), Linkage::Local) };
        let mut b = FuncBuilder::new(name, f.sig.clone(), linkage);
        for &t in &f.locals[f.sig.params.len()..] {
            b.new_local(t);
        }
        let mut lw = Lower { p, f, b, tag: tag + 1000 * j as u64, va_types: &mut data };
        lw.init_slots();
        let body = if j == last { &p.main } else { &f.body };
        for s in body {
            lw.s(s);
        }
        if lw.b.is_open() {
            let r = f.ret.as_ref().map(|e| lw.e(e));
            if f.rets.is_empty() {
                lw.b.terminate(Term::Ret(r));
            } else {
                let mut vals = vec![r.expect("first result")];
                vals.extend(f.rets.iter().map(|e| lw.e(e)).collect::<Vec<_>>());
                lw.b.ret_n(&vals);
            }
        }
        tag = lw.tag;
        m.funcs.push(lw.b.finish());
    }
    m.data = data;
    m
}

// ------------------------------------------------------------------ interpreter host

#[derive(Default)]
struct CkHost {
    out: String,
}
fn fbits(s: &mut String, d: f64) {
    if d.is_nan() {
        s.push_str(" nan");
    } else {
        let _ = write!(s, " {:x}", d.to_bits());
    }
}
impl Host for CkHost {
    fn call_extern(&mut self, name: &str, args: &[(Ty, Bits)], _fixed: usize, mem: &Memory<'_>) -> Result<Option<Bits>, Stop> {
        let tag = args[0].1 as i64;
        match name {
            "oir_ck" => {
                let _ = writeln!(self.out, "{tag} {:x}", args[1].1);
            }
            "oir_ckf" => {
                let _ = write!(self.out, "{tag}");
                fbits(&mut self.out, f64::from_bits(args[1].1));
                self.out.push('\n');
            }
            "oir_va" => {
                let types = mem.read_cstr(args[1].1).ok_or_else(|| Stop::Error("oir_va: bad types".into()))?;
                let _ = write!(self.out, "{tag} va");
                for (c, (_, v)) in types.iter().zip(&args[2..]) {
                    match c {
                        b'i' => {
                            let _ = write!(self.out, " {:x}", *v as u32);
                        }
                        b'l' => {
                            let _ = write!(self.out, " {:x}", *v);
                        }
                        _ => fbits(&mut self.out, f64::from_bits(*v)),
                    }
                }
                self.out.push('\n');
            }
            _ => return Err(Stop::Error(format!("unknown extern {name}"))),
        }
        Ok(None)
    }
}

pub(crate) fn interpret(m: &oir::verify::Verified) -> Result<String, String> {
    let mut it = oir::interp::Interpreter::new(m, CkHost::default());
    match it.run_main("main")? {
        oir::interp::Outcome::Exit(0) => Ok(std::mem::take(&mut it.host_mut().out)),
        other => Err(format!("interpreter: {other:?}")),
    }
}

// ------------------------------------------------------------------ backends

pub(crate) type Backend = (&'static str, fn(&oir::verify::Verified) -> Result<Vec<u8>, String>);

pub(crate) fn backends() -> Vec<Backend> {
    vec![
        ("native", |m| codegen_native::compile(m, codegen_native::Mode::Fast)),
        ("native-baseline", |m| codegen_native::compile(m, codegen_native::Mode::Baseline)),
        #[cfg(feature = "cranelift")]
        ("cranelift", codegen_cranelift::compile),
    ]
}

/// Compile with `be`, link with the helper, run; the program's stdout.
pub(crate) fn run_backend(be: &Backend, m: &oir::verify::Verified, dir: &Path, helper: &Path) -> Result<String, String> {
    let obj = (be.1)(m).map_err(|e| format!("{}: compile error: {e}", be.0))?;
    if (be.1)(m).ok().as_ref() != Some(&obj) {
        return Err(format!("{}: compiling the same module twice gave different objects", be.0));
    }
    let o = dir.join(format!("{}.o", be.0));
    let exe = dir.join(be.0);
    std::fs::write(&o, obj).map_err(|e| e.to_string())?;
    let st = Command::new("clang").args(["-arch", "arm64"]).arg(&o).arg(helper).arg("-o").arg(&exe).output().map_err(|e| e.to_string())?;
    if !st.status.success() {
        return Err(format!("{}: link failed: {}", be.0, String::from_utf8_lossy(&st.stderr)));
    }
    let out = Command::new(&exe).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("{}: program exited with {}", be.0, out.status));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// None if every backend agrees with the interpreter; otherwise a description.
fn check(p: &Prog, dir: &Path, helper: &Path, only: Option<&str>) -> Option<String> {
    let m = match oir::verify::verify(lower(p)) {
        Ok(m) => m,
        Err(e) => return Some(format!("generator produced invalid OIR: {}", e.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("; "))),
    };
    let want = match interpret(&m) {
        Ok(s) => s,
        Err(e) => return Some(e),
    };
    // M6: the native backend's OIR cleanup (`oir::opt`), checked on its own: the optimized
    // module must verify and the interpreter must print the same.
    if only.is_none_or(|o| o == "oir-opt") {
        let (om, _) = oir::opt::optimize_module(&m);
        match oir::verify::verify(om) {
            Err(e) => return Some(format!("oir-opt: optimized OIR fails verification: {}", e.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("; "))),
            Ok(om) => match interpret(&om) {
                Ok(got) if got == want => {}
                Ok(got) => {
                    let line = want.lines().zip(got.lines()).position(|(a, b)| a != b).unwrap_or(0);
                    return Some(format!(
                        "oir-opt: interpreter output differs at line {}: want `{}`, got `{}`",
                        line + 1,
                        want.lines().nth(line).unwrap_or("<eof>"),
                        got.lines().nth(line).unwrap_or("<eof>")
                    ));
                }
                Err(e) => return Some(format!("oir-opt: {e}")),
            },
        }
    }
    for be in backends() {
        if only.is_some_and(|o| o != be.0) {
            continue;
        }
        match run_backend(&be, &m, dir, helper) {
            Ok(got) if got == want => {}
            Ok(got) => {
                let line = want.lines().zip(got.lines()).position(|(a, b)| a != b).unwrap_or(want.lines().count().min(got.lines().count()));
                return Some(format!(
                    "{}: output differs from the interpreter at line {}: want `{}`, got `{}`",
                    be.0,
                    line + 1,
                    want.lines().nth(line).unwrap_or("<eof>"),
                    got.lines().nth(line).unwrap_or("<eof>")
                ));
            }
            Err(e) => return Some(e),
        }
    }
    None
}

/// All programs obtained by deleting one statement (anywhere) or simplifying one call.
fn shrinks(p: &Prog) -> Vec<Prog> {
    fn del(v: &[S], out: &mut Vec<Vec<S>>) {
        for i in 0..v.len() {
            let mut w = v.to_vec();
            w.remove(i);
            out.push(w);
            let mut inner: Vec<Vec<S>> = Vec::new();
            match &v[i] {
                S::If(c, a, e) => {
                    let mut xs = Vec::new();
                    del(a, &mut xs);
                    inner.extend(xs.into_iter().map(|a2| vec![S::If(c.clone(), a2, e.clone())]));
                    let mut ys = Vec::new();
                    del(e, &mut ys);
                    inner.extend(ys.into_iter().map(|e2| vec![S::If(c.clone(), a.clone(), e2)]));
                }
                S::Loop(c, n, b, k) => {
                    let mut xs = Vec::new();
                    del(b, &mut xs);
                    inner.extend(xs.into_iter().map(|b2| vec![S::Loop(*c, *n, b2, k.clone())]));
                    if k.is_some() {
                        inner.push(vec![S::Loop(*c, *n, b.clone(), None)]);
                    }
                }
                _ => {}
            }
            for s in inner {
                let mut w = v.to_vec();
                w.splice(i..=i, s);
                out.push(w);
            }
        }
    }
    let mut out = Vec::new();
    let mut ms = Vec::new();
    del(&p.main, &mut ms);
    out.extend(ms.into_iter().map(|main| Prog { main, ..p.clone() }));
    for j in 0..p.funcs.len() - 1 {
        let mut bs = Vec::new();
        del(&p.funcs[j].body, &mut bs);
        for body in bs {
            let mut q = p.clone();
            q.funcs[j].body = body;
            out.push(q);
        }
        if let Some(r) = &p.funcs[j].ret
            && !matches!(r, E::I(..) | E::F(..))
        {
            let mut q = p.clone();
            let t = q.funcs[j].sig.ret.expect("ret").ty;
            q.funcs[j].ret = Some(if t.is_float() { E::F(t, 0.0) } else { E::I(t, 0) });
            out.push(q);
        }
    }
    out
}

fn minimize(mut p: Prog, dir: &Path, helper: &Path, backend: &str) -> Prog {
    let mut steps = 0;
    'outer: loop {
        for q in shrinks(&p) {
            steps += 1;
            if steps > 3000 {
                break 'outer;
            }
            if check(&q, dir, helper, Some(backend)).is_some_and(|e| !e.starts_with("generator") && !e.starts_with("interpreter")) {
                p = q;
                continue 'outer;
            }
        }
        break;
    }
    p
}

pub fn run(env: &Env, n: usize, seed: u64) -> bool {
    run_mode(env, n, seed, false)
}

/// `difftest oirmem`: the generator with memory operations (M3B).
pub fn run_mem(env: &Env, n: usize, seed: u64) -> bool {
    run_mode(env, n, seed, true)
}

fn run_mode(env: &Env, n: usize, seed: u64, mem: bool) -> bool {
    let dir = env.work.join(if mem { "oirmem" } else { "oir" });
    std::fs::create_dir_all(&dir).unwrap();
    let helper_c = dir.join("helper.c");
    let helper = dir.join("helper.o");
    std::fs::write(&helper_c, C_HELPER).unwrap();
    let st = Command::new("clang").args(["-O2", "-c", "-arch", "arm64"]).arg(&helper_c).arg("-o").arg(&helper).status().expect("clang");
    assert!(st.success(), "cannot compile the C helper");
    let mut names: Vec<&str> = backends().iter().map(|b| b.0).collect();
    names.push("oir-opt");
    let mut fails = 0;
    let mut insts = 0usize;
    let mut opt_total = (0u64, 0u64, 0u64, 0u64);
    for i in 0..n as u64 {
        let s = seed.wrapping_mul(1_000_003).wrapping_add(i);
        let p = gen_prog_mode(s, mem);
        let lm = lower(&p);
        insts += lm.funcs.iter().flat_map(|f| &f.blocks).map(|b| b.insts.len() + 1).sum::<usize>();
        let os = oir::opt::optimize_module(&lm).1;
        opt_total.0 += os.forwarded_loads as u64;
        opt_total.1 += os.folded_consts as u64;
        opt_total.2 += os.folded_addrs as u64;
        opt_total.3 += (os.removed_insts + os.removed_slot_writes) as u64;
        let work = dir.join("cur");
        std::fs::create_dir_all(&work).unwrap();
        if let Some(e) = check(&p, &work, &helper, None) {
            fails += 1;
            let backend = e.split(':').next().unwrap_or("").to_string();
            let case = dir.join(s.to_string());
            std::fs::create_dir_all(&case).unwrap();
            std::fs::write(case.join("full.oir"), oir::print::module_str(&lower(&p))).unwrap();
            let min = if names.contains(&backend.as_str()) { minimize(p, &work, &helper, &backend) } else { p };
            let why = check(&min, &work, &helper, None).unwrap_or_else(|| e.clone());
            std::fs::write(case.join("min.oir"), oir::print::module_str(&lower(&min))).unwrap();
            std::fs::write(case.join("helper.c"), C_HELPER).unwrap();
            println!("FAIL seed {s}: {e}\n     minimized: {why}\n     reproducer: {}", case.display());
        }
    }
    let mode = if mem { "oirmem" } else { "oir" };
    println!(
        "   oir-opt exercised: {} forwarded loads, {} folded constants, {} folded addresses, {} removed instructions",
        opt_total.0, opt_total.1, opt_total.2, opt_total.3
    );
    println!("== {mode} ({n} random modules, {insts} OIR instructions; interpreter vs {}): {} passed, {fails} failed", names.join(", "), n - fails);
    fails == 0
}
