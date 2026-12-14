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

use crate::Env;
use crate::progen::Rng;
use oir::interp::{Bits, Host, Memory, Stop};
use oir::{
    AbiParam, BinOp, CallConv, CastOp, Data, DataId, Ext, Extern, ExternId, FloatCC, FuncBuilder, FuncId, Global, GlobalId, InstKind, IntCC, Linkage, LocalId,
    Module, Sig, Term, Ty, UnOp,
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
}

#[derive(Clone, Debug)]
struct F {
    sig: Sig,
    locals: Vec<Ty>,
    body: Vec<S>,
    ret: Option<E>,
}

#[derive(Clone, Debug)]
struct Prog {
    globals: Vec<(Ty, u64)>,
    funcs: Vec<F>,
    main: Vec<S>,
}

fn ty_of(p: &Prog, f: &F, e: &E) -> Ty {
    match e {
        E::I(t, _) | E::F(t, _) | E::Bin(_, t, ..) | E::Un(_, t, _) => *t,
        E::Local(l) => f.locals[*l as usize],
        E::Global(g) => p.globals[*g as usize].0,
        E::Icmp(..) | E::Fcmp(..) => Ty::I8,
        E::Cast(_, _, to, _) => *to,
        E::Call(j, _) => p.funcs[*j as usize].sig.ret.expect("value call").ty,
    }
}

struct G<'a> {
    rng: &'a mut Rng,
    funcs: Vec<F>,
    globals: Vec<(Ty, u64)>,
    /// estimated dynamic cost (OIR instructions) of each finished function
    cost: Vec<u64>,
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
            let cands: Vec<u32> =
                (0..self.funcs.len() as u32).filter(|&j| self.funcs[j as usize].sig.ret.map(|r| r.ty) == Some(t) && self.cost[j as usize] < *budget).collect();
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
        let params: Vec<Ty> = self.funcs[j as usize].sig.params.iter().map(|p| p.ty).collect();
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
        for _ in 0..n {
            let writable: Vec<u32> = (0..f.locals.len() as u32).filter(|l| !counters.contains(l) && Some(*l) != ctx).collect();
            let s = match self.rng.below(20) {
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
                    let cands: Vec<u32> =
                        (0..self.funcs.len() as u32).filter(|&j| self.funcs[j as usize].sig.ret.is_none() && self.cost[j as usize] * mult < *budget).collect();
                    if cands.is_empty() {
                        continue;
                    }
                    let j = *self.rng.pick(&cands);
                    *budget = budget.saturating_sub(self.cost[j as usize] * mult);
                    let mut b = *budget / mult.max(1);
                    let args = self.args(f, j, 2, &mut b);
                    S::CallVoid(j, args)
                }
                _ => continue,
            };
            out.push(s);
        }
        out
    }
}

fn gen_prog(seed: u64) -> Prog {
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
    let mut g = G { rng: &mut rng, funcs: Vec::new(), globals, cost: Vec::new() };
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
        let sig = Sig { params: params.clone(), ret, cc };
        let mut f = F { sig, locals: params.iter().map(|p| p.ty).collect(), body: Vec::new(), ret: None };
        for _ in 0..g.rng.below(6) {
            let t = *g.rng.pick(&ALL_TYS);
            f.locals.push(t);
        }
        let mut budget = 4000u64;
        let n = 2 + g.rng.below(10) as usize;
        f.body = g.stmts(&mut f, n, 0, &[], 1, &mut budget);
        if let Some(r) = ret {
            let mut b = budget;
            f.ret = Some(g.expr(&f, r.ty, 4, &mut b));
        }
        g.cost.push(4000 - budget.min(4000) + 50);
        g.funcs.push(f);
    }
    // main: no locals of its own beyond scratch; calls and checks.
    let mut mf = F { sig: Sig { params: vec![], ret: Some(AbiParam::new(Ty::I32)), cc: CallConv::C }, locals: Vec::new(), body: Vec::new(), ret: None };
    for _ in 0..4 {
        let t = *g.rng.pick(&ALL_TYS);
        mf.locals.push(t);
    }
    let mut main = Vec::new();
    let mut budget = 200_000u64;
    for j in 0..nf as u32 {
        for _ in 0..1 + g.rng.below(3) {
            let args = g.args(&mf, j, 2, &mut budget);
            match g.funcs[j as usize].sig.ret {
                Some(_) => main.push(S::Check(E::Call(j, args))),
                None => main.push(S::CallVoid(j, args)),
            }
        }
    }
    main.extend(g.stmts(&mut mf, 6, 0, &[], 1, &mut budget));
    for k in 0..g.globals.len() as u32 {
        main.push(S::Check(E::Global(k)));
    }
    let main_locals = mf.locals.clone();
    let mut prog = Prog { globals: g.globals, funcs: g.funcs, main };
    prog.funcs.push(F { sig: mf.sig, locals: main_locals, body: Vec::new(), ret: Some(E::I(Ty::I32, 0)) });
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
                let args = args.iter().map(|a| self.e(a)).collect();
                let rt = self.p.funcs[*j as usize].sig.ret.map(|r| r.ty);
                self.b.call(InstKind::Call { func: FuncId(*j), args }, rt).expect("value call")
            }
        }
    }

    fn check(&mut self, v: oir::ValueId, t: Ty) {
        self.tag += 1;
        let tag = self.b.ins(InstKind::Iconst { ty: Ty::I64, imm: self.tag }, Ty::I64);
        if t.is_float() {
            let v = if t == Ty::F32 { self.b.ins(InstKind::Cast { op: CastOp::FPromote, from: Ty::F32, to: Ty::F64, a: v }, Ty::F64) } else { v };
            self.b.call(InstKind::CallExtern { ext: X_CKF, args: vec![tag, v], fixed: 2 }, None);
        } else {
            let v = if t != Ty::I64 { self.b.ins(InstKind::Cast { op: CastOp::Zext, from: t, to: Ty::I64, a: v }, Ty::I64) } else { v };
            self.b.call(InstKind::CallExtern { ext: X_CK, args: vec![tag, v], fixed: 2 }, None);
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
                self.va_types.push(Data { name: format!("va_types{}", d.0), bytes: types });
                let p = self.b.ins(InstKind::DataAddr(d), Ty::Ptr);
                vals.insert(1, p);
                self.b.call(InstKind::CallExtern { ext: X_VA, args: vals, fixed: 2 }, None);
            }
            S::CallVoid(j, args) => {
                let args = args.iter().map(|a| self.e(a)).collect();
                self.b.call(InstKind::Call { func: FuncId(*j), args }, None);
            }
        }
    }
}

/// The checking externs implemented by [`C_HELPER`] and the interpreter host, in the
/// order of `X_CK`, `X_CKF` and `X_VA`.
pub(crate) fn ck_externs() -> Vec<Extern> {
    let ck = |name: &str, params: Vec<Ty>, variadic: bool| Extern {
        name: name.into(),
        sig: Sig { params: params.into_iter().map(AbiParam::new).collect(), ret: None, cc: CallConv::C },
        variadic,
    };
    vec![ck("oir_ck", vec![Ty::I64, Ty::I64], false), ck("oir_ckf", vec![Ty::I64, Ty::F64], false), ck("oir_va", vec![Ty::I64, Ty::Ptr], true)]
}

fn lower(p: &Prog) -> Module {
    let mut m = Module { name: "oirgen".into(), ..Default::default() };
    m.externs = ck_externs();
    m.globals = p.globals.iter().enumerate().map(|(i, (t, init))| Global { name: format!("g{i}"), ty: *t, init: *init }).collect();
    let mut data = Vec::new();
    let mut tag = 0u64;
    let last = p.funcs.len() - 1;
    for (j, f) in p.funcs.iter().enumerate() {
        let (name, linkage) = if j == last { ("main".to_string(), Linkage::Export) } else { (format!("f{j}"), Linkage::Local) };
        let mut b = FuncBuilder::new(name, f.sig.clone(), linkage);
        for &t in &f.locals[f.sig.params.len()..] {
            b.new_local(t);
        }
        let mut lw = Lower { p, f, b, tag: tag + 1000 * j as u64, va_types: &mut data };
        let body = if j == last { &p.main } else { &f.body };
        for s in body {
            lw.s(s);
        }
        if lw.b.is_open() {
            let r = f.ret.as_ref().map(|e| lw.e(e));
            lw.b.terminate(Term::Ret(r));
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
    let dir = env.work.join("oir");
    std::fs::create_dir_all(&dir).unwrap();
    let helper_c = dir.join("helper.c");
    let helper = dir.join("helper.o");
    std::fs::write(&helper_c, C_HELPER).unwrap();
    let st = Command::new("clang").args(["-O2", "-c", "-arch", "arm64"]).arg(&helper_c).arg("-o").arg(&helper).status().expect("clang");
    assert!(st.success(), "cannot compile the C helper");
    let names: Vec<&str> = backends().iter().map(|b| b.0).collect();
    let mut fails = 0;
    let mut insts = 0usize;
    for i in 0..n as u64 {
        let s = seed.wrapping_mul(1_000_003).wrapping_add(i);
        let p = gen_prog(s);
        insts += lower(&p).funcs.iter().flat_map(|f| &f.blocks).map(|b| b.insts.len() + 1).sum::<usize>();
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
    println!("== oir ({n} random modules, {insts} OIR instructions; interpreter vs {}): {} passed, {fails} failed", names.join(", "), n - fails);
    fails == 0
}
