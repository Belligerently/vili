//! Negative tests for the OIR verifier (M1 review item 6.4): each case takes a valid module,
//! breaks exactly one invariant, and requires the verifier to reject it with the expected
//! message. A backend never sees a module that fails here (`verify::Verified`).

use oir::verify::{verify, verify_module};
use oir::*;

fn p(ty: Ty) -> AbiParam {
    AbiParam::new(ty)
}

/// A small valid module exercising every kind of reference:
/// `f(a: i32, b: f64, ctx: ptr) -> i64` (Odin convention), `main() -> i32` (C, exported),
/// a variadic extern, a global and a data object.
fn base() -> Module {
    let fsig = Sig::simple(vec![p(Ty::I32), p(Ty::F64), p(Ty::Ptr)], Some(p(Ty::I64)), CallConv::Odin);
    let mut b = FuncBuilder::new("f".into(), fsig, Linkage::Local);
    let tmp = b.new_local(Ty::I64);
    let a = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I32);
    let a64 = b.ins(InstKind::Cast { op: CastOp::Sext, from: Ty::I32, to: Ty::I64, a }, Ty::I64);
    let g = b.ins(InstKind::GlobalGet(GlobalId(0)), Ty::I64);
    let s = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: a64, b: g }, Ty::I64);
    b.ins_void(InstKind::LocalSet(tmp, s));
    let x = b.ins(InstKind::LocalGet(LocalId(1)), Ty::F64);
    let zero = b.ins(InstKind::Fconst { ty: Ty::F64, value: 0.0 }, Ty::F64);
    let c = b.ins(InstKind::Fcmp { cc: FloatCC::Lt, ty: Ty::F64, a: x, b: zero }, Ty::I8);
    let (neg, done) = (b.new_block(), b.new_block());
    b.terminate(Term::Br { cond: c, then_: neg, else_: done });
    b.switch_to(neg);
    let t = b.ins(InstKind::LocalGet(tmp), Ty::I64);
    let n = b.ins(InstKind::Un { op: UnOp::Neg, ty: Ty::I64, a: t }, Ty::I64);
    b.ins_void(InstKind::LocalSet(tmp, n));
    b.terminate(Term::Jump(done));
    b.switch_to(done);
    let r = b.ins(InstKind::LocalGet(tmp), Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    let f = b.finish();

    let mut m = FuncBuilder::new("main".into(), Sig::simple(vec![], Some(p(Ty::I32)), CallConv::C), Linkage::Export);
    let a = m.ins(InstKind::Iconst { ty: Ty::I32, imm: 7 }, Ty::I32);
    let x = m.ins(InstKind::Fconst { ty: Ty::F64, value: -1.5 }, Ty::F64);
    let ctx = m.ins(InstKind::Iconst { ty: Ty::Ptr, imm: 0 }, Ty::Ptr);
    let r = m.call_func(FuncId(0), &[a, x, ctx], Some(Ty::I64)).unwrap();
    let fmt = m.ins(InstKind::DataAddr(DataId(0)), Ty::Ptr);
    m.call_extern(ExternId(0), &[fmt, r], 1, Some(Ty::I32));
    let z = m.ins(InstKind::Iconst { ty: Ty::I32, imm: 0 }, Ty::I32);
    m.terminate(Term::Ret(Some(z)));
    Module {
        name: "base".into(),
        funcs: vec![f, m.finish()],
        externs: vec![Extern { name: "printf".into(), sig: Sig::simple(vec![p(Ty::Ptr)], Some(p(Ty::I32)), CallConv::C), variadic: true }],
        globals: vec![Global { name: "g".into(), ty: Ty::I64, init: 5 }],
        data: vec![Data { name: "fmt".into(), bytes: b"%lld\n\0".to_vec(), align: 1 }],
        statics: vec![],
        sigs: vec![],
    }
}

fn inst(m: &mut Module, f: usize, b: usize, i: usize) -> &mut InstKind {
    &mut m.funcs[f].block_insts_mut(b)[i].kind
}

/// Append call arguments to function `f`'s operand buffer.
fn ops(m: &mut Module, f: usize, v: &[ValueId]) -> oir::Args {
    m.funcs[f].push_args(v)
}

type Mutation = fn(&mut Module);

fn cases() -> Vec<(&'static str, Mutation, &'static str)> {
    vec![
        // --- value references ---
        ("value out of range", |m| *inst(m, 0, 0, 2) = InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: ValueId(999), b: ValueId(2) }, "not defined earlier"),
        (
            "use before definition",
            |m| *inst(m, 0, 0, 1) = InstKind::Cast { op: CastOp::Sext, from: Ty::I32, to: Ty::I64, a: ValueId(5) },
            "not defined earlier",
        ),
        ("cross-block value", |m| *inst(m, 0, 2, 0) = InstKind::Un { op: UnOp::Neg, ty: Ty::I64, a: ValueId(3) }, "not defined earlier"),
        ("value defined twice", |m| m.funcs[0].block_insts_mut(1)[0].result = Some(ValueId(0)), "defined twice"),
        ("result id out of range", |m| m.funcs[0].block_insts_mut(1)[0].result = Some(ValueId(500)), "out of range"),
        ("recorded type differs", |m| m.funcs[0].value_types[0] = Ty::I64, "recorded type differs"),
        ("discarded result", |m| m.funcs[0].block_insts_mut(0)[0].result = None, "discarded"),
        ("result on void instruction", |m| m.funcs[0].block_insts_mut(0)[4].result = Some(ValueId(0)), "without a result"),
        // --- types ---
        ("bin lhs type", |m| *inst(m, 0, 0, 3) = InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: ValueId(0), b: ValueId(2) }, "lhs type mismatch"),
        ("bin rhs type", |m| *inst(m, 0, 0, 3) = InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: ValueId(1), b: ValueId(0) }, "rhs type mismatch"),
        ("float op on int", |m| *inst(m, 0, 0, 3) = InstKind::Bin { op: BinOp::FAdd, ty: Ty::I64, a: ValueId(1), b: ValueId(2) }, "fadd on i64"),
        ("int op on ptr", |m| *inst(m, 1, 0, 2) = InstKind::Bin { op: BinOp::Add, ty: Ty::Ptr, a: ValueId(0), b: ValueId(0) }, "on ptr"),
        ("fcmp on int", |m| *inst(m, 0, 0, 7) = InstKind::Fcmp { cc: FloatCC::Lt, ty: Ty::I64, a: ValueId(1), b: ValueId(1) }, "fcmp type error"),
        ("icmp operand type", |m| *inst(m, 0, 0, 7) = InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: ValueId(1), b: ValueId(4) }, "icmp type error"),
        ("unary type", |m| *inst(m, 0, 1, 1) = InstKind::Un { op: UnOp::FNeg, ty: Ty::I64, a: ValueId(7) }, "type error"),
        (
            "invalid cast widen->narrow sext",
            |m| *inst(m, 0, 0, 1) = InstKind::Cast { op: CastOp::Sext, from: Ty::I32, to: Ty::I8, a: ValueId(0) },
            "invalid cast",
        ),
        (
            "cast operand mismatch",
            |m| *inst(m, 0, 0, 1) = InstKind::Cast { op: CastOp::Sext, from: Ty::I16, to: Ty::I64, a: ValueId(0) },
            "operand type mismatch",
        ),
        ("fdemote wrong direction", |m| *inst(m, 0, 0, 1) = InstKind::Cast { op: CastOp::FDemote, from: Ty::I32, to: Ty::F32, a: ValueId(0) }, "invalid cast"),
        ("iconst not truncated", |m| *inst(m, 1, 0, 0) = InstKind::Iconst { ty: Ty::I32, imm: 1 << 32 }, "not truncated"),
        ("iconst of float type", |m| *inst(m, 1, 0, 0) = InstKind::Iconst { ty: Ty::F32, imm: 0 }, "non-integer"),
        ("fconst of int type", |m| *inst(m, 1, 0, 1) = InstKind::Fconst { ty: Ty::I64, value: 1.0 }, "non-float"),
        (
            "f32 fconst not representable",
            |m| {
                *inst(m, 0, 0, 6) = InstKind::Fconst { ty: Ty::F32, value: 0.1 };
                m.funcs[0].value_types[5] = Ty::F32;
            },
            "not exactly representable",
        ),
        // --- locals and globals ---
        ("bad local", |m| *inst(m, 0, 0, 0) = InstKind::LocalGet(LocalId(77)), "bad local"),
        ("local.set type", |m| *inst(m, 0, 0, 4) = InstKind::LocalSet(LocalId(3), ValueId(0)), "type mismatch"),
        ("local.set to missing local", |m| *inst(m, 0, 0, 4) = InstKind::LocalSet(LocalId(9), ValueId(3)), "bad local"),
        ("param local type", |m| m.funcs[0].locals[0] = Ty::I64, "parameter local"),
        ("fewer locals than params", |m| m.funcs[0].locals.truncate(1), "fewer locals"),
        ("bad global", |m| *inst(m, 0, 0, 2) = InstKind::GlobalGet(GlobalId(3)), "bad global"),
        ("global.set type", |m| *inst(m, 0, 0, 4) = InstKind::GlobalSet(GlobalId(0), ValueId(0)), "type mismatch"),
        ("global init not truncated", |m| m.globals[0] = Global { name: "g".into(), ty: Ty::I8, init: 0x100 }, "not truncated"),
        ("bad data", |m| *inst(m, 1, 0, 4) = InstKind::DataAddr(DataId(4)), "bad data"),
        // --- signatures and calls ---
        (
            "odin sig without context",
            |m| {
                m.funcs[0].sig.params.pop();
                m.funcs[0].locals.remove(2);
            },
            "trailing ptr context",
        ),
        ("ext on wide type", |m| m.funcs[0].sig.params[0].ext = Ext::Sext, "extension on non-narrow"),
        ("ext on wide extern param", |m| m.externs[0].sig.params[0].ext = Ext::Zext, "extension on non-narrow"),
        ("extern not C", |m| m.externs[0].sig.cc = CallConv::Odin, "C convention"),
        ("call bad function", |m| *inst(m, 1, 0, 3) = InstKind::Call { func: FuncId(9), args: ops(m, 1, &[]) }, "bad function"),
        ("call arg count", |m| *inst(m, 1, 0, 3) = InstKind::Call { func: FuncId(0), args: ops(m, 1, &[ValueId(0), ValueId(1)]) }, "wrong argument count"),
        (
            "call arg type",
            |m| *inst(m, 1, 0, 3) = InstKind::Call { func: FuncId(0), args: ops(m, 1, &[ValueId(1), ValueId(1), ValueId(2)]) },
            "argument type mismatch",
        ),
        ("call result type", |m| m.funcs[1].value_types[3] = Ty::I32, "recorded type differs"),
        (
            "call args out of bounds",
            |m| *inst(m, 1, 0, 3) = InstKind::Call { func: FuncId(0), args: oir::Args { start: 9999, len: 3 } },
            "argument range out of bounds",
        ),
        ("block insts out of bounds", |m| m.funcs[1].blocks[0].insts = oir::InstRange { start: 1, len: 9999 }, "instruction range out of bounds"),
        ("extern bad id", |m| *inst(m, 1, 0, 5) = InstKind::CallExtern { ext: ExternId(3), args: ops(m, 1, &[]), fixed: 0 }, "bad extern"),
        (
            "extern fixed count",
            |m| *inst(m, 1, 0, 5) = InstKind::CallExtern { ext: ExternId(0), args: ops(m, 1, &[ValueId(4), ValueId(3)]), fixed: 2 },
            "wrong argument count",
        ),
        ("extern too few args", |m| *inst(m, 1, 0, 5) = InstKind::CallExtern { ext: ExternId(0), args: ops(m, 1, &[]), fixed: 1 }, "wrong argument count"),
        (
            "unpromoted vararg",
            |m| {
                *inst(m, 1, 0, 6) = InstKind::Iconst { ty: Ty::I8, imm: 0 };
                m.funcs[1].value_types[6] = Ty::I8;
                m.funcs[1].block_insts_mut(0).swap(5, 6);
                m.funcs[1].block_insts_mut(0)[6].kind = InstKind::CallExtern { ext: ExternId(0), args: ops(m, 1, &[ValueId(4), ValueId(6)]), fixed: 1 };
                m.funcs[1].block_insts_mut(0)[6].result = Some(ValueId(5));
                m.funcs[1].blocks[0].term = Term::Ret(Some(ValueId(5)));
            },
            "argument 1 type mismatch",
        ),
        // --- control flow ---
        ("jump to missing block", |m| m.funcs[0].blocks[1].term = Term::Jump(BlockId(9)), "missing"),
        ("branch to missing block", |m| m.funcs[0].blocks[0].term = Term::Br { cond: ValueId(6), then_: BlockId(1), else_: BlockId(5) }, "missing block"),
        ("branch to entry", |m| m.funcs[0].blocks[1].term = Term::Jump(BlockId(0)), "entry block"),
        ("conditional branch to entry", |m| m.funcs[0].blocks[0].term = Term::Br { cond: ValueId(6), then_: BlockId(0), else_: BlockId(2) }, "entry block"),
        ("branch cond not i8", |m| m.funcs[0].blocks[0].term = Term::Br { cond: ValueId(5), then_: BlockId(1), else_: BlockId(2) }, "not i8"),
        (
            "branch cond from other block",
            |m| m.funcs[0].blocks[1].term = Term::Br { cond: ValueId(6), then_: BlockId(2), else_: BlockId(2) },
            "not defined earlier",
        ),
        (
            "return type",
            |m| {
                *inst(m, 0, 2, 0) = InstKind::LocalGet(LocalId(1));
                m.funcs[0].value_types[9] = Ty::F64;
            },
            "return type mismatch",
        ),
        ("missing return value", |m| m.funcs[0].blocks[2].term = Term::Ret(None), "return type mismatch"),
        (
            "value returned from void",
            |m| {
                m.funcs[1].sig.ret = None;
            },
            "return type mismatch",
        ),
        ("no blocks", |m| m.funcs[0].blocks.clear(), "no blocks"),
        // --- atomics (M7.5) ---
        (
            "cas failure ordering that releases",
            |m| {
                *inst(m, 1, 0, 6) = InstKind::AtomicCas {
                    ty: Ty::I32,
                    ptr: ValueId(2),
                    expected: ValueId(0),
                    new: ValueId(0),
                    success: AtomicOrder::SeqCst,
                    failure: AtomicOrder::Release,
                }
            },
            "failure ordering release",
        ),
        // --- indirect-call signatures (M7.5: never checked before) ---
        ("odin signature without context", |m| m.sigs = vec![Sig::simple(vec![p(Ty::I32)], None, CallConv::Odin)], "trailing ptr context"),
        (
            "indirect result not first",
            |m| {
                let mut s = Sig::simple(vec![p(Ty::I32), p(Ty::Ptr)], None, CallConv::C);
                s.sret = true;
                m.sigs = vec![s];
            },
            "indirect result address",
        ),
        (
            "too many integer results",
            |m| {
                let mut s = Sig::simple(vec![p(Ty::Ptr)], Some(p(Ty::I64)), CallConv::Odin);
                s.rets = vec![p(Ty::I64); 8];
                m.sigs = vec![s];
            },
            "more than 8 results",
        ),
        // --- module ---
        ("duplicate function/extern", |m| m.funcs[0].name = "printf".into(), "duplicate symbol"),
        ("duplicate global/data", |m| m.data[0].name = "g".into(), "duplicate symbol"),
        ("duplicate data/function", |m| m.data[0].name = "main".into(), "duplicate symbol"),
        ("empty name", |m| m.globals[0].name = String::new(), "invalid symbol name"),
        ("NUL in name", |m| m.funcs[0].name = "f\0x".into(), "invalid symbol name"),
        (
            "pointer to thread-local static",
            |m| {
                let st = |name: &str, relocs, thread_local| Static { name: name.into(), size: 8, align: 8, init: vec![], relocs, thread_local };
                m.statics = vec![st("tls", vec![], true), st("holder", vec![(0, AddrOf::Static(StaticId(0), 0))], false)];
            },
            "thread-local static",
        ),
    ]
}

#[test]
fn base_module_is_valid() {
    let m = base();
    verify_module(&m).unwrap();
    // The verified wrapper is the only way into a backend; it derefs to the same module.
    assert_eq!(verify(m.clone()).unwrap().funcs.len(), m.funcs.len());
}

#[test]
fn every_broken_invariant_is_rejected() {
    let mut failures = Vec::new();
    for (name, mutate, want) in cases() {
        let mut m = base();
        mutate(&mut m);
        match verify_module(&m) {
            Ok(()) => failures.push(format!("{name}: accepted")),
            Err(errs) => {
                // The intended error must be the first one reported (later ones may cascade from
                // it), so a broken fixture cannot pass by tripping an unrelated check.
                if !errs[0].msg.contains(want) {
                    failures.push(format!("{name}: expected '{want}', got {:?}", errs.iter().map(|e| &e.msg).collect::<Vec<_>>()));
                }
            }
        }
        assert!(verify(m).is_err(), "{name}: Verified constructed from an invalid module");
    }
    assert!(failures.is_empty(), "{} verifier cases failed:\n{}", failures.len(), failures.join("\n"));
}
