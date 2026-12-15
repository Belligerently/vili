//! Register allocation under pressure (M3A): more simultaneously live values than
//! allocatable registers, so the Fast mode evicts values to stack slots, including at
//! global loads (whose destination is chosen before the ADRP/LDR relocation pair) and
//! around calls. Compilation succeeding means every relocation passed the backend's
//! target check; execution is verified end to end by `difftest` (corpus program
//! 149_register_pressure, `bench-check pressure`, `oir`).

use codegen_native::{Mode, compile_with_stats};
use oir::*;

fn pressure_module(live: usize) -> verify::Verified {
    let mut m = Module { name: "p".into(), ..Default::default() };
    for k in 0..live {
        m.globals.push(Global { name: format!("g{k}"), ty: Ty::I64, init: k as u64 * 7 + 3 });
    }
    let sig = |n: usize| Sig::simple((0..n).map(|_| AbiParam::new(Ty::I64)).collect(), Some(AbiParam::new(Ty::I64)), CallConv::C);
    // leaf(x) = x * 3
    let mut b = FuncBuilder::new("leaf".into(), sig(1), Linkage::Local);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let k = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 3 }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: x, b: k }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    m.funcs.push(b.finish());
    // f(a): loads every global (all live at once), with a call in the middle, then folds
    // them in reverse order; also keeps `live` floats live.
    let mut b = FuncBuilder::new("f".into(), sig(1), Linkage::Export);
    let a = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let mut vs = vec![a];
    for k in 0..live {
        let g = b.ins(InstKind::GlobalGet(GlobalId(k as u32)), Ty::I64);
        let v = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: g, b: vs[vs.len() - 1] }, Ty::I64);
        vs.push(v);
        if k == live / 2 {
            let c = b.call_func(FuncId(0), &[v], Some(Ty::I64)).unwrap();
            vs.push(c);
        }
    }
    let mut fs = vec![b.ins(InstKind::Cast { op: CastOp::SIntToF, from: Ty::I64, to: Ty::F64, a }, Ty::F64)];
    for k in 0..live {
        let c = b.ins(InstKind::Fconst { ty: Ty::F64, value: k as f64 + 0.5 }, Ty::F64);
        let p = fs[fs.len() - 1];
        fs.push(b.ins(InstKind::Bin { op: BinOp::FMul, ty: Ty::F64, a: p, b: c }, Ty::F64));
    }
    let mut s = *vs.last().unwrap();
    for &v in vs.iter().rev().skip(1) {
        s = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: s, b: v }, Ty::I64);
    }
    let mut t = *fs.last().unwrap();
    for &v in fs.iter().rev().skip(1) {
        t = b.ins(InstKind::Bin { op: BinOp::FAdd, ty: Ty::F64, a: t, b: v }, Ty::F64);
    }
    let ti = b.ins(InstKind::Cast { op: CastOp::FToSInt, from: Ty::F64, to: Ty::I64, a: t }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I64, a: s, b: ti }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    m.funcs.push(b.finish());
    verify::verify(m).expect("valid OIR")
}

#[test]
fn eviction_under_pressure() {
    // 12 live values fit in the registers; 40 do not.
    let (_, low) = compile_with_stats(&pressure_module(12), Mode::Fast).unwrap();
    assert_eq!(low.evictions, 0);
    let m = pressure_module(40);
    let (obj, st) = compile_with_stats(&m, Mode::Fast).unwrap();
    assert!(st.evictions > 0, "expected evictions with 40 live values");
    let (obj2, _) = compile_with_stats(&m, Mode::Fast).unwrap();
    assert_eq!(obj, obj2, "deterministic");
    let (_, base) = compile_with_stats(&m, Mode::Baseline).unwrap();
    assert_eq!(base.evictions, 0, "the baseline mode never evicts");
}
