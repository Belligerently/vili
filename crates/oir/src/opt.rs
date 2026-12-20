//! Block-local cleanup of a function before native code generation (M6).
//!
//! A single linear pass per block, plus one function-wide sweep. It is deliberately
//! *local*: no global dataflow, no code motion, no change to the control-flow graph, so it
//! keeps the native backend's development-build compile times. It does:
//!
//! * **Store-to-load forwarding and load reuse on private stack slots.** A slot is
//!   *private* when every use of its address (and of addresses derived from it by
//!   `PtrAdd`) is as the address of a `Load`, `Store`, `MemCopy` or `MemZero`, an `Icmp`
//!   operand, or the base of another `PtrAdd`: no call, store, local, global or return
//!   ever sees it. Nothing but this function's own accesses through those addresses can
//!   then read or write it, so within a block the bytes last stored (or zeroed, or copied
//!   from another private slot) at a known offset are known exactly, and a later load of
//!   the same offset and type yields that value without touching memory.
//! * **Local forwarding.** Within a block, a `LocalGet` after a `LocalSet` (or another
//!   `LocalGet`) of the same local, with no call in between, yields the same value
//!   (locals are not addressable, so only `LocalSet` changes them). Not across calls,
//!   where it would make a value live through the call instead of the local's home.
//! * **Constant folding** of integer `Bin`, `Un`, `Icmp` and `Cast` (`Sext`, `Zext`,
//!   `Trunc`) whose operands are constants, with the interpreter's own evaluation
//!   functions (so the folded value is the interpreter's by construction); division that
//!   would trap is not folded. A few identities (`x + 0`, `x | 0`, `x * 1`, `x << 0`, ...)
//!   replace a result with its operand.
//! * **Address folding:** `Load`/`Store` through `PtrAdd(p, +k)` become accesses at
//!   `p + k`, and chains of constant `PtrAdd`s collapse.
//! * **Dead code:** pure instructions whose results are unused are removed; stores,
//!   zeroing and copies into a private slot that is never read are removed, and so is
//!   the slot's address computation (the backend then gives the slot no frame space).
//!
//! Values stay block-local and keep their ids; instruction order is unchanged apart from
//! removals; call argument lists are untouched. The result passes the OIR verifier
//! (checked in tests and by `difftest oir`, which also runs the interpreter on the
//! function before and after).

use crate::interp::{eval_bin, eval_cast, eval_icmp, eval_un};
use crate::*;

/// What a pointer value is known to point to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ptr {
    None,
    /// Slot `s` at constant byte offset `o`.
    Slot(u32, i64),
    /// Somewhere in slot `s` (variable offset).
    SlotDyn(u32),
}

/// One known fact about a private slot's bytes.
#[derive(Clone, Copy)]
enum Fact {
    /// Bytes `[off, off + ty.bytes())` hold value `v` of type `ty`.
    Val { slot: u32, off: i64, ty: Ty, v: ValueId },
    /// Bytes `[lo, hi)` are zero.
    Zero { slot: u32, lo: i64, hi: i64 },
}

impl Fact {
    fn slot(&self) -> u32 {
        match *self {
            Fact::Val { slot, .. } | Fact::Zero { slot, .. } => slot,
        }
    }
    fn range(&self) -> (i64, i64) {
        match *self {
            Fact::Val { off, ty, .. } => (off, off + ty.bytes() as i64),
            Fact::Zero { lo, hi, .. } => (lo, hi),
        }
    }
}

/// Facts kept per block; older facts are dropped beyond this (bounds the pass's cost on
/// huge straight-line initializers).
const MAX_FACTS: usize = 64;

/// Reusable buffers (one per module compilation).
#[derive(Default)]
pub struct OptScratch {
    subst: Vec<ValueId>,
    konst: Vec<Option<u64>>,
    ptr: Vec<Ptr>,
    padd: Vec<Option<(ValueId, i64)>>,
    escaped: Vec<bool>,
    read: Vec<bool>,
    dead: Vec<bool>,
    used: Vec<u32>,
    facts: Vec<Fact>,
    tmp: Vec<Fact>,
    insts: Vec<Inst>,
    /// Per local: (stamp, value it holds); valid when the stamp is the current one.
    lval: Vec<(u32, ValueId)>,
    stamp: u32,
    local_read: Vec<bool>,
    writes: Vec<u32>,
    remat: Vec<Remat>,
    def_of: Vec<u32>,
    rbw: Vec<bool>,
    exposed: Vec<bool>,
    wstamp: Vec<u32>,
    da: DaScratch,
}

/// What every write of a local stores (step 1b).
#[derive(Clone, Copy)]
enum Remat {
    Unknown,
    Kind(InstKind),
    No,
}

/// Instructions that compute the same value wherever they are placed.
fn rematerializable(m: &Module, k: &InstKind) -> bool {
    match k {
        InstKind::Iconst { .. } | InstKind::Fconst { .. } | InstKind::DataAddr(_) | InstKind::FuncAddr(_) | InstKind::ExternAddr(_) => true,
        InstKind::StaticAddr(s) => !m.statics[s.index()].thread_local,
        _ => false,
    }
}

/// Equality that tells -0.0 from 0.0 (and treats equal NaN bit patterns as equal).
fn same_kind(a: &InstKind, b: &InstKind) -> bool {
    match (a, b) {
        (InstKind::Fconst { ty: t1, value: v1 }, InstKind::Fconst { ty: t2, value: v2 }) => t1 == t2 && v1.to_bits() == v2.to_bits(),
        _ => a == b,
    }
}

/// Statistics of one run (for tests and measurements).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OptStats {
    pub forwarded_loads: u32,
    pub folded_consts: u32,
    pub folded_addrs: u32,
    pub removed_insts: u32,
    pub removed_slot_writes: u32,
    pub forwarded_locals: u32,
    pub expanded_copies: u32,
    pub remat_locals: u32,
}

fn is_int(t: Ty) -> bool {
    t.is_int()
}

fn reset<T: Clone>(v: &mut Vec<T>, n: usize, x: T) {
    v.clear();
    v.resize(n, x)
}

fn fits_i32(x: i64) -> bool {
    i32::try_from(x).is_ok()
}

fn each_operand_mut(args_buf: &mut [ValueId], k: &mut InstKind, mut f: impl FnMut(&mut ValueId)) {
    match k {
        InstKind::LocalSet(_, v) | InstKind::GlobalSet(_, v) => f(v),
        InstKind::Bin { a, b, .. } | InstKind::Icmp { a, b, .. } | InstKind::Fcmp { a, b, .. } => {
            f(a);
            f(b)
        }
        InstKind::Un { a, .. } | InstKind::Cast { a, .. } => f(a),
        InstKind::Call { args, .. } | InstKind::CallExtern { args, .. } => {
            for v in &mut args_buf[args.start as usize..(args.start + args.len) as usize] {
                f(v)
            }
        }
        InstKind::CallIndirect { callee, args, .. } => {
            for v in &mut args_buf[args.start as usize..(args.start + args.len) as usize] {
                f(v)
            }
            f(callee)
        }
        InstKind::PtrAdd { ptr, idx, .. } => {
            f(ptr);
            if let Some(i) = idx {
                f(i)
            }
        }
        InstKind::Load { ptr, .. } => f(ptr),
        InstKind::Store { ptr, val, .. } => {
            f(ptr);
            f(val)
        }
        InstKind::MemCopy { dst, src, .. } => {
            f(dst);
            f(src)
        }
        InstKind::MemZero { dst, .. } => f(dst),
        InstKind::AtomicLoad { ptr, .. } => f(ptr),
        InstKind::AtomicStore { ptr, val, .. } | InstKind::AtomicRmw { ptr, val, .. } => {
            f(ptr);
            f(val)
        }
        InstKind::AtomicCas { ptr, expected, new, .. } => {
            f(ptr);
            f(expected);
            f(new)
        }
        InstKind::BoundsCheck { idx, len } => {
            f(idx);
            f(len)
        }
        InstKind::SliceCheck { lo, hi, len } => {
            f(lo);
            f(hi);
            f(len)
        }
        InstKind::Alloca { size, .. } => f(size),
        InstKind::VBin { a, b, .. } | InstKind::VCmp { a, b, .. } => {
            f(a);
            f(b);
        }
        InstKind::VUn { a, .. } | InstKind::VSplat { a, .. } => f(a),
        InstKind::VInsert { v, a, .. } => {
            f(v);
            f(a);
        }
        InstKind::VSelect { mask, a, b } => {
            f(mask);
            f(a);
            f(b);
        }
        InstKind::Iconst { .. }
        | InstKind::Fconst { .. }
        | InstKind::LocalGet(_)
        | InstKind::GlobalGet(_)
        | InstKind::DataAddr(_)
        | InstKind::SlotAddr(_)
        | InstKind::StaticAddr(_)
        | InstKind::FuncAddr(_)
        | InstKind::ExternAddr(_)
        | InstKind::Fence { .. }
        | InstKind::SpinHint
        | InstKind::ReadCycleCounter { .. }
        | InstKind::CallResult { .. } => {}
    }
}

fn each_operand(args_buf: &[ValueId], k: &InstKind, mut f: impl FnMut(ValueId)) {
    let mut k2 = *k;
    // Calls read their arguments from the shared buffer; a scratch copy keeps this simple.
    match &k2 {
        InstKind::Call { args, .. } | InstKind::CallExtern { args, .. } | InstKind::CallIndirect { args, .. } => {
            for &v in &args_buf[args.start as usize..(args.start + args.len) as usize] {
                f(v)
            }
            if let InstKind::CallIndirect { callee, .. } = k2 {
                f(callee)
            }
        }
        _ => each_operand_mut(&mut [], &mut k2, |v| f(*v)),
    }
}

fn term_operands(f: &Func, t: &Term, mut g: impl FnMut(ValueId)) {
    match t {
        Term::Br { cond, .. } => g(*cond),
        Term::Ret(Some(v)) => g(*v),
        Term::RetN(a) => f.args(*a).iter().for_each(|&v| g(v)),
        _ => {}
    }
}

/// Optimize `f` in place (see the module documentation). `m` supplies statics (to tell
/// thread-local address computations, which call a thunk, from plain ones).
pub fn optimize(m: &Module, f: &mut Func, sc: &mut OptScratch) -> OptStats {
    let mut st = OptStats::default();
    let nv = f.value_types.len();
    let ns = f.slots.len();
    sc.subst.clear();
    sc.subst.extend((0..nv as u32).map(ValueId));
    reset(&mut sc.konst, nv, None);
    reset(&mut sc.ptr, nv, Ptr::None);
    reset(&mut sc.padd, nv, None);
    reset(&mut sc.escaped, ns, false);
    reset(&mut sc.read, ns, false);
    reset(&mut sc.dead, f.insts.len(), false);
    reset(&mut sc.lval, f.locals.len(), (0, ValueId(0)));
    sc.stamp = 0;

    // ---- 1. Which slots are private (function-wide; derivations are block-local).
    if ns != 0 {
        let ptr = &mut sc.ptr;
        let escaped = &mut sc.escaped;
        for blk in &f.blocks {
            let r = blk.insts;
            for inst in &f.insts[r.start as usize..(r.start + r.len) as usize] {
                let slot_of = |p: &Vec<Ptr>, v: ValueId| match p[v.index()] {
                    Ptr::Slot(s, _) | Ptr::SlotDyn(s) => Some(s),
                    Ptr::None => None,
                };
                let esc = |v: ValueId, ptr: &Vec<Ptr>, escaped: &mut Vec<bool>| {
                    if let Some(s) = slot_of(ptr, v) {
                        escaped[s as usize] = true;
                    }
                };
                match &inst.kind {
                    InstKind::SlotAddr(s) => ptr[inst.result.expect("verified").index()] = Ptr::Slot(s.0, 0),
                    InstKind::PtrAdd { ptr: p, idx, .. } => {
                        if let Some(i) = idx {
                            esc(*i, ptr, escaped);
                        }
                        if let Some(s) = slot_of(ptr, *p) {
                            ptr[inst.result.expect("verified").index()] = Ptr::SlotDyn(s);
                        }
                    }
                    InstKind::Load { .. } | InstKind::MemCopy { .. } | InstKind::MemZero { .. } | InstKind::Icmp { .. } => {}
                    InstKind::Store { val, .. } => esc(*val, ptr, escaped),
                    k => each_operand(&f.operands, k, |v| esc(v, ptr, escaped)),
                }
            }
            term_operands(f, &blk.term, |v| {
                if let Ptr::Slot(s, _) | Ptr::SlotDyn(s) = ptr[v.index()] {
                    escaped[s as usize] = true;
                }
            });
        }
        reset(ptr, nv, Ptr::None);
    }

    // ---- 1b. Locals that every write sets to the same constant or address, and that no
    // path reads before a write: each read becomes that constant again (rematerialized),
    // and the writes then die. Lowering carries bounds-check lengths and static base
    // addresses across the check's blocks in such locals.
    let nl = f.locals.len();
    let nparams = f.sig.params.len();
    sc.remat.clear();
    sc.remat.resize(nl, Remat::Unknown);
    let mut any_remat = false;
    let mut any_remat_checked = false;
    if nl > nparams {
        reset(&mut sc.def_of, nv, u32::MAX);
        // Locals read in some block before that block writes them ("exposed"), found with
        // a per-block stamp of the last block that wrote each local.
        reset(&mut sc.exposed, nl, false);
        reset(&mut sc.wstamp, nl, 0u32);
        for (bi, blk) in f.blocks.iter().enumerate() {
            let r = blk.insts;
            let stamp = bi as u32 + 1;
            for k in r.start as usize..(r.start + r.len) as usize {
                let inst = &f.insts[k];
                if let Some(v) = inst.result {
                    sc.def_of[v.index()] = k as u32;
                }
                if let InstKind::LocalGet(l) = inst.kind
                    && sc.wstamp[l.index()] != stamp
                {
                    sc.exposed[l.index()] = true;
                }
                if let InstKind::LocalSet(l, v) = inst.kind {
                    sc.wstamp[l.index()] = stamp;
                    let d = sc.def_of[v.index()];
                    let kind = (d != u32::MAX).then(|| f.insts[d as usize].kind).filter(|k| rematerializable(m, k));
                    sc.remat[l.index()] = match (sc.remat[l.index()], kind) {
                        _ if l.index() < nparams => Remat::No,
                        (Remat::Unknown, Some(k)) => Remat::Kind(k),
                        (Remat::Kind(k0), Some(k)) if same_kind(&k0, &k) => Remat::Kind(k0),
                        _ => Remat::No,
                    };
                }
            }
        }
        any_remat = sc.remat.iter().any(|r| matches!(r, Remat::Kind(_)));
        // The common case needs no data-flow analysis (M6.5): no candidate is read in a
        // block before that block writes it, so every read sees a write of its own block.
        if any_remat && !sc.remat.iter().zip(&sc.exposed).any(|(r, &e)| e && matches!(r, Remat::Kind(_))) {
            any_remat_checked = true;
        }
        if any_remat && !any_remat_checked {
            sc.rbw.clear();
            sc.rbw.resize(nl, false);
            if read_before_write(f, nparams, &mut sc.rbw, &mut sc.da) {
                for (r, &b) in sc.remat.iter_mut().zip(&sc.rbw) {
                    if b {
                        *r = Remat::No;
                    }
                }
            } else {
                sc.remat.iter_mut().for_each(|r| *r = Remat::No);
            }
        }
    }

    // ---- 2. One forward pass per block, writing the instructions anew (a copy may become
    // several stores).
    let insts = &f.insts;
    let operands = &mut f.operands;
    sc.insts.clear();
    for bi in 0..f.blocks.len() {
        let r = f.blocks[bi].insts;
        let out_start = sc.insts.len() as u32;
        sc.facts.clear();
        sc.stamp += 1;
        for &orig in &insts[r.start as usize..(r.start + r.len) as usize] {
            let mut cur = orig;
            let inst = &mut cur;
            let mut emit = true;
            let subst = &sc.subst;
            each_operand_mut(operands, &mut inst.kind, |v| *v = subst[v.index()]);
            let res = inst.result;
            match inst.kind {
                InstKind::Iconst { ty, imm } if is_int(ty) => sc.konst[res.expect("verified").index()] = Some(imm),
                InstKind::LocalSet(l, v) => sc.lval[l.index()] = (sc.stamp, v),
                InstKind::LocalGet(l) if any_remat && matches!(sc.remat[l.index()], Remat::Kind(_)) => {
                    let Remat::Kind(k) = sc.remat[l.index()] else { unreachable!() };
                    inst.kind = k;
                    if let InstKind::Iconst { ty, imm } = k
                        && is_int(ty)
                    {
                        sc.konst[res.expect("verified").index()] = Some(imm);
                    }
                    st.remat_locals += 1;
                }
                InstKind::LocalGet(l) => {
                    let r = res.expect("verified");
                    match sc.lval[l.index()] {
                        (t, v) if t == sc.stamp => {
                            sc.subst[r.index()] = v;
                            st.forwarded_locals += 1;
                        }
                        _ => sc.lval[l.index()] = (sc.stamp, r),
                    }
                }
                InstKind::Call { .. } | InstKind::CallExtern { .. } | InstKind::CallIndirect { .. } => sc.stamp += 1,
                InstKind::SlotAddr(s) => sc.ptr[res.expect("verified").index()] = Ptr::Slot(s.0, 0),
                InstKind::PtrAdd { ptr, idx, scale, off } => {
                    let r = res.expect("verified");
                    let mut off = off as i64;
                    let mut var = idx;
                    if let Some(i) = idx
                        && let Some(c) = sc.konst[i.index()]
                    {
                        off = off.wrapping_add((c as i64).wrapping_mul(scale as i64));
                        var = None;
                    } else if idx.is_some() && scale == 0 {
                        var = None;
                    }
                    let (mut base, mut total) = (ptr, off);
                    if var.is_none()
                        && let Some((p2, o2)) = sc.padd[ptr.index()]
                        && fits_i32(o2.wrapping_add(off))
                    {
                        base = p2;
                        total = o2.wrapping_add(off);
                    }
                    if var.is_none() && fits_i32(total) {
                        if (base, total) != (ptr, off) || var != idx {
                            inst.kind = InstKind::PtrAdd { ptr: base, idx: None, scale: 0, off: total as i32 };
                            st.folded_addrs += 1;
                        }
                        if total == 0 {
                            sc.subst[r.index()] = base;
                        } else {
                            sc.padd[r.index()] = Some((base, total));
                        }
                    }
                    sc.ptr[r.index()] = match (sc.ptr[base.index()], var) {
                        (Ptr::Slot(s, o), None) if fits_i32(total) => Ptr::Slot(s, o + total),
                        (Ptr::Slot(s, _) | Ptr::SlotDyn(s), _) => Ptr::SlotDyn(s),
                        _ => Ptr::None,
                    };
                }
                InstKind::Load { ty, ptr, off } => {
                    let r = res.expect("verified");
                    let (ptr, off) = fold_addr(sc, ptr, off as i64, &mut st);
                    inst.kind = InstKind::Load { ty, ptr, off: off as i32 };
                    if let Ptr::Slot(s, o) = sc.ptr[ptr.index()]
                        && !sc.escaped[s as usize]
                    {
                        let at = o + off;
                        let end = at + ty.bytes() as i64;
                        let same = |a: Ty, b: Ty| a == b || matches!((a, b), (Ty::Ptr, Ty::I64) | (Ty::I64, Ty::Ptr));
                        let hit = sc.facts.iter().rev().find_map(|fa| match *fa {
                            Fact::Val { slot, off: fo, ty: ft, v } if slot == s && fo == at && same(ft, ty) => Some(Some((v, ft))),
                            Fact::Zero { slot, lo, hi } if slot == s && lo <= at && end <= hi => Some(None),
                            _ => None,
                        });
                        match hit {
                            Some(Some((v, ft))) if ft == ty => {
                                sc.subst[r.index()] = v;
                                st.forwarded_loads += 1;
                            }
                            Some(Some((v, ft))) => {
                                // The same 8 bytes stored as a pointer and loaded as an
                                // integer (or the reverse): a bit-preserving cast.
                                let op = if ft == Ty::Ptr { CastOp::PtrToInt } else { CastOp::IntToPtr };
                                inst.kind = InstKind::Cast { op, from: ft, to: ty, a: v };
                                st.forwarded_loads += 1;
                            }
                            // No vector constant exists in OIR (M7.5): the load stays.
                            Some(None) if ty == Ty::V128 => push_fact(&mut sc.facts, Fact::Val { slot: s, off: at, ty, v: r }),
                            Some(None) => {
                                inst.kind = if ty.is_float() { InstKind::Fconst { ty, value: 0.0 } } else { InstKind::Iconst { ty, imm: 0 } };
                                if is_int(ty) {
                                    sc.konst[r.index()] = Some(0);
                                }
                                st.forwarded_loads += 1;
                            }
                            None => push_fact(&mut sc.facts, Fact::Val { slot: s, off: at, ty, v: r }),
                        }
                    }
                }
                InstKind::Store { ty, ptr, off, val } => {
                    let (ptr, off) = fold_addr(sc, ptr, off as i64, &mut st);
                    inst.kind = InstKind::Store { ty, ptr, off: off as i32, val };
                    match sc.ptr[ptr.index()] {
                        Ptr::Slot(s, o) if !sc.escaped[s as usize] => {
                            let at = o + off;
                            kill(&mut sc.facts, s, at, at + ty.bytes() as i64);
                            push_fact(&mut sc.facts, Fact::Val { slot: s, off: at, ty, v: val });
                        }
                        Ptr::SlotDyn(s) if !sc.escaped[s as usize] => sc.facts.retain(|fa| fa.slot() != s),
                        _ => {}
                    }
                }
                InstKind::MemZero { dst, size } => match sc.ptr[dst.index()] {
                    Ptr::Slot(s, o) if !sc.escaped[s as usize] => {
                        let hi = o + size as i64;
                        kill(&mut sc.facts, s, o, hi);
                        push_fact(&mut sc.facts, Fact::Zero { slot: s, lo: o, hi });
                    }
                    Ptr::SlotDyn(s) if !sc.escaped[s as usize] => sc.facts.retain(|fa| fa.slot() != s),
                    _ => {}
                },
                InstKind::MemCopy { dst, src, size } => {
                    // A copy whose whole source is known values (stored in this block into
                    // a private slot) becomes stores of those values: the source is then
                    // often never read, and its stores and frame space go (M6).
                    if zero_cover(sc, src, size) && !same_addr(sc, dst, src) {
                        sc.insts.push(Inst { result: None, kind: InstKind::MemZero { dst, size } });
                        emit = false;
                        st.expanded_copies += 1;
                    } else if let Some(n) = known_cover(sc, src, size)
                        && !same_addr(sc, dst, src)
                    {
                        let Ptr::Slot(_, so) = sc.ptr[src.index()] else { unreachable!() };
                        let _ = n;
                        let base = sc.insts.len();
                        // Facts covering [so, so+size), in offset order.
                        sc.tmp.clear();
                        let Ptr::Slot(ss, _) = sc.ptr[src.index()] else { unreachable!() };
                        for fa in &sc.facts {
                            if let Fact::Val { slot, off, ty, v } = *fa
                                && slot == ss
                                && so <= off
                                && off + ty.bytes() as i64 <= so + size as i64
                            {
                                sc.tmp.push(Fact::Val { slot, off, ty, v });
                            }
                        }
                        sc.tmp.sort_by_key(|fa| match *fa {
                            Fact::Val { off, .. } => off,
                            Fact::Zero { lo, .. } => lo,
                        });
                        for fa in &sc.tmp {
                            if let Fact::Val { off, ty, v, .. } = *fa {
                                sc.insts.push(Inst { result: None, kind: InstKind::Store { ty, ptr: dst, off: (off - so) as i32, val: v } });
                            }
                        }
                        debug_assert!(sc.insts.len() > base);
                        emit = false;
                        st.expanded_copies += 1;
                    }
                    // Facts about the source range, moved to the destination (taken before
                    // the destination's are dropped: the ranges may overlap).
                    sc.tmp.clear();
                    if let (Ptr::Slot(ss, so), Ptr::Slot(_, d_o)) = (sc.ptr[src.index()], sc.ptr[dst.index()])
                        && !sc.escaped[ss as usize]
                    {
                        let (lo, hi) = (so, so + size as i64);
                        let delta = d_o - so;
                        for fa in &sc.facts {
                            if fa.slot() != ss {
                                continue;
                            }
                            match *fa {
                                Fact::Val { off, ty, v, .. } if lo <= off && off + ty.bytes() as i64 <= hi => {
                                    sc.tmp.push(Fact::Val { slot: 0, off: off + delta, ty, v })
                                }
                                Fact::Zero { lo: zl, hi: zh, .. } if zl.max(lo) < zh.min(hi) => {
                                    sc.tmp.push(Fact::Zero { slot: 0, lo: zl.max(lo) + delta, hi: zh.min(hi) + delta })
                                }
                                _ => {}
                            }
                        }
                    }
                    match sc.ptr[dst.index()] {
                        Ptr::Slot(s, o) if !sc.escaped[s as usize] => {
                            kill(&mut sc.facts, s, o, o + size as i64);
                            for fa in sc.tmp.drain(..) {
                                let fa = match fa {
                                    Fact::Val { off, ty, v, .. } => Fact::Val { slot: s, off, ty, v },
                                    Fact::Zero { lo, hi, .. } => Fact::Zero { slot: s, lo, hi },
                                };
                                push_fact(&mut sc.facts, fa);
                            }
                        }
                        Ptr::SlotDyn(s) if !sc.escaped[s as usize] => sc.facts.retain(|fa| fa.slot() != s),
                        _ => {}
                    }
                }
                InstKind::Bin { op, ty, a, b } if is_int(ty) => {
                    let r = res.expect("verified");
                    let (ka, kb) = (sc.konst[a.index()], sc.konst[b.index()]);
                    if let (Some(x), Some(y)) = (ka, kb)
                        && let Ok(z) = eval_bin(op, ty, x, y)
                    {
                        inst.kind = InstKind::Iconst { ty, imm: z };
                        sc.konst[r.index()] = Some(z);
                        st.folded_consts += 1;
                    } else if let Some(z) = identity(op, ty, a, b, ka, kb) {
                        match z {
                            Ident::Val(v) => sc.subst[r.index()] = v,
                            Ident::Const(c) => {
                                inst.kind = InstKind::Iconst { ty, imm: c };
                                sc.konst[r.index()] = Some(c);
                            }
                        }
                        st.folded_consts += 1;
                    }
                }
                InstKind::Un { op, ty, a } if is_int(ty) => {
                    if let Some(x) = sc.konst[a.index()] {
                        let z = eval_un(op, ty, x);
                        inst.kind = InstKind::Iconst { ty, imm: z };
                        sc.konst[res.expect("verified").index()] = Some(z);
                        st.folded_consts += 1;
                    }
                }
                InstKind::Icmp { cc, ty, a, b } if is_int(ty) => {
                    if let (Some(x), Some(y)) = (sc.konst[a.index()], sc.konst[b.index()]) {
                        let z = eval_icmp(cc, ty, x, y) as u64;
                        inst.kind = InstKind::Iconst { ty: Ty::I8, imm: z };
                        sc.konst[res.expect("verified").index()] = Some(z);
                        st.folded_consts += 1;
                    }
                }
                InstKind::Cast { op: op @ (CastOp::Sext | CastOp::Zext | CastOp::Trunc), from, to, a } if is_int(from) && is_int(to) => {
                    if let Some(x) = sc.konst[a.index()] {
                        let z = eval_cast(op, from, to, x);
                        inst.kind = InstKind::Iconst { ty: to, imm: z };
                        sc.konst[res.expect("verified").index()] = Some(z);
                        st.folded_consts += 1;
                    }
                }
                _ => {}
            }
            if emit {
                sc.insts.push(cur);
            }
        }
        f.blocks[bi].insts = InstRange { start: out_start, len: sc.insts.len() as u32 - out_start };
        // Terminator operands.
        let subst = &sc.subst;
        match &mut f.blocks[bi].term {
            Term::Br { cond, .. } => *cond = subst[cond.index()],
            Term::Ret(Some(v)) => *v = subst[v.index()],
            Term::RetN(a) => {
                for v in &mut operands[a.start as usize..(a.start + a.len) as usize] {
                    *v = subst[v.index()];
                }
            }
            _ => {}
        }
    }

    std::mem::swap(&mut f.insts, &mut sc.insts);
    reset(&mut sc.dead, f.insts.len(), false);

    // ---- 3. Dead code, then writes into private slots that nothing reads, then dead code
    // again (the writes' address computations). Removing a copy out of a slot can leave
    // that slot unread in turn, so this repeats (a few rounds cover the chains lowering
    // produces: a value's slot, copied to a variable's slot, copied to an argument's).
    dce(m, f, sc, &mut st);
    // The writes that may die (into private slots, or to locals), collected once.
    sc.writes.clear();
    for blk in &f.blocks {
        let r = blk.insts;
        for k in r.start as usize..(r.start + r.len) as usize {
            if sc.dead[k] {
                continue;
            }
            let dst = match f.insts[k].kind {
                InstKind::Store { ptr, .. } => ptr,
                InstKind::MemZero { dst, .. } | InstKind::MemCopy { dst, .. } => dst,
                InstKind::LocalSet(..) => {
                    sc.writes.push(k as u32);
                    continue;
                }
                _ => continue,
            };
            if let Ptr::Slot(s, _) | Ptr::SlotDyn(s) = sc.ptr[dst.index()]
                && !sc.escaped[s as usize]
            {
                sc.writes.push(k as u32);
            }
        }
    }
    for _round in 0..4 {
        // `dce` left in `read`/`local_read` what the live instructions read.
        let mut removed_writes = false;
        for &k in &sc.writes {
            let k = k as usize;
            if sc.dead[k] {
                continue;
            }
            let unread = match f.insts[k].kind {
                InstKind::LocalSet(l, _) => !sc.local_read[l.index()],
                InstKind::Store { ptr: d, .. } | InstKind::MemZero { dst: d, .. } | InstKind::MemCopy { dst: d, .. } => {
                    matches!(sc.ptr[d.index()], Ptr::Slot(s, _) | Ptr::SlotDyn(s) if !sc.read[s as usize])
                }
                _ => false,
            };
            if unread {
                sc.dead[k] = true;
                if matches!(f.insts[k].kind, InstKind::LocalSet(..)) {
                    st.removed_insts += 1;
                } else {
                    st.removed_slot_writes += 1;
                }
                removed_writes = true;
            }
        }
        if !removed_writes {
            break;
        }
        dce(m, f, sc, &mut st);
    }
    compact(f, sc);
    st
}

/// Largest copy turned into stores, and most stores it may become.
const EXPAND_MAX_BYTES: u32 = 64;
const EXPAND_MAX_STORES: usize = 8;

/// If the bytes `[src, src + size)` are exactly covered, without gaps or overlaps, by
/// known values (facts of a private slot), how many.
fn known_cover(sc: &mut OptScratch, src: ValueId, size: u32) -> Option<usize> {
    let Ptr::Slot(s, so) = sc.ptr[src.index()] else { return None };
    if sc.escaped[s as usize] || size == 0 || size > EXPAND_MAX_BYTES {
        return None;
    }
    let (lo, hi) = (so, so + size as i64);
    // Bitmask of covered bytes (size <= 64).
    let mut mask = 0u64;
    let mut n = 0;
    for fa in &sc.facts {
        match *fa {
            Fact::Val { slot, off, ty, .. } if slot == s => {
                let end = off + ty.bytes() as i64;
                if end <= lo || off >= hi {
                    continue;
                }
                if off < lo || end > hi {
                    return None; // straddles the range
                }
                let bits = if ty.bytes() == 8 { u64::MAX >> (64 - 8) } else { (1u64 << ty.bytes()) - 1 } << (off - lo);
                if mask & bits != 0 {
                    return None; // overlapping facts (e.g. an i32 load fact inside an i64 store fact): give up
                }
                mask |= bits;
                n += 1;
            }
            Fact::Zero { slot, lo: zl, hi: zh } if slot == s && zl < hi && zh > lo => return None,
            _ => {}
        }
    }
    let full = if size == 64 { u64::MAX } else { (1u64 << size) - 1 };
    (mask == full && n <= EXPAND_MAX_STORES).then_some(n)
}

/// Whether the bytes `[src, src + size)` are known to be zero.
fn zero_cover(sc: &OptScratch, src: ValueId, size: u32) -> bool {
    let Ptr::Slot(s, so) = sc.ptr[src.index()] else { return false };
    !sc.escaped[s as usize]
        && size > 0
        && sc.facts.iter().any(|fa| matches!(*fa, Fact::Zero { slot, lo, hi } if slot == s && lo <= so && so + size as i64 <= hi))
}

/// `ptr + off` with a constant `PtrAdd` producing `ptr` folded in.
fn fold_addr(sc: &OptScratch, ptr: ValueId, off: i64, st: &mut OptStats) -> (ValueId, i64) {
    if let Some((p, o)) = sc.padd[ptr.index()]
        && fits_i32(o + off)
    {
        st.folded_addrs += 1;
        return (p, o + off);
    }
    (ptr, off)
}

fn kill(facts: &mut Vec<Fact>, s: u32, lo: i64, hi: i64) {
    facts.retain(|fa| {
        if fa.slot() != s {
            return true;
        }
        let (a, b) = fa.range();
        b <= lo || hi <= a
    });
}

fn push_fact(facts: &mut Vec<Fact>, fa: Fact) {
    if facts.len() >= MAX_FACTS {
        facts.remove(0);
    }
    facts.push(fa);
}

enum Ident {
    Val(ValueId),
    Const(u64),
}

/// Whether two pointers are known to be the same address: the same value, or the same
/// offset in the same slot (M6.5, M6 audit finding 4: the copy expansion compared value ids
/// only). A copy onto itself is left as it is.
fn same_addr(sc: &OptScratch, a: ValueId, b: ValueId) -> bool {
    a == b || matches!((sc.ptr[a.index()], sc.ptr[b.index()]), (Ptr::Slot(s, o), Ptr::Slot(t, p)) if s == t && o == p)
}

/// Algebraic identities with one constant operand (integer types).
fn identity(op: BinOp, ty: Ty, a: ValueId, b: ValueId, ka: Option<u64>, kb: Option<u64>) -> Option<Ident> {
    let ones = crate::interp::mask(ty);
    let bits = ty.bits() as u64;
    // `UMulHi` (the high half of an unsigned product) commutes too (M6.5, M6 audit finding 9).
    let comm = matches!(op, BinOp::Add | BinOp::Mul | BinOp::UMulHi | BinOp::And | BinOp::Or | BinOp::Xor);
    // Normalize a constant to the right for commutative operators.
    let (x, kx, ky) = if comm && ka.is_some() && kb.is_none() { (b, kb, ka) } else { (a, ka, kb) };
    if a == b {
        // Both operands are the same value.
        return match op {
            BinOp::And | BinOp::Or => Some(Ident::Val(a)),
            BinOp::Xor | BinOp::Sub => Some(Ident::Const(0)),
            _ => None,
        };
    }
    let k = ky?;
    if kx.is_some() {
        return None;
    }
    match op {
        BinOp::Add | BinOp::Sub | BinOp::Or | BinOp::Xor if k == 0 => Some(Ident::Val(x)),
        BinOp::Shl | BinOp::LShr | BinOp::AShr if k == 0 => Some(Ident::Val(x)),
        BinOp::Shl | BinOp::LShr if k >= bits => Some(Ident::Const(0)),
        BinOp::Mul if k == 1 => Some(Ident::Val(x)),
        BinOp::Mul | BinOp::And | BinOp::UMulHi if k == 0 => Some(Ident::Const(0)),
        BinOp::And if k & ones == ones => Some(Ident::Val(x)),
        _ => None,
    }
}

/// Mark pure instructions whose results are unused (block-local, backward), never
/// removing anything with an effect or a possible trap: calls, stores, copies, checks,
/// division, local and global writes, loads other than from private slots, thread-local
/// address computations (a thunk call) and `CallResult` (bound to its call).
/// Remove dead pure instructions; also records in `read` and `local_read` which private
/// slots and locals the remaining instructions read.
fn dce(m: &Module, f: &Func, sc: &mut OptScratch, st: &mut OptStats) {
    let nv = f.value_types.len();
    sc.used.clear();
    sc.used.resize(nv, 0);
    sc.read.iter_mut().for_each(|r| *r = false);
    sc.local_read.clear();
    sc.local_read.resize(f.locals.len(), false);
    for blk in &f.blocks {
        term_operands(f, &blk.term, |v| sc.used[v.index()] += 1);
        let r = blk.insts;
        for k in (r.start as usize..(r.start + r.len) as usize).rev() {
            if sc.dead[k] {
                continue;
            }
            let inst = &f.insts[k];
            let removable = match inst.result {
                Some(res) if sc.used[res.index()] == 0 => match &inst.kind {
                    InstKind::Iconst { .. }
                    | InstKind::Fconst { .. }
                    | InstKind::LocalGet(_)
                    | InstKind::GlobalGet(_)
                    | InstKind::DataAddr(_)
                    | InstKind::SlotAddr(_)
                    | InstKind::FuncAddr(_)
                    | InstKind::ExternAddr(_)
                    | InstKind::PtrAdd { .. }
                    | InstKind::Un { .. }
                    | InstKind::Icmp { .. }
                    | InstKind::Fcmp { .. }
                    | InstKind::Cast { .. }
                    | InstKind::VBin { .. }
                    | InstKind::VUn { .. }
                    | InstKind::VCmp { .. }
                    | InstKind::VSplat { .. }
                    | InstKind::VInsert { .. }
                    | InstKind::VSelect { .. } => true,
                    InstKind::StaticAddr(s) => !m.statics[s.index()].thread_local,
                    InstKind::Bin { op, .. } => !matches!(op, BinOp::SDiv | BinOp::UDiv | BinOp::SRem | BinOp::URem),
                    InstKind::Load { ptr, .. } => matches!(sc.ptr[ptr.index()], Ptr::Slot(s, _) if !sc.escaped[s as usize]),
                    _ => false,
                },
                _ => false,
            };
            if removable {
                sc.dead[k] = true;
                st.removed_insts += 1;
                continue;
            }
            each_operand(&f.operands, &inst.kind, |v| sc.used[v.index()] += 1);
            let p = match inst.kind {
                InstKind::Load { ptr, .. } => sc.ptr[ptr.index()],
                InstKind::MemCopy { src, .. } => sc.ptr[src.index()],
                InstKind::LocalGet(l) => {
                    sc.local_read[l.index()] = true;
                    continue;
                }
                _ => continue,
            };
            if let Ptr::Slot(s, _) | Ptr::SlotDyn(s) = p {
                sc.read[s as usize] = true;
            }
        }
    }
}

/// Drop the dead instructions and renumber the blocks' instruction ranges.
fn compact(f: &mut Func, sc: &mut OptScratch) {
    if !sc.dead.iter().any(|&d| d) {
        return;
    }
    // In place: step 2 stored the blocks' instructions in block order, so the write
    // position never passes the read position.
    let mut w = 0usize;
    for bi in 0..f.blocks.len() {
        let r = f.blocks[bi].insts;
        debug_assert!(r.start as usize >= w);
        let start = w as u32;
        for k in r.start as usize..(r.start + r.len) as usize {
            if !sc.dead[k] {
                f.insts[w] = f.insts[k];
                w += 1;
            }
        }
        f.blocks[bi].insts = InstRange { start, len: w as u32 - start };
    }
    f.insts.truncate(w);
}

/// Copy `src` into `dst`, reusing `dst`'s allocations.
pub fn copy_func(dst: &mut Func, src: &Func) {
    dst.name.clone_from(&src.name);
    dst.sig.clone_from(&src.sig);
    dst.linkage = src.linkage;
    dst.locals.clone_from(&src.locals);
    dst.value_types.clone_from(&src.value_types);
    dst.blocks.clone_from(&src.blocks);
    dst.insts.clone_from(&src.insts);
    dst.operands.clone_from(&src.operands);
    dst.slots.clone_from(&src.slots);
}

/// Optimize every function of a module (for tests and `difftest`).
pub fn optimize_module(m: &Module) -> (Module, OptStats) {
    let mut out = m.clone();
    let mut sc = OptScratch::default();
    let mut total = OptStats::default();
    for i in 0..out.funcs.len() {
        let mut f = std::mem::replace(&mut out.funcs[i], m.funcs[i].clone());
        let s = optimize(m, &mut f, &mut sc);
        out.funcs[i] = f;
        total.forwarded_loads += s.forwarded_loads;
        total.folded_consts += s.folded_consts;
        total.folded_addrs += s.folded_addrs;
        total.removed_insts += s.removed_insts;
        total.removed_slot_writes += s.removed_slot_writes;
        total.forwarded_locals += s.forwarded_locals;
        total.expanded_copies += s.expanded_copies;
        total.remat_locals += s.remat_locals;
    }
    (out, total)
}

/// Bound on the bit matrices of the local dataflow analyses (blocks × locals).
pub const DA_LIMIT_BITS: usize = 1 << 24;

/// Reusable buffers of [`read_before_write`].
#[derive(Default)]
pub struct DaScratch {
    pstart: Vec<u32>,
    preds: Vec<u32>,
    fill: Vec<u32>,
    gen_: Vec<u64>,
    out: Vec<u64>,
    cur: Vec<u64>,
    /// [`block_order`]'s result and work lists (public so that other analyses over the
    /// same function can reuse the order).
    pub order: Vec<u32>,
    mark: Vec<bool>,
    stack: Vec<(u32, u8)>,
}

/// The blocks of `f` in reverse postorder from the entry, followed by the blocks the
/// entry does not reach (in index order), into `sc.order` (M6.5).
///
/// Forward data-flow problems converge in few passes when blocks are visited in this
/// order, backward ones when visited in its reverse; plain index order can take a pass per
/// level of nesting, because lowering numbers a statement's join block before the blocks
/// of its body. The order changes only how fast an iteration reaches its fixed point, never
/// the fixed point itself.
pub fn block_order(f: &Func, sc: &mut DaScratch) {
    let nb = f.blocks.len();
    let order = &mut sc.order;
    order.clear();
    reset(&mut sc.mark, nb, false);
    sc.stack.clear();
    if nb == 0 {
        return;
    }
    sc.mark[0] = true;
    sc.stack.push((0, 0));
    while let Some(top) = sc.stack.last_mut() {
        let (b, k) = *top;
        let next = match (&f.blocks[b as usize].term, k) {
            (&Term::Jump(t), 0) | (&Term::Br { then_: t, .. }, 0) | (&Term::Br { else_: t, .. }, 1) => Some(t),
            _ => None,
        };
        match next {
            Some(t) => {
                top.1 += 1;
                if !sc.mark[t.index()] {
                    sc.mark[t.index()] = true;
                    sc.stack.push((t.0, 0));
                }
            }
            None => {
                order.push(b);
                sc.stack.pop();
            }
        }
    }
    order.reverse();
    order.extend((0..nb as u32).filter(|&b| !sc.mark[b as usize]));
}

fn reuse_take<T: Clone>(v: &mut Vec<T>, n: usize, x: T) -> Vec<T> {
    let mut w = std::mem::take(v);
    w.clear();
    w.resize(n, x);
    w
}

fn give_back<T>(slot: &mut Vec<T>, v: Vec<T>) {
    *slot = v;
}

/// Definite assignment (M6): set `read_first[l]` for each local that some path from the
/// entry may read before writing it; such locals are zeroed in the prologue (OIR locals
/// start at zero). A forward must-analysis over the CFG: the locals assigned on entry to
/// a block are those assigned at the end of every predecessor; parameters are assigned
/// at entry. Returns false (leaving `read_first` to the caller) above [`DA_LIMIT_BITS`].
pub fn read_before_write(f: &Func, nparams: usize, read_first: &mut [bool], sc: &mut DaScratch) -> bool {
    let nb = f.blocks.len();
    let nl = f.locals.len();
    let words = nl.div_ceil(64);
    if nb * words * 64 > DA_LIMIT_BITS {
        return false;
    }
    // Predecessor lists (CSR).
    let mut pstart = reuse_take(&mut sc.pstart, nb + 1, 0u32);
    for blk in &f.blocks {
        match blk.term {
            Term::Jump(t) => pstart[t.index() + 1] += 1,
            Term::Br { then_, else_, .. } => {
                pstart[then_.index() + 1] += 1;
                pstart[else_.index() + 1] += 1;
            }
            _ => {}
        }
    }
    for b in 0..nb {
        pstart[b + 1] += pstart[b];
    }
    let mut preds = reuse_take(&mut sc.preds, pstart[nb] as usize, 0u32);
    let mut fill = reuse_take(&mut sc.fill, nb, 0u32);
    for (bi, blk) in f.blocks.iter().enumerate() {
        let mut add = |t: BlockId| {
            let at = pstart[t.index()] + fill[t.index()];
            preds[at as usize] = bi as u32;
            fill[t.index()] += 1;
        };
        match blk.term {
            Term::Jump(t) => add(t),
            Term::Br { then_, else_, .. } => {
                add(then_);
                add(else_);
            }
            _ => {}
        }
    }
    // gen[b]: locals set in b; out[b] = in[b] | gen[b]; in[entry] = parameters,
    // in[b] = AND of out[p] (all ones until a predecessor is known: an optimistic start,
    // as for every must-analysis).
    let mut gen_ = reuse_take(&mut sc.gen_, nb * words, 0u64);
    let mut out = reuse_take(&mut sc.out, nb * words, u64::MAX);
    for (bi, blk) in f.blocks.iter().enumerate() {
        for inst in f.insts_of(blk) {
            if let InstKind::LocalSet(l, _) = inst.kind {
                gen_[bi * words + l.index() / 64] |= 1 << (l.index() % 64);
            }
        }
    }
    let mut cur = reuse_take(&mut sc.cur, words, 0u64);
    let entry_in = |cur: &mut [u64]| {
        cur.iter_mut().for_each(|w| *w = 0);
        for p in 0..nparams.min(nl) {
            cur[p / 64] |= 1 << (p % 64);
        }
    };
    block_order(f, sc);
    let order = std::mem::take(&mut sc.order);
    let mut changed = true;
    while changed {
        changed = false;
        for &b in &order {
            let b = b as usize;
            if b == 0 {
                entry_in(&mut cur);
            } else {
                cur.iter_mut().for_each(|w| *w = u64::MAX);
            }
            for &p in &preds[pstart[b] as usize..pstart[b + 1] as usize] {
                let p = p as usize;
                for w in 0..words {
                    cur[w] &= out[p * words + w];
                }
            }
            for w in 0..words {
                let o = cur[w] | gen_[b * words + w];
                if o != out[b * words + w] {
                    out[b * words + w] = o;
                    changed = true;
                }
            }
        }
    }
    // A read of a local not assigned on entry and not yet set in the block.
    for (b, blk) in f.blocks.iter().enumerate() {
        if b == 0 {
            entry_in(&mut cur);
        } else {
            cur.iter_mut().for_each(|w| *w = u64::MAX);
        }
        for &p in &preds[pstart[b] as usize..pstart[b + 1] as usize] {
            for w in 0..words {
                cur[w] &= out[p as usize * words + w];
            }
        }
        for inst in f.insts_of(blk) {
            match inst.kind {
                InstKind::LocalGet(l) if cur[l.index() / 64] & (1 << (l.index() % 64)) == 0 => read_first[l.index()] = true,
                InstKind::LocalSet(l, _) => cur[l.index() / 64] |= 1 << (l.index() % 64),
                _ => {}
            }
        }
    }
    give_back(&mut sc.order, order);
    give_back(&mut sc.pstart, pstart);
    give_back(&mut sc.preds, preds);
    give_back(&mut sc.fill, fill);
    give_back(&mut sc.gen_, gen_);
    give_back(&mut sc.out, out);
    give_back(&mut sc.cur, cur);
    true
}
