//! Self-contained backend checks that need no external tools: compilation of a module that
//! uses every OIR instruction kind succeeds in both register modes, is deterministic (the
//! same bytes on every run, a prerequisite for caching and incremental builds), and yields
//! a 64-bit arm64 Mach-O object with compact unwind entries. Execution correctness is
//! tested end to end by `difftest` (corpus, gen, abi, oir, unwind).

use codegen_native::{Mode, compile};
use oir::*;

fn module() -> verify::Verified {
    let mut m = Module { name: "t".into(), ..Default::default() };
    m.externs.push(Extern {
        name: "printf".into(),
        sig: Sig { params: vec![AbiParam::new(Ty::Ptr)], ret: Some(AbiParam::new(Ty::I32)), cc: CallConv::C },
        variadic: true,
    });
    m.globals.push(Global { name: "g".into(), ty: Ty::I16, init: 7 });
    m.data.push(Data { name: "fmt".into(), bytes: b"%d %f\n\0".to_vec() });

    // f(a: i8 sext, b: f32, 10 more i64 params on the stack, ctx) -> i16 sext
    let mut params = vec![AbiParam { ty: Ty::I8, ext: Ext::Sext }, AbiParam::new(Ty::F32)];
    params.extend((0..10).map(|_| AbiParam::new(Ty::I64)));
    params.push(AbiParam::new(Ty::Ptr));
    let sig = Sig { params, ret: Some(AbiParam { ty: Ty::I16, ext: Ext::Sext }), cc: CallConv::Odin };
    let mut b = FuncBuilder::new("f".into(), sig, Linkage::Local);
    let acc = b.new_local(Ty::I64);
    let i = b.new_local(Ty::I32);
    let (head, body, exit) = (b.new_block(), b.new_block(), b.new_block());
    let z = b.ins(InstKind::Iconst { ty: Ty::I32, imm: 0 }, Ty::I32);
    b.ins_void(InstKind::LocalSet(i, z));
    b.terminate(Term::Jump(head));
    b.switch_to(head);
    let iv = b.ins(InstKind::LocalGet(i), Ty::I32);
    let n = b.ins(InstKind::Iconst { ty: Ty::I32, imm: 10 }, Ty::I32);
    let c = b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I32, a: iv, b: n }, Ty::I8);
    b.terminate(Term::Br { cond: c, then_: body, else_: exit });
    b.switch_to(body);
    let a = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I8);
    let a64 = b.ins(InstKind::Cast { op: CastOp::Sext, from: Ty::I8, to: Ty::I64, a }, Ty::I64);
    let s = b.ins(InstKind::LocalGet(LocalId(11)), Ty::I64);
    let q = b.ins(InstKind::Bin { op: BinOp::SDiv, ty: Ty::I64, a: s, b: a64 }, Ty::I64);
    let sh = b.ins(InstKind::Bin { op: BinOp::AShr, ty: Ty::I64, a: q, b: a }, Ty::I64);
    let ac = b.ins(InstKind::LocalGet(acc), Ty::I64);
    let sum = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: ac, b: sh }, Ty::I64);
    b.ins_void(InstKind::LocalSet(acc, sum));
    let f = b.ins(InstKind::LocalGet(LocalId(1)), Ty::F32);
    let fd = b.ins(InstKind::Cast { op: CastOp::FPromote, from: Ty::F32, to: Ty::F64, a: f }, Ty::F64);
    let k = b.ins(InstKind::Fconst { ty: Ty::F64, value: 0.1 }, Ty::F64);
    let fm = b.ins(InstKind::Bin { op: BinOp::FMul, ty: Ty::F64, a: fd, b: k }, Ty::F64);
    let fmt = b.ins(InstKind::DataAddr(DataId(0)), Ty::Ptr);
    let iv2 = b.ins(InstKind::LocalGet(i), Ty::I32);
    b.call(InstKind::CallExtern { ext: ExternId(0), args: vec![fmt, iv2, fm], fixed: 1 }, Some(Ty::I32));
    let g = b.ins(InstKind::GlobalGet(GlobalId(0)), Ty::I16);
    let one = b.ins(InstKind::Iconst { ty: Ty::I16, imm: 1 }, Ty::I16);
    let g2 = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I16, a: g, b: one }, Ty::I16);
    b.ins_void(InstKind::GlobalSet(GlobalId(0), g2));
    let iv3 = b.ins(InstKind::LocalGet(i), Ty::I32);
    let one32 = b.ins(InstKind::Iconst { ty: Ty::I32, imm: 1 }, Ty::I32);
    let nx = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I32, a: iv3, b: one32 }, Ty::I32);
    b.ins_void(InstKind::LocalSet(i, nx));
    b.terminate(Term::Jump(head));
    b.switch_to(exit);
    let r = b.ins(InstKind::LocalGet(acc), Ty::I64);
    let r16 = b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: Ty::I16, a: r }, Ty::I16);
    b.terminate(Term::Ret(Some(r16)));
    m.funcs.push(b.finish());

    let mut b = FuncBuilder::new("main".into(), Sig { params: vec![], ret: Some(AbiParam::new(Ty::I32)), cc: CallConv::C }, Linkage::Export);
    let mut args = vec![b.ins(InstKind::Iconst { ty: Ty::I8, imm: 0xfd }, Ty::I8), b.ins(InstKind::Fconst { ty: Ty::F32, value: 2.5 }, Ty::F32)];
    for k in 0..10 {
        args.push(b.ins(InstKind::Iconst { ty: Ty::I64, imm: 1000 + k }, Ty::I64));
    }
    args.push(b.ins(InstKind::Iconst { ty: Ty::Ptr, imm: 0 }, Ty::Ptr));
    let r = b.call(InstKind::Call { func: FuncId(0), args }, Some(Ty::I16)).unwrap();
    let r32 = b.ins(InstKind::Cast { op: CastOp::Sext, from: Ty::I16, to: Ty::I32, a: r }, Ty::I32);
    b.terminate(Term::Ret(Some(r32)));
    m.funcs.push(b.finish());
    verify::verify(m).expect("test module verifies")
}

#[test]
fn deterministic_macho_objects_in_both_modes() {
    let m = module();
    for mode in [Mode::Fast, Mode::Baseline] {
        let a = compile(&m, mode).expect("compiles");
        let b = compile(&m, mode).expect("compiles");
        assert_eq!(a, b, "{mode:?}: output must be deterministic");
        assert_eq!(&a[..4], &[0xcf, 0xfa, 0xed, 0xfe], "MH_MAGIC_64");
        assert_eq!(u32::from_le_bytes(a[4..8].try_into().unwrap()), 0x0100_000c, "CPU_TYPE_ARM64");
        assert!(a.windows(16).any(|w| w == b"__compact_unwind"), "compact unwind section present");
    }
    assert_ne!(compile(&m, Mode::Fast).unwrap(), compile(&m, Mode::Baseline).unwrap());
}
