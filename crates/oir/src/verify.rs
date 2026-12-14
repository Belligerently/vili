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
//! * symbol names (functions, externs, globals, data) are unique, non-empty, NUL-free;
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
    let symbols =
        m.funcs.iter().map(|f| &f.name).chain(m.externs.iter().map(|e| &e.name)).chain(m.globals.iter().map(|g| &g.name)).chain(m.data.iter().map(|d| &d.name));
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
    for g in &m.globals {
        if g.ty.bits() < 64 && g.init >> g.ty.bits() != 0 {
            errs.push(VerifyError { func: g.name.clone(), block: None, msg: format!("global initialiser {:#x} not truncated to {}", g.init, g.ty.name()) });
        }
    }
    for f in &m.funcs {
        verify_func(m, f, &mut errs);
    }
    if errs.is_empty() { Ok(()) } else { Err(errs) }
}

fn check_sig(sig: &Sig, who: &str, errs: &mut Vec<VerifyError>) {
    if sig.cc == CallConv::Odin && sig.params.last().map(|p| p.ty) != Some(Ty::Ptr) {
        errs.push(VerifyError { func: who.to_string(), block: None, msg: "odin convention requires a trailing ptr context parameter".into() });
    }
    for p in sig.params.iter().chain(sig.ret.iter()) {
        if p.ext != Ext::None && !matches!(p.ty, Ty::I8 | Ty::I16) {
            errs.push(VerifyError { func: who.into(), block: None, msg: "extension on non-narrow type".into() });
        }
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
    for (bi, b) in f.blocks.iter().enumerate() {
        let bi32 = bi as u32;
        // Values usable so far in this block.
        let mut live = vec![false; nvals];
        let ty_of = |v: ValueId| f.value_types.get(v.index()).copied();
        macro_rules! use_val {
            ($v:expr, $live:expr) => {{
                let v: ValueId = $v;
                if v.index() >= nvals || !$live[v.index()] {
                    err(Some(bi32), format!("use of {v} which is not defined earlier in this block"));
                    None
                } else {
                    ty_of(v)
                }
            }};
        }
        for inst in &b.insts {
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
                        UnOp::FNeg => ty.is_float(),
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
                    };
                    if !ok {
                        err(Some(bi32), format!("invalid cast {op:?} {} -> {}", from.name(), to.name()));
                    }
                    Some(*to)
                }
                InstKind::Call { func, args } => match m.funcs.get(func.index()) {
                    None => {
                        err(Some(bi32), format!("bad function {func}"));
                        None
                    }
                    Some(callee) => {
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
                        let count_ok = if e.variadic { *fixed == np && args.len() >= np } else { *fixed == np && args.len() == np };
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
                        e.sig.ret.map(|r| r.ty)
                    }
                },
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
                    live[r.index()] = true;
                }
                (None, Some(_)) if !matches!(inst.kind, InstKind::Call { .. } | InstKind::CallExtern { .. }) => {
                    err(Some(bi32), "instruction result discarded without a value id".into());
                }
                (Some(r), None) => err(Some(bi32), format!("{r} defined by an instruction without a result")),
                _ => {}
            }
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
                if v.is_some() != want.is_some() || (vt.is_some() && vt != want) {
                    err(Some(bi32), "return type mismatch".into());
                }
            }
            Term::Unreachable => {}
        }
    }
}
