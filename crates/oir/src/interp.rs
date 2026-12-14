//! Reference interpreter for OIR.
//!
//! It is the executable definition of OIR semantics: generated machine code must
//! behave exactly like this interpreter (checked by the differential tests).
//! Foreign calls are delegated to a [`Host`], so this crate stays free of FFI.

use crate::*;

/// A scalar runtime value: the bit pattern zero-extended to 64 bits
/// (`F32` values hold their IEEE single-precision bits).
pub type Bits = u64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrapKind {
    DivisionByZero,
    Unreachable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// The program called a foreign `exit`-like function.
    Exit(i32),
    Trap(TrapKind),
    /// Interpreter limitation or host error (never a program behaviour).
    Error(String),
}

/// Outcome of running a program's C `main`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Exit(i32),
    Trap(TrapKind),
}

pub trait Host {
    /// Perform a foreign call. `args` carry their OIR types; for variadic callees,
    /// `args[fixed..]` are the promoted variadic arguments.
    fn call_extern(&mut self, name: &str, args: &[(Ty, Bits)], fixed: usize, mem: &Memory<'_>) -> Result<Option<Bits>, Stop>;
}

/// Read-only view of the program's static data for hosts (C strings).
pub struct Memory<'m> {
    module: &'m Module,
}

const DATA_BASE_SHIFT: u32 = 32;

pub fn data_ptr(d: DataId, offset: u32) -> Bits {
    ((d.0 as u64 + 1) << DATA_BASE_SHIFT) | offset as u64
}

impl Memory<'_> {
    /// Bytes of the NUL-terminated string at `ptr` (without the terminator).
    pub fn read_cstr(&self, ptr: Bits) -> Option<Vec<u8>> {
        let d = (ptr >> DATA_BASE_SHIFT).checked_sub(1)? as usize;
        let off = (ptr & 0xffff_ffff) as usize;
        let bytes = &self.module.data.get(d)?.bytes;
        let rest = bytes.get(off..)?;
        let end = rest.iter().position(|&b| b == 0)?;
        Some(rest[..end].to_vec())
    }
}

pub fn mask(ty: Ty) -> u64 {
    if ty.bits() >= 64 { u64::MAX } else { (1u64 << ty.bits()) - 1 }
}

pub fn sext(v: Bits, ty: Ty) -> i64 {
    let bits = ty.bits();
    if bits >= 64 {
        v as i64
    } else {
        let shift = 64 - bits;
        ((v << shift) as i64) >> shift
    }
}

fn f32_of(v: Bits) -> f32 {
    f32::from_bits(v as u32)
}
fn f64_of(v: Bits) -> f64 {
    f64::from_bits(v)
}
fn float_bits(ty: Ty, x: f64) -> Bits {
    if ty == Ty::F32 { (x as f32).to_bits() as u64 } else { x.to_bits() }
}

pub fn eval_bin(op: BinOp, ty: Ty, a: Bits, b: Bits) -> Result<Bits, TrapKind> {
    let m = mask(ty);
    let bits = ty.bits() as u64;
    Ok(match op {
        BinOp::Add => a.wrapping_add(b) & m,
        BinOp::Sub => a.wrapping_sub(b) & m,
        BinOp::Mul => a.wrapping_mul(b) & m,
        BinOp::And => a & b,
        BinOp::Or => a | b,
        BinOp::Xor => a ^ b,
        BinOp::UDiv | BinOp::URem | BinOp::SDiv | BinOp::SRem if b & m == 0 => {
            return Err(TrapKind::DivisionByZero);
        }
        BinOp::UDiv => a / b,
        BinOp::URem => a % b,
        BinOp::SDiv => {
            let (sa, sb) = (sext(a, ty), sext(b, ty));
            if sb == -1 { sa.wrapping_neg() as u64 & m } else { (sa / sb) as u64 & m }
        }
        BinOp::SRem => {
            let (sa, sb) = (sext(a, ty), sext(b, ty));
            if sb == -1 { 0 } else { (sa % sb) as u64 & m }
        }
        BinOp::Shl => {
            if b >= bits {
                0
            } else {
                (a << b) & m
            }
        }
        BinOp::LShr => {
            if b >= bits {
                0
            } else {
                a >> b
            }
        }
        BinOp::AShr => {
            let sa = sext(a, ty);
            if b >= bits { (if sa < 0 { -1i64 } else { 0 }) as u64 & m } else { (sa >> b) as u64 & m }
        }
        BinOp::FAdd | BinOp::FSub | BinOp::FMul | BinOp::FDiv => {
            if ty == Ty::F32 {
                let (x, y) = (f32_of(a), f32_of(b));
                let r = match op {
                    BinOp::FAdd => x + y,
                    BinOp::FSub => x - y,
                    BinOp::FMul => x * y,
                    _ => x / y,
                };
                r.to_bits() as u64
            } else {
                let (x, y) = (f64_of(a), f64_of(b));
                let r = match op {
                    BinOp::FAdd => x + y,
                    BinOp::FSub => x - y,
                    BinOp::FMul => x * y,
                    _ => x / y,
                };
                r.to_bits()
            }
        }
    })
}

pub fn eval_un(op: UnOp, ty: Ty, a: Bits) -> Bits {
    match op {
        UnOp::Neg => a.wrapping_neg() & mask(ty),
        UnOp::Not => !a & mask(ty),
        UnOp::FNeg => {
            if ty == Ty::F32 {
                a ^ 0x8000_0000
            } else {
                a ^ 0x8000_0000_0000_0000
            }
        }
    }
}

pub fn eval_icmp(cc: IntCC, ty: Ty, a: Bits, b: Bits) -> bool {
    let (sa, sb) = (sext(a, ty), sext(b, ty));
    match cc {
        IntCC::Eq => a == b,
        IntCC::Ne => a != b,
        IntCC::Slt => sa < sb,
        IntCC::Sle => sa <= sb,
        IntCC::Sgt => sa > sb,
        IntCC::Sge => sa >= sb,
        IntCC::Ult => a < b,
        IntCC::Ule => a <= b,
        IntCC::Ugt => a > b,
        IntCC::Uge => a >= b,
    }
}

pub fn eval_fcmp(cc: FloatCC, ty: Ty, a: Bits, b: Bits) -> bool {
    let (x, y) = if ty == Ty::F32 { (f32_of(a) as f64, f32_of(b) as f64) } else { (f64_of(a), f64_of(b)) };
    match cc {
        FloatCC::Eq => x == y,
        FloatCC::Ne => x != y,
        FloatCC::Lt => x < y,
        FloatCC::Le => x <= y,
        FloatCC::Gt => x > y,
        FloatCC::Ge => x >= y,
    }
}

pub fn eval_cast(op: CastOp, from: Ty, to: Ty, a: Bits) -> Bits {
    let fval = || if from == Ty::F32 { f32_of(a) as f64 } else { f64_of(a) };
    match op {
        CastOp::Sext => sext(a, from) as u64 & mask(to),
        CastOp::Zext => a,
        CastOp::Trunc => a & mask(to),
        CastOp::FPromote => (f32_of(a) as f64).to_bits(),
        CastOp::FDemote => (f64_of(a) as f32).to_bits() as u64,
        CastOp::SIntToF => {
            let s = sext(a, from);
            if to == Ty::F32 { (s as f32).to_bits() as u64 } else { (s as f64).to_bits() }
        }
        CastOp::UIntToF => {
            if to == Ty::F32 {
                (a as f32).to_bits() as u64
            } else {
                (a as f64).to_bits()
            }
        }
        // Rust's float→int `as` saturates and maps NaN to 0: exactly AArch64 fcvtzs/fcvtzu.
        // Saturation width: 32 bits for an f32 source and a target of at most 32 bits,
        // otherwise 64 bits (see `CastOp::FToSInt`).
        CastOp::FToSInt if from == Ty::F32 && to.bits() <= 32 => (fval() as i32) as u32 as u64 & mask(to),
        CastOp::FToUInt if from == Ty::F32 && to.bits() <= 32 => (fval() as u32) as u64 & mask(to),
        CastOp::FToSInt => (fval() as i64) as u64 & mask(to),
        CastOp::FToUInt => (fval() as u64) & mask(to),
    }
}

/// Maximum OIR call depth. Deeper recursion is reported as an interpreter limitation
/// (`Stop::Error`), never as a program behaviour: whether a compiled program overflows
/// its 8 MiB native stack depends on the backend's frame sizes.
pub const MAX_DEPTH: usize = 20_000;
/// Stack for a thread running the interpreter: each OIR call is one native `exec` frame
/// (about 2.1 KiB unoptimized, 0.35 KiB optimized; locals and values live on the heap),
/// so `MAX_DEPTH` needs about 43 MiB in the worst (debug) case. Checked by
/// `deepest_recursion_fits_the_stack`; only touched pages become resident.
pub const INTERP_STACK: usize = 128 << 20;

pub struct Interpreter<'m, H: Host> {
    module: &'m Module,
    host: H,
    globals: Vec<Bits>,
    depth: usize,
    /// Number of OIR instructions executed (a deterministic work counter).
    pub steps: u64,
}

impl<'m, H: Host> Interpreter<'m, H> {
    pub fn new(module: &'m crate::verify::Verified, host: H) -> Self {
        let module: &'m Module = module;
        let globals = module.globals.iter().map(|g| g.init).collect();
        Interpreter { module, host, globals, depth: 0, steps: 0 }
    }

    pub fn host_mut(&mut self) -> &mut H {
        &mut self.host
    }

    /// Run the function named `entry` (the C `main`, returning i32) and report how the
    /// program ended. Call this on a thread with a large stack (frames recurse natively).
    pub fn run_main(&mut self, entry: &str) -> Result<Outcome, String> {
        let f = self.module.func_by_name(entry).ok_or_else(|| format!("no entry function `{entry}`"))?;
        let nparams = self.module.funcs[f.index()].sig.params.len();
        match self.call(f, &vec![0; nparams]) {
            Ok(v) => Ok(Outcome::Exit(sext(v.unwrap_or(0), Ty::I32) as i32)),
            Err(Stop::Exit(c)) => Ok(Outcome::Exit(c)),
            Err(Stop::Trap(t)) => Ok(Outcome::Trap(t)),
            Err(Stop::Error(e)) => Err(e),
        }
    }

    pub fn call(&mut self, fid: FuncId, args: &[Bits]) -> Result<Option<Bits>, Stop> {
        if self.depth >= MAX_DEPTH {
            return Err(Stop::Error(format!("call depth exceeds the interpreter's limit of {MAX_DEPTH}")));
        }
        self.depth += 1;
        let r = self.exec(fid, args);
        self.depth -= 1;
        r
    }

    fn exec(&mut self, fid: FuncId, args: &[Bits]) -> Result<Option<Bits>, Stop> {
        let m = self.module;
        let f = &m.funcs[fid.index()];
        let mut locals = vec![0u64; f.locals.len()];
        locals[..args.len()].copy_from_slice(args);
        let mut vals = vec![0u64; f.value_types.len()];
        let mut bb = BlockId(0);
        loop {
            let block = &f.blocks[bb.index()];
            for inst in &block.insts {
                self.steps += 1;
                let r: Option<Bits> = match &inst.kind {
                    InstKind::Iconst { imm, .. } => Some(*imm),
                    InstKind::Fconst { ty, value } => Some(float_bits(*ty, *value)),
                    InstKind::LocalGet(l) => Some(locals[l.index()]),
                    InstKind::LocalSet(l, v) => {
                        locals[l.index()] = vals[v.index()];
                        None
                    }
                    InstKind::GlobalGet(g) => Some(self.globals[g.index()]),
                    InstKind::GlobalSet(g, v) => {
                        self.globals[g.index()] = vals[v.index()];
                        None
                    }
                    InstKind::DataAddr(d) => Some(data_ptr(*d, 0)),
                    InstKind::Bin { op, ty, a, b } => Some(eval_bin(*op, *ty, vals[a.index()], vals[b.index()]).map_err(Stop::Trap)?),
                    InstKind::Un { op, ty, a } => Some(eval_un(*op, *ty, vals[a.index()])),
                    InstKind::Icmp { cc, ty, a, b } => Some(eval_icmp(*cc, *ty, vals[a.index()], vals[b.index()]) as u64),
                    InstKind::Fcmp { cc, ty, a, b } => Some(eval_fcmp(*cc, *ty, vals[a.index()], vals[b.index()]) as u64),
                    InstKind::Cast { op, from, to, a } => Some(eval_cast(*op, *from, *to, vals[a.index()])),
                    InstKind::Call { func, args } => {
                        let a: Vec<Bits> = args.iter().map(|v| vals[v.index()]).collect();
                        self.call(*func, &a)?
                    }
                    InstKind::CallExtern { ext, args, fixed } => {
                        let e = &m.externs[ext.index()];
                        let a: Vec<(Ty, Bits)> = args.iter().map(|v| (f.value_types[v.index()], vals[v.index()])).collect();
                        let mem = Memory { module: m };
                        let r = self.host.call_extern(&e.name, &a, *fixed, &mem)?;
                        // Narrow C results are only defined in their low bits.
                        r.map(|bits| bits & e.sig.ret.map(|p| mask(p.ty)).unwrap_or(u64::MAX))
                    }
                };
                if let (Some(dst), Some(v)) = (inst.result, r) {
                    vals[dst.index()] = v;
                }
            }
            match &block.term {
                Term::Jump(t) => bb = *t,
                Term::Br { cond, then_, else_ } => bb = if vals[cond.index()] != 0 { *then_ } else { *else_ },
                Term::Ret(v) => return Ok(v.map(|v| vals[v.index()])),
                Term::Unreachable => return Err(Stop::Trap(TrapKind::Unreachable)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoHost;
    impl Host for NoHost {
        fn call_extern(&mut self, _: &str, _: &[(Ty, Bits)], _: usize, _: &Memory<'_>) -> Result<Option<Bits>, Stop> {
            Err(Stop::Error("no externs".into()))
        }
    }

    /// `f(n) = n == 0 ? 0 : 1 + f(n - 1)` called as `f(depth)`.
    fn recursion_module(depth: u64) -> crate::verify::Verified {
        let sig = Sig { params: vec![AbiParam::new(Ty::I64)], ret: Some(AbiParam::new(Ty::I64)), cc: CallConv::C };
        let mut b = FuncBuilder::new("f".into(), sig.clone(), Linkage::Local);
        let n = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
        let zero = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 0 }, Ty::I64);
        let c = b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: n, b: zero }, Ty::I8);
        let (base, rec) = (b.new_block(), b.new_block());
        b.terminate(Term::Br { cond: c, then_: base, else_: rec });
        b.switch_to(base);
        let z = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 0 }, Ty::I64);
        b.terminate(Term::Ret(Some(z)));
        b.switch_to(rec);
        let n = b.ins(InstKind::LocalGet(LocalId(0)), Ty::I64);
        let one = b.ins(InstKind::Iconst { ty: Ty::I64, imm: 1 }, Ty::I64);
        let m = b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: n, b: one }, Ty::I64);
        let r = b.call(InstKind::Call { func: FuncId(0), args: vec![m] }, Some(Ty::I64)).unwrap();
        let s = b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: r, b: one }, Ty::I64);
        b.terminate(Term::Ret(Some(s)));
        let f = b.finish();
        let mut main = FuncBuilder::new("main".into(), Sig { params: vec![], ret: Some(AbiParam::new(Ty::I32)), cc: CallConv::C }, Linkage::Export);
        let d = main.ins(InstKind::Iconst { ty: Ty::I64, imm: depth }, Ty::I64);
        let r = main.call(InstKind::Call { func: FuncId(0), args: vec![d] }, Some(Ty::I64)).unwrap();
        let r = main.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: Ty::I32, a: r }, Ty::I32);
        main.terminate(Term::Ret(Some(r)));
        let m = Module { name: "rec".into(), funcs: vec![f, main.finish()], externs: vec![], globals: vec![], data: vec![] };
        crate::verify::verify(m).unwrap()
    }

    #[test]
    fn deepest_recursion_fits_the_stack() {
        let stack = std::env::var("OIR_STACK_PROBE_MIB").ok().and_then(|s| s.parse::<usize>().ok()).map_or(INTERP_STACK, |m| m << 20);
        std::thread::Builder::new()
            .stack_size(stack)
            .spawn(|| {
                // main + f(MAX_DEPTH - 2) .. f(0) is exactly MAX_DEPTH frames.
                let m = recursion_module(MAX_DEPTH as u64 - 2);
                let r = Interpreter::new(&m, NoHost).run_main("main");
                assert_eq!(r, Ok(Outcome::Exit((MAX_DEPTH - 2) as i32)));
                let m = recursion_module(MAX_DEPTH as u64 - 1);
                let r = Interpreter::new(&m, NoHost).run_main("main");
                assert!(matches!(r, Err(ref e) if e.contains("interpreter's limit")), "{r:?}");
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn division_semantics() {
        assert_eq!(eval_bin(BinOp::SDiv, Ty::I32, 0x8000_0000, 0xffff_ffff), Ok(0x8000_0000));
        assert_eq!(eval_bin(BinOp::SRem, Ty::I32, 0x8000_0000, 0xffff_ffff), Ok(0));
        assert_eq!(eval_bin(BinOp::SDiv, Ty::I8, 0xf9, 2), Ok(0xfd)); // -7 / 2 == -3
        assert_eq!(eval_bin(BinOp::UDiv, Ty::I64, 1, 0), Err(TrapKind::DivisionByZero));
    }

    #[test]
    fn shift_semantics() {
        assert_eq!(eval_bin(BinOp::Shl, Ty::I32, 1, 31), Ok(0x8000_0000));
        assert_eq!(eval_bin(BinOp::Shl, Ty::I32, 1, 32), Ok(0));
        assert_eq!(eval_bin(BinOp::AShr, Ty::I32, 0xffff_fff8, 1), Ok(0xffff_fffc));
        assert_eq!(eval_bin(BinOp::AShr, Ty::I32, 0xffff_fff8, 40), Ok(0xffff_ffff));
        assert_eq!(eval_bin(BinOp::LShr, Ty::I8, 0x80, 8), Ok(0));
    }

    #[test]
    fn float_to_int_matches_observed_reference() {
        // i32(1e20) == -1 and i32(-1e20) == 0 with the official compiler at -o:none.
        assert_eq!(eval_cast(CastOp::FToSInt, Ty::F64, Ty::I32, 1e20f64.to_bits()), 0xffff_ffff);
        assert_eq!(eval_cast(CastOp::FToSInt, Ty::F64, Ty::I32, (-1e20f64).to_bits()), 0);
        assert_eq!(eval_cast(CastOp::FToUInt, Ty::F64, Ty::I8, 300f64.to_bits()), 44);
        assert_eq!(eval_cast(CastOp::FToUInt, Ty::F64, Ty::I8, (-5f64).to_bits()), 0);
        assert_eq!(eval_cast(CastOp::FToSInt, Ty::F64, Ty::I32, f64::NAN.to_bits()), 0);
        // f64 4e9 -> i32 is -294967296 (64-bit saturation, then truncation) ...
        assert_eq!(eval_cast(CastOp::FToSInt, Ty::F64, Ty::I32, 4e9f64.to_bits()), (-294967296i32) as u32 as u64);
        // ... but f32 4e9 -> i32 saturates at 32 bits, and -> i8 truncates that.
        let f = 4e9f32.to_bits() as u64; // F32 values are held as their f32 bit pattern
        assert_eq!(eval_cast(CastOp::FToSInt, Ty::F32, Ty::I32, f), 0x7fff_ffff);
        assert_eq!(eval_cast(CastOp::FToSInt, Ty::F32, Ty::I8, f), 0xff);
    }
}
