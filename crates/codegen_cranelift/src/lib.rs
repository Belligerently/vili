//! TEMPORARY prototyping backend (decision D2a): OIR → Cranelift → arm64 Mach-O object.
//!
//! This crate is the only place that knows about Cranelift. It can be deleted (and the
//! `cranelift` feature of `vili` disabled) without touching OIR or the frontend.
//!
//! OIR semantics that Cranelift does not provide directly are expanded here:
//! * integer division/remainder: a zero divisor executes `brk` (SIGTRAP, like the
//!   official compiler's `llvm.trap`), `MIN / -1 == MIN` and `MIN % -1 == 0`;
//! * shifts: amounts >= the bit width give 0 (or the sign fill for `ashr`) instead of
//!   Cranelift's modulo-width behaviour;
//! * float→int: saturating conversion at the width OIR specifies, then truncation;
//! * memory (M3B): stack slots are explicit Cranelift stack slots; loads and stores use
//!   plain `MemFlags` (no alignment or non-trapping assumption); copies and zeroing up to
//!   128 bytes are inline 8/4/2/1-byte accesses (all loads before the stores), larger ones
//!   call `memmove`/`memset`; failed bounds checks execute `brk` like division by zero;
//! * C variadic calls: Cranelift has no varargs, so the call uses a padded signature in
//!   which dummy arguments fill x0–x7 and v0–v7, forcing every variadic argument onto
//!   the stack in 8-byte slots, which is where Apple arm64 passes variadic arguments.

use cranelift_codegen::Context;
use cranelift_codegen::ir::condcodes::{FloatCC as CFloatCC, IntCC as CIntCC};
use cranelift_codegen::ir::{
    self, AbiParam as CAbiParam, ArgumentExtension, ArgumentPurpose, Block, InstBuilder, MemFlagsData, StackSlotData, StackSlotKind, TrapCode, Type, Value,
    types,
};
use cranelift_codegen::isa::{self, CallConv as CCallConv};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_module::{DataDescription, DataId, FuncId, Linkage as CLinkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use oir::{BinOp, CastOp, Ext, FloatCC, InstKind, IntCC, Lanes, Linkage, RmwOp, Term, Ty, UnOp, VecCC, VecOp, VecUn};

pub const TRIPLE: &str = "aarch64-apple-darwin";

/// Compile a verified OIR module to the bytes of a Mach-O relocatable object.
pub fn compile(m: &oir::verify::Verified) -> Result<Vec<u8>, String> {
    compile_with_stats(m).map(|(obj, _)| obj)
}

/// Phase timings of one compilation (for benchmarks; same meaning as in `codegen_native`
/// where the phases correspond).
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    /// ISA construction and symbol declarations.
    pub setup_ns: u64,
    /// OIR -> Cranelift IR translation (`cranelift_frontend`).
    pub translate_ns: u64,
    /// `define_function`: legalization, lowering, register allocation (regalloc2),
    /// emission, branch relaxation.
    pub codegen_ns: u64,
    /// `finish().emit()`: Mach-O serialization by `cranelift_object` / `object`.
    pub object_ns: u64,
}

/// [`compile`], also returning [`Stats`].
pub fn compile_with_stats(m: &oir::verify::Verified) -> Result<(Vec<u8>, Stats), String> {
    let m: &oir::Module = m;
    let t_start = std::time::Instant::now();
    let mut st = Stats::default();
    let mut flags = settings::builder();
    flags.set("opt_level", "none").map_err(|e| e.to_string())?;
    flags.set("is_pic", "true").map_err(|e| e.to_string())?;
    // Thread-local statics are Mach-O thread-local variables (M4).
    flags.set("tls_model", "macho").map_err(|e| e.to_string())?;
    // Apple arm64 ABI: x29 always addresses a valid frame record; keeps lldb backtraces
    // complete without unwind tables.
    flags.set("preserve_frame_pointers", "true").map_err(|e| e.to_string())?;
    flags.set("enable_verifier", if cfg!(debug_assertions) { "true" } else { "false" }).map_err(|e| e.to_string())?;
    let triple: target_lexicon::Triple = TRIPLE.parse().map_err(|e| format!("{e:?}"))?;
    let mut ib = isa::lookup(triple).map_err(|e| e.to_string())?;
    // Apple M1 and later implement the ARMv8.1 LSE atomics (M7): single-instruction
    // read-modify-writes instead of load/store-exclusive loops.
    ib.set("has_lse", "true").map_err(|e| e.to_string())?;
    let isa = ib.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())?;
    let builder = ObjectBuilder::new(isa, m.name.clone(), cranelift_module::default_libcall_names()).map_err(|e| e.to_string())?;
    let mut module = ObjectModule::new(builder);
    let cc = CCallConv::AppleAarch64;

    // Declarations, in OIR order (deterministic output).
    let mut funcs = Vec::new();
    for f in &m.funcs {
        let sig = signature(&f.sig, cc);
        let linkage = match f.linkage {
            Linkage::Local => CLinkage::Local,
            Linkage::Export => CLinkage::Export,
        };
        funcs.push(module.declare_function(&f.name, linkage, &sig).map_err(|e| e.to_string())?);
    }
    let mut externs = Vec::new();
    for x in &m.externs {
        let sig = signature(&x.sig, cc);
        externs.push(module.declare_function(&x.name, CLinkage::Import, &sig).map_err(|e| e.to_string())?);
    }
    // `read_cycle_counter[_frequency]` (M7): Cranelift has no instruction for them, so local
    // helpers of fixed bytes (`mrs x0, CNTVCT_EL0` or `CNTFRQ_EL0`; `ret`) are called instead.
    let mut cycle = [None; 2];
    for (k, (name, mrs)) in
        [("vili.read_cycle_counter", oir::aarch64::MRS_CNTVCT_EL0), ("vili.read_cycle_counter_frequency", oir::aarch64::MRS_CNTFRQ_EL0)].into_iter().enumerate()
    {
        let frequency = k == 1;
        if m.funcs.iter().any(|f| f.insts.iter().any(|i| i.kind == InstKind::ReadCycleCounter { frequency })) {
            let mut sig = module.make_signature();
            sig.returns.push(CAbiParam::new(types::I64));
            let id = module.declare_function(name, CLinkage::Local, &sig).map_err(|e| e.to_string())?;
            let code: Vec<u8> = [mrs, 0xd65f_03c0].iter().flat_map(|w| w.to_le_bytes()).collect();
            module.define_function_bytes(id, 4, &code, &[]).map_err(|e| e.to_string())?;
            cycle[k] = Some(id);
        }
    }
    let mut globals = Vec::new();
    for g in &m.globals {
        let id = module.declare_data(&g.name, CLinkage::Local, true, false).map_err(|e| e.to_string())?;
        let mut d = DataDescription::new();
        let size = (g.ty.bits() / 8) as usize;
        d.define(g.init.to_le_bytes()[..size].to_vec().into_boxed_slice());
        d.set_align(size as u64);
        module.define_data(id, &d).map_err(|e| e.to_string())?;
        globals.push(id);
    }
    let mut data = Vec::new();
    for x in &m.data {
        let id = module.declare_data(&x.name, CLinkage::Local, false, false).map_err(|e| e.to_string())?;
        let mut d = DataDescription::new();
        d.define(x.bytes.clone().into_boxed_slice());
        d.set_align(u64::from(x.align.max(1)));
        module.define_data(id, &d).map_err(|e| e.to_string())?;
        data.push(id);
    }

    // Statics: all declared first (their relocations may refer to each other).
    let mut statics = Vec::new();
    for st in &m.statics {
        statics.push(module.declare_data(&st.name, CLinkage::Local, true, st.thread_local).map_err(|e| e.to_string())?);
    }
    for (k, st) in m.statics.iter().enumerate() {
        let mut d = DataDescription::new();
        let mut bytes = st.init.clone();
        bytes.resize((st.size as usize).max(1), 0);
        d.define(bytes.into_boxed_slice());
        d.set_align(st.align.max(1) as u64);
        for &(off, t) in &st.relocs {
            match t {
                oir::AddrOf::Data(x, a) => {
                    let gv = module.declare_data_in_data(data[x.index()], &mut d);
                    d.write_data_addr(off, gv, a as i64);
                }
                oir::AddrOf::Static(x, a) => {
                    let gv = module.declare_data_in_data(statics[x.index()], &mut d);
                    d.write_data_addr(off, gv, a as i64);
                }
                oir::AddrOf::Func(fi) => {
                    let fr = module.declare_func_in_data(funcs[fi.index()], &mut d);
                    d.write_function_addr(off, fr);
                }
                oir::AddrOf::Extern(x) => {
                    let fr = module.declare_func_in_data(externs[x.index()], &mut d);
                    d.write_function_addr(off, fr);
                }
            }
        }
        module.define_data(statics[k], &d).map_err(|e| e.to_string())?;
    }

    let mut ctx = module.make_context();
    let mut fctx = FunctionBuilderContext::new();
    let items = Items { funcs: &funcs, externs: &externs, globals: &globals, data: &data, statics: &statics, cycle };
    st.setup_ns = t_start.elapsed().as_nanos() as u64;
    for (i, f) in m.funcs.iter().enumerate() {
        let t0 = std::time::Instant::now();
        ctx.func.signature = signature(&f.sig, cc);
        translate(&mut module, &mut ctx, &mut fctx, m, f, &items, cc)?;
        let t1 = std::time::Instant::now();
        module.define_function(funcs[i], &mut ctx).map_err(|e| format!("{}: {e:?}", f.name))?;
        module.clear_context(&mut ctx);
        st.translate_ns += (t1 - t0).as_nanos() as u64;
        st.codegen_ns += t1.elapsed().as_nanos() as u64;
    }
    let t0 = std::time::Instant::now();
    let obj = module.finish().emit().map_err(|e| e.to_string())?;
    st.object_ns = t0.elapsed().as_nanos() as u64;
    Ok((obj, st))
}

struct Items<'a> {
    funcs: &'a [FuncId],
    externs: &'a [FuncId],
    globals: &'a [DataId],
    data: &'a [DataId],
    statics: &'a [DataId],
    cycle: [Option<FuncId>; 2],
}

fn cty(t: Ty) -> Type {
    match t {
        Ty::I8 => types::I8,
        Ty::I16 => types::I16,
        Ty::I32 => types::I32,
        Ty::I64 | Ty::Ptr => types::I64,
        Ty::F32 => types::F32,
        Ty::F64 => types::F64,
        Ty::V128 => types::I8X16,
    }
}

/// The Cranelift vector type of these lanes (M7.5). An OIR `V128` is an `I8X16` between
/// instructions and is reinterpreted (`bitcast`, little-endian lane order) for each one.
fn vty(l: Lanes) -> Type {
    match l {
        Lanes::I8x16 => types::I8X16,
        Lanes::I16x8 => types::I16X8,
        Lanes::I32x4 => types::I32X4,
        Lanes::I64x2 => types::I64X2,
        Lanes::F32x4 => types::F32X4,
        Lanes::F64x2 => types::F64X2,
    }
}

fn le() -> MemFlagsData {
    let mut f = MemFlagsData::new();
    f.set_endianness(cranelift_codegen::ir::Endianness::Little);
    f
}

/// `v` (any 128-bit vector) as type `t`.
fn vcast(b: &mut FunctionBuilder, t: Type, v: Value) -> Value {
    if b.func.dfg.value_type(v) == t { v } else { b.ins().bitcast(t, le(), v) }
}

/// NEON `ushl`/`sshl` (M7.5), lane by lane: Cranelift's shifts take one amount and
/// reduce it modulo the lane width.
fn vshl(b: &mut FunctionBuilder, op: VecOp, l: Lanes, x: Value, y: Value) -> Value {
    let t = vty(l);
    let (x, y) = (vcast(b, t, x), vcast(b, t, y));
    let lt = cty(l.lane());
    let bits = l.lane().bits() as i64;
    let signed = op == VecOp::Sshl;
    let mut r = x;
    for i in 0..l.count() as u8 {
        let xi = b.ins().extractlane(x, i);
        let yi = b.ins().extractlane(y, i);
        let a8 = if lt == types::I8 { yi } else { b.ins().ireduce(types::I8, yi) };
        let a = b.ins().sextend(types::I64, a8);
        let xw = if lt == types::I64 {
            xi
        } else if signed {
            b.ins().sextend(types::I64, xi)
        } else {
            b.ins().uextend(types::I64, xi)
        };
        let zero = b.ins().iconst(types::I64, 0);
        let left = b.ins().ishl(xw, a);
        let in_range = b.ins().icmp_imm_s(CIntCC::SignedLessThan, a, bits);
        let left = b.ins().select(in_range, left, zero);
        let n = b.ins().ineg(a);
        let right = if signed {
            let c63 = b.ins().iconst(types::I64, 63);
            let n = b.ins().umin(n, c63);
            b.ins().sshr(xw, n)
        } else {
            let sh = b.ins().ushr(xw, n);
            let ok = b.ins().icmp_imm_s(CIntCC::SignedLessThan, n, 64);
            b.ins().select(ok, sh, zero)
        };
        let nonneg = b.ins().icmp_imm_s(CIntCC::SignedGreaterThanOrEqual, a, 0);
        let v = b.ins().select(nonneg, left, right);
        let v = if lt == types::I64 { v } else { b.ins().ireduce(lt, v) };
        r = b.ins().insertlane(r, v, i);
    }
    vcast(b, types::I8X16, r)
}

fn vbin(b: &mut FunctionBuilder, op: VecOp, l: Lanes, x: Value, y: Value) -> Value {
    if matches!(op, VecOp::Ushl | VecOp::Sshl) {
        return vshl(b, op, l, x, y);
    }
    let t = vty(l);
    let (x, y) = (vcast(b, t, x), vcast(b, t, y));
    let r = match op {
        VecOp::Add if l.is_float() => b.ins().fadd(x, y),
        VecOp::Sub if l.is_float() => b.ins().fsub(x, y),
        VecOp::Mul if l.is_float() => b.ins().fmul(x, y),
        VecOp::Add => b.ins().iadd(x, y),
        VecOp::Sub => b.ins().isub(x, y),
        VecOp::Mul => b.ins().imul(x, y),
        VecOp::Div => b.ins().fdiv(x, y),
        VecOp::And => b.ins().band(x, y),
        VecOp::Or => b.ins().bor(x, y),
        VecOp::Xor => b.ins().bxor(x, y),
        VecOp::AndNot => b.ins().band_not(x, y),
        VecOp::SMin => b.ins().smin(x, y),
        VecOp::SMax => b.ins().smax(x, y),
        VecOp::UMin => b.ins().umin(x, y),
        VecOp::UMax => b.ins().umax(x, y),
        VecOp::SAddSat => b.ins().sadd_sat(x, y),
        VecOp::UAddSat => b.ins().uadd_sat(x, y),
        VecOp::SSubSat => b.ins().ssub_sat(x, y),
        VecOp::USubSat => b.ins().usub_sat(x, y),
        VecOp::Ushl | VecOp::Sshl => unreachable!("vshl"),
        // `a < b ? a : b` (ordered), not Cranelift's NaN-propagating `fmin`.
        VecOp::FMin | VecOp::FMax => {
            let cc = if op == VecOp::FMin { CFloatCC::LessThan } else { CFloatCC::GreaterThan };
            let m = b.ins().fcmp(cc, x, y);
            let m = vcast(b, t, m);
            b.ins().bitselect(m, x, y)
        }
    };
    vcast(b, types::I8X16, r)
}

fn abi(p: &oir::AbiParam) -> CAbiParam {
    let mut a = CAbiParam::new(cty(p.ty));
    a.extension = match p.ext {
        Ext::None => ArgumentExtension::None,
        Ext::Sext => ArgumentExtension::Sext,
        Ext::Zext => ArgumentExtension::Uext,
    };
    a
}

fn signature(s: &oir::Sig, cc: CCallConv) -> ir::Signature {
    let mut sig = ir::Signature::new(cc);
    sig.params.extend(s.params.iter().map(abi));
    if s.sret {
        // The indirect result address goes in x8 (AAPCS64 indirect result register).
        sig.params[0] = CAbiParam::special(types::I64, ArgumentPurpose::StructReturn);
    }
    sig.returns.extend(s.results().map(abi));
    sig
}

fn translate(
    module: &mut ObjectModule,
    ctx: &mut Context,
    fctx: &mut FunctionBuilderContext,
    m: &oir::Module,
    f: &oir::Func,
    items: &Items,
    cc: CCallConv,
) -> Result<(), String> {
    // Cranelift has no dynamic stack allocation (M7): refused, never emulated.
    if f.insts.iter().any(|i| matches!(i.kind, InstKind::Alloca { .. })) {
        return Err(format!("{}: intrinsics.alloca is not supported by the Cranelift backend (use the native backend)", f.name));
    }
    let mut b = FunctionBuilder::new(&mut ctx.func, fctx);
    let blocks: Vec<Block> = f.blocks.iter().map(|_| b.create_block()).collect();
    let vars: Vec<Variable> = f.locals.iter().map(|t| b.declare_var(cty(*t))).collect();
    let mut vals: Vec<Option<Value>> = vec![None; f.value_types.len()];
    let mut call_res: Vec<Value> = Vec::new();
    let slots: Vec<ir::StackSlot> = f
        .slots
        .iter()
        .map(|sl| b.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, sl.size, sl.align.max(1).trailing_zeros() as u8)))
        .collect();
    let cfg = module.target_config();

    // Entry: copy parameters into their locals and zero-initialise the rest.
    b.append_block_params_for_function_params(blocks[0]);
    b.switch_to_block(blocks[0]);
    let params: Vec<Value> = b.block_params(blocks[0]).to_vec();
    for (i, v) in params.into_iter().enumerate() {
        b.def_var(vars[i], v);
    }
    for (i, t) in f.locals.iter().enumerate().skip(f.sig.params.len()) {
        let z = zero(&mut b, *t);
        b.def_var(vars[i], z);
    }

    for (bi, blk) in f.blocks.iter().enumerate() {
        if bi != 0 {
            b.switch_to_block(blocks[bi]);
        }
        for inst in f.insts_of(blk) {
            let get = |v: oir::ValueId| vals[v.index()].expect("OIR value defined before use (verified)");
            let r: Option<Value> = match &inst.kind {
                InstKind::Iconst { ty, imm } => Some(b.ins().iconst(cty(*ty), *imm as i64)),
                InstKind::Fconst { ty: Ty::F32, value } => Some(b.ins().f32const(*value as f32)),
                InstKind::Fconst { value, .. } => Some(b.ins().f64const(*value)),
                InstKind::LocalGet(l) => Some(b.use_var(vars[l.index()])),
                InstKind::LocalSet(l, v) => {
                    b.def_var(vars[l.index()], get(*v));
                    None
                }
                InstKind::GlobalGet(g) => {
                    let gv = module.declare_data_in_func(items.globals[g.index()], b.func);
                    let addr = b.ins().symbol_value(types::I64, gv);
                    Some(b.ins().load(cty(m.globals[g.index()].ty), MemFlagsData::trusted(), addr, 0))
                }
                InstKind::GlobalSet(g, v) => {
                    let gv = module.declare_data_in_func(items.globals[g.index()], b.func);
                    let addr = b.ins().symbol_value(types::I64, gv);
                    b.ins().store(MemFlagsData::trusted(), get(*v), addr, 0);
                    None
                }
                InstKind::DataAddr(d) => {
                    let gv = module.declare_data_in_func(items.data[d.index()], b.func);
                    Some(b.ins().symbol_value(types::I64, gv))
                }
                InstKind::Bin { op, ty, a, b: y } => Some(binop(&mut b, *op, *ty, get(*a), get(*y))),
                InstKind::Un { op, a, ty } => Some(match op {
                    UnOp::Neg => b.ins().ineg(get(*a)),
                    UnOp::Not => b.ins().bnot(get(*a)),
                    UnOp::FNeg => b.ins().fneg(get(*a)),
                    UnOp::Clz => b.ins().clz(get(*a)),
                    UnOp::Ctz => b.ins().ctz(get(*a)),
                    UnOp::Bswap if *ty == Ty::I8 => get(*a),
                    UnOp::Bswap => b.ins().bswap(get(*a)),
                    UnOp::FSqrt => b.ins().sqrt(get(*a)),
                    UnOp::FCeil => b.ins().ceil(get(*a)),
                    UnOp::FFloor => b.ins().floor(get(*a)),
                    UnOp::FTrunc => b.ins().trunc(get(*a)),
                    UnOp::FNearest => b.ins().nearest(get(*a)),
                }),
                InstKind::Icmp { cc, a, b: y, .. } => Some(b.ins().icmp(intcc(*cc), get(*a), get(*y))),
                InstKind::Fcmp { cc, a, b: y, .. } => Some(b.ins().fcmp(floatcc(*cc), get(*a), get(*y))),
                InstKind::Cast { op, from, to, a } => Some(cast(&mut b, *op, *from, *to, get(*a))),
                InstKind::VBin { op, lanes, a, b: y } => Some(vbin(&mut b, *op, *lanes, get(*a), get(*y))),
                InstKind::VUn { op, lanes, a } => {
                    let x = vcast(&mut b, vty(*lanes), get(*a));
                    let r = match op {
                        VecUn::Neg if lanes.is_float() => b.ins().fneg(x),
                        VecUn::Neg => b.ins().ineg(x),
                        VecUn::Not => b.ins().bnot(x),
                    };
                    Some(vcast(&mut b, types::I8X16, r))
                }
                InstKind::VCmp { cc, lanes, a, b: y } => {
                    let t = vty(*lanes);
                    let (x, y) = (vcast(&mut b, t, get(*a)), vcast(&mut b, t, get(*y)));
                    let r = match cc {
                        VecCC::Int(c) => b.ins().icmp(intcc(*c), x, y),
                        VecCC::Float(c) => b.ins().fcmp(floatcc(*c), x, y),
                    };
                    Some(vcast(&mut b, types::I8X16, r))
                }
                InstKind::VSplat { lanes, a } => {
                    let r = b.ins().splat(vty(*lanes), get(*a));
                    Some(vcast(&mut b, types::I8X16, r))
                }
                InstKind::VInsert { lanes, v, lane, a } => {
                    let x = vcast(&mut b, vty(*lanes), get(*v));
                    let r = b.ins().insertlane(x, get(*a), *lane);
                    Some(vcast(&mut b, types::I8X16, r))
                }
                InstKind::VSelect { mask, a, b: y } => Some(b.ins().bitselect(get(*mask), get(*a), get(*y))),
                InstKind::Call { func, args } => {
                    let fref = module.declare_func_in_func(items.funcs[func.index()], b.func);
                    let args: Vec<Value> = f.args(*args).iter().map(|v| get(*v)).collect();
                    let call = b.ins().call(fref, &args);
                    call_res.clear();
                    call_res.extend_from_slice(b.inst_results(call));
                    call_res.first().copied()
                }
                InstKind::CallExtern { ext, args, fixed } => {
                    let x = &m.externs[ext.index()];
                    let fref = module.declare_func_in_func(items.externs[ext.index()], b.func);
                    let args: Vec<Value> = f.args(*args).iter().map(|v| get(*v)).collect();
                    let call = if x.variadic { variadic_call(&mut b, fref, &x.sig, &args, *fixed as usize, cc) } else { b.ins().call(fref, &args) };
                    call_res.clear();
                    call_res.extend_from_slice(b.inst_results(call));
                    call_res.first().copied()
                }
                InstKind::FuncAddr(fi) => {
                    let fref = module.declare_func_in_func(items.funcs[fi.index()], b.func);
                    Some(b.ins().func_addr(types::I64, fref))
                }
                InstKind::ExternAddr(x) => {
                    let fref = module.declare_func_in_func(items.externs[x.index()], b.func);
                    Some(b.ins().func_addr(types::I64, fref))
                }
                InstKind::CallIndirect { callee, sig, args } => {
                    let sref = b.import_signature(signature(&m.sigs[sig.index()], cc));
                    let args: Vec<Value> = f.args(*args).iter().map(|v| get(*v)).collect();
                    let call = b.ins().call_indirect(sref, get(*callee), &args);
                    call_res.clear();
                    call_res.extend_from_slice(b.inst_results(call));
                    call_res.first().copied()
                }
                InstKind::CallResult { idx } => Some(call_res[*idx as usize]),
                InstKind::SlotAddr(sl) => Some(b.ins().stack_addr(types::I64, slots[sl.index()], 0)),
                InstKind::StaticAddr(st) => {
                    let gv = module.declare_data_in_func(items.statics[st.index()], b.func);
                    if m.statics[st.index()].thread_local { Some(b.ins().tls_value(types::I64, gv)) } else { Some(b.ins().symbol_value(types::I64, gv)) }
                }
                InstKind::PtrAdd { ptr, idx, scale, off } => {
                    let mut v = get(*ptr);
                    if let Some(i) = idx {
                        let t = b.ins().imul_imm_s(get(*i), *scale as i64);
                        v = b.ins().iadd(v, t);
                    }
                    if *off != 0 {
                        v = b.ins().iadd_imm_s(v, *off as i64);
                    }
                    Some(v)
                }
                InstKind::Load { ty, ptr, off } => Some(b.ins().load(cty(*ty), MemFlagsData::new(), get(*ptr), *off)),
                InstKind::Store { ptr, off, val, .. } => {
                    b.ins().store(MemFlagsData::new(), get(*val), get(*ptr), *off);
                    None
                }
                InstKind::MemCopy { dst, src, size } => {
                    mem_copy(&mut b, cfg, get(*dst), Some(get(*src)), *size);
                    None
                }
                InstKind::MemZero { dst, size } => {
                    mem_copy(&mut b, cfg, get(*dst), None, *size);
                    None
                }
                InstKind::BoundsCheck { idx, len } => {
                    let bad = b.ins().icmp(CIntCC::UnsignedGreaterThanOrEqual, get(*idx), get(*len));
                    trap_if(&mut b, bad, TrapCode::user(2).unwrap());
                    None
                }
                InstKind::SliceCheck { lo, hi, len } => {
                    let a = b.ins().icmp(CIntCC::UnsignedGreaterThan, get(*lo), get(*hi));
                    let c = b.ins().icmp(CIntCC::UnsignedGreaterThan, get(*hi), get(*len));
                    let bad = b.ins().bor(a, c);
                    trap_if(&mut b, bad, TrapCode::user(2).unwrap());
                    None
                }
                // M7: Cranelift's atomics are all sequentially consistent, which is at least
                // as strong as any ordering asked for; a signal fence needs no instruction.
                InstKind::AtomicLoad { ty, ptr, .. } => Some(b.ins().atomic_load(cty(*ty), MemFlagsData::new(), get(*ptr))),
                InstKind::AtomicStore { ptr, val, .. } => {
                    b.ins().atomic_store(MemFlagsData::new(), get(*val), get(*ptr));
                    None
                }
                InstKind::AtomicRmw { op, ty, ptr, val, .. } => {
                    let op = match op {
                        RmwOp::Add => ir::AtomicRmwOp::Add,
                        RmwOp::Sub => ir::AtomicRmwOp::Sub,
                        RmwOp::And => ir::AtomicRmwOp::And,
                        RmwOp::Nand => ir::AtomicRmwOp::Nand,
                        RmwOp::Or => ir::AtomicRmwOp::Or,
                        RmwOp::Xor => ir::AtomicRmwOp::Xor,
                        RmwOp::Xchg => ir::AtomicRmwOp::Xchg,
                    };
                    Some(b.ins().atomic_rmw(cty(*ty), MemFlagsData::new(), op, get(*ptr), get(*val)))
                }
                InstKind::AtomicCas { ptr, expected, new, .. } => Some(b.ins().atomic_cas(MemFlagsData::new(), get(*ptr), get(*expected), get(*new))),
                // Cranelift has no spin hint; leaving it out changes no behaviour.
                InstKind::SpinHint => None,
                InstKind::ReadCycleCounter { frequency } => {
                    let fref = module.declare_func_in_func(items.cycle[*frequency as usize].expect("declared above"), b.func);
                    let call = b.ins().call(fref, &[]);
                    Some(b.inst_results(call)[0])
                }
                InstKind::Alloca { .. } => unreachable!("refused above"),
                InstKind::Fence { thread, .. } => {
                    if *thread {
                        b.ins().fence();
                    }
                    None
                }
            };
            if let (Some(id), Some(v)) = (inst.result, r) {
                vals[id.index()] = Some(v);
            }
        }
        match &blk.term {
            Term::Jump(t) => {
                b.ins().jump(blocks[t.index()], &[]);
            }
            Term::Br { cond, then_, else_ } => {
                let c = vals[cond.index()].expect("defined");
                b.ins().brif(c, blocks[then_.index()], &[], blocks[else_.index()], &[]);
            }
            Term::Ret(v) => {
                let rv: Vec<Value> = v.iter().map(|v| vals[v.index()].expect("defined")).collect();
                b.ins().return_(&rv);
            }
            Term::RetN(a) => {
                let rv: Vec<Value> = f.args(*a).iter().map(|v| vals[v.index()].expect("defined")).collect();
                b.ins().return_(&rv);
            }
            Term::Unreachable => {
                // `brk` (SIGTRAP), as the native backend and the official `llvm.trap`;
                // the trap after it only terminates the block.
                b.ins().debugtrap();
                b.ins().trap(TrapCode::user(1).unwrap());
            }
        }
    }
    b.seal_all_blocks();
    b.finalize(cfg);
    Ok(())
}

fn zero(b: &mut FunctionBuilder, t: Ty) -> Value {
    match t {
        Ty::F32 => b.ins().f32const(0.0),
        Ty::F64 => b.ins().f64const(0.0),
        Ty::V128 => {
            let z = b.ins().iconst(types::I8, 0);
            b.ins().splat(types::I8X16, z)
        }
        _ => b.ins().iconst(cty(t), 0),
    }
}

fn intcc(cc: IntCC) -> CIntCC {
    match cc {
        IntCC::Eq => CIntCC::Equal,
        IntCC::Ne => CIntCC::NotEqual,
        IntCC::Slt => CIntCC::SignedLessThan,
        IntCC::Sle => CIntCC::SignedLessThanOrEqual,
        IntCC::Sgt => CIntCC::SignedGreaterThan,
        IntCC::Sge => CIntCC::SignedGreaterThanOrEqual,
        IntCC::Ult => CIntCC::UnsignedLessThan,
        IntCC::Ule => CIntCC::UnsignedLessThanOrEqual,
        IntCC::Ugt => CIntCC::UnsignedGreaterThan,
        IntCC::Uge => CIntCC::UnsignedGreaterThanOrEqual,
    }
}

fn floatcc(cc: FloatCC) -> CFloatCC {
    match cc {
        FloatCC::Eq => CFloatCC::Equal,
        FloatCC::Ne => CFloatCC::NotEqual,
        FloatCC::Lt => CFloatCC::LessThan,
        FloatCC::Le => CFloatCC::LessThanOrEqual,
        FloatCC::Gt => CFloatCC::GreaterThan,
        FloatCC::Ge => CFloatCC::GreaterThanOrEqual,
    }
}

/// Branch to a block that executes `brk` (SIGTRAP) when `divisor` is zero.
fn trap_if_zero(b: &mut FunctionBuilder, divisor: Value) {
    let is_zero = b.ins().icmp_imm_s(CIntCC::Equal, divisor, 0);
    trap_if(b, is_zero, TrapCode::INTEGER_DIVISION_BY_ZERO);
}

/// Execute `brk` (SIGTRAP, as the official compiler's `llvm.trap`) if `cond` is nonzero.
fn trap_if(b: &mut FunctionBuilder, cond: Value, code: TrapCode) {
    let trap = b.create_block();
    let cont = b.create_block();
    b.ins().brif(cond, trap, &[], cont, &[]);
    b.switch_to_block(trap);
    b.set_cold_block(trap);
    b.ins().debugtrap();
    b.ins().trap(code);
    b.switch_to_block(cont);
}

/// `MemCopy` (src given) or `MemZero`, as described in the crate documentation.
fn mem_copy(b: &mut FunctionBuilder, cfg: cranelift_codegen::isa::TargetFrontendConfig, dst: Value, src: Option<Value>, size: u32) {
    if size == 0 {
        return;
    }
    if size > 128 {
        let n = b.ins().iconst(types::I64, size as i64);
        match src {
            Some(s) => b.call_memmove(cfg, dst, s, n),
            None => {
                // `call_memset` takes the byte as an i8 and widens it itself (M7.5: an i32
                // here is invalid IR that only Cranelift's verifier, on in debug builds,
                // reported; found by running the corpus with a debug build).
                let z = b.ins().iconst(types::I8, 0);
                b.call_memset(cfg, dst, z, n);
            }
        }
        return;
    }
    let mut chunks = Vec::new();
    let mut k = 0u32;
    while k < size {
        let w = match size - k {
            8.. => 8,
            4..=7 => 4,
            2..=3 => 2,
            _ => 1,
        };
        chunks.push((k as i32, Type::int(8 * w as u16).unwrap()));
        k += w;
    }
    let fl = MemFlagsData::new();
    match src {
        Some(s) => {
            let vals: Vec<Value> = chunks.iter().map(|&(o, t)| b.ins().load(t, fl, s, o)).collect();
            for (&(o, _), v) in chunks.iter().zip(vals) {
                b.ins().store(fl, v, dst, o);
            }
        }
        None => {
            for &(o, t) in &chunks {
                let z = b.ins().iconst(t, 0);
                b.ins().store(fl, z, dst, o);
            }
        }
    }
}

fn binop(b: &mut FunctionBuilder, op: BinOp, ty: Ty, x: Value, y: Value) -> Value {
    let t = cty(ty);
    let bits = ty.bits() as i64;
    match op {
        BinOp::Add => b.ins().iadd(x, y),
        BinOp::Sub => b.ins().isub(x, y),
        BinOp::Mul => b.ins().imul(x, y),
        BinOp::UDiv => {
            trap_if_zero(b, y);
            b.ins().udiv(x, y)
        }
        BinOp::URem => {
            trap_if_zero(b, y);
            b.ins().urem(x, y)
        }
        BinOp::SDiv | BinOp::SRem => {
            trap_if_zero(b, y);
            // Divisor -1: MIN / -1 == MIN (= wrapping negation) and MIN % -1 == 0.
            let is_m1 = b.ins().icmp_imm_s(CIntCC::Equal, y, -1);
            let one = b.ins().iconst(t, 1);
            let safe = b.ins().select(is_m1, one, y);
            if op == BinOp::SDiv {
                let q = b.ins().sdiv(x, safe);
                let neg = b.ins().ineg(x);
                b.ins().select(is_m1, neg, q)
            } else {
                let r = b.ins().srem(x, safe);
                let z = b.ins().iconst(t, 0);
                b.ins().select(is_m1, z, r)
            }
        }
        BinOp::And => b.ins().band(x, y),
        BinOp::Or => b.ins().bor(x, y),
        BinOp::Xor => b.ins().bxor(x, y),
        BinOp::UMulHi => b.ins().umulhi(x, y),
        BinOp::Shl | BinOp::LShr | BinOp::AShr => {
            // The amount is unsigned and may have any integer type.
            let big = b.ins().icmp_imm_u(CIntCC::UnsignedGreaterThanOrEqual, y, bits);
            let (shifted, fill) = match op {
                BinOp::Shl => (b.ins().ishl(x, y), b.ins().iconst(t, 0)),
                BinOp::LShr => (b.ins().ushr(x, y), b.ins().iconst(t, 0)),
                _ => (b.ins().sshr(x, y), b.ins().sshr_imm_u(x, bits - 1)),
            };
            b.ins().select(big, fill, shifted)
        }
        BinOp::FAdd => b.ins().fadd(x, y),
        BinOp::FSub => b.ins().fsub(x, y),
        BinOp::FMul => b.ins().fmul(x, y),
        BinOp::FDiv => b.ins().fdiv(x, y),
    }
}

fn cast(b: &mut FunctionBuilder, op: CastOp, from: Ty, to: Ty, x: Value) -> Value {
    let (ft, tt) = (cty(from), cty(to));
    match op {
        CastOp::Sext => b.ins().sextend(tt, x),
        CastOp::Zext => b.ins().uextend(tt, x),
        CastOp::Trunc => b.ins().ireduce(tt, x),
        CastOp::FPromote => b.ins().fpromote(tt, x),
        CastOp::PtrToInt | CastOp::IntToPtr => x,
        CastOp::FDemote => b.ins().fdemote(tt, x),
        CastOp::SIntToF | CastOp::UIntToF => {
            let signed = op == CastOp::SIntToF;
            let x = if from.bits() < 32 { if signed { b.ins().sextend(types::I32, x) } else { b.ins().uextend(types::I32, x) } } else { x };
            if signed { b.ins().fcvt_from_sint(tt, x) } else { b.ins().fcvt_from_uint(tt, x) }
        }
        CastOp::FToSInt | CastOp::FToUInt => {
            let wide = if ft == types::F32 && to.bits() <= 32 { types::I32 } else { types::I64 };
            let v = if op == CastOp::FToSInt { b.ins().fcvt_to_sint_sat(wide, x) } else { b.ins().fcvt_to_uint_sat(wide, x) };
            if tt == wide { v } else { b.ins().ireduce(tt, v) }
        }
    }
}

fn variadic_call(b: &mut FunctionBuilder, fref: ir::FuncRef, sig: &oir::Sig, args: &[Value], fixed: usize, cc: CCallConv) -> ir::Inst {
    let mut csig = signature(sig, cc);
    let mut cargs: Vec<Value> = args[..fixed].to_vec();
    let ints = sig.params.iter().filter(|p| !p.ty.is_float()).count();
    let floats = sig.params.len() - ints;
    for _ in ints..8 {
        csig.params.push(CAbiParam::new(types::I64));
        cargs.push(b.ins().iconst(types::I64, 0));
    }
    for _ in floats..8 {
        csig.params.push(CAbiParam::new(types::F64));
        cargs.push(b.ins().f64const(0.0));
    }
    for &v in &args[fixed..] {
        // Every variadic argument occupies an 8-byte stack slot.
        let t = b.func.dfg.value_type(v);
        let v = if t == types::I32 { b.ins().sextend(types::I64, v) } else { v };
        let t = b.func.dfg.value_type(v);
        csig.params.push(CAbiParam::new(t));
        cargs.push(v);
    }
    let sigref = b.import_signature(csig);
    let addr = b.ins().func_addr(types::I64, fref);
    b.ins().call_indirect(sigref, addr, &cargs)
}
