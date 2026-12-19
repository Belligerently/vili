//! Size limits of the native backend (M3A): large stack frames, the 16 MiB frame limit,
//! and conditional branches beyond the ±1 MiB `b.cond` range. Beyond the frame limit the
//! backend fails with an error; out-of-range conditional branches are relaxed (M6). It
//! never emits a wrongly encoded frame or branch. M6 adds stack probing, large outgoing
//! argument areas and register-assignment regressions. Execution of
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
    // Read in another block, so Fast mode's block-local cleanup (M6) cannot forward the
    // values and the locals keep their stack homes.
    let next = b.new_block();
    b.terminate(Term::Jump(next));
    b.switch_to(next);
    let a = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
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
    let p = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let mut s = p;
    for k in 0..n {
        // Operands that Fast mode's cleanup (M6) cannot fold (`s ^ s` would be 0).
        let (op, y) = if k % 2 == 0 { (BinOp::Add, s) } else { (BinOp::Xor, p) };
        s = b.ins(InstKind::Bin { op, ty: Ty::I64, a: s, b: y }, Ty::I64);
    }
    b.terminate(Term::Ret(Some(s)));
    b.switch_to(far);
    let a = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    b.terminate(Term::Ret(Some(a)));
    b.finish()
}

#[test]
fn conditional_branch_range() {
    // ~200k instructions (0.8 MiB): in range. ~300k (1.2 MiB): out of `b.cond` range, so
    // (M6) the function is compiled again with the far-branch layout (it used to be an
    // error). Execution of a relaxed function is checked by `far_branch_runs` below and
    // by running the corpus with VILI_NATIVE_FAR_BRANCHES=1.
    let near = compile(&module(far_branch(200_000)), Mode::Fast).expect("in range");
    let far = compile(&module(far_branch(300_000)), Mode::Fast).expect("relaxed");
    assert!(far.len() > near.len() + 4 * 90_000, "the 300k-instruction function is really compiled: {} vs {}", far.len(), near.len());
    compile(&module(far_branch(300_000)), Mode::Baseline).expect("relaxed (baseline)");
}

/// Link `f` (exported as `_f`) with a C driver that prints `f(arg)`; run it.
fn run_c(obj: &[u8], arg: i64, tag: &str) -> String {
    let dir = std::env::temp_dir().join(format!("vili-limits-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (o, c, exe) = (dir.join("f.o"), dir.join("main.c"), dir.join("a.out"));
    std::fs::write(&o, obj).unwrap();
    std::fs::write(&c, format!("#include <stdio.h>\nlong long f(long long);\nint main(void) {{ printf(\"%lld\\n\", f({arg})); return 0; }}\n")).unwrap();
    let st = std::process::Command::new("clang").args(["-arch", "arm64"]).arg(&c).arg(&o).arg("-o").arg(&exe).status().expect("clang");
    assert!(st.success(), "link");
    let out = std::process::Command::new(&exe).output().expect("run");
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn far_branch_runs() {
    // Both directions of the relaxed conditional branch, against the interpreter.
    let m = module(far_branch(300_000));
    for mode in [Mode::Fast, Mode::Baseline] {
        let obj = compile(&m, mode).expect("relaxed");
        for arg in [0i64, 5] {
            let want = interp::Interpreter::new(&m, NoHost).call(FuncId(0), &[arg as u64]).unwrap().unwrap() as i64;
            assert_eq!(run_c(&obj, arg, &format!("{mode:?}{arg}")).trim(), want.to_string(), "{mode:?} f({arg})");
        }
    }
}

struct NoHost;
impl interp::Host for NoHost {
    fn call_extern(&mut self, _: &str, _: &[(Ty, interp::Bits)], _: usize, _: &interp::Memory<'_>) -> Result<Option<interp::Bits>, interp::Stop> {
        Err(interp::Stop::Error("no externs".into()))
    }
}

/// Link `f` with a C driver that calls `f(7)` on a thread with a `stack`-byte stack.
fn run_on_thread(obj: &[u8], stack: usize, tag: &str) -> std::process::Output {
    let dir = std::env::temp_dir().join(format!("vili-limits-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (o, c, exe) = (dir.join("f.o"), dir.join("main.c"), dir.join("a.out"));
    std::fs::write(&o, obj).unwrap();
    std::fs::write(
        &c,
        format!(
            "#include <stdio.h>\n#include <pthread.h>\nlong long f(long long);\n\
             static void *run(void *p) {{ (void)p; printf(\"%lld\\n\", f(7)); return 0; }}\n\
             int main(void) {{ pthread_attr_t a; pthread_attr_init(&a); pthread_attr_setstacksize(&a, {stack}); \
             pthread_t t; pthread_create(&t, &a, run, 0); pthread_join(t, 0); return 0; }}\n"
        ),
    )
    .unwrap();
    let st = std::process::Command::new("clang").args(["-arch", "arm64"]).arg(&c).arg(&o).arg("-o").arg(&exe).status().expect("clang");
    assert!(st.success(), "link");
    std::process::Command::new(&exe).output().expect("run")
}

#[test]
fn large_frames_are_probed() {
    // A ~1 MiB frame (M6): on an 8 MiB stack it runs; on a 64 KiB thread stack the
    // prologue's page-by-page probe must fault on the guard page (a signal), never step
    // over it into other memory.
    let m = module(many_locals(131_000));
    for mode in [Mode::Fast, Mode::Baseline] {
        let obj = compile(&m, mode).unwrap();
        let ok = run_on_thread(&obj, 8 << 20, &format!("big{mode:?}"));
        assert!(ok.status.success(), "{mode:?}: 8 MiB stack");
        assert_eq!(String::from_utf8_lossy(&ok.stdout).trim(), "7", "{mode:?}");
        let small = run_on_thread(&obj, 64 << 10, &format!("small{mode:?}"));
        use std::os::unix::process::ExitStatusExt;
        assert!(small.status.signal().is_some(), "{mode:?}: 64 KiB stack must fault, got {:?}", small.status);
    }
}

/// `callee(a0..a{n-1}) = a0*1 + a{n/2}*3 + a{n-1}*5`, called by `f(x)` with `a_k = x + k`.
fn many_args(n: usize) -> Module {
    let mut m = Module { name: "a".into(), ..Default::default() };
    let sig_n = Sig::simple((0..n).map(|_| AbiParam::new(Ty::I64)).collect(), Some(AbiParam::new(Ty::I64)), CallConv::C);
    let mut b = FuncBuilder::new("callee".into(), sig_n, Linkage::Local);
    let mut acc = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 0 }, Ty::I64);
    for (k, w) in [(0, 1u64), (n / 2, 3), (n - 1, 5)] {
        let v = b.ins(InstKind::LocalGet(LocalId(k as u32)), Ty::I64);
        let c = b.ins(InstKind::Iconst { ty: Ty::I64, imm: w }, Ty::I64);
        let p = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: v, b: c }, Ty::I64);
        acc = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: acc, b: p }, Ty::I64);
    }
    b.terminate(Term::Ret(Some(acc)));
    m.funcs.push(b.finish());
    let mut b = FuncBuilder::new("f".into(), sig(), Linkage::Export);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let args: Vec<ValueId> = (0..n)
        .map(|k| {
            let c = b.ins(InstKind::Iconst { ty: Ty::I64, imm: k as u64 }, Ty::I64);
            b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: x, b: c }, Ty::I64)
        })
        .collect();
    let r = b.call_func(FuncId(0), &args, Some(Ty::I64)).unwrap();
    b.terminate(Term::Ret(Some(r)));
    m.funcs.push(b.finish());
    m
}

#[test]
fn large_stack_argument_areas() {
    // 600 arguments (a ~4.7 KiB outgoing area) and 5000 (~40 KiB: incoming offsets beyond
    // the scaled 12-bit `ldr` range). Result against the interpreter.
    for n in [600usize, 5000] {
        let m = verify::verify(many_args(n)).expect("valid");
        let want = interp::Interpreter::new(&m, NoHost).call(FuncId(1), &[7]).unwrap().unwrap() as i64;
        for mode in [Mode::Fast, Mode::Baseline] {
            let obj = compile(&m, mode).unwrap_or_else(|e| panic!("{n} args, {mode:?}: {e}"));
            assert_eq!(run_c(&obj, 7, &format!("args{n}{mode:?}")).trim(), want.to_string(), "{n} args, {mode:?}");
        }
    }
}

/// M6 regression: a local not live across any call may take a caller-saved home, but a
/// value read from it that is still used after a call must not stay in that register.
/// `clob(y)` uses x9.. for its own locals; `f(x)` keeps `v = l1` across the call.
#[test]
fn caller_saved_homes_do_not_hold_values_across_calls() {
    let mut m = Module { name: "c".into(), ..Default::default() };
    let mut b = FuncBuilder::new("clob".into(), sig(), Linkage::Local);
    let (l1, l2) = (b.new_local(Ty::I64), b.new_local(Ty::I64));
    let y = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let k = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 1000 }, Ty::I64);
    let p = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: y, b: k }, Ty::I64);
    b.ins_void(InstKind::LocalSet(l1, p));
    b.ins_void(InstKind::LocalSet(l2, k));
    let nx = b.new_block();
    b.terminate(Term::Jump(nx));
    b.switch_to(nx);
    let a = b.ins(InstKind::LocalGet(l1), Ty::I64);
    let c = b.ins(InstKind::LocalGet(l2), Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a, b: c }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    m.funcs.push(b.finish());
    let mut b = FuncBuilder::new("f".into(), sig(), Linkage::Export);
    let l1 = b.new_local(Ty::I64);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let three = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 3 }, Ty::I64);
    let x3 = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: x, b: three }, Ty::I64);
    b.ins_void(InstKind::LocalSet(l1, x3));
    let nx = b.new_block();
    b.terminate(Term::Jump(nx));
    b.switch_to(nx);
    let v = b.ins(InstKind::LocalGet(l1), Ty::I64);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let c = b.call_func(FuncId(0), &[x], Some(Ty::I64)).unwrap();
    let r = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: v, b: c }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    m.funcs.push(b.finish());
    let m = verify::verify(m).expect("valid");
    let want = interp::Interpreter::new(&m, NoHost).call(FuncId(1), &[7]).unwrap().unwrap() as i64;
    for mode in [Mode::Fast, Mode::Baseline] {
        let obj = compile(&m, mode).unwrap();
        assert_eq!(run_c(&obj, 7, &format!("cs{mode:?}")).trim(), want.to_string(), "{mode:?}");
    }
}

/// M6 audit regression: in a block that ends in `unreachable`, only the last call (with
/// no local read after it) is cold. `f(x)` has no other calls, so it is a leaf apart
/// from that block, where `clob(5)` returns, clobbering x9.., and `exit(l1)` then reads
/// `l1` again. The process must exit with status 3*x (21 for x = 7).
#[test]
fn a_returning_call_before_a_diverging_one_is_not_cold() {
    let mut m = Module { name: "d".into(), ..Default::default() };
    m.externs.push(Extern { name: "exit".into(), sig: Sig::simple(vec![AbiParam::new(Ty::I32)], None, CallConv::C), variadic: false });
    let mut b = FuncBuilder::new("clob".into(), sig(), Linkage::Local);
    let (l1, l2, l3) = (b.new_local(Ty::I64), b.new_local(Ty::I64), b.new_local(Ty::I64));
    let y = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let k = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 1000 }, Ty::I64);
    let p = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: y, b: k }, Ty::I64);
    for l in [l1, l2, l3] {
        b.ins_void(InstKind::LocalSet(l, p));
    }
    let nx = b.new_block();
    b.terminate(Term::Jump(nx));
    b.switch_to(nx);
    let (a, c, d) = (b.ins(InstKind::LocalGet(l1), Ty::I64), b.ins(InstKind::LocalGet(l2), Ty::I64), b.ins(InstKind::LocalGet(l3), Ty::I64));
    let r = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a, b: c }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: r, b: d }, Ty::I64);
    b.terminate(Term::Ret(Some(r)));
    m.funcs.push(b.finish());

    let mut b = FuncBuilder::new("f".into(), sig(), Linkage::Export);
    let l1 = b.new_local(Ty::I64);
    let (die, out) = (b.new_block(), b.new_block());
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let three = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 3 }, Ty::I64);
    let x3 = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: x, b: three }, Ty::I64);
    b.ins_void(InstKind::LocalSet(l1, x3));
    let z = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 0 }, Ty::I64);
    let c = b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::I64, a: x, b: z }, Ty::I8);
    b.terminate(Term::Br { cond: c, then_: die, else_: out });
    b.switch_to(die);
    // clob's own homes (x9..) get 5 and 5000: different from l1's 21.
    let five = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 5 }, Ty::I64);
    b.call_func(FuncId(0), &[five], Some(Ty::I64));
    let v = b.ins(InstKind::LocalGet(l1), Ty::I64);
    let v32 = b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: Ty::I32, a: v }, Ty::I32);
    b.call_extern(ExternId(0), &[v32], 1, None);
    b.terminate(Term::Unreachable);
    b.switch_to(out);
    let v = b.ins(InstKind::LocalGet(l1), Ty::I64);
    b.terminate(Term::Ret(Some(v)));
    m.funcs.push(b.finish());
    let m = verify::verify(m).expect("valid");
    let dir = std::env::temp_dir().join(format!("vili-limits-{}-cold", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for mode in [Mode::Fast, Mode::Baseline] {
        let obj = compile(&m, mode).unwrap();
        let (o, c, exe) = (dir.join(format!("f{mode:?}.o")), dir.join("main.c"), dir.join(format!("a{mode:?}.out")));
        std::fs::write(&o, obj).unwrap();
        std::fs::write(&c, "long long f(long long);\nint main(void) { return (int)f(7) == 21 ? 100 : 101; }\n").unwrap();
        let st = std::process::Command::new("clang").args(["-arch", "arm64"]).arg(&c).arg(&o).arg("-o").arg(&exe).status().expect("clang");
        assert!(st.success(), "link");
        let out = std::process::Command::new(&exe).output().expect("run");
        assert_eq!(out.status.code(), Some(21), "{mode:?}: f(7) must call exit(21)");
    }
}

/// M6.5: home sharing between locals must follow the code generator's live ranges, not
/// only the reads and writes. More locals than home registers turn sharing on; the locals
/// created first take registers first and later ones may share them. Two patterns would be
/// miscompiled by plain liveness (both act on register homes; the second is pinned down by
/// `shared_homes_respect_coalescing`):
/// * alias: `v = get a` names `a`'s home until `v`'s last use, after `set b`; `a` is dead
///   after the get, but `b` must not share its home;
/// * coalescing: `w` (only used by `set c, w`) is computed straight into `c`'s home before
///   `get a2` reads `a2`; `a2` and `c` must not share a home.
///
/// `b` and `c` are read only in a later block, so the block-local cleanup keeps them.
#[test]
fn shared_homes_respect_aliases() {
    let mut b = FuncBuilder::new("f".into(), sig(), Linkage::Export);
    let (a, bl, a2, c) = (b.new_local(Ty::I64), b.new_local(Ty::I64), b.new_local(Ty::I64), b.new_local(Ty::I64));
    let long: Vec<LocalId> = (0..10).map(|_| b.new_local(Ty::I64)).collect();
    let res = b.new_local(Ty::I64);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let one = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 1 }, Ty::I64);
    let x1 = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: x, b: one }, Ty::I64);
    b.ins_void(InstKind::LocalSet(a, x1));
    let x2 = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: x, b: x }, Ty::I64);
    b.ins_void(InstKind::LocalSet(a2, x2));
    for (i, &l) in long.iter().enumerate() {
        let k = b.ins(InstKind::Iconst { ty: Ty::I64, imm: i as u64 + 3 }, Ty::I64);
        let v = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: x, b: k }, Ty::I64);
        b.ins_void(InstKind::LocalSet(l, v));
    }
    let b1 = b.new_block();
    b.terminate(Term::Jump(b1));
    b.switch_to(b1);
    // Alias: v (a's home) is used after `set b`.
    let v = b.ins(InstKind::LocalGet(a), Ty::I64);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let k = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 100 }, Ty::I64);
    let w = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: x, b: k }, Ty::I64);
    b.ins_void(InstKind::LocalSet(bl, w));
    let k3 = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 3 }, Ty::I64);
    let r = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: v, b: k3 }, Ty::I64);
    // Coalescing: w2 goes to c's home before a2 is read.
    let k7 = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 7 }, Ty::I64);
    let w2 = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: x, b: k7 }, Ty::I64);
    let y = b.ins(InstKind::LocalGet(a2), Ty::I64);
    let z = b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I64, a: y, b: r }, Ty::I64);
    b.ins_void(InstKind::LocalSet(c, w2));
    b.ins_void(InstKind::LocalSet(res, z));
    let b2 = b.new_block();
    b.terminate(Term::Jump(b2));
    b.switch_to(b2);
    let z = b.ins(InstKind::LocalGet(res), Ty::I64);
    let bv = b.ins(InstKind::LocalGet(bl), Ty::I64);
    let mut s = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: z, b: bv }, Ty::I64);
    let cv = b.ins(InstKind::LocalGet(c), Ty::I64);
    s = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: s, b: cv }, Ty::I64);
    for &l in &long {
        let v = b.ins(InstKind::LocalGet(l), Ty::I64);
        s = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: s, b: v }, Ty::I64);
    }
    b.terminate(Term::Ret(Some(s)));
    let m = module(b.finish());
    for arg in [5i64, -9] {
        let want = interp::Interpreter::new(&m, NoHost).call(FuncId(0), &[arg as u64]).unwrap().unwrap() as i64;
        for mode in [Mode::Fast, Mode::Baseline] {
            let obj = compile(&m, mode).unwrap();
            assert_eq!(run_c(&obj, arg, &format!("share{mode:?}{arg}")).trim(), want.to_string(), "{mode:?} f({arg})");
        }
    }
}

/// M6.5: the coalescing pattern of `shared_homes_respect_aliases`, alone (there the greedy
/// assignment pairs `c` with another local, so only the alias is tested). The
/// parameter stays live to the end, so `a2`'s register is the only home `c` could share;
/// `w` is computed into `c`'s home before `a2` is read, so they must not share it.
#[test]
fn shared_homes_respect_coalescing() {
    let mut b = FuncBuilder::new("f".into(), sig(), Linkage::Export);
    let (a2, c) = (b.new_local(Ty::I64), b.new_local(Ty::I64));
    let long: Vec<LocalId> = (0..10).map(|_| b.new_local(Ty::I64)).collect();
    let res = b.new_local(Ty::I64);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let x2 = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: x, b: x }, Ty::I64);
    b.ins_void(InstKind::LocalSet(a2, x2));
    for (i, &l) in long.iter().enumerate() {
        let k = b.ins(InstKind::Iconst { ty: Ty::I64, imm: i as u64 + 3 }, Ty::I64);
        let v = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: x, b: k }, Ty::I64);
        b.ins_void(InstKind::LocalSet(l, v));
    }
    let b1 = b.new_block();
    b.terminate(Term::Jump(b1));
    b.switch_to(b1);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    let k7 = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 7 }, Ty::I64);
    let w = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: x, b: k7 }, Ty::I64);
    let y = b.ins(InstKind::LocalGet(a2), Ty::I64);
    let k5 = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 5 }, Ty::I64);
    let z = b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I64, a: y, b: k5 }, Ty::I64);
    b.ins_void(InstKind::LocalSet(c, w));
    b.ins_void(InstKind::LocalSet(res, z));
    let b2 = b.new_block();
    b.terminate(Term::Jump(b2));
    b.switch_to(b2);
    let z = b.ins(InstKind::LocalGet(res), Ty::I64);
    let cv = b.ins(InstKind::LocalGet(c), Ty::I64);
    let mut s = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: z, b: cv }, Ty::I64);
    let x = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    s = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: s, b: x }, Ty::I64);
    for &l in &long {
        let v = b.ins(InstKind::LocalGet(l), Ty::I64);
        s = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: s, b: v }, Ty::I64);
    }
    b.terminate(Term::Ret(Some(s)));
    let m = module(b.finish());
    for arg in [5i64, -9] {
        let want = interp::Interpreter::new(&m, NoHost).call(FuncId(0), &[arg as u64]).unwrap().unwrap() as i64;
        for mode in [Mode::Fast, Mode::Baseline] {
            let obj = compile(&m, mode).unwrap();
            assert_eq!(run_c(&obj, arg, &format!("coal{mode:?}{arg}")).trim(), want.to_string(), "{mode:?} f({arg})");
        }
    }
}

/// M6.5 final-audit regression: a coalescing candidate `v` for `LocalSet(l, v)` defined
/// before a read of `l`'s old value. Codegen does not coalesce then (the old value is
/// still needed), so `l` stays live above `v`'s definition; the interference walk first
/// treated it as dead there, which let `p` (written and dead before `v`) share `l`'s home
/// and overwrite the parameter. The call keeps Fast mode's cleanup from forwarding `p`;
/// twelve long-lived locals create register pressure, so homes are shared.
#[test]
fn shared_homes_keep_a_local_read_after_its_coalescing_candidate() {
    let mut m = Module { name: "s".into(), ..Default::default() };
    let mut b = FuncBuilder::new("id".into(), sig(), Linkage::Local);
    let y = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
    b.terminate(Term::Ret(Some(y)));
    m.funcs.push(b.finish());
    let mut b = FuncBuilder::new("f".into(), sig(), Linkage::Export);
    let l = LocalId(0);
    let (p, res, out) = (b.new_local(Ty::I64), b.new_local(Ty::I64), b.new_local(Ty::I64));
    let long: Vec<LocalId> = (0..12).map(|_| b.new_local(Ty::I64)).collect();
    let x = b.ins(InstKind::LocalGet(l), Ty::I64);
    for (i, &lg) in long.iter().enumerate() {
        let k = b.ins(InstKind::Iconst { ty: Ty::I64, imm: i as u64 + 3 }, Ty::I64);
        let v = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: x, b: k }, Ty::I64);
        b.ins_void(InstKind::LocalSet(lg, v));
    }
    let b1 = b.new_block();
    b.terminate(Term::Jump(b1));
    b.switch_to(b1);
    let g0 = b.ins(InstKind::LocalGet(long[0]), Ty::I64);
    let k5 = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 5 }, Ty::I64);
    let k = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: g0, b: k5 }, Ty::I64);
    b.ins_void(InstKind::LocalSet(p, k));
    let c = b.call_func(FuncId(0), &[g0], Some(Ty::I64)).unwrap();
    let yp = b.ins(InstKind::LocalGet(p), Ty::I64);
    let z = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: yp, b: c }, Ty::I64);
    b.ins_void(InstKind::LocalSet(res, z));
    let g1 = b.ins(InstKind::LocalGet(long[1]), Ty::I64);
    let k7 = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 7 }, Ty::I64);
    let v = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: g1, b: k7 }, Ty::I64);
    let old = b.ins(InstKind::LocalGet(l), Ty::I64);
    b.ins_void(InstKind::LocalSet(l, v));
    let k1 = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 1000 }, Ty::I64);
    let t = b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: old, b: k1 }, Ty::I64);
    b.ins_void(InstKind::LocalSet(out, t));
    let b2 = b.new_block();
    b.terminate(Term::Jump(b2));
    b.switch_to(b2);
    let mut s = b.ins(InstKind::LocalGet(out), Ty::I64);
    for lg in [res, l].into_iter().chain(long.iter().copied()) {
        let v = b.ins(InstKind::LocalGet(lg), Ty::I64);
        s = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: s, b: v }, Ty::I64);
    }
    b.terminate(Term::Ret(Some(s)));
    m.funcs.push(b.finish());
    let m = verify::verify(m).expect("valid");
    for arg in [5i64, -9] {
        let want = interp::Interpreter::new(&m, NoHost).call(FuncId(1), &[arg as u64]).unwrap().unwrap() as i64;
        for mode in [Mode::Fast, Mode::Baseline] {
            let obj = compile(&m, mode).unwrap();
            assert_eq!(run_c(&obj, arg, &format!("rd{mode:?}{arg}")).trim(), want.to_string(), "{mode:?} f({arg})");
        }
    }
}
