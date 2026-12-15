//! Backend benchmarks on identical verified OIR (M2 §11).
//!
//! ```text
//! difftest bench KIND SIZE SEED BACKEND REPS [OBJ]   time one backend; one JSON line on stdout
//! difftest bench-check KIND SIZE SEED                 interpreter vs every backend on that workload
//! ```
//! `KIND` is a generated OIR shape (see [`KINDS`]), `odin:PATH` (an Odin source file lowered
//! by the vili frontend) or `corpus` (every accepted `tests/odin/run` program, compiled
//! one module at a time). Generation and verification happen before any timing, so every
//! backend receives exactly the same verified OIR, and the frontend never contributes to
//! backend numbers. `BACKEND` is `native`, `native-baseline`, `cranelift` or `none` (the
//! latter measures the process without any code generation, as a memory baseline).
//!
//! Generated workloads are executable: `main` calls every function through driver
//! functions whose results go to `oir_ck`, with arguments derived from run-time values, so
//! `bench-check` can compare each backend's executable with the OIR interpreter.

use crate::Env;
use crate::oirgen;
use crate::progen::Rng;
use oir::{
    AbiParam, BinOp, BlockId, CallConv, CastOp, Ext, FloatCC, FuncBuilder, FuncId, Global, GlobalId, InstKind, IntCC, Linkage, LocalId, Module, Sig, Term, Ty,
    UnOp, ValueId,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

pub const KINDS: &[&str] = &["small", "large", "branch", "arith", "float", "call", "pressure"];

// ------------------------------------------------------------------ allocation counting

/// Global allocator that forwards to the system allocator and, while [`COUNTING`] is set,
/// counts allocated bytes and allocation calls (reallocations count their new size).
pub struct Counting;
static COUNTING: AtomicBool = AtomicBool::new(false);
static BYTES: AtomicU64 = AtomicU64::new(0);
static CALLS: AtomicU64 = AtomicU64::new(0);
/// Live heap bytes allocated minus freed while counting (may go negative when memory
/// allocated earlier is freed), and the highest value reached since `reset_live`.
static LIVE: AtomicI64 = AtomicI64::new(0);
static PEAK: AtomicI64 = AtomicI64::new(0);

fn count(n: usize) {
    if COUNTING.load(Relaxed) {
        BYTES.fetch_add(n as u64, Relaxed);
        CALLS.fetch_add(1, Relaxed);
        let live = LIVE.fetch_add(n as i64, Relaxed) + n as i64;
        PEAK.fetch_max(live, Relaxed);
    }
}

fn uncount(n: usize) {
    if COUNTING.load(Relaxed) {
        LIVE.fetch_sub(n as i64, Relaxed);
    }
}

/// Allocation counters for in-process measurements (`difftest frontend`).
#[derive(Clone, Copy, Default, Debug)]
pub struct AllocStats {
    pub bytes: u64,
    pub calls: u64,
    /// Net live bytes at the end, relative to the start.
    pub live: i64,
    /// Highest net live bytes reached, relative to the start.
    pub peak: i64,
}

/// Start counting from zero.
pub fn counting_start() {
    BYTES.store(0, Relaxed);
    CALLS.store(0, Relaxed);
    LIVE.store(0, Relaxed);
    PEAK.store(0, Relaxed);
    COUNTING.store(true, Relaxed);
}

/// Stop counting and return the counters accumulated since `counting_start`.
pub fn counting_stop() -> AllocStats {
    COUNTING.store(false, Relaxed);
    AllocStats { bytes: BYTES.load(Relaxed), calls: CALLS.load(Relaxed), live: LIVE.load(Relaxed), peak: PEAK.load(Relaxed) }
}

// SAFETY: every method forwards its arguments unchanged to `System`, which upholds the
// `GlobalAlloc` contract; the only addition is updating atomic counters. Unsafe is needed
// because `GlobalAlloc` is an unsafe trait (allowed locally; the workspace denies it).
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count(l.size());
        // SAFETY: forwarded unchanged (see above).
        unsafe { System.alloc(l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        count(l.size());
        // SAFETY: forwarded unchanged.
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        uncount(l.size());
        // SAFETY: forwarded unchanged.
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        uncount(l.size());
        count(n);
        // SAFETY: forwarded unchanged.
        unsafe { System.realloc(p, l, n) }
    }
}

// ------------------------------------------------------------------ OIR generation

fn tr(t: Ty, v: u64) -> u64 {
    match t {
        Ty::I8 => v & 0xff,
        Ty::I16 => v & 0xffff,
        Ty::I32 => v & 0xffff_ffff,
        _ => v,
    }
}

/// Thin helpers over `FuncBuilder`.
struct W {
    b: FuncBuilder,
}

impl W {
    fn new(name: String, params: Vec<AbiParam>, ret: Ty, cc: CallConv, linkage: Linkage) -> W {
        let mut params = params;
        if cc == CallConv::Odin {
            params.push(AbiParam::new(Ty::Ptr));
        }
        W { b: FuncBuilder::new(name, Sig::simple(params, Some(AbiParam::new(ret)), cc), linkage) }
    }
    fn ic(&mut self, t: Ty, v: u64) -> ValueId {
        self.b.ins(InstKind::Iconst { ty: t, imm: tr(t, v) }, t)
    }
    fn fc(&mut self, t: Ty, v: f64) -> ValueId {
        let value = if t == Ty::F32 { v as f32 as f64 } else { v };
        self.b.ins(InstKind::Fconst { ty: t, value }, t)
    }
    fn bin(&mut self, op: BinOp, t: Ty, a: ValueId, b: ValueId) -> ValueId {
        self.b.ins(InstKind::Bin { op, ty: t, a, b }, t)
    }
    fn un(&mut self, op: UnOp, t: Ty, a: ValueId) -> ValueId {
        self.b.ins(InstKind::Un { op, ty: t, a }, t)
    }
    fn get(&mut self, l: LocalId, t: Ty) -> ValueId {
        self.b.ins(InstKind::LocalGet(l), t)
    }
    fn set(&mut self, l: LocalId, v: ValueId) {
        self.b.ins_void(InstKind::LocalSet(l, v));
    }
    fn cast(&mut self, op: CastOp, from: Ty, to: Ty, a: ValueId) -> ValueId {
        self.b.ins(InstKind::Cast { op, from, to, a }, to)
    }
    fn icmp(&mut self, cc: IntCC, t: Ty, a: ValueId, b: ValueId) -> ValueId {
        self.b.ins(InstKind::Icmp { cc, ty: t, a, b }, Ty::I8)
    }
    fn fcmp(&mut self, cc: FloatCC, t: Ty, a: ValueId, b: ValueId) -> ValueId {
        self.b.ins(InstKind::Fcmp { cc, ty: t, a, b }, Ty::I8)
    }
    fn br(&mut self, c: ValueId, t: BlockId, e: BlockId) {
        self.b.terminate(Term::Br { cond: c, then_: t, else_: e });
    }
    fn jump(&mut self, t: BlockId) {
        self.b.terminate(Term::Jump(t));
    }
    /// Convert an I64 to `t` (truncation, or signed int -> float).
    fn conv_from_i64(&mut self, t: Ty, v: ValueId) -> ValueId {
        match t {
            Ty::I64 => v,
            Ty::Ptr => self.ic(Ty::Ptr, 0),
            Ty::F32 | Ty::F64 => self.cast(CastOp::SIntToF, Ty::I64, t, v),
            _ => self.cast(CastOp::Trunc, Ty::I64, t, v),
        }
    }
    /// Widen any scalar to I64 (sign extension; saturating float conversion).
    fn conv_to_i64(&mut self, t: Ty, v: ValueId) -> ValueId {
        match t {
            Ty::I64 => v,
            Ty::F32 | Ty::F64 => self.cast(CastOp::FToSInt, t, Ty::I64, v),
            Ty::Ptr => self.ic(Ty::I64, 0),
            _ => self.cast(CastOp::Sext, t, Ty::I64, v),
        }
    }
}

const INT_OPS: [BinOp; 13] = [
    BinOp::Add,
    BinOp::Sub,
    BinOp::Mul,
    BinOp::SDiv,
    BinOp::UDiv,
    BinOp::SRem,
    BinOp::URem,
    BinOp::And,
    BinOp::Or,
    BinOp::Xor,
    BinOp::Shl,
    BinOp::LShr,
    BinOp::AShr,
];
const INT_TYS: [Ty; 4] = [Ty::I8, Ty::I16, Ty::I32, Ty::I64];
const CCS: [IntCC; 10] = [IntCC::Eq, IntCC::Ne, IntCC::Slt, IntCC::Sle, IntCC::Sgt, IntCC::Sge, IntCC::Ult, IntCC::Ule, IntCC::Ugt, IntCC::Uge];

/// `a op b` at width `t` for two I64 inputs, result widened back to I64. Divisors are
/// forced odd (non-zero) so no generated program traps.
fn int_step(w: &mut W, rng: &mut Rng, a: ValueId, b: ValueId) -> ValueId {
    let t = *rng.pick(&INT_TYS);
    let op = *rng.pick(&INT_OPS);
    let x = w.conv_from_i64(t, a);
    let mut y = w.conv_from_i64(t, b);
    if matches!(op, BinOp::SDiv | BinOp::UDiv | BinOp::SRem | BinOp::URem) {
        let one = w.ic(t, 1);
        y = w.bin(BinOp::Or, t, y, one);
    } else if rng.chance(30) && !op.is_shift() {
        y = w.ic(t, rng.next());
    } else if op.is_shift() && rng.chance(50) {
        y = w.ic(t, rng.below(t.bits() as u64 + 2));
    }
    let r = w.bin(op, t, x, y);
    let r = if rng.chance(10) { w.un(if rng.chance(50) { UnOp::Neg } else { UnOp::Not }, t, r) } else { r };
    if t == Ty::I64 { r } else { w.cast(if rng.chance(50) { CastOp::Sext } else { CastOp::Zext }, t, Ty::I64, r) }
}

fn float_step(w: &mut W, rng: &mut Rng, t: Ty, a: ValueId, b: ValueId) -> ValueId {
    let op = *rng.pick(&[BinOp::FAdd, BinOp::FSub, BinOp::FMul, BinOp::FDiv]);
    let b = if rng.chance(30) { w.fc(t, *rng.pick(&[0.5, 1.25, -3.0, 1e-3, 7.75])) } else { b };
    let r = w.bin(op, t, a, b);
    if rng.chance(10) { w.un(UnOp::FNeg, t, r) } else { r }
}

fn int_params(n: usize) -> Vec<AbiParam> {
    vec![AbiParam::new(Ty::I64); n]
}

/// `small`: ~20 instructions, a diamond, global data access.
fn gen_small(name: String, rng: &mut Rng, nglobals: u32) -> oir::Func {
    let mut w = W::new(name, int_params(2), Ty::I64, CallConv::Odin, Linkage::Local);
    let (t, r) = (w.b.new_local(Ty::I64), w.b.new_local(Ty::I64));
    let (b1, b2, b3) = (w.b.new_block(), w.b.new_block(), w.b.new_block());
    let a = w.get(LocalId(0), Ty::I64);
    let b = w.get(LocalId(1), Ty::I64);
    let g = GlobalId(rng.below(nglobals as u64) as u32);
    let gv = w.b.ins(InstKind::GlobalGet(g), Ty::I64);
    let k = w.ic(Ty::I64, rng.next() | 1);
    let x = w.bin(BinOp::Mul, Ty::I64, a, k);
    let x = w.bin(BinOp::Add, Ty::I64, x, b);
    let x = w.bin(BinOp::Xor, Ty::I64, x, gv);
    let s = w.ic(Ty::I64, 3 + rng.below(20));
    let sh = w.bin(BinOp::LShr, Ty::I64, x, s);
    let y = w.bin(BinOp::Xor, Ty::I64, x, sh);
    w.set(t, y);
    let lim = w.ic(Ty::I64, rng.next());
    let c = w.icmp(*rng.pick(&CCS), Ty::I64, y, lim);
    w.br(c, b1, b2);
    for (blk, op) in [(b1, BinOp::Add), (b2, BinOp::Mul)] {
        w.b.switch_to(blk);
        let v = w.get(t, Ty::I64);
        let k = w.ic(Ty::I64, rng.below(1000) + 3);
        let v = w.bin(op, Ty::I64, v, k);
        w.set(r, v);
        w.jump(b3);
    }
    w.b.switch_to(b3);
    let v = w.get(r, Ty::I64);
    w.b.ins_void(InstKind::GlobalSet(g, v));
    w.b.terminate(Term::Ret(Some(v)));
    w.b.finish()
}

/// `arith`: straight-line integer arithmetic at every width, split into a few blocks.
fn gen_arith(name: String, rng: &mut Rng) -> oir::Func {
    let mut w = W::new(name, int_params(2), Ty::I64, CallConv::Odin, Linkage::Local);
    let carry: Vec<LocalId> = (0..2).map(|_| w.b.new_local(Ty::I64)).collect();
    let mut vals = vec![w.get(LocalId(0), Ty::I64), w.get(LocalId(1), Ty::I64)];
    for blk in 0..4 {
        for _ in 0..10 {
            let a = vals[vals.len() - 1 - rng.below(vals.len().min(6) as u64) as usize];
            let b = vals[vals.len() - 1 - rng.below(vals.len().min(6) as u64) as usize];
            let r = int_step(&mut w, rng, a, b);
            vals.push(r);
        }
        if blk < 3 {
            let n = vals.len();
            w.set(carry[0], vals[n - 1]);
            w.set(carry[1], vals[n - 2]);
            let next = w.b.new_block();
            w.jump(next);
            w.b.switch_to(next);
            vals = vec![w.get(carry[0], Ty::I64), w.get(carry[1], Ty::I64)];
        }
    }
    let r = *vals.last().unwrap();
    w.b.terminate(Term::Ret(Some(r)));
    w.b.finish()
}

/// `float`: f32/f64 arithmetic, conversions and float compares with branches.
fn gen_float(name: String, rng: &mut Rng) -> oir::Func {
    let mut w = W::new(name, int_params(2), Ty::I64, CallConv::Odin, Linkage::Local);
    let (l64, l32) = (w.b.new_local(Ty::F64), w.b.new_local(Ty::F32));
    let a = w.get(LocalId(0), Ty::I64);
    let b = w.get(LocalId(1), Ty::I64);
    let x = w.cast(CastOp::SIntToF, Ty::I64, Ty::F64, a);
    let y = w.cast(CastOp::UIntToF, Ty::I64, Ty::F32, b);
    w.set(l64, x);
    w.set(l32, y);
    for _ in 0..3 {
        let (mut d, mut s) = (w.get(l64, Ty::F64), w.get(l32, Ty::F32));
        let (mut d2, mut s2) = (d, s);
        for _ in 0..6 {
            let nd = float_step(&mut w, rng, Ty::F64, d, d2);
            d2 = d;
            d = nd;
            let ns = float_step(&mut w, rng, Ty::F32, s, s2);
            s2 = s;
            s = ns;
        }
        let ps = w.cast(CastOp::FPromote, Ty::F32, Ty::F64, s);
        let dd = w.cast(CastOp::FDemote, Ty::F64, Ty::F32, d);
        let d = w.bin(BinOp::FAdd, Ty::F64, d, ps);
        let s = w.bin(BinOp::FSub, Ty::F32, s, dd);
        w.set(l64, d);
        w.set(l32, s);
        let c = w.fcmp(*rng.pick(&[FloatCC::Lt, FloatCC::Ge, FloatCC::Ne, FloatCC::Eq]), Ty::F64, d, ps);
        let (bt, be, bj) = (w.b.new_block(), w.b.new_block(), w.b.new_block());
        w.br(c, bt, be);
        w.b.switch_to(bt);
        let v = w.get(l64, Ty::F64);
        let h = w.fc(Ty::F64, 0.5);
        let v = w.bin(BinOp::FMul, Ty::F64, v, h);
        w.set(l64, v);
        w.jump(bj);
        w.b.switch_to(be);
        let v = w.get(l32, Ty::F32);
        let i = w.cast(CastOp::FToSInt, Ty::F32, Ty::I32, v);
        let v = w.cast(CastOp::SIntToF, Ty::I32, Ty::F32, i);
        w.set(l32, v);
        w.jump(bj);
        w.b.switch_to(bj);
    }
    let d = w.get(l64, Ty::F64);
    let s = w.get(l32, Ty::F32);
    let i = w.cast(CastOp::FToSInt, Ty::F64, Ty::I64, d);
    let j = w.cast(CastOp::FToUInt, Ty::F32, Ty::I64, s);
    let r = w.bin(BinOp::Xor, Ty::I64, i, j);
    w.b.terminate(Term::Ret(Some(r)));
    w.b.finish()
}

/// `branch`: a chain of diamonds and three-way cascades plus a short loop with a branch.
fn gen_branch(name: String, rng: &mut Rng) -> oir::Func {
    let mut w = W::new(name, int_params(2), Ty::I64, CallConv::Odin, Linkage::Local);
    let acc = w.b.new_local(Ty::I64);
    let i = w.b.new_local(Ty::I64);
    let a = w.get(LocalId(0), Ty::I64);
    w.set(acc, a);
    for step in 0..12 {
        let v = w.get(acc, Ty::I64);
        let k = if rng.chance(50) { w.get(LocalId(1), Ty::I64) } else { w.ic(Ty::I64, rng.next() >> rng.below(64)) };
        let c = w.icmp(*rng.pick(&CCS), Ty::I64, v, k);
        let (bt, be, bj) = (w.b.new_block(), w.b.new_block(), w.b.new_block());
        w.br(c, bt, be);
        w.b.switch_to(bt);
        let v = w.get(acc, Ty::I64);
        let k1 = w.ic(Ty::I64, rng.next());
        let v = w.bin(BinOp::Add, Ty::I64, v, k1);
        w.set(acc, v);
        w.jump(bj);
        w.b.switch_to(be);
        if step % 3 == 0 {
            // Three-way: a second test in the else arm.
            let v = w.get(acc, Ty::I64);
            let k2 = w.ic(Ty::I32, rng.next());
            let n = w.cast(CastOp::Trunc, Ty::I64, Ty::I32, v);
            let c2 = w.icmp(*rng.pick(&CCS), Ty::I32, n, k2);
            let (b2t, b2e) = (w.b.new_block(), w.b.new_block());
            w.br(c2, b2t, b2e);
            for (blk, op) in [(b2t, BinOp::Sub), (b2e, BinOp::Xor)] {
                w.b.switch_to(blk);
                let v = w.get(acc, Ty::I64);
                let k = w.ic(Ty::I64, rng.next());
                let v = w.bin(op, Ty::I64, v, k);
                w.set(acc, v);
                w.jump(bj);
            }
        } else {
            let v = w.get(acc, Ty::I64);
            let k = w.ic(Ty::I64, rng.next());
            let v = w.bin(BinOp::Xor, Ty::I64, v, k);
            w.set(acc, v);
            w.jump(bj);
        }
        w.b.switch_to(bj);
    }
    // for i in 0..<4 { if acc&1 { acc = acc*3+1 } else { acc >>= 1 } }
    let z = w.ic(Ty::I64, 0);
    w.set(i, z);
    let (head, body, odd, even, latch, exit) = (w.b.new_block(), w.b.new_block(), w.b.new_block(), w.b.new_block(), w.b.new_block(), w.b.new_block());
    w.jump(head);
    w.b.switch_to(head);
    let iv = w.get(i, Ty::I64);
    let n = w.ic(Ty::I64, 4);
    let c = w.icmp(IntCC::Slt, Ty::I64, iv, n);
    w.br(c, body, exit);
    w.b.switch_to(body);
    let v = w.get(acc, Ty::I64);
    let one = w.ic(Ty::I64, 1);
    let bit = w.bin(BinOp::And, Ty::I64, v, one);
    let c = w.icmp(IntCC::Ne, Ty::I64, bit, one);
    w.br(c, even, odd);
    w.b.switch_to(odd);
    let v = w.get(acc, Ty::I64);
    let three = w.ic(Ty::I64, 3);
    let v = w.bin(BinOp::Mul, Ty::I64, v, three);
    let one = w.ic(Ty::I64, 1);
    let v = w.bin(BinOp::Add, Ty::I64, v, one);
    w.set(acc, v);
    w.jump(latch);
    w.b.switch_to(even);
    let v = w.get(acc, Ty::I64);
    let one = w.ic(Ty::I64, 1);
    let v = w.bin(BinOp::LShr, Ty::I64, v, one);
    w.set(acc, v);
    w.jump(latch);
    w.b.switch_to(latch);
    let iv = w.get(i, Ty::I64);
    let one = w.ic(Ty::I64, 1);
    let iv = w.bin(BinOp::Add, Ty::I64, iv, one);
    w.set(i, iv);
    w.jump(head);
    w.b.switch_to(exit);
    let v = w.get(acc, Ty::I64);
    w.b.terminate(Term::Ret(Some(v)));
    w.b.finish()
}

/// Parameters of the `call` workload's leaf functions: 9 integer and 3 float arguments,
/// so some integers go on the stack; narrow ones carry ABI extensions.
fn call_leaf_params() -> Vec<AbiParam> {
    let p = |ty, ext| AbiParam { ty, ext };
    vec![
        p(Ty::I64, Ext::None),
        p(Ty::I32, Ext::None),
        p(Ty::I8, Ext::Sext),
        p(Ty::F64, Ext::None),
        p(Ty::I16, Ext::Zext),
        p(Ty::I64, Ext::None),
        p(Ty::F32, Ext::None),
        p(Ty::I64, Ext::None),
        p(Ty::I32, Ext::None),
        p(Ty::I64, Ext::None),
        p(Ty::F64, Ext::None),
        p(Ty::I8, Ext::Zext),
    ]
}

fn gen_call_leaf(name: String, rng: &mut Rng) -> oir::Func {
    let params = call_leaf_params();
    let n = params.len();
    let tys: Vec<Ty> = params.iter().map(|p| p.ty).collect();
    let mut w = W::new(name, params, Ty::I64, CallConv::Odin, Linkage::Local);
    let mut acc = w.ic(Ty::I64, rng.next());
    for (i, &t) in tys.iter().enumerate().take(n) {
        let v = w.get(LocalId(i as u32), t);
        let v = w.conv_to_i64(t, v);
        let k = w.ic(Ty::I64, rng.next() | 1);
        let m = w.bin(BinOp::Mul, Ty::I64, acc, k);
        acc = w.bin(if i % 2 == 0 { BinOp::Add } else { BinOp::Xor }, Ty::I64, m, v);
    }
    w.b.terminate(Term::Ret(Some(acc)));
    w.b.finish()
}

/// Arguments for `sig` derived from the run-time I64 `seed` (and the trailing context).
fn args_for(w: &mut W, rng: &mut Rng, sig: &Sig, seed: ValueId) -> Vec<ValueId> {
    let n = sig.params.len() - usize::from(sig.cc == CallConv::Odin);
    let mut v = Vec::new();
    for p in &sig.params[..n] {
        let k = w.ic(Ty::I64, rng.next());
        let x = w.bin(BinOp::Xor, Ty::I64, seed, k);
        v.push(w.conv_from_i64(p.ty, x));
    }
    if sig.cc == CallConv::Odin {
        v.push(w.ic(Ty::Ptr, 0));
    }
    v
}

/// `call`: computes values, calls two earlier leaf functions while they stay live, then
/// combines everything.
fn gen_call_caller(name: String, rng: &mut Rng, m: &Module, leaves: &[u32]) -> oir::Func {
    let mut w = W::new(name, int_params(2), Ty::I64, CallConv::Odin, Linkage::Local);
    let a = w.get(LocalId(0), Ty::I64);
    let b = w.get(LocalId(1), Ty::I64);
    let mut live = vec![a, b];
    for _ in 0..6 {
        let x = live[rng.below(live.len() as u64) as usize];
        let y = live[rng.below(live.len() as u64) as usize];
        live.push(int_step(&mut w, rng, x, y));
    }
    for _ in 0..2 {
        let callee = leaves[leaves.len() - 1 - rng.below(leaves.len().min(4) as u64) as usize];
        let sig = m.funcs[callee as usize].sig.clone();
        let seed = live[rng.below(live.len() as u64) as usize];
        let args = args_for(&mut w, rng, &sig, seed);
        let r = w.b.call_func(FuncId(callee), &args, Some(Ty::I64)).unwrap();
        live.push(r);
    }
    let mut acc = live[0];
    for &v in &live[1..] {
        acc = w.bin(BinOp::Add, Ty::I64, acc, v);
    }
    w.b.terminate(Term::Ret(Some(acc)));
    w.b.finish()
}

/// `pressure`: 40 integer and 12 float values all live at once (combined in reverse order
/// at the end); every other function also calls a helper while they are live.
fn gen_pressure(name: String, rng: &mut Rng, helper: Option<u32>) -> oir::Func {
    let mut w = W::new(name, int_params(2), Ty::I64, CallConv::Odin, Linkage::Local);
    let a = w.get(LocalId(0), Ty::I64);
    let b = w.get(LocalId(1), Ty::I64);
    let mut iv = vec![a, b];
    for i in 2..40 {
        let k = w.ic(Ty::I64, rng.next() | 1);
        let m = w.bin(BinOp::Mul, Ty::I64, iv[i - 1], k);
        iv.push(w.bin(if i % 2 == 0 { BinOp::Add } else { BinOp::Xor }, Ty::I64, m, iv[i - 2]));
    }
    let mut fv = vec![w.cast(CastOp::SIntToF, Ty::I64, Ty::F64, a)];
    for i in 1..12 {
        let k = w.fc(Ty::F64, 1.0 + i as f64 / 8.0);
        fv.push(w.bin(BinOp::FMul, Ty::F64, fv[i - 1], k));
    }
    if let Some(h) = helper {
        let z = w.ic(Ty::Ptr, 0);
        let r = w.b.call_func(FuncId(h), &[iv[39], iv[20], z], Some(Ty::I64)).unwrap();
        iv.push(r);
    }
    let mut s = *iv.last().unwrap();
    for &v in iv.iter().rev().skip(1) {
        s = w.bin(BinOp::Sub, Ty::I64, s, v);
    }
    let mut f = *fv.last().unwrap();
    for &v in fv.iter().rev().skip(1) {
        f = w.bin(BinOp::FAdd, Ty::F64, f, v);
    }
    let fi = w.cast(CastOp::FToSInt, Ty::F64, Ty::I64, f);
    let r = w.bin(BinOp::Xor, Ty::I64, s, fi);
    w.b.terminate(Term::Ret(Some(r)));
    w.b.finish()
}

/// `large`: one function of about `target` instructions: loops (3 iterations), diamonds
/// and straight-line statements over 12 integer and 4 float locals.
fn gen_large(name: String, rng: &mut Rng, target: usize) -> oir::Func {
    let mut w = W::new(name, int_params(2), Ty::I64, CallConv::Odin, Linkage::Local);
    let il: Vec<LocalId> = (0..12).map(|_| w.b.new_local(Ty::I64)).collect();
    let fl: Vec<LocalId> = (0..4).map(|_| w.b.new_local(Ty::F64)).collect();
    let ctr = w.b.new_local(Ty::I64);
    for (k, &l) in il.iter().enumerate() {
        let p = w.get(LocalId((k % 2) as u32), Ty::I64);
        let c = w.ic(Ty::I64, rng.next());
        let v = w.bin(BinOp::Xor, Ty::I64, p, c);
        w.set(l, v);
    }
    for &l in &fl {
        let p = w.get(LocalId(0), Ty::I64);
        let v = w.cast(CastOp::SIntToF, Ty::I64, Ty::F64, p);
        w.set(l, v);
    }
    let stmt = |w: &mut W, rng: &mut Rng| {
        if rng.chance(15) {
            let (d, x, y) = (*rng.pick(&fl), *rng.pick(&fl), *rng.pick(&fl));
            let a = w.get(x, Ty::F64);
            let b = w.get(y, Ty::F64);
            let r = float_step(w, rng, Ty::F64, a, b);
            w.set(d, r);
        } else {
            let (d, x, y) = (*rng.pick(&il), *rng.pick(&il), *rng.pick(&il));
            let a = w.get(x, Ty::I64);
            let b = w.get(y, Ty::I64);
            let r = int_step(w, rng, a, b);
            w.set(d, r);
        }
    };
    let insts = |w: &W| w.b.inst_count();
    while insts(&w) < target {
        match rng.below(3) {
            0 => {
                let z = w.ic(Ty::I64, 0);
                w.set(ctr, z);
                let (head, body, exit) = (w.b.new_block(), w.b.new_block(), w.b.new_block());
                w.jump(head);
                w.b.switch_to(head);
                let i = w.get(ctr, Ty::I64);
                let n = w.ic(Ty::I64, 3);
                let c = w.icmp(IntCC::Slt, Ty::I64, i, n);
                w.br(c, body, exit);
                w.b.switch_to(body);
                for _ in 0..8 {
                    stmt(&mut w, rng);
                }
                let i = w.get(ctr, Ty::I64);
                let one = w.ic(Ty::I64, 1);
                let i = w.bin(BinOp::Add, Ty::I64, i, one);
                w.set(ctr, i);
                w.jump(head);
                w.b.switch_to(exit);
            }
            1 => {
                let x = w.get(*rng.pick(&il), Ty::I64);
                let y = w.get(*rng.pick(&il), Ty::I64);
                let c = w.icmp(*rng.pick(&CCS), Ty::I64, x, y);
                let (bt, be, bj) = (w.b.new_block(), w.b.new_block(), w.b.new_block());
                w.br(c, bt, be);
                for blk in [bt, be] {
                    w.b.switch_to(blk);
                    for _ in 0..4 {
                        stmt(&mut w, rng);
                    }
                    w.jump(bj);
                }
                w.b.switch_to(bj);
            }
            _ => {
                for _ in 0..8 {
                    stmt(&mut w, rng);
                }
            }
        }
    }
    let mut acc = w.get(il[0], Ty::I64);
    for &l in &il[1..] {
        let v = w.get(l, Ty::I64);
        acc = w.bin(BinOp::Add, Ty::I64, acc, v);
    }
    for &l in &fl {
        let v = w.get(l, Ty::F64);
        let v = w.cast(CastOp::FToSInt, Ty::F64, Ty::I64, v);
        acc = w.bin(BinOp::Xor, Ty::I64, acc, v);
    }
    w.b.terminate(Term::Ret(Some(acc)));
    w.b.finish()
}

/// Static OIR instruction count: instructions plus one terminator per block.
pub fn inst_count(m: &Module) -> usize {
    m.funcs.iter().map(|f| f.blocks.iter().map(|b| b.insts.len() + 1).sum::<usize>()).sum()
}

/// A generated workload of at least `size` OIR instructions in its work functions.
pub fn generate(kind: &str, size: usize, seed: u64) -> Result<Module, String> {
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut m = Module { name: format!("bench_{kind}"), externs: oirgen::ck_externs(), ..Default::default() };
    const NGLOBALS: u32 = 8;
    m.globals = (0..NGLOBALS).map(|i| Global { name: format!("g{i}"), ty: Ty::I64, init: rng.next() >> i }).collect();
    let mut work = Vec::new();
    let mut leaves = Vec::new();
    let mut total = 0;
    while total < size {
        let idx = m.funcs.len() as u32;
        let name = format!("{kind}_{idx}");
        let f = match kind {
            "small" => gen_small(name, &mut rng, NGLOBALS),
            "arith" => gen_arith(name, &mut rng),
            "float" => gen_float(name, &mut rng),
            "branch" => gen_branch(name, &mut rng),
            "large" => gen_large(name, &mut rng, 20_000.min(size)),
            "call" if leaves.len() < 2 || rng.chance(40) => {
                leaves.push(idx);
                gen_call_leaf(name, &mut rng)
            }
            "call" => gen_call_caller(name, &mut rng, &m, &leaves),
            "pressure" => {
                if leaves.is_empty() {
                    leaves.push(idx);
                    gen_small(name, &mut rng, NGLOBALS)
                } else {
                    gen_pressure(name, &mut rng, idx.is_multiple_of(2).then_some(leaves[0]))
                }
            }
            _ => return Err(format!("unknown workload kind `{kind}` (kinds: {}, odin:PATH, corpus)", KINDS.join(", "))),
        };
        total += f.blocks.iter().map(|b| b.insts.len() + 1).sum::<usize>();
        m.funcs.push(f);
        work.push(idx);
    }
    // Drivers: up to 64 calls each, every result folded into a running value that also
    // feeds the next call's arguments.
    let mut drivers = Vec::new();
    for (k, chunk) in work.chunks(64).enumerate() {
        let mut w = W::new(format!("driver_{k}"), int_params(1), Ty::I64, CallConv::Odin, Linkage::Local);
        let mut acc = w.get(LocalId(0), Ty::I64);
        for &f in chunk {
            let sig = m.funcs[f as usize].sig.clone();
            let args = args_for(&mut w, &mut rng, &sig, acc);
            let r = w.b.call_func(FuncId(f), &args, Some(Ty::I64)).unwrap();
            let k31 = w.ic(Ty::I64, 31);
            let t = w.bin(BinOp::Mul, Ty::I64, acc, k31);
            acc = w.bin(BinOp::Xor, Ty::I64, t, r);
        }
        w.b.terminate(Term::Ret(Some(acc)));
        drivers.push(m.funcs.len() as u32);
        m.funcs.push(w.b.finish());
    }
    let mut w = W::new("main".into(), vec![], Ty::I32, CallConv::C, Linkage::Export);
    let mut acc = w.ic(Ty::I64, seed);
    for (k, &d) in drivers.iter().enumerate() {
        let z = w.ic(Ty::Ptr, 0);
        let r = w.b.call_func(FuncId(d), &[acc, z], Some(Ty::I64)).unwrap();
        let tag = w.ic(Ty::I64, k as u64);
        w.b.call_extern(oir::ExternId(0), &[tag, r], 2, None);
        acc = r;
    }
    let z = w.ic(Ty::I32, 0);
    w.b.terminate(Term::Ret(Some(z)));
    m.funcs.push(w.b.finish());
    Ok(m)
}

/// The modules of a workload: generated, one Odin file, or the run corpus.
fn modules(env: &Env, kind: &str, size: usize, seed: u64) -> Result<Vec<Module>, String> {
    let lower = |path: &std::path::Path| -> Result<Option<Module>, String> {
        let src = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let Ok(ast) = vili::parser::parse_file(&src) else { return Ok(None) };
        let Ok(mut ck) = vili::check::check(&ast) else { return Ok(None) };
        Ok(Some(vili::lower::lower(&ast, &mut ck).map_err(|d| format!("{}: lowering: {}", path.display(), d.msg))?))
    };
    if let Some(path) = kind.strip_prefix("odin:") {
        return Ok(vec![lower(std::path::Path::new(path))?.ok_or_else(|| format!("{path}: rejected by the vili frontend"))?]);
    }
    if kind == "corpus" {
        let mut files: Vec<_> = std::fs::read_dir(env.root.join("tests/odin/run"))
            .map_err(|e| e.to_string())?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "odin"))
            .collect();
        files.sort();
        let mut v = Vec::new();
        for f in files {
            if let Some(m) = lower(&f)? {
                v.push(m);
            }
        }
        return Ok(v);
    }
    Ok(vec![generate(kind, size, seed)?])
}

/// Size of the `__text` section of a Mach-O object (parsed directly from the load commands).
fn text_size(obj: &[u8]) -> Option<u64> {
    let u32_at = |o: usize| obj.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let u64_at = |o: usize| obj.get(o..o + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
    let ncmds = u32_at(16)?;
    let mut off = 32;
    for _ in 0..ncmds {
        let (cmd, size) = (u32_at(off)?, u32_at(off + 4)? as usize);
        if cmd == 0x19 {
            let nsects = u32_at(off + 64)?;
            for s in 0..nsects as usize {
                let so = off + 72 + s * 80;
                if obj.get(so..so + 6)? == b"__text" {
                    return u64_at(so + 40);
                }
            }
        }
        off += size;
    }
    None
}

pub fn median(v: &mut [u64]) -> u64 {
    v.sort_unstable();
    if v.is_empty() { 0 } else { v[v.len() / 2] }
}

/// Phase timings of one compile: (codegen ns, object ns, translate ns, setup ns).
type Compiled = (Vec<u8>, [u64; 4]);

fn compile_one(backend: &str, m: &oir::verify::Verified) -> Result<Compiled, String> {
    match backend {
        "native" | "native-baseline" => {
            let mode = if backend == "native" { codegen_native::Mode::Fast } else { codegen_native::Mode::Baseline };
            let (o, s) = codegen_native::compile_with_stats(m, mode)?;
            Ok((o, [s.codegen_ns, s.object_ns, 0, 0]))
        }
        #[cfg(feature = "cranelift")]
        "cranelift" => {
            let (o, s) = codegen_cranelift::compile_with_stats(m)?;
            Ok((o, [s.codegen_ns, s.object_ns, s.translate_ns, s.setup_ns]))
        }
        "none" => Ok((Vec::new(), [0; 4])),
        _ => Err(format!("backend `{backend}` is not available in this difftest build")),
    }
}

/// `difftest bench KIND SIZE SEED BACKEND REPS [OBJ]`
pub fn run(env: &Env, args: &[String]) -> bool {
    let kind = args.first().map(String::as_str).unwrap_or("small");
    let size: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10_000);
    let seed: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let backend = args.get(3).map(String::as_str).unwrap_or("native");
    let reps: usize = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(5).max(1);
    let obj_out = args.get(5);

    let t0 = Instant::now();
    let mods = match modules(env, kind, size, seed) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("bench: {e}");
            return false;
        }
    };
    let t1 = Instant::now();
    let mut vs = Vec::new();
    for m in mods {
        match oir::verify::verify(m) {
            Ok(v) => vs.push(v),
            Err(e) => {
                eprintln!("bench: workload does not verify: {}", e[0].msg);
                return false;
            }
        }
    }
    let t2 = Instant::now();
    let insts: usize = vs.iter().map(|m| inst_count(m)).sum();
    let funcs: usize = vs.iter().map(|m| m.funcs.len()).sum();
    let blocks: usize = vs.iter().map(|m| m.funcs.iter().map(|f| f.blocks.len()).sum::<usize>()).sum();
    let foot_before = vili::sys::usage().phys_footprint_peak;

    // First (cold) compile, with allocation counting.
    let first = Instant::now();
    COUNTING.store(true, Relaxed);
    let mut objs = Vec::new();
    for m in &vs {
        match compile_one(backend, m) {
            Ok((o, _)) => objs.push(o),
            Err(e) => {
                COUNTING.store(false, Relaxed);
                eprintln!("bench: {backend}: {e}");
                return false;
            }
        }
    }
    COUNTING.store(false, Relaxed);
    let first_ns = first.elapsed().as_nanos() as u64;
    let foot_after = vili::sys::usage().phys_footprint_peak;
    let obj_bytes: usize = objs.iter().map(Vec::len).sum();
    let text_bytes: u64 = objs.iter().map(|o| text_size(o).unwrap_or(0)).sum();
    if let (Some(p), Some(o)) = (obj_out, objs.first()) {
        let _ = std::fs::write(p, o);
    }
    drop(objs);

    // Timed repetitions (warm).
    let (mut wall, mut instr) = (Vec::new(), Vec::new());
    let mut phases: [Vec<u64>; 4] = Default::default();
    for _ in 0..reps {
        let u0 = vili::sys::usage().instructions;
        let s = Instant::now();
        let mut ph = [0u64; 4];
        for m in &vs {
            let (o, p) = compile_one(backend, m).expect("compiled before");
            std::hint::black_box(o);
            for i in 0..4 {
                ph[i] += p[i];
            }
        }
        wall.push(s.elapsed().as_nanos() as u64);
        instr.push(vili::sys::usage().instructions - u0);
        for i in 0..4 {
            phases[i].push(ph[i]);
        }
    }
    let med = median(&mut wall.clone());
    let min = *wall.iter().min().unwrap();
    let mean = wall.iter().sum::<u64>() as f64 / wall.len() as f64;
    let sd = (wall.iter().map(|&x| (x as f64 - mean).powi(2)).sum::<f64>() / wall.len() as f64).sqrt();
    let pm: Vec<u64> = phases.iter_mut().map(|v| median(v)).collect();
    println!(
        "{{\"kind\":\"{kind}\",\"size\":{size},\"seed\":{seed},\"backend\":\"{backend}\",\"modules\":{},\"funcs\":{funcs},\"blocks\":{blocks},\"oir_insts\":{insts},\
\"gen_ns\":{},\"verify_ns\":{},\"first_ns\":{first_ns},\"reps_ns\":{:?},\"median_ns\":{med},\"min_ns\":{min},\"cv\":{:.4},\"ns_per_inst\":{:.2},\
\"instructions_median\":{},\"instructions_per_inst\":{:.1},\"codegen_ns\":{},\"object_ns\":{},\"translate_ns\":{},\"setup_ns\":{},\
\"alloc_bytes\":{},\"alloc_calls\":{},\"footprint_peak_before\":{foot_before},\"footprint_peak_after\":{foot_after},\"obj_bytes\":{obj_bytes},\"text_bytes\":{text_bytes}}}",
        vs.len(),
        (t1 - t0).as_nanos(),
        (t2 - t1).as_nanos(),
        wall,
        sd / mean,
        med as f64 / insts.max(1) as f64,
        median(&mut instr.clone()),
        median(&mut instr) as f64 / insts.max(1) as f64,
        pm[0],
        pm[1],
        pm[2],
        pm[3],
        BYTES.load(Relaxed),
        CALLS.load(Relaxed),
    );
    true
}

/// `difftest bench-check KIND SIZE SEED`: the workload's executable output under every
/// backend must equal the interpreter's (generated kinds only).
pub fn check(env: &Env, args: &[String]) -> bool {
    let kind = args.first().map(String::as_str).unwrap_or("small");
    let size: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10_000);
    let seed: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let m = match generate(kind, size, seed).map(oir::verify::verify) {
        Ok(Ok(m)) => m,
        Ok(Err(e)) => {
            println!("FAIL bench-check {kind}: invalid OIR: {}", e[0].msg);
            return false;
        }
        Err(e) => {
            println!("FAIL bench-check {kind}: {e}");
            return false;
        }
    };
    let dir = env.work.join("bench").join(format!("{kind}_{size}_{seed}"));
    std::fs::create_dir_all(&dir).unwrap();
    let helper = dir.join("helper.c");
    std::fs::write(&helper, oirgen::C_HELPER).unwrap();
    let want = match oirgen::interpret(&m) {
        Ok(s) => s,
        Err(e) => {
            println!("FAIL bench-check {kind}: {e}");
            return false;
        }
    };
    let mut ok = true;
    for be in oirgen::backends() {
        match oirgen::run_backend(&be, &m, &dir, &helper) {
            Ok(got) if got == want => {}
            Ok(_) => {
                println!("FAIL bench-check {kind} {size} {seed}: {} output differs from the interpreter", be.0);
                ok = false;
            }
            Err(e) => {
                println!("FAIL bench-check {kind} {size} {seed}: {e}");
                ok = false;
            }
        }
    }
    if ok {
        println!(
            "ok bench-check {kind} {size} {seed}: {} OIR instructions, {} output lines, every backend matches the interpreter",
            inst_count(&m),
            want.lines().count()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
    ok
}
