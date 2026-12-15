//! Size limits of the native backend (M3A): large stack frames, the 16 MiB frame limit,
//! and conditional branches beyond the ±1 MiB `b.cond` range. Beyond a limit the backend
//! fails with an error; it never emits a wrongly encoded frame or branch. Execution of
//! large frames is verified end to end by `difftest corpus` (150_large_frame).

use codegen_native::{Mode, compile};
use oir::*;

fn module(f: Func) -> verify::Verified {
    let mut m = Module { name: "l".into(), ..Default::default() };
    m.funcs.push(f);
    verify::verify(m).expect("valid OIR")
}

fn sig() -> Sig {
    Sig::simple(vec![AbiParam::new(Ty::I64)], Some(AbiParam::new(Ty::I64)), CallConv::C)
}

/// `n` locals, each written once and read once, folded into the result.
fn many_locals(n: usize) -> Func {
    let mut b = FuncBuilder::new("f".into(), sig(), Linkage::Export);
    let ls: Vec<LocalId> = (0..n).map(|_| b.new_local(Ty::I64)).collect();
    let a = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    for &l in &ls {
        b.ins_void(InstKind::LocalSet(l, a));
    }
    let mut s = a;
    for &l in &ls {
        let v = b.ins(InstKind::LocalGet(l), Ty::I64);
        s = b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I64, a: s, b: v }, Ty::I64);
    }
    b.terminate(Term::Ret(Some(s)));
    b.finish()
}

#[test]
fn large_frames_compile() {
    // ~4.8 KiB (sub sp with lsl #12), ~40 KiB (slots beyond the scaled 12-bit offset range,
    // addressed through the address temporary), ~1 MiB.
    for n in [600, 5000, 131_000] {
        let m = module(many_locals(n));
        for mode in [Mode::Fast, Mode::Baseline] {
            let a = compile(&m, mode).unwrap_or_else(|e| panic!("{n} locals, {mode:?}: {e}"));
            assert_eq!(a, compile(&m, mode).unwrap(), "deterministic");
        }
    }
}

#[test]
fn frame_limit_is_an_error() {
    let m = module(many_locals((1 << 21) + 8));
    for mode in [Mode::Fast, Mode::Baseline] {
        let e = compile(&m, mode).expect_err("16 MiB frame");
        assert!(e.contains("exceeds the native backend's limit"), "{e}");
    }
}

/// A conditional branch over a block of about `n` machine instructions.
fn far_branch(n: usize) -> Func {
    let mut b = FuncBuilder::new("f".into(), sig(), Linkage::Export);
    let (near, far) = (b.new_block(), b.new_block());
    let a = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let z = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 0 }, Ty::I64);
    let c = b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a, b: z }, Ty::I8);
    // `near` follows, so the branch to `far` is the conditional one.
    b.terminate(Term::Br { cond: c, then_: near, else_: far });
    b.switch_to(near);
    let mut s = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    for k in 0..n {
        let op = if k % 2 == 0 { BinOp::Add } else { BinOp::Xor };
        s = b.ins(InstKind::Bin { op, ty: Ty::I64, a: s, b: s }, Ty::I64);
    }
    b.terminate(Term::Ret(Some(s)));
    b.switch_to(far);
    let a = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    b.terminate(Term::Ret(Some(a)));
    b.finish()
}

#[test]
fn conditional_branch_range() {
    // ~200k instructions (0.8 MiB): in range. ~300k (1.2 MiB): out of range, an error.
    compile(&module(far_branch(200_000)), Mode::Fast).expect("in range");
    let e = compile(&module(far_branch(300_000)), Mode::Fast).expect_err("out of range");
    assert!(e.contains("conditional branch displacement") && e.contains("single-pass branch layout"), "{e}");
}
