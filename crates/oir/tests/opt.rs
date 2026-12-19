//! `oir::opt` (M6): every rewrite of the native backend's block-local cleanup, each on a
//! small hand-built function. Each test checks the optimized module still verifies, that
//! the interpreter computes the same result before and after, and that the rewrite under
//! test happened (or, for the negative cases, did not).

use oir::interp::{Bits, Interpreter, Memory, Stop};
use oir::*;

struct NoHost;
impl oir::interp::Host for NoHost {
    fn call_extern(&mut self, _: &str, _: &[(Ty, Bits)], _: usize, _: &Memory<'_>) -> Result<Option<Bits>, Stop> {
        Err(Stop::Error("no externs".into()))
    }
}

fn i64c(b: &mut FuncBuilder, v: u64) -> ValueId {
    b.ins(InstKind::Iconst { ty: Ty::I64, imm: v }, Ty::I64)
}

fn sig(n: usize) -> Sig {
    Sig::simple((0..n).map(|_| AbiParam::new(Ty::I64)).collect(), Some(AbiParam::new(Ty::I64)), CallConv::C)
}

/// Run function `f` (by index) with `args` on the original and the optimized module;
/// returns (result, optimized module, stats).
fn check(m: Module, f: usize, args: &[u64]) -> (u64, Module, oir::opt::OptStats) {
    let (om, st) = oir::opt::optimize_module(&m);
    let a = verify::verify(m).expect("valid input");
    let b = verify::verify(om.clone()).unwrap_or_else(|e| panic!("optimized OIR fails verification: {e:?}\n{}", print::module_str(&om)));
    let ra = Interpreter::new(&a, NoHost).call(FuncId(f as u32), args).map_err(|e| format!("{e:?}")).unwrap();
    let rb = Interpreter::new(&b, NoHost).call(FuncId(f as u32), args).map_err(|e| format!("{e:?}")).unwrap();
    assert_eq!(ra, rb, "interpreter result changed\n{}", print::module_str(&om));
    (ra.unwrap_or(0), om, st)
}

fn count(m: &Module, f: usize, p: impl Fn(&InstKind) -> bool) -> usize {
    m.funcs[f].insts.iter().filter(|i| p(&i.kind)).count()
}

fn module(funcs: Vec<Func>) -> Module {
    Module { name: "t".into(), funcs, ..Default::default() }
}

#[test]
fn store_to_load_forwarding_on_a_private_slot() {
    // f(x) = { s[0] = x; s[8] = 7; return s[0] + s[8] }
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let s = b.new_slot(16, 8);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let p = b.ins(InstKind::SlotAddr(s), Ty::Ptr);
    b.ins_void(InstKind::Store { ty: Ty::I64, ptr: p, off: 0, val: x });
    let k = i64c(&mut b, 7);
    b.ins_void(InstKind::Store { ty: Ty::I64, ptr: p, off: 8, val: k });
    let a = b.ins(InstKind::Load { ty: Ty::I64, ptr: p, off: 0 }, Ty::I64);
    let c = b.ins(InstKind::Load { ty: Ty::I64, ptr: p, off: 8 }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a, b: c }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    let (r, om, st) = check(module(vec![b.finish()]), 0, &[35]);
    assert_eq!(r, 42);
    assert_eq!(st.forwarded_loads, 2);
    // The slot is then never read: its stores and address go too.
    assert_eq!(count(&om, 0, |k| matches!(k, InstKind::Load { .. } | InstKind::Store { .. } | InstKind::SlotAddr(_))), 0);
}

#[test]
fn an_escaped_slot_is_not_forwarded() {
    // g(p) = { p[0] = 5; return 0 }; f() = { s[0] = 1; g(&s); return s[0] }
    let mut g = FuncBuilder::new("g".into(), Sig::simple(vec![AbiParam::new(Ty::Ptr)], Some(AbiParam::new(Ty::I64)), CallConv::C), Linkage::Local);
    let p = g.ins(InstKind::LocalGet(LocalId(0)), Ty::Ptr);
    let k = i64c(&mut g, 5);
    g.ins_void(InstKind::Store { ty: Ty::I64, ptr: p, off: 0, val: k });
    let z = i64c(&mut g, 0);
    g.terminate(Term::Ret(Some(z)));
    let mut b = FuncBuilder::new("f".into(), sig(0), Linkage::Export);
    let s = b.new_slot(8, 8);
    let p = b.ins(InstKind::SlotAddr(s), Ty::Ptr);
    let one = i64c(&mut b, 1);
    b.ins_void(InstKind::Store { ty: Ty::I64, ptr: p, off: 0, val: one });
    b.call_func(FuncId(0), &[p], Some(Ty::I64));
    let r = b.ins(InstKind::Load { ty: Ty::I64, ptr: p, off: 0 }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    let (r, om, st) = check(module(vec![g.finish(), b.finish()]), 1, &[]);
    assert_eq!(r, 5);
    assert_eq!(st.forwarded_loads, 0);
    assert_eq!(count(&om, 1, |k| matches!(k, InstKind::Load { .. })), 1);
}

#[test]
fn a_pointer_stored_and_loaded_as_an_integer_becomes_a_cast() {
    // f(x) = { s[0] = ptr(&t); return i64(s[0]) - i64(&t) + x }
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let s = b.new_slot(8, 8);
    let t = b.new_slot(8, 8);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let ps = b.ins(InstKind::SlotAddr(s), Ty::Ptr);
    let pt = b.ins(InstKind::SlotAddr(t), Ty::Ptr);
    let pti = b.ins(InstKind::Cast { op: CastOp::PtrToInt, from: Ty::Ptr, to: Ty::I64, a: pt }, Ty::I64);
    let ptp = b.ins(InstKind::Cast { op: CastOp::IntToPtr, from: Ty::I64, to: Ty::Ptr, a: pti }, Ty::Ptr);
    b.ins_void(InstKind::Store { ty: Ty::Ptr, ptr: ps, off: 0, val: ptp });
    let l = b.ins(InstKind::Load { ty: Ty::I64, ptr: ps, off: 0 }, Ty::I64);
    let d = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: l, b: pti }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: d, b: x }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    let (r, _om, st) = check(module(vec![b.finish()]), 0, &[9]);
    assert_eq!(r, 9);
    assert_eq!(st.forwarded_loads, 1);
}

#[test]
fn constant_folding_keeps_trapping_division() {
    // f() = 6*7 + (1 / 0)  -- the division must stay (it traps).
    let mut b = FuncBuilder::new("f".into(), sig(0), Linkage::Export);
    let a = i64c(&mut b, 6);
    let c = i64c(&mut b, 7);
    let m = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a, b: c }, Ty::I64);
    let one = i64c(&mut b, 1);
    let zero = i64c(&mut b, 0);
    let _d = b.ins(InstKind::Bin { op: BinOp::SDiv, ty: Ty::I64, a: one, b: zero }, Ty::I64);
    b.terminate(Term::Ret(Some(m)));
    let m = module(vec![b.finish()]);
    let (om, _) = oir::opt::optimize_module(&m);
    verify::verify(om.clone()).expect("valid");
    assert_eq!(count(&om, 0, |k| matches!(k, InstKind::Bin { op: BinOp::SDiv, .. })), 1, "{}", print::module_str(&om));
    assert_eq!(count(&om, 0, |k| matches!(k, InstKind::Bin { op: BinOp::Mul, .. })), 0);
}

#[test]
fn umulhi_folds_and_evaluates() {
    // f(x) = umulhi(x, 3) + umulhi(2^63, 4) (= 2)
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let k3 = i64c(&mut b, 3);
    let h = b.ins(InstKind::Bin { op: BinOp::UMulHi, ty: Ty::I64, a: x, b: k3 }, Ty::I64);
    let big = i64c(&mut b, 1 << 63);
    let k4 = i64c(&mut b, 4);
    let h2 = b.ins(InstKind::Bin { op: BinOp::UMulHi, ty: Ty::I64, a: big, b: k4 }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: h, b: h2 }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    let (r, om, _) = check(module(vec![b.finish()]), 0, &[u64::MAX]);
    assert_eq!(r, 2 + 2); // umulhi(2^64-1, 3) = 2
    assert_eq!(count(&om, 0, |k| matches!(k, InstKind::Bin { op: BinOp::UMulHi, .. })), 1);
}

#[test]
fn locals_forward_within_a_block_but_not_across_calls() {
    // id(x) = x; f(x) = { l1 = x*2; a = l1; id(0); b = l1; return a + b }
    let mut id = FuncBuilder::new("id".into(), sig(1), Linkage::Local);
    let x = id.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    id.terminate(Term::Ret(Some(x)));
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let l1 = b.new_local(Ty::I64);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let two = i64c(&mut b, 2);
    let y = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: x, b: two }, Ty::I64);
    b.ins_void(InstKind::LocalSet(l1, y));
    let a = b.ins(InstKind::LocalGet(l1), Ty::I64);
    let z = i64c(&mut b, 0);
    b.call_func(FuncId(0), &[z], Some(Ty::I64));
    let c = b.ins(InstKind::LocalGet(l1), Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a, b: c }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    let (r, om, st) = check(module(vec![id.finish(), b.finish()]), 1, &[5]);
    assert_eq!(r, 20);
    assert_eq!(st.forwarded_locals, 1, "only the get before the call");
    assert_eq!(count(&om, 1, |k| matches!(k, InstKind::LocalGet(l) if *l == l1)), 1);
}

#[test]
fn writes_to_a_never_read_local_are_removed() {
    // f(x) = { l1 = x + 1 (never read); return x }
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let l1 = b.new_local(Ty::I64);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let one = i64c(&mut b, 1);
    let y = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: x, b: one }, Ty::I64);
    b.ins_void(InstKind::LocalSet(l1, y));
    b.terminate(Term::Ret(Some(x)));
    let (r, om, _) = check(module(vec![b.finish()]), 0, &[4]);
    assert_eq!(r, 4);
    assert_eq!(count(&om, 0, |k| matches!(k, InstKind::LocalSet(..) | InstKind::Bin { .. })), 0);
}

/// f(x): t = {x, x+1} (private temp), copied (16 bytes) into v at offset `dst_off` of a
/// 32-byte slot that is read in the next block; returns v[dst_off] * 1000 + v[dst_off+8].
fn copy_func(overlap: bool) -> Func {
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let v = b.new_slot(32, 8);
    let t = if overlap { v } else { b.new_slot(16, 8) };
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let one = i64c(&mut b, 1);
    let x1 = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: x, b: one }, Ty::I64);
    let pt = b.ins(InstKind::SlotAddr(t), Ty::Ptr);
    b.ins_void(InstKind::Store { ty: Ty::I64, ptr: pt, off: 0, val: x });
    b.ins_void(InstKind::Store { ty: Ty::I64, ptr: pt, off: 8, val: x1 });
    let pv = b.ins(InstKind::SlotAddr(v), Ty::Ptr);
    // Overlapping (memmove): copy [0,16) to [8,24).
    let dst = b.ins(InstKind::PtrAdd { ptr: pv, idx: None, scale: 0, off: 8 }, Ty::Ptr);
    b.ins_void(InstKind::MemCopy { dst, src: pt, size: 16 });
    let next = b.new_block();
    b.terminate(Term::Jump(next));
    b.switch_to(next);
    let pv = b.ins(InstKind::SlotAddr(v), Ty::Ptr);
    let a = b.ins(InstKind::Load { ty: Ty::I64, ptr: pv, off: 8 }, Ty::I64);
    let c = b.ins(InstKind::Load { ty: Ty::I64, ptr: pv, off: 16 }, Ty::I64);
    let k = i64c(&mut b, 1000);
    let am = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a, b: k }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: am, b: c }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    b.finish()
}

#[test]
fn a_copy_from_a_known_temporary_becomes_stores() {
    let (r, om, st) = check(module(vec![copy_func(false)]), 0, &[3]);
    assert_eq!(r, 3004);
    assert_eq!(st.expanded_copies, 1);
    assert_eq!(count(&om, 0, |k| matches!(k, InstKind::MemCopy { .. })), 0);
    // The temporary is gone: only the two stores into v remain.
    assert_eq!(count(&om, 0, |k| matches!(k, InstKind::Store { .. })), 2, "{}", print::module_str(&om));
}

#[test]
fn an_overlapping_copy_expands_with_memmove_semantics() {
    let (r, _, st) = check(module(vec![copy_func(true)]), 0, &[3]);
    assert_eq!(r, 3004);
    assert_eq!(st.expanded_copies, 1);
}

#[test]
fn a_copy_of_zeroed_bytes_becomes_zeroing() {
    // f() = { t = 0 (16 bytes); v = t; next block: return v[0] + v[8] + 1 }
    let mut b = FuncBuilder::new("f".into(), sig(0), Linkage::Export);
    let t = b.new_slot(16, 8);
    let v = b.new_slot(16, 8);
    let pt = b.ins(InstKind::SlotAddr(t), Ty::Ptr);
    b.ins_void(InstKind::MemZero { dst: pt, size: 16 });
    let pv = b.ins(InstKind::SlotAddr(v), Ty::Ptr);
    let k = i64c(&mut b, 9);
    b.ins_void(InstKind::Store { ty: Ty::I64, ptr: pv, off: 0, val: k });
    b.ins_void(InstKind::MemCopy { dst: pv, src: pt, size: 16 });
    let next = b.new_block();
    b.terminate(Term::Jump(next));
    b.switch_to(next);
    let pv = b.ins(InstKind::SlotAddr(v), Ty::Ptr);
    let a = b.ins(InstKind::Load { ty: Ty::I64, ptr: pv, off: 0 }, Ty::I64);
    let c = b.ins(InstKind::Load { ty: Ty::I64, ptr: pv, off: 8 }, Ty::I64);
    let s = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a, b: c }, Ty::I64);
    let one = i64c(&mut b, 1);
    let r = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: s, b: one }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    let (r, om, st) = check(module(vec![b.finish()]), 0, &[]);
    assert_eq!(r, 1);
    assert_eq!(st.expanded_copies, 1);
    assert_eq!(count(&om, 0, |k| matches!(k, InstKind::MemCopy { .. })), 0);
}

#[test]
fn a_partially_known_source_is_still_copied() {
    // t[0] known, t[8] not (written in an earlier block): the copy stays.
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let t = b.new_slot(16, 8);
    let v = b.new_slot(16, 8);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let pt = b.ins(InstKind::SlotAddr(t), Ty::Ptr);
    b.ins_void(InstKind::Store { ty: Ty::I64, ptr: pt, off: 8, val: x });
    let next = b.new_block();
    b.terminate(Term::Jump(next));
    b.switch_to(next);
    let pt = b.ins(InstKind::SlotAddr(t), Ty::Ptr);
    let k = i64c(&mut b, 2);
    b.ins_void(InstKind::Store { ty: Ty::I64, ptr: pt, off: 0, val: k });
    let pv = b.ins(InstKind::SlotAddr(v), Ty::Ptr);
    b.ins_void(InstKind::MemCopy { dst: pv, src: pt, size: 16 });
    let last = b.new_block();
    b.terminate(Term::Jump(last));
    b.switch_to(last);
    let pv = b.ins(InstKind::SlotAddr(v), Ty::Ptr);
    let a = b.ins(InstKind::Load { ty: Ty::I64, ptr: pv, off: 0 }, Ty::I64);
    let c = b.ins(InstKind::Load { ty: Ty::I64, ptr: pv, off: 8 }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a, b: c }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    let (r, om, st) = check(module(vec![b.finish()]), 0, &[40]);
    assert_eq!(r, 42);
    assert_eq!(st.expanded_copies, 0);
    assert_eq!(count(&om, 0, |k| matches!(k, InstKind::MemCopy { .. })), 1);
}

#[test]
fn same_operand_identities() {
    // f(x) = ((x ^ x) + (x - x)) + (x & x) + (x | x)  = 2x
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let mut vs = Vec::new();
    for op in [BinOp::Xor, BinOp::Sub, BinOp::And, BinOp::Or] {
        vs.push(b.ins(InstKind::Bin { op, ty: Ty::I64, a: x, b: x }, Ty::I64));
    }
    let mut s = vs[0];
    for &v in &vs[1..] {
        s = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: s, b: v }, Ty::I64);
    }
    b.terminate(Term::Ret(Some(s)));
    let (r, om, _) = check(module(vec![b.finish()]), 0, &[21]);
    assert_eq!(r, 42);
    assert_eq!(count(&om, 0, |k| matches!(k, InstKind::Bin { .. })), 1, "{}", print::module_str(&om));
}

/// f(x): l1 = 240 (in b0 or, when `both` is false, only on the x != 0 path); b3 returns
/// l1 + x. With both writes, the read is rematerialized as the constant; with one write,
/// the other path reads l1 before any write (0), so the local must stay.
fn const_local(both: bool) -> Func {
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let l1 = b.new_local(Ty::I64);
    let (t, e, j) = (b.new_block(), b.new_block(), b.new_block());
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let z = i64c(&mut b, 0);
    let c = b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::I64, a: x, b: z }, Ty::I8);
    b.terminate(Term::Br { cond: c, then_: t, else_: e });
    for (blk, write) in [(t, true), (e, both)] {
        b.switch_to(blk);
        if write {
            let k = i64c(&mut b, 240);
            b.ins_void(InstKind::LocalSet(l1, k));
        }
        b.terminate(Term::Jump(j));
    }
    b.switch_to(j);
    let v = b.ins(InstKind::LocalGet(l1), Ty::I64);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: v, b: x }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    b.finish()
}

#[test]
fn a_local_always_set_to_one_constant_is_rematerialized() {
    for x in [0u64, 5] {
        let (r, om, st) = check(module(vec![const_local(true)]), 0, &[x]);
        assert_eq!(r, 240 + x);
        assert_eq!(st.remat_locals, 1);
        assert_eq!(count(&om, 0, |k| matches!(k, InstKind::LocalSet(l, _) if l.0 == 1)), 0, "{}", print::module_str(&om));
    }
}

#[test]
fn a_local_read_before_written_on_some_path_is_kept() {
    for (x, want) in [(0u64, 0u64), (5, 245)] {
        let (r, om, st) = check(module(vec![const_local(false)]), 0, &[x]);
        assert_eq!(r, want);
        assert_eq!(st.remat_locals, 0);
        assert_eq!(count(&om, 0, |k| matches!(k, InstKind::LocalSet(l, _) if l.0 == 1)), 1);
    }
}

#[test]
fn address_folding_wraps_on_huge_constant_indices() {
    // M6.5 regression test for the M6 audit's debug-build overflow: constant indices whose
    // scaled offsets overflow i64 fold with wrapping arithmetic (no panic in debug builds)
    // and the result matches the interpreter's wrapping pointer arithmetic.
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let s = b.new_slot(16, 8);
    let p = b.ins(InstKind::SlotAddr(s), Ty::Ptr);
    let k = i64c(&mut b, 0x4000_0000_0000_0001);
    let q = b.ins(InstKind::PtrAdd { ptr: p, idx: Some(k), scale: 8, off: 0 }, Ty::Ptr);
    let k2 = i64c(&mut b, u64::MAX / 3);
    let r = b.ins(InstKind::PtrAdd { ptr: q, idx: Some(k2), scale: 1 << 20, off: i32::MAX }, Ty::Ptr);
    let pi = b.ins(InstKind::Cast { op: CastOp::PtrToInt, from: Ty::Ptr, to: Ty::I64, a: p }, Ty::I64);
    let ri = b.ins(InstKind::Cast { op: CastOp::PtrToInt, from: Ty::Ptr, to: Ty::I64, a: r }, Ty::I64);
    let d = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: ri, b: pi }, Ty::I64);
    b.terminate(Term::Ret(Some(d)));
    let (r, _, _) = check(module(vec![b.finish()]), 0, &[0]);
    let want = 0x4000_0000_0000_0001u64.wrapping_mul(8).wrapping_add((u64::MAX / 3).wrapping_mul(1 << 20)).wrapping_add(i32::MAX as u64);
    assert_eq!(r, want);
}

#[test]
fn umulhi_with_a_zero_on_the_left_folds() {
    // M6.5 (M6 audit finding 9): `UMulHi` commutes, so `umulhi 0, x` is 0 as `umulhi x, 0`.
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let z = i64c(&mut b, 0);
    let h = b.ins(InstKind::Bin { op: BinOp::UMulHi, ty: Ty::I64, a: z, b: x }, Ty::I64);
    b.terminate(Term::Ret(Some(h)));
    let (r, om, _) = check(module(vec![b.finish()]), 0, &[u64::MAX]);
    assert_eq!(r, 0);
    assert_eq!(count(&om, 0, |k| matches!(k, InstKind::Bin { op: BinOp::UMulHi, .. })), 0);
}

#[test]
fn a_copy_onto_its_own_address_is_not_expanded() {
    // M6.5 (M6 audit finding 4): two pointer values with the same known address are the
    // same place, so a copy between them is not expanded into stores.
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let s = b.new_slot(16, 8);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let p = b.ins(InstKind::SlotAddr(s), Ty::Ptr);
    b.ins_void(InstKind::Store { ty: Ty::I64, ptr: p, off: 0, val: x });
    b.ins_void(InstKind::Store { ty: Ty::I64, ptr: p, off: 8, val: x });
    let p2 = b.ins(InstKind::SlotAddr(s), Ty::Ptr);
    b.ins_void(InstKind::MemCopy { dst: p2, src: p, size: 16 });
    let a = b.ins(InstKind::Load { ty: Ty::I64, ptr: p2, off: 8 }, Ty::I64);
    b.terminate(Term::Ret(Some(a)));
    let (r, _, st) = check(module(vec![b.finish()]), 0, &[9]);
    assert_eq!(r, 9);
    assert_eq!(st.expanded_copies, 0);
}
