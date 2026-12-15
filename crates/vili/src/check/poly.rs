//! Parametric polymorphism for procedures (M4, basic): templates, argument-driven
//! inference and cached instances, following the official compiler's model
//! (`check_procedure_type` with polymorphic parameters, `find_or_generate_polymorphic_procedure`).
//!
//! A procedure with `$` parameters is a *template*: it is never lowered. A call infers a
//! binding for each polymorphic name from the argument types (`$T`, `$T/Spec`, `[]$E`,
//! `^$T`, `[$N]$E`, `[dynamic]$E`, `map[$K]$V`) and constant parameters (`$N: int`,
//! `$T: typeid`); each distinct binding set is an *instance*, a procedure whose signature
//! and body are checked with the bindings in scope. Constant parameters are compile-time
//! only: instances do not take them at run time.
//!
//! Not supported yet: polymorphic record types (`struct($T)`), `where` clauses, and
//! polymorphic names that only a default value or result could bind.

use super::*;
use crate::types::TypeKind;

/// A binding of a polymorphic name.
#[derive(Clone, Debug, PartialEq)]
pub enum Binding {
    Type(TypeId),
    Const(TypeId, ConstVal),
}

/// The polymorphic names of an instance, in order of introduction.
pub type Bindings = Vec<(Sym, Binding)>;

/// What an argument offers to inference.
#[derive(Clone)]
pub(super) struct ArgInfo {
    pub ty: TypeId,
    pub val: Option<ConstVal>,
    /// The argument is a type (for `$T: typeid`).
    pub is_type: bool,
    pub span: Span,
    pub expr: ExprId,
}

impl<'a> Checker<'a> {
    /// Does `lit` declare polymorphic parameters?
    pub(super) fn lit_is_poly(&self, lit: &ProcLit) -> bool {
        lit.params.iter().any(|p| p.has(pflag::POLY_CONST) || p.ty.is_some_and(|t| self.has_poly(self.ex(t))))
    }

    /// Does the type expression `e` introduce a polymorphic name?
    fn has_poly(&self, e: &Expr) -> bool {
        let f = |x: ExprId| self.has_poly(self.ex(x));
        match e.kind {
            ExprKind::PolyType { .. } => true,
            ExprKind::Paren(x) | ExprKind::PointerType(x) | ExprKind::MultiPointerType(x) | ExprKind::SliceType(x) | ExprKind::DynArrayType(x) => f(x),
            ExprKind::ArrayType { len, elem } => len.is_some_and(f) || f(elem),
            ExprKind::MapType { key, value } => f(key) || f(value),
            ExprKind::FixedDynArrayType { cap, elem } => f(cap) || f(elem),
            ExprKind::TypeidType(Some(x)) => f(x),
            ExprKind::TypeDirective { arg, ty, .. } => arg.is_some_and(f) || f(ty),
            ExprKind::TypeLit(i) => match self.file.type_lits[i as usize] {
                TypeLit::BitSet { elem, underlying, .. } => elem.is_some_and(f) || underlying.is_some_and(f),
                _ => false,
            },
            _ => false,
        }
    }

    /// The template's arguments (positional, then named), by parameter index of the
    /// template's literal; `None` for a parameter left to its default.
    /// Arguments by template parameter, the variadic arguments, and whether there were
    /// more positional arguments than parameters.
    fn template_args(&mut self, lit: &'a ProcLit, args: &'a [ExprId]) -> (Vec<Option<ExprId>>, Vec<ExprId>, bool) {
        let n = lit.params.len();
        let mut out: Vec<Option<ExprId>> = vec![None; n];
        let mut rest = Vec::new();
        let mut extra = false;
        let mut pos = 0;
        for &a in args {
            let ae = self.ex(a);
            if let ExprKind::FieldValue { field, value } = ae.kind {
                let name = self.text(self.ex(field));
                match lit.params.iter().position(|p| self.nm(&p.name) == name) {
                    Some(i) => out[i] = Some(value),
                    None => extra = true,
                }
                continue;
            }
            if pos < n && lit.params[pos].has(pflag::VARIADIC) {
                rest.push(a); // variadic arguments are never inferred from
            } else if pos < n {
                out[pos] = Some(a);
                pos += 1;
            } else {
                extra = true;
            }
        }
        (out, rest, extra)
    }

    /// Infer the bindings of template `pid` from its call arguments. `Ok(None)` when the
    /// arguments do not fit (for procedure groups); errors when `strict`.
    pub(super) fn infer(&mut self, pid: usize, args: &'a [ExprId], strict: bool) -> PResult<Option<Bindings>> {
        let file: &'a File = self.file;
        let lit: &'a ProcLit = self.out.proc_lit(file, pid).expect("template literal");
        let (by_param, rest, extra) = self.template_args(lit, args);
        // In a procedure group (`!strict`) every argument is described, so the candidate's
        // other parameters can be checked as well (upstream checks each candidate fully).
        let group = !strict;
        if group && extra {
            return Ok(None);
        }
        let mut infos: Vec<Option<ArgInfo>> = Vec::with_capacity(by_param.len());
        for (i, a) in by_param.iter().enumerate() {
            let p = &lit.params[i];
            let wanted = p.has(pflag::POLY_CONST) || p.ty.is_some_and(|t| self.has_poly(self.ex(t)));
            let Some(a) = a else {
                if group && !wanted && p.default.is_none() && !p.has(pflag::VARIADIC) {
                    return Ok(None);
                }
                infos.push(None);
                continue;
            };
            if !wanted && !group {
                infos.push(None);
                continue;
            }
            match self.arg_info(*a, strict)? {
                Some(info) => infos.push(Some(info)),
                None => return Ok(None),
            }
        }
        let mut rest_infos = Vec::new();
        if group {
            for &a in &rest {
                match self.arg_info(a, strict)? {
                    Some(info) => rest_infos.push(info),
                    None => return Ok(None),
                }
            }
        }
        self.poly_score = 0;
        let di = self.out.procs[pid].decl.expect("template declaration");
        let prev = self.enter_file(self.file.decl_file[di] as usize);
        let saved = self.scopes.split_off(1);
        self.scopes.push(Scope::default());
        let mut r = self.infer_in(lit, &infos, strict);
        // No early return here: the caller's scopes are restored below.
        if group && matches!(r, Ok(Some(_))) {
            r = match self.group_fit(lit, &infos, &rest_infos) {
                Ok(true) => r,
                Ok(false) => Ok(None),
                Err(e) => Err(e),
            };
        }
        self.scopes.truncate(1);
        self.scopes.extend(saved);
        self.leave(prev);
        r
    }

    /// Describe an argument (a value or a type). An argument that is not a valid operand is
    /// an error in a direct call (`strict`); for a group candidate it only means the
    /// candidate does not fit (None).
    fn arg_info(&mut self, a: ExprId, strict: bool) -> PResult<Option<ArgInfo>> {
        let ae = self.ex(a);
        let o = match self.expr(ae, None) {
            Ok(o) => o,
            Err(e) if strict => return Err(e),
            Err(_) => return Ok(None),
        };
        let is_type = matches!(o.kind, OpKind::TypeExpr(_));
        let ty = match o.kind {
            OpKind::TypeExpr(t) => t,
            _ => match self.expect_value(ae, &o) {
                Ok(()) => o.ty,
                Err(e) if strict => return Err(e),
                Err(_) => return Ok(None),
            },
        };
        Ok(Some(ArgInfo { ty, val: o.val.clone(), is_type, span: ae.span, expr: a }))
    }

    /// With the bindings in scope: do the arguments of the template's non-polymorphic
    /// parameters fit? Adds to `poly_score`.
    fn group_fit(&mut self, lit: &'a ProcLit, infos: &[Option<ArgInfo>], rest: &[ArgInfo]) -> PResult<bool> {
        for (i, p) in lit.params.iter().enumerate() {
            let poly = p.has(pflag::POLY_CONST) || p.ty.is_some_and(|t| self.has_poly(self.ex(t)));
            if poly {
                if infos[i].is_some() {
                    self.poly_score += 2;
                }
                continue;
            }
            let Some(t) = p.ty else { continue };
            let pt = self.resolve_type(self.ex(t))?;
            if p.has(pflag::VARIADIC) {
                for a in rest {
                    if self.arg_score(a, pt).is_none() {
                        return Ok(false);
                    }
                    self.poly_score += 1;
                }
                continue;
            }
            let Some(a) = &infos[i] else { continue };
            match self.arg_score(a, pt) {
                Some(s) => self.poly_score += s,
                None => return Ok(false),
            }
        }
        Ok(true)
    }

    /// How well an argument fits a parameter type (None: it does not).
    pub(super) fn arg_score(&self, a: &ArgInfo, pt: TypeId) -> Option<u32> {
        if a.is_type {
            return (pt == TypeId::TYPEID).then_some(3);
        }
        if a.ty == pt {
            Some(3)
        } else if a.ty.is_untyped() && a.val.is_some() && self.represent(self.ex(a.expr), a.val.as_ref().unwrap(), a.ty, pt, false).is_ok() {
            Some(if a.ty.default_type() == pt { 2 } else { 1 })
        } else if (a.ty == TypeId::UNTYPED_NIL && TypeTable::nillable(pt.core())) || (!a.ty.is_untyped() && self.implicitly(a.ty, pt)) {
            Some(1)
        } else {
            None
        }
    }

    fn infer_in(&mut self, lit: &'a ProcLit, infos: &[Option<ArgInfo>], strict: bool) -> PResult<Option<Bindings>> {
        let mut b: Bindings = Vec::new();
        for (i, p) in lit.params.iter().enumerate() {
            let Some(info) = &infos[i] else {
                if p.has(pflag::POLY_CONST) && p.default.is_none() {
                    return self.mismatch(strict, p.name.span, format!("Missing polymorphic parameter '{}'", self.nm(&p.name)));
                }
                continue;
            };
            if p.has(pflag::POLY_CONST)
                && let Some(t) = p.ty
                && let ExprKind::TypeidType(spec) = strip_parens(self.file, self.ex(t)).kind
            {
                // `$T: typeid` or `$T: typeid/Spec` (the type must match `Spec`).
                if !info.is_type {
                    return self.mismatch(strict, info.span, format!("Expected a type for the polymorphic parameter '{}'", self.nm(&p.name)));
                }
                self.bind(&mut b, p.name.sym, Binding::Type(info.ty));
                if let Some(spec) = spec
                    && !self.poly_match(self.ex(spec), info.ty, &mut b)?
                {
                    return self.mismatch(
                        strict,
                        info.span,
                        format!("Cannot determine polymorphic type from parameter: '{}' to '{}'", self.tname(info.ty), self.text(self.ex(t))),
                    );
                }
                continue;
            }
            if p.has(pflag::POLY_CONST) {
                // `$N: T`.
                let pt = match p.ty {
                    Some(t) => self.resolve_type(self.ex(t))?,
                    None => TypeId::INVALID,
                };
                let binding = if pt == TypeId::TYPEID || info.is_type {
                    if !info.is_type {
                        return self.mismatch(strict, info.span, format!("Expected a type for the polymorphic parameter '{}'", self.nm(&p.name)));
                    }
                    Binding::Type(info.ty)
                } else {
                    let Some(v) = info.val.clone() else {
                        return self.mismatch(strict, info.span, format!("Expected a constant value for the polymorphic parameter '{}'", self.nm(&p.name)));
                    };
                    let t = if pt == TypeId::INVALID { info.ty.default_type() } else { pt };
                    Binding::Const(t, v)
                };
                self.bind(&mut b, p.name.sym, binding);
                continue;
            }
            let pat = self.ex(p.ty.unwrap());
            if info.ty.is_untyped()
                && let ExprKind::PolyType { name, .. } = strip_parens(self.file, pat).kind
                && b.iter().any(|(n, _)| *n == name.sym)
            {
                continue; // an untyped constant converts to the bound type (checked later)
            }
            let mut at = info.ty;
            if at.is_untyped() {
                at = at.default_type();
                if at == TypeId::UNTYPED_STRING {
                    at = TypeId::STRING;
                }
            }
            if !self.poly_match(pat, at, &mut b)? {
                return self.mismatch(
                    strict,
                    info.span,
                    format!("Cannot determine polymorphic type from parameter: '{}' to '{}'", self.tname(info.ty), self.text(pat)),
                );
            }
        }
        Ok(Some(b))
    }

    fn mismatch(&self, strict: bool, span: Span, msg: String) -> PResult<Option<Bindings>> {
        if strict { err(at(span), Category::TypeMismatch, msg) } else { Ok(None) }
    }

    /// Record a binding (visible to later parameter types).
    fn bind(&mut self, b: &mut Bindings, name: Sym, binding: Binding) {
        let kind = match &binding {
            Binding::Type(t) => SymKind::TypeName(*t),
            Binding::Const(t, v) => SymKind::Const { ty: *t, val: v.clone() },
        };
        let s = self.add_sym(Some(name), Span::new(0, 0), kind);
        self.scopes.last_mut().unwrap().insert(name, s);
        b.push((name, binding));
    }

    /// Match type pattern `pat` against type `t`, binding polymorphic names.
    fn poly_match(&mut self, pat: &'a Expr, t: TypeId, b: &mut Bindings) -> PResult<bool> {
        let base = self.out.tt.base(t).unwrap_or(t);
        let kind = self.out.tt.kind(base).clone();
        match pat.kind {
            ExprKind::Paren(x) => self.poly_match(self.ex(x), t, b),
            ExprKind::PolyType { name, spec } => {
                if let Some((_, prev)) = b.iter().find(|(n, _)| *n == name.sym) {
                    return Ok(matches!(prev, Binding::Type(p) if *p == t));
                }
                self.bind(b, name.sym, Binding::Type(t));
                match spec {
                    Some(s) => self.poly_match(self.ex(s), t, b),
                    None => Ok(true),
                }
            }
            ExprKind::PointerType(x) => match kind {
                TypeKind::Pointer(e) => self.poly_match(self.ex(x), e, b),
                _ => Ok(false),
            },
            ExprKind::MultiPointerType(x) => match kind {
                TypeKind::MultiPointer(e) => self.poly_match(self.ex(x), e, b),
                _ => Ok(false),
            },
            ExprKind::SliceType(x) => match kind {
                TypeKind::Slice(e) => self.poly_match(self.ex(x), e, b),
                _ => Ok(false),
            },
            ExprKind::DynArrayType(x) => match kind {
                TypeKind::DynArray(e) => self.poly_match(self.ex(x), e, b),
                _ => Ok(false),
            },
            ExprKind::MapType { key, value } => match kind {
                TypeKind::Map { key: k, value: v } => Ok(self.poly_match(self.ex(key), k, b)? && self.poly_match(self.ex(value), v, b)?),
                _ => Ok(false),
            },
            ExprKind::ArrayType { len: Some(len), elem } => match kind {
                TypeKind::Array { len: n, elem: e } => {
                    let le = self.ex(len);
                    let len_ok = match le.kind {
                        ExprKind::PolyType { name, .. } => {
                            let v = ConstVal::Int(BigInt::from_i128(n as i128));
                            match b.iter().find(|(x, _)| *x == name.sym) {
                                Some((_, Binding::Const(_, pv))) => *pv == v,
                                Some(_) => false,
                                None => {
                                    self.bind(b, name.sym, Binding::Const(TypeId::int(IntTy::Int), v));
                                    true
                                }
                            }
                        }
                        _ => self.const_count(le, "array length")? == n,
                    };
                    Ok(len_ok && self.poly_match(self.ex(elem), e, b)?)
                }
                _ => Ok(false),
            },
            // `bit_set[$E]`, `bit_set[$E; $U]` (the runtime's `card`): upstream matches the
            // element type (an enum, or `int`/`rune` for a range) and never binds a pattern in
            // the underlying-type position, which therefore matches any bit_set (verified
            // against dev-2026-12: `size_of(U)` is "Undeclared name: U").
            ExprKind::TypeLit(i) if self.has_poly(pat) => match (self.file.type_lits[i as usize].clone(), kind) {
                (TypeLit::BitSet { elem: Some(pe), .. }, TypeKind::BitSet { elem: e, .. }) => self.poly_match(self.ex(pe), e, b),
                (TypeLit::BitSet { elem: Some(_), .. }, _) => Ok(false),
                _ => err(at(pat.span), Category::Unsupported, format!("the polymorphic pattern '{}' is not supported by Vili yet", self.text(pat))),
            },
            // `#soa`/`#sparse`/... types are not supported, so no argument has one.
            ExprKind::TypeDirective { name, .. } if self.nm(&name) != "simd" => Ok(false),
            // Fixed-capacity dynamic arrays are not supported, so no value has such a type.
            ExprKind::FixedDynArrayType { .. } => Ok(false),
            _ if self.has_poly(pat) => {
                err(at(pat.span), Category::Unsupported, format!("the polymorphic pattern '{}' is not supported by Vili yet", self.text(pat)))
            }
            _ => {
                // A plain type (possibly naming earlier bindings): `t` must be it.
                let p = self.resolve_type(pat)?;
                let pb = self.out.tt.base(p).unwrap_or(p);
                Ok(p == t || pb == base)
            }
        }
    }

    /// The instance of template `pid` for bindings `b` (created and its body queued on
    /// first use).
    pub(super) fn instantiate(&mut self, pid: usize, b: Bindings) -> PResult<usize> {
        let key = (pid, format!("{b:?}"));
        if let Some(&i) = self.poly_instances.get(&key) {
            return Ok(i);
        }
        let di = self.out.procs[pid].decl.expect("template declaration");
        let Decl::Proc { name, lit, attrs } = &self.file.decls[di] else { unreachable!() };
        let prev = self.enter_file(self.file.decl_file[di] as usize);
        let saved = self.scopes.split_off(1);
        let saved_proc = self.cur_proc.take();
        let mut sc = Scope::default();
        for (n, binding) in &b {
            let kind = match binding {
                Binding::Type(t) => SymKind::TypeName(*t),
                Binding::Const(t, v) => SymKind::Const { ty: *t, val: v.clone() },
            };
            let s = self.add_sym(Some(*n), Span::new(0, 0), kind);
            sc.insert(*n, s);
        }
        self.scopes.push(sc.clone());
        self.instantiating = true;
        let id = self.next_inst;
        self.next_inst += 1;
        let saved_inst = self.out.inst.replace(id);
        let r = self.proc_signature(name, lit, attrs, Some(di), false);
        self.out.inst.set(saved_inst);
        self.instantiating = false;
        self.scopes.truncate(1);
        self.scopes.extend(saved);
        self.cur_proc = saved_proc;
        self.leave(prev);
        let inst = r?;
        let p = &mut self.out.procs[inst];
        p.link_name = format!("{}-{inst}", p.link_name);
        p.instance = Some(Rc::new(sc));
        p.inst = id;
        self.poly_instances.insert(key, inst);
        if !self.work.contains(&inst) {
            self.work.push(inst);
        }
        Ok(inst)
    }
}
