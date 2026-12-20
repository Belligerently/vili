//! OIR verifier. Every module is verified before it reaches a backend or the
//! interpreter; a failure here is always a compiler bug, never a user error.
//!
//! Invariants checked:
//! * ids (values, locals, blocks, functions, externs, globals, data) are in range;
//! * every value is defined exactly once and used only later in the same block;
//! * operand and result types match each operation's typing rule;
//! * call arguments match the callee signature (with C variadic promotion rules);
//! * `Odin` convention functions end with a `Ptr` context parameter;
//! * returns match the function's result type; branch conditions are `I8`;
//! * symbol names (functions, externs, globals, data, statics) are unique, non-empty,
//!   NUL-free;
//! * constants are canonical: integer immediates and global initialisers are truncated to
//!   their width, `F32` constants are exactly representable as `f32`;
//! * the entry block (`b0`) has no predecessors, so backends may place a prologue there.
//!
//! Backends and the interpreter accept only [`Verified`] modules, which only [`verify`]
//! constructs, so unverified OIR cannot reach them.

use crate::*;

/// A module that has passed the verifier. Read-only: it can be inspected through `Deref`
/// but not mutated without giving up the guarantee (`into_inner`).
#[derive(Debug, Clone)]
pub struct Verified(Module);

impl std::ops::Deref for Verified {
    type Target = Module;
    fn deref(&self) -> &Module {
        &self.0
    }
}

impl Verified {
    pub fn into_inner(self) -> Module {
        self.0
    }
}

/// Verify `m`, returning it wrapped as [`Verified`] or every error found.
pub fn verify(m: Module) -> Result<Verified, Vec<VerifyError>> {
    verify_module(&m)?;
    Ok(Verified(m))
}

#[derive(Debug, Clone, PartialEq)]
pub struct VerifyError {
    pub func: String,
    pub block: Option<u32>,
    pub msg: String,
}

impl std::fmt::Display for VerifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.block {
            Some(b) => write!(f, "OIR verify error in @{} b{}: {}", self.func, b, self.msg),
            None => write!(f, "OIR verify error in @{}: {}", self.func, self.msg),
        }
    }
}

pub fn verify_module(m: &Module) -> Result<(), Vec<VerifyError>> {
    let mut errs = Vec::new();
    let mut names = std::collections::HashSet::new();
    let symbols = m
        .funcs
        .iter()
        .map(|f| &f.name)
        .chain(m.externs.iter().map(|e| &e.name))
        .chain(m.globals.iter().map(|g| &g.name))
        .chain(m.data.iter().map(|d| &d.name))
        .chain(m.statics.iter().map(|s| &s.name));
    for name in symbols {
        if name.is_empty() || name.contains('\0') {
            errs.push(VerifyError { func: name.clone(), block: None, msg: "invalid symbol name (empty or contains NUL)".into() });
        }
        if !names.insert(name.as_str()) {
            errs.push(VerifyError { func: name.clone(), block: None, msg: "duplicate symbol".into() });
        }
    }
    for e in &m.externs {
        if e.sig.cc != CallConv::C {
            errs.push(VerifyError { func: e.name.clone(), block: None, msg: "extern must use C convention".into() });
        }
        check_sig(&e.sig, &e.name, &mut errs);
    }
    for d in &m.data {
        if !d.align.is_power_of_two() || d.align > MAX_STATIC_ALIGN {
            errs.push(VerifyError {
                func: d.name.clone(),
                block: None,
                msg: format!("data alignment {} is not a power of two in 1..={MAX_STATIC_ALIGN}", d.align),
            });
        }
    }
    for g in &m.globals {
        if g.ty == Ty::V128 {
            errs.push(VerifyError { func: g.name.clone(), block: None, msg: "global of type v128".into() });
        }
        if g.ty.bits() < 64 && g.init >> g.ty.bits() != 0 {
            errs.push(VerifyError { func: g.name.clone(), block: None, msg: format!("global initialiser {:#x} not truncated to {}", g.init, g.ty.name()) });
        }
    }
    for st in &m.statics {
        let mut e = |msg: String| errs.push(VerifyError { func: st.name.clone(), block: None, msg });
        if st.size > 1 << 31 {
            e("static too large".into());
        }
        // Up to 4096 (M7: a `#align(64)` global).
        if !st.align.is_power_of_two() || st.align > MAX_STATIC_ALIGN {
            e(format!("static alignment {} is not a power of two in 1..={MAX_STATIC_ALIGN}", st.align));
        }
        if st.init.len() > st.size as usize {
            e("static initialiser longer than the static".into());
        }
        for &(off, target) in &st.relocs {
            if off as u64 + 8 > st.size as u64 {
                e(format!("relocation at +{off} outside the static"));
            }
            let ok = match target {
                AddrOf::Data(d, _) => d.index() < m.data.len(),
                AddrOf::Static(x, _) => x.index() < m.statics.len(),
                AddrOf::Func(fi) => fi.index() < m.funcs.len(),
                AddrOf::Extern(x) => x.index() < m.externs.len(),
            };
            if !ok {
                e(format!("relocation at +{off} to a missing item"));
            } else if let AddrOf::Static(x, _) = target
                && m.statics[x.index()].thread_local
            {
                e(format!("relocation at +{off} to thread-local static {}", m.statics[x.index()].name));
            }
        }
    }
    // Indirect-call signatures (M7.5: INVARIANTS §9 item 2; V6-V9 ran only on functions and
    // externs).
    for (i, sig) in m.sigs.iter().enumerate() {
        check_sig(sig, &format!("<indirect-call signature {i}>"), &mut errs);
    }
    for f in &m.funcs {
        verify_func(m, f, &mut errs);
    }
    if errs.is_empty() { Ok(()) } else { Err(errs) }
}

/// Verify one function of `m` (M7.5: the native backend checks each function `oir::opt`
/// produced, which is not part of `m`, before compiling it).
pub fn verify_func_of(m: &Module, f: &Func) -> Result<(), Vec<VerifyError>> {
    let mut errs = Vec::new();
    verify_func(m, f, &mut errs);
    if errs.is_empty() { Ok(()) } else { Err(errs) }
}

/// The largest alignment of data and statics (M7: `#align(N)` globals, upstream's limit).
const MAX_STATIC_ALIGN: u32 = 4096;

/// The types an atomic instruction accesses (M7.5, MR-24: written out four times before).
fn atomic_ty(ty: Ty) -> bool {
    matches!(ty, Ty::I8 | Ty::I16 | Ty::I32 | Ty::I64)
}

fn valid_align(a: u32) -> bool {
    a.is_power_of_two() && a <= 16
}

fn check_sig(sig: &Sig, who: &str, errs: &mut Vec<VerifyError>) {
    if sig.cc == CallConv::Odin && sig.params.last().map(|p| p.ty) != Some(Ty::Ptr) {
        errs.push(VerifyError { func: who.to_string(), block: None, msg: "odin convention requires a trailing ptr context parameter".into() });
    }
    for p in sig.params.iter().chain(sig.results()) {
        if p.ext != Ext::None && !matches!(p.ty, Ty::I8 | Ty::I16) {
            errs.push(VerifyError { func: who.into(), block: None, msg: "extension on non-narrow type".into() });
        }
    }
    if !sig.rets.is_empty() && sig.ret.is_none() {
        errs.push(VerifyError { func: who.into(), block: None, msg: "further results without a first result".into() });
    }
    let fl = sig.results().filter(|r| r.ty.is_float()).count();
    if fl > 8 || sig.results().count() - fl > 8 {
        errs.push(VerifyError { func: who.into(), block: None, msg: "more than 8 results of one register class".into() });
    }
    if sig.sret && sig.params.first().map(|p| p.ty) != Some(Ty::Ptr) {
        errs.push(VerifyError { func: who.into(), block: None, msg: "indirect result address must be a ptr first parameter".into() });
    }
}

fn verify_func(m: &Module, f: &Func, errs: &mut Vec<VerifyError>) {
    let mut err = |block: Option<u32>, msg: String| {
        errs.push(VerifyError { func: f.name.clone(), block, msg });
    };
    let mut sig_errs = Vec::new();
    check_sig(&f.sig, &f.name, &mut sig_errs);
    for e in sig_errs {
        err(None, e.msg);
    }
    if f.blocks.is_empty() {
        err(None, "function has no blocks".into());
        return;
    }
    for (i, sl) in f.slots.iter().enumerate() {
        if sl.size > 1 << 31 {
            err(None, format!("slot s{i} too large"));
        }
        if !valid_align(sl.align) {
            err(None, format!("slot s{i} alignment {} is not a power of two in 1..=16", sl.align));
        }
    }
    if f.locals.len() < f.sig.params.len() {
        err(None, "fewer locals than parameters".into());
        return;
    }
    for (i, p) in f.sig.params.iter().enumerate() {
        if f.locals[i] != p.ty {
            err(None, format!("parameter local l{i} type mismatch"));
        }
    }
    let nvals = f.value_types.len();
    let mut defined_in: Vec<Option<u32>> = vec![None; nvals];
    // Values usable so far in the current block: `live[v] == block index + 1` (one array
    // per function, tagged by block, instead of a fresh array per block; M3A).
    let mut live = vec![0u32; nvals];
    for (bi, b) in f.blocks.iter().enumerate() {
        let bi32 = bi as u32;
        let ty_of = |v: ValueId| f.value_types.get(v.index()).copied();
        macro_rules! use_val {
            ($v:expr, $live:expr) => {{
                let v: ValueId = $v;
                if v.index() >= nvals || $live[v.index()] != bi32 + 1 {
                    err(Some(bi32), format!("use of {v} which is not defined earlier in this block"));
                    None
                } else {
                    ty_of(v)
                }
            }};
        }
        macro_rules! expect_ty {
            ($v:expr, $t:expr, $what:literal) => {{
                if let Some(t) = use_val!($v, live)
                    && t != $t
                {
                    err(Some(bi32), format!("{} has type {}, expected {}", $what, t.name(), $t.name()));
                }
            }};
        }
        let Some(insts) = f.get_insts(b) else {
            err(Some(bi32), "instruction range out of bounds".into());
            continue;
        };
        // Further results of the last call, still to be read with `CallResult`.
        let mut pending: Vec<Ty> = Vec::new();
        let mut next_idx = 1u32;
        for inst in insts {
            if !pending.is_empty() && !matches!(inst.kind, InstKind::CallResult { .. }) {
                err(Some(bi32), "a call with further results must be followed by its call.result instructions".into());
                pending.clear();
            }
            let expect: Option<Ty> = match &inst.kind {
                InstKind::Iconst { ty, imm } => {
                    if !(ty.is_int() || *ty == Ty::Ptr) {
                        err(Some(bi32), "iconst of non-integer type".into());
                    } else if ty.bits() < 64 && imm >> ty.bits() != 0 {
                        err(Some(bi32), format!("iconst {imm:#x} not truncated to {}", ty.name()));
                    }
                    Some(*ty)
                }
                InstKind::Fconst { ty, value } => {
                    if !ty.is_float() {
                        err(Some(bi32), "fconst of non-float type".into());
                    } else if *ty == Ty::F32 && !value.is_nan() && (*value as f32) as f64 != *value {
                        // Backends narrow the f64 payload; a non-representable value would be
                        // rounded a second time there.
                        err(Some(bi32), format!("fconst {value:e} is not exactly representable as f32"));
                    }
                    Some(*ty)
                }
                InstKind::LocalGet(l) => match f.locals.get(l.index()) {
                    Some(t) => Some(*t),
                    None => {
                        err(Some(bi32), format!("bad local {l}"));
                        None
                    }
                },
                InstKind::LocalSet(l, v) => {
                    let vt = use_val!(*v, live);
                    match f.locals.get(l.index()) {
                        Some(t) if vt.is_some() && vt != Some(*t) => {
                            err(Some(bi32), format!("local.set {l} type mismatch"));
                        }
                        None => err(Some(bi32), format!("bad local {l}")),
                        _ => {}
                    }
                    None
                }
                InstKind::GlobalGet(g) => match m.globals.get(g.index()) {
                    Some(gl) => Some(gl.ty),
                    None => {
                        err(Some(bi32), format!("bad global {g}"));
                        None
                    }
                },
                InstKind::GlobalSet(g, v) => {
                    let vt = use_val!(*v, live);
                    match m.globals.get(g.index()) {
                        Some(gl) if vt.is_some() && vt != Some(gl.ty) => {
                            err(Some(bi32), format!("global.set {g} type mismatch"));
                        }
                        None => err(Some(bi32), format!("bad global {g}")),
                        _ => {}
                    }
                    None
                }
                InstKind::DataAddr(d) => {
                    if d.index() >= m.data.len() {
                        err(Some(bi32), format!("bad data {d}"));
                    }
                    Some(Ty::Ptr)
                }
                InstKind::Bin { op, ty, a, b } => {
                    let at = use_val!(*a, live);
                    let bt = use_val!(*b, live);
                    let ok_ty = if op.is_float() { ty.is_float() } else { ty.is_int() };
                    if !ok_ty {
                        err(Some(bi32), format!("{} on {}", op.name(), ty.name()));
                    }
                    if at.is_some() && at != Some(*ty) {
                        err(Some(bi32), format!("{} lhs type mismatch", op.name()));
                    }
                    if let Some(bt) = bt {
                        let ok = if op.is_shift() { bt.is_int() } else { bt == *ty };
                        if !ok {
                            err(Some(bi32), format!("{} rhs type mismatch", op.name()));
                        }
                    }
                    Some(*ty)
                }
                InstKind::Un { op, ty, a } => {
                    let at = use_val!(*a, live);
                    let ok = match op {
                        UnOp::FNeg | UnOp::FSqrt | UnOp::FCeil | UnOp::FFloor | UnOp::FTrunc | UnOp::FNearest => ty.is_float(),
                        UnOp::Clz | UnOp::Ctz | UnOp::Bswap => ty.is_int(),
                        _ => ty.is_int(),
                    };
                    if !ok || (at.is_some() && at != Some(*ty)) {
                        err(Some(bi32), format!("{op:?} type error"));
                    }
                    Some(*ty)
                }
                InstKind::Icmp { ty, a, b, .. } => {
                    let at = use_val!(*a, live);
                    let bt = use_val!(*b, live);
                    if !(ty.is_int() || *ty == Ty::Ptr) || (at.is_some() && at != Some(*ty)) || (bt.is_some() && bt != Some(*ty)) {
                        err(Some(bi32), "icmp type error".into());
                    }
                    Some(Ty::I8)
                }
                InstKind::Fcmp { ty, a, b, .. } => {
                    let at = use_val!(*a, live);
                    let bt = use_val!(*b, live);
                    if !ty.is_float() || (at.is_some() && at != Some(*ty)) || (bt.is_some() && bt != Some(*ty)) {
                        err(Some(bi32), "fcmp type error".into());
                    }
                    Some(Ty::I8)
                }
                InstKind::Cast { op, from, to, a } => {
                    let at = use_val!(*a, live);
                    if at.is_some() && at != Some(*from) {
                        err(Some(bi32), format!("{op:?} operand type mismatch"));
                    }
                    let ok = match op {
                        CastOp::Sext | CastOp::Zext => from.is_int() && to.is_int() && from.bits() < to.bits(),
                        CastOp::Trunc => from.is_int() && to.is_int() && from.bits() > to.bits(),
                        CastOp::FPromote => *from == Ty::F32 && *to == Ty::F64,
                        CastOp::FDemote => *from == Ty::F64 && *to == Ty::F32,
                        CastOp::SIntToF | CastOp::UIntToF => from.is_int() && to.is_float(),
                        CastOp::FToSInt | CastOp::FToUInt => from.is_float() && to.is_int(),
                        CastOp::PtrToInt => *from == Ty::Ptr && *to == Ty::I64,
                        CastOp::IntToPtr => *from == Ty::I64 && *to == Ty::Ptr,
                    };
                    if !ok {
                        err(Some(bi32), format!("invalid cast {op:?} {} -> {}", from.name(), to.name()));
                    }
                    Some(*to)
                }
                InstKind::FuncAddr(fi) => {
                    if fi.index() >= m.funcs.len() {
                        err(Some(bi32), format!("bad function {fi}"));
                    }
                    Some(Ty::Ptr)
                }
                InstKind::ExternAddr(x) => {
                    if x.index() >= m.externs.len() {
                        err(Some(bi32), format!("bad extern {x}"));
                    }
                    Some(Ty::Ptr)
                }
                InstKind::CallIndirect { callee, sig, args } => match m.sigs.get(sig.index()) {
                    None => {
                        err(Some(bi32), format!("bad signature {sig}"));
                        None
                    }
                    Some(cs) => {
                        if let Some(t) = use_val!(*callee, live)
                            && t != Ty::Ptr
                        {
                            err(Some(bi32), "call.indirect: callee is not a pointer".into());
                        }
                        let args = f.get_args(*args).unwrap_or_else(|| {
                            err(Some(bi32), "call.indirect: argument range out of bounds".into());
                            &[]
                        });
                        if args.len() != cs.params.len() {
                            err(Some(bi32), "call.indirect: wrong argument count".into());
                        }
                        for (a, p) in args.iter().zip(&cs.params) {
                            if let Some(t) = use_val!(*a, live)
                                && t != p.ty
                            {
                                err(Some(bi32), "call.indirect: argument type mismatch".into());
                            }
                        }
                        pending = cs.rets.iter().rev().map(|r| r.ty).collect();
                        next_idx = 1;
                        cs.ret.map(|r| r.ty)
                    }
                },
                InstKind::Call { func, args } => match m.funcs.get(func.index()) {
                    None => {
                        err(Some(bi32), format!("bad function {func}"));
                        None
                    }
                    Some(callee) => {
                        let args = f.get_args(*args).unwrap_or_else(|| {
                            err(Some(bi32), format!("call @{}: argument range out of bounds", callee.name));
                            &[]
                        });
                        if args.len() != callee.sig.params.len() {
                            err(Some(bi32), format!("call @{}: wrong argument count", callee.name));
                        }
                        for (a, p) in args.iter().zip(&callee.sig.params) {
                            if let Some(t) = use_val!(*a, live)
                                && t != p.ty
                            {
                                err(Some(bi32), format!("call @{}: argument type mismatch", callee.name));
                            }
                        }
                        pending = callee.sig.rets.iter().rev().map(|r| r.ty).collect();
                        next_idx = 1;
                        callee.sig.ret.map(|r| r.ty)
                    }
                },
                InstKind::CallExtern { ext, args, fixed } => match m.externs.get(ext.index()) {
                    None => {
                        err(Some(bi32), format!("bad extern {ext}"));
                        None
                    }
                    Some(e) => {
                        let np = e.sig.params.len();
                        let args = f.get_args(*args).unwrap_or_else(|| {
                            err(Some(bi32), format!("call.extern @{}: argument range out of bounds", e.name));
                            &[]
                        });
                        let fixed = *fixed as usize;
                        let count_ok = if e.variadic { fixed == np && args.len() >= np } else { fixed == np && args.len() == np };
                        if !count_ok {
                            err(Some(bi32), format!("call.extern @{}: wrong argument count", e.name));
                        }
                        for (i, a) in args.iter().enumerate() {
                            if let Some(t) = use_val!(*a, live) {
                                let ok = if i < np { t == e.sig.params[i].ty } else { matches!(t, Ty::I32 | Ty::I64 | Ty::F64 | Ty::Ptr) };
                                if !ok {
                                    err(Some(bi32), format!("call.extern @{}: argument {i} type mismatch", e.name));
                                }
                            }
                        }
                        pending = e.sig.rets.iter().rev().map(|r| r.ty).collect();
                        next_idx = 1;
                        e.sig.ret.map(|r| r.ty)
                    }
                },
                InstKind::CallResult { idx } => match pending.pop() {
                    Some(t) if *idx == next_idx => {
                        next_idx += 1;
                        Some(t)
                    }
                    _ => {
                        err(Some(bi32), format!("call.result {idx} does not follow its call"));
                        pending.clear();
                        None
                    }
                },
                InstKind::SlotAddr(sl) => {
                    if sl.index() >= f.slots.len() {
                        err(Some(bi32), format!("bad slot {sl}"));
                    }
                    Some(Ty::Ptr)
                }
                InstKind::StaticAddr(st) => {
                    if st.index() >= m.statics.len() {
                        err(Some(bi32), format!("bad static {st}"));
                    }
                    Some(Ty::Ptr)
                }
                InstKind::PtrAdd { ptr, idx, scale, .. } => {
                    expect_ty!(*ptr, Ty::Ptr, "ptr.add base");
                    if let Some(i) = idx {
                        expect_ty!(*i, Ty::I64, "ptr.add index");
                    }
                    if *scale > 1 << 31 {
                        err(Some(bi32), "ptr.add scale too large".into());
                    }
                    Some(Ty::Ptr)
                }
                InstKind::Load { ty, ptr, .. } => {
                    expect_ty!(*ptr, Ty::Ptr, "load address");
                    Some(*ty)
                }
                InstKind::Store { ty, ptr, val, .. } => {
                    expect_ty!(*ptr, Ty::Ptr, "store address");
                    expect_ty!(*val, *ty, "stored value");
                    None
                }
                InstKind::MemCopy { dst, src, size } => {
                    expect_ty!(*dst, Ty::Ptr, "mem.copy destination");
                    expect_ty!(*src, Ty::Ptr, "mem.copy source");
                    if *size > 1 << 31 {
                        err(Some(bi32), "mem.copy size too large".into());
                    }
                    None
                }
                InstKind::MemZero { dst, size } => {
                    expect_ty!(*dst, Ty::Ptr, "mem.zero destination");
                    if *size > 1 << 31 {
                        err(Some(bi32), "mem.zero size too large".into());
                    }
                    None
                }
                InstKind::BoundsCheck { idx, len } => {
                    expect_ty!(*idx, Ty::I64, "check.bounds index");
                    expect_ty!(*len, Ty::I64, "check.bounds length");
                    None
                }
                InstKind::SliceCheck { lo, hi, len } => {
                    expect_ty!(*lo, Ty::I64, "check.slice low");
                    expect_ty!(*hi, Ty::I64, "check.slice high");
                    expect_ty!(*len, Ty::I64, "check.slice length");
                    None
                }
                InstKind::AtomicLoad { ty, ptr, order } => {
                    if !atomic_ty(*ty) {
                        err(Some(bi32), format!("atomic.load of {ty:?}"));
                    }
                    if order.releases() && *order != AtomicOrder::SeqCst {
                        err(Some(bi32), format!("atomic.load with ordering {}", order.name()));
                    }
                    expect_ty!(*ptr, Ty::Ptr, "atomic.load address");
                    Some(*ty)
                }
                InstKind::AtomicStore { ty, ptr, val, order } => {
                    if !atomic_ty(*ty) {
                        err(Some(bi32), format!("atomic.store of {ty:?}"));
                    }
                    if order.acquires() && *order != AtomicOrder::SeqCst {
                        err(Some(bi32), format!("atomic.store with ordering {}", order.name()));
                    }
                    expect_ty!(*ptr, Ty::Ptr, "atomic.store address");
                    expect_ty!(*val, *ty, "atomic.store value");
                    None
                }
                InstKind::AtomicRmw { ty, ptr, val, .. } => {
                    if !atomic_ty(*ty) {
                        err(Some(bi32), format!("atomic.rmw of {ty:?}"));
                    }
                    expect_ty!(*ptr, Ty::Ptr, "atomic.rmw address");
                    expect_ty!(*val, *ty, "atomic.rmw value");
                    Some(*ty)
                }
                InstKind::AtomicCas { ty, ptr, expected, new, failure, .. } => {
                    if !atomic_ty(*ty) {
                        err(Some(bi32), format!("atomic.cas of {ty:?}"));
                    }
                    // A failed exchange only loads (M7.5: INVARIANTS §9 item 4; upstream's
                    // checker refuses these failure orderings).
                    if failure.releases() && *failure != AtomicOrder::SeqCst {
                        err(Some(bi32), format!("atomic.cas with failure ordering {}", failure.name()));
                    }
                    expect_ty!(*ptr, Ty::Ptr, "atomic.cas address");
                    expect_ty!(*expected, *ty, "atomic.cas expected value");
                    expect_ty!(*new, *ty, "atomic.cas new value");
                    Some(*ty)
                }
                InstKind::SpinHint => None,
                InstKind::ReadCycleCounter { .. } => Some(Ty::I64),
                InstKind::Alloca { size, align } => {
                    expect_ty!(*size, Ty::I64, "alloca size");
                    if !align.is_power_of_two() {
                        err(Some(bi32), format!("alloca alignment {align} is not a power of two"));
                    }
                    Some(Ty::Ptr)
                }
                InstKind::VBin { op, lanes, a, b } => {
                    expect_ty!(*a, Ty::V128, "vector operand");
                    expect_ty!(*b, Ty::V128, "vector operand");
                    if !op.allows(*lanes) {
                        err(Some(bi32), format!("vector {} on {}", op.name(), lanes.name()));
                    }
                    Some(Ty::V128)
                }
                InstKind::VUn { a, .. } => {
                    expect_ty!(*a, Ty::V128, "vector operand");
                    Some(Ty::V128)
                }
                InstKind::VCmp { cc, lanes, a, b } => {
                    expect_ty!(*a, Ty::V128, "vector operand");
                    expect_ty!(*b, Ty::V128, "vector operand");
                    if matches!(cc, VecCC::Float(_)) != lanes.is_float() {
                        err(Some(bi32), format!("vector compare kind does not match {}", lanes.name()));
                    }
                    Some(Ty::V128)
                }
                InstKind::VSplat { lanes, a } => {
                    expect_ty!(*a, lanes.lane(), "splatted scalar");
                    Some(Ty::V128)
                }
                InstKind::VInsert { lanes, v, lane, a } => {
                    expect_ty!(*v, Ty::V128, "vector operand");
                    expect_ty!(*a, lanes.lane(), "inserted scalar");
                    if u32::from(*lane) >= lanes.count() {
                        err(Some(bi32), format!("lane {lane} out of range for {}", lanes.name()));
                    }
                    Some(Ty::V128)
                }
                InstKind::VSelect { mask, a, b } => {
                    expect_ty!(*mask, Ty::V128, "select mask");
                    expect_ty!(*a, Ty::V128, "vector operand");
                    expect_ty!(*b, Ty::V128, "vector operand");
                    Some(Ty::V128)
                }
                InstKind::Fence { order, .. } => {
                    if *order == AtomicOrder::Relaxed {
                        err(Some(bi32), "relaxed fence".into());
                    }
                    None
                }
            };
            match (inst.result, expect) {
                (Some(r), Some(t)) => {
                    if r.index() >= nvals {
                        err(Some(bi32), format!("result {r} out of range"));
                        continue;
                    }
                    if defined_in[r.index()].is_some() {
                        err(Some(bi32), format!("{r} defined twice"));
                    }
                    defined_in[r.index()] = Some(bi32);
                    if f.value_types[r.index()] != t {
                        err(Some(bi32), format!("{r} recorded type differs from instruction type"));
                    }
                    live[r.index()] = bi32 + 1;
                }
                (None, Some(_)) if !matches!(inst.kind, InstKind::Call { .. } | InstKind::CallExtern { .. } | InstKind::CallIndirect { .. }) => {
                    err(Some(bi32), "instruction result discarded without a value id".into());
                }
                (Some(r), None) => err(Some(bi32), format!("{r} defined by an instruction without a result")),
                _ => {}
            }
        }
        if !pending.is_empty() {
            err(Some(bi32), "a call with further results must be followed by its call.result instructions".into());
        }
        let nb = f.blocks.len();
        let check_block = |t: BlockId| t.index() < nb;
        match &b.term {
            Term::Jump(t) => {
                if !check_block(*t) {
                    err(Some(bi32), format!("jump to missing {t}"));
                } else if t.index() == 0 {
                    err(Some(bi32), "branch to the entry block".into());
                }
            }
            Term::Br { cond, then_, else_ } => {
                if let Some(t) = use_val!(*cond, live)
                    && t != Ty::I8
                {
                    err(Some(bi32), "branch condition is not i8".into());
                }
                if !check_block(*then_) || !check_block(*else_) {
                    err(Some(bi32), "branch to missing block".into());
                } else if then_.index() == 0 || else_.index() == 0 {
                    err(Some(bi32), "branch to the entry block".into());
                }
            }
            Term::Ret(v) => {
                let vt = v.and_then(|v| use_val!(v, live));
                let want = f.sig.ret.map(|r| r.ty);
                if v.is_some() != want.is_some() || (vt.is_some() && vt != want) || !f.sig.rets.is_empty() {
                    err(Some(bi32), "return type mismatch".into());
                }
            }
            Term::RetN(a) => {
                let vals = f.get_args(*a).unwrap_or(&[]);
                if f.sig.rets.is_empty() || vals.len() != f.sig.results().count() {
                    err(Some(bi32), "ret.n count mismatch".into());
                }
                for (&v, r) in vals.iter().zip(f.sig.results()) {
                    if let Some(t) = use_val!(v, live)
                        && t != r.ty
                    {
                        err(Some(bi32), "return type mismatch".into());
                    }
                }
            }
            Term::Unreachable => {}
        }
    }
}
