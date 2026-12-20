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
//! Polymorphic record types (`struct($T)`) are in `poly_record.rs`; `where` clauses are
//! checked per instance (M5).

use super::*;
use crate::types::TypeKind;

/// A binding of a polymorphic name.
#[derive(Clone, Debug, PartialEq)]
pub enum Binding {
    Type(TypeId),
    Const(TypeId, ConstVal),
    /// A constant aggregate (M7.5, upstream issue 7566: `$dims: [Dim]int`): the compound
    /// literal and the instance it is evaluated in. Instances are told apart by its value.
    Agg(TypeId, AggConst),
}

/// A constant compound literal bound to a polymorphic parameter: equal (and printed, which
/// makes the instance key) by its flattened value, not by the expression that spells it.
#[derive(Clone)]
pub struct AggConst {
    pub expr: ExprId,
    pub inst: u32,
    pub key: Rc<str>,
}

impl std::fmt::Debug for AggConst {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.key)
    }
}

impl PartialEq for AggConst {
    fn eq(&self, o: &Self) -> bool {
        self.key == o.key
    }
}

impl Binding {
    /// The symbol a binding declares in its instance.
    pub(super) fn sym_kind(&self) -> SymKind {
        match self {
            Binding::Type(t) => SymKind::TypeName(*t),
            Binding::Const(t, v) => SymKind::Const { ty: *t, val: v.clone() },
            Binding::Agg(t, a) => SymKind::ConstExpr { ty: *t, expr: a.expr, inst: a.inst },
        }
    }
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

    /// The polymorphic names (`$T`) the type expression `e` introduces.
    pub(super) fn poly_names(&self, e: &Expr, out: &mut Vec<Sym>) {
        let mut f = |x: ExprId| self.poly_names(self.ex(x), out);
        match e.kind {
            // `$T/[]$E` declares `E` too (M7.5: core:slice `sort_by_constant`'s
            // `$less: proc(i, j: E)` was "Undeclared name: E").
            ExprKind::PolyType { name, spec } => {
                if let Some(s) = spec {
                    f(s);
                }
                out.push(name.sym);
            }
            ExprKind::Paren(x) | ExprKind::PointerType(x) | ExprKind::MultiPointerType(x) | ExprKind::SliceType(x) | ExprKind::DynArrayType(x) => f(x),
            ExprKind::ArrayType { len, elem } => {
                if let Some(l) = len {
                    f(l);
                }
                f(elem)
            }
            ExprKind::MapType { key, value } => {
                f(key);
                f(value)
            }
            ExprKind::FixedDynArrayType { cap, elem } => {
                f(cap);
                f(elem)
            }
            ExprKind::TypeidType(Some(x)) => f(x),
            ExprKind::TypeDirective { arg, ty, .. } => {
                if let Some(a) = arg {
                    f(a);
                }
                f(ty)
            }
            ExprKind::Call { args, .. } => {
                for &a in self.ls(args) {
                    f(a);
                }
            }
            ExprKind::TypeLit(i) => {
                if let TypeLit::BitSet { elem, underlying, .. } = self.file.type_lits[i as usize] {
                    if let Some(x) = elem {
                        f(x);
                    }
                    if let Some(x) = underlying {
                        f(x);
                    }
                }
            }
            ExprKind::Proc(i) => {
                let lit = &self.file.procs[i as usize];
                if lit.is_type {
                    for p in &lit.params {
                        if let Some(t) = p.ty {
                            f(t);
                        }
                    }
                    for &(_, r) in &lit.results {
                        f(r);
                    }
                }
            }
            _ => {}
        }
    }

    /// Does the type expression `e` introduce a polymorphic name?
    pub(super) fn has_poly(&self, e: &Expr) -> bool {
        let f = |x: ExprId| self.has_poly(self.ex(x));
        match e.kind {
            ExprKind::PolyType { .. } => true,
            ExprKind::Paren(x) | ExprKind::PointerType(x) | ExprKind::MultiPointerType(x) | ExprKind::SliceType(x) | ExprKind::DynArrayType(x) => f(x),
            ExprKind::ArrayType { len, elem } => len.is_some_and(f) || f(elem),
            ExprKind::MapType { key, value } => f(key) || f(value),
            ExprKind::FixedDynArrayType { cap, elem } => f(cap) || f(elem),
            ExprKind::TypeidType(Some(x)) => f(x),
            ExprKind::TypeDirective { arg, ty, .. } => arg.is_some_and(f) || f(ty),
            // `Queue($T)` (M5).
            ExprKind::Call { args, .. } => self.ls(args).iter().any(|&a| f(a)),
            ExprKind::TypeLit(i) => match self.file.type_lits[i as usize] {
                TypeLit::BitSet { elem, underlying, .. } => elem.is_some_and(f) || underlying.is_some_and(f),
                _ => false,
            },
            // `proc(T) -> $U` (M5).
            ExprKind::Proc(i) => {
                let lit = &self.file.procs[i as usize];
                lit.is_type && (lit.params.iter().any(|p| p.ty.is_some_and(f)) || lit.results.iter().any(|&(_, r)| f(r)))
            }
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
        // Arguments that need a type hint (an implicit selector or an untyped compound
        // literal, M5: `hodgepodge_sort(.., .Ordered)` for `$KIND: Sort_Kind`) take the
        // parameter's type when it names no polymorphic type, resolved in the template's
        // scope.
        let needs_hint = |s: &Self, a: ExprId| s.deferrable_untyped(s.ex(a));
        let mut hints: Vec<Option<TypeId>> = vec![None; by_param.len()];
        let mut unsupported: Option<Diag> = None;
        if by_param.iter().any(|a| a.is_some_and(|a| needs_hint(self, a))) {
            let (file, outer) = self.template_env(pid);
            let prev = self.enter_file(file);
            let saved = self.scopes.split_off(1);
            self.scopes.extend(outer);
            for (i, a) in by_param.iter().enumerate() {
                let p = &lit.params[i];
                if let Some(a) = a
                    && needs_hint(self, *a)
                    && let Some(t) = p.ty
                    && !self.has_poly(self.ex(t))
                    && !matches!(strip_parens(self.file, self.ex(t)).kind, ExprKind::TypeidType(_))
                {
                    // An unsupported parameter type is reported as such rather than as the
                    // argument's missing hint (M5.5: `core:container/pool` reported
                    // `.Relaxed` instead of the unsupported type behind it).
                    match self.resolve_type(self.ex(t)) {
                        Ok(ty) => hints[i] = Some(ty),
                        Err(d) if d.cat == Category::Unsupported => {
                            unsupported.get_or_insert(d);
                        }
                        Err(_) => {}
                    }
                }
            }
            self.scopes.truncate(1);
            self.scopes.extend(saved);
            self.leave(prev);
        }
        if let Some(d) = unsupported {
            return Err(d);
        }
        let mut infos: Vec<Option<ArgInfo>> = Vec::with_capacity(by_param.len());
        // One call returning several values supplies the first parameters (M5.5:
        // `must(diff.changes_make(..))` for `must :: proc(value: $T, err: Error) -> T` in
        // tests/core/diff).
        let multi = match args {
            [a] if matches!(strip_parens(self.file, self.ex(*a)).kind, ExprKind::Call { .. }) => match self.expr(self.ex(*a), None) {
                Ok(Operand { kind: OpKind::Tuple(ts), .. }) if ts.len() > 1 => Some((*a, ts)),
                Ok(_) => None,
                Err(e) if strict => return Err(e),
                Err(_) => return Ok(None),
            },
            _ => None,
        };
        if let Some((a, ts)) = multi {
            if ts.len() > lit.params.len() {
                return if strict {
                    err(at(self.ex(a).span), Category::ArgCount, format!("Too many arguments for '{}'", self.text(self.ex(a))))
                } else {
                    Ok(None)
                };
            }
            let span = self.ex(a).span;
            // A group member whose parameters beyond the results have no default does not
            // fit (M7: cbor `err_conv(..)` with 2- and 3-value members).
            if group && lit.params[ts.len()..].iter().any(|p| p.default.is_none() && !p.has(pflag::VARIADIC)) {
                return Ok(None);
            }
            infos = (0..by_param.len()).map(|i| ts.get(i).map(|&ty| ArgInfo { ty, val: None, is_type: false, span, expr: a })).collect();
        } else {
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
                // An implicit selector or untyped compound literal for a polymorphic parameter
                // binds nothing: it is checked against the instance's parameter type, bound by
                // the other arguments (upstream `arg_is_deferrable_untyped_expr`; M5.5:
                // `testing.expect_value(t, err, .Malformed_Quantum)` in tests/core).
                if hints[i].is_none() && needs_hint(self, *a) && p.ty.is_some_and(|t| self.has_poly(self.ex(t))) {
                    infos.push(None);
                    continue;
                }
                match self.arg_info(*a, strict, hints[i])? {
                    Some(info) => infos.push(Some(info)),
                    None => return Ok(None),
                }
            }
        }
        // `..$T` (M5): the variadic arguments bind the pattern; the first one (or the element
        // type of a `..spread` slice) decides, the others convert to it when checked.
        for (i, p) in lit.params.iter().enumerate() {
            if p.has(pflag::VARIADIC)
                && infos[i].is_none()
                && p.ty.is_some_and(|t| self.has_poly(self.ex(t)))
                && let Some(&a) = rest.first()
            {
                let (x, spread) = match self.ex(a).kind {
                    ExprKind::Spread(x) => (x, true),
                    _ => (a, false),
                };
                let Some(mut info) = self.arg_info(x, strict, None)? else { return Ok(None) };
                if spread {
                    match self.base_kind(info.ty) {
                        Some(TypeKind::Slice(e)) => info.ty = e,
                        _ => return Ok(None),
                    }
                }
                infos[i] = Some(info);
            }
        }
        let mut rest_infos = Vec::new();
        if group {
            for &a in &rest {
                // `..s` passes a slice as the variadic parameter itself (M5).
                let (x, spread) = match self.ex(a).kind {
                    ExprKind::Spread(x) => (x, true),
                    _ => (a, false),
                };
                match self.arg_info(x, strict, None)? {
                    Some(info) => rest_infos.push((info, spread)),
                    None => return Ok(None),
                }
            }
        }
        self.poly_score = 0;
        let (file, outer) = self.template_env(pid);
        let prev = self.enter_file(file);
        let saved = self.scopes.split_off(1);
        self.scopes.extend(outer);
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
    fn arg_info(&mut self, a: ExprId, strict: bool, hint: Option<TypeId>) -> PResult<Option<ArgInfo>> {
        let ae = self.ex(a);
        let o = match self.expr(ae, hint) {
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
    /// parameters fit? Adds to `poly_score` (scaled by 4, as `group_member_score`).
    fn group_fit(&mut self, lit: &'a ProcLit, infos: &[Option<ArgInfo>], rest: &[(ArgInfo, bool)]) -> PResult<bool> {
        for (i, p) in lit.params.iter().enumerate() {
            let poly = p.has(pflag::POLY_CONST) || p.ty.is_some_and(|t| self.has_poly(self.ex(t)));
            if poly {
                if let Some(a) = &infos[i] {
                    // An untyped constant must still fit the instantiated parameter type
                    // (`copy(buf[:], "µ")` is not `copy_slice`: `"µ"` is no `[]u8`).
                    if a.ty.is_untyped()
                        && !a.is_type
                        && !p.has(pflag::POLY_CONST)
                        && let Some(t) = p.ty
                        && let Ok(pt) = self.resolve_type(self.ex(t))
                        && self.arg_score(a, pt).is_none()
                    {
                        return Ok(false);
                    }
                    self.poly_score += 8;
                }
                continue;
            }
            let pt = match (p.ty, p.default) {
                (Some(t), _) => self.resolve_type(self.ex(t))?,
                // `allocator := context.allocator`: the default value's type (M5.5: an
                // argument for it must fit too).
                (None, Some(d)) if infos[i].is_some() => {
                    let o = self.default_param_operand(self.ex(d))?;
                    if o.ty.is_untyped() { o.ty.default_type() } else { o.ty }
                }
                _ => continue,
            };
            if p.has(pflag::VARIADIC) {
                for (a, spread) in rest {
                    let want = if *spread { self.out.tt.slice(pt) } else { pt };
                    // A variadic element ranks just below a direct argument (M5, upstream
                    // `assign_score_function`): `append(&hs, h)` is `append_elem`.
                    let Some(s) = self.scaled_score(a, want, true) else {
                        return Ok(false);
                    };
                    self.poly_score += s;
                }
                continue;
            }
            let Some(a) = &infos[i] else { continue };
            match self.scaled_score(a, pt, false) {
                Some(s) => self.poly_score += s,
                // `#any_int`: fits, with the lowest score (M5.5: `make([]T, i32(n))`).
                None if p.has(pflag::ANY_INT) && self.any_int_fits(self.ex(a.expr), a.ty, a.val.as_ref(), a.is_type, pt) => {}
                None => return Ok(false),
            }
        }
        Ok(true)
    }

    /// An argument's score for a procedure group (four steps per `arg_score` point, one less
    /// for a variadic element). Any value fits an `any` parameter, with the lowest score
    /// (upstream `check_distance_between_types`: `MAXIMUM_TYPE_DISTANCE`; M5.5:
    /// `core:terminal/ansi`'s `color` group never matched).
    pub(super) fn scaled_score(&self, a: &ArgInfo, pt: TypeId, variadic: bool) -> Option<u32> {
        // An argument without a type of its own in a group call (`deferrable_untyped`).
        if a.ty == TypeId::INVALID {
            return self.deferred_fits(self.ex(a.expr), pt).then_some(if variadic { 11 } else { 12 });
        }
        match self.arg_score(a, pt) {
            Some(s) => Some(if variadic { s * 4 - 1 } else { s * 4 }),
            None => (pt.core() == Core::Any && !a.is_type).then_some(0),
        }
    }

    /// Whether an argument without a type of its own (`deferrable_untyped`) fits a parameter
    /// of type `pt`: an implicit selector an enum with that member (M5.5), an untyped compound
    /// literal a type a compound literal can have (M7), and a ternary of those when both of
    /// its branches fit (M7.5, upstream `arg_is_deferrable_untyped_expr`).
    fn deferred_fits(&self, e: &Expr, pt: TypeId) -> bool {
        match strip_parens(self.file, e).kind {
            ExprKind::Compound { ty: None, .. } => matches!(
                pt.core(),
                Core::Struct
                    | Core::Array
                    | Core::Slice
                    | Core::DynArray
                    | Core::Map
                    | Core::BitSet
                    | Core::EnumArray
                    | Core::BitField
                    | Core::Simd
                    | Core::FixedDynArray
            ),
            ExprKind::ImplicitSel(name) => match self.base_kind(pt) {
                Some(TypeKind::Enum(en)) => self.out.tt.names.lookup(self.nm(&name)).is_some_and(|s| en.fields.iter().any(|f| f.0 == s)),
                _ => false,
            },
            ExprKind::Ternary { then_, else_, .. } => self.deferred_fits(self.ex(then_), pt) && self.deferred_fits(self.ex(else_), pt),
            _ => false,
        }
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
        } else if a.ty.is_untyped() && a.val.is_none() && a.ty != TypeId::UNTYPED_NIL {
            // An untyped value that is not constant (`1 if c else 0`, `1 << n`; M5.5:
            // `big.set(res, 1 if square else 0)`): by its class.
            let n = pt.native();
            let fits = match a.ty {
                TypeId::UNTYPED_INT | TypeId::UNTYPED_RUNE => n.is_integer() || n.is_any_float(),
                TypeId::UNTYPED_FLOAT => n.is_any_float(),
                TypeId::UNTYPED_BOOL => pt.is_boolean(),
                TypeId::UNTYPED_STRING => matches!(pt.core(), Core::String | Core::Cstring),
                _ => false,
            };
            fits.then_some(if a.ty.default_type() == pt { 2 } else { 1 })
        } else if (a.ty == TypeId::UNTYPED_NIL && self.out.tt.has_nil(pt)) || (!a.ty.is_untyped() && self.implicitly(a.ty, pt)) {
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
                // `$N: T`. Its type may name a type an earlier parameter bound (M7.5,
                // tests/issues/test_issue_poly_proc_dollar_param: `box: Box($T), $f:
                // proc(^T) -> i32` was "Undeclared name: T").
                let pt = match p.ty {
                    Some(t) => {
                        for (n, binding) in &b {
                            if !self.scopes.last().is_some_and(|sc| sc.contains_key(n)) {
                                let kind = binding.sym_kind();
                                let s = self.add_sym(Some(*n), Span::new(0, 0), kind);
                                self.scopes.last_mut().expect("the inference scope").insert(*n, s);
                            }
                        }
                        self.resolve_type(self.ex(t))?
                    }
                    None => TypeId::INVALID,
                };
                let binding = if pt == TypeId::TYPEID || info.is_type {
                    if !info.is_type {
                        return self.mismatch(strict, info.span, format!("Expected a type for the polymorphic parameter '{}'", self.nm(&p.name)));
                    }
                    Binding::Type(info.ty)
                } else {
                    let t = if pt == TypeId::INVALID { info.ty.default_type() } else { pt };
                    if info.val.is_none()
                        && let Some((expr, inst)) = self.const_lit_of(self.ex(info.expr))
                    {
                        let Some(key) = self.const_agg_key(expr, inst) else {
                            return err(
                                at(info.span),
                                Category::Unsupported,
                                format!(
                                    "a constant aggregate holding values Vili does not fold (procedures, pointers, nested slices) as the polymorphic parameter '{}' is not supported by Vili yet",
                                    self.nm(&p.name)
                                ),
                            );
                        };
                        self.bind(&mut b, p.name.sym, Binding::Agg(t, AggConst { expr, inst, key: Rc::from(format!("{}={key}", self.out.tt.canonical(t))) }));
                        continue;
                    }
                    let Some(v) = info.val.clone() else {
                        // A procedure as a constant polymorphic argument: Vili's constants hold
                        // no procedure values yet (M5.5).
                        if matches!(self.base_kind(pt), Some(TypeKind::Proc(_))) || matches!(self.base_kind(info.ty), Some(TypeKind::Proc(_))) {
                            return err(
                                at(info.span),
                                Category::Unsupported,
                                format!("a procedure as the constant polymorphic parameter '{}' is not supported by Vili yet", self.nm(&p.name)),
                            );
                        }
                        return self.mismatch(strict, info.span, format!("Expected a constant value for the polymorphic parameter '{}'", self.nm(&p.name)));
                    };
                    Binding::Const(t, v)
                };
                self.bind(&mut b, p.name.sym, binding);
                continue;
            }
            // A parameter typed by its default (`loc := #caller_location`) binds nothing.
            let Some(pty) = p.ty else { continue };
            let pat = self.ex(pty);
            // A parameter whose type names no polymorphic type (`less: proc(i, j: E) -> bool`
            // once `E` is bound) binds nothing: in a group its argument is checked for
            // assignability by `group_fit` (M5: an exact match refused `proc(a, b: string)`).
            if !self.has_poly(pat) {
                continue;
            }
            if info.ty.is_untyped()
                && let ExprKind::PolyType { name, .. } = strip_parens(self.file, pat).kind
                && b.iter().any(|(n, _)| *n == name.sym)
            {
                continue; // an untyped constant converts to the bound type (checked later)
            }
            // A type given for a value parameter whose `$T` an earlier argument bound to
            // `typeid` is a `typeid` value (M5.5, upstream #7975: `expect_value(t,
            // typeid_of(X), f64)`); it does not bind `$T` itself (`id(f64)` is an error).
            let info_ty = if info.is_type { TypeId::TYPEID } else { info.ty };
            // `value, expected: $T` with `T` bound by `value`: `expected` need only convert to
            // it (upstream; M5.5, tests/core/strings: `expect_value(t, raw_data(s), (^byte)(c))`
            // binds `T = [^]u8`, and `^u8` converts to it).
            if let ExprKind::PolyType { name, spec: None } = strip_parens(self.file, pat).kind
                && let Some((_, Binding::Type(bt))) = b.iter().find(|(n, _)| *n == name.sym)
                && (self.implicitly(info_ty, *bt) || self.broadcasts_to(info_ty, *bt))
            {
                continue;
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
        let kind = binding.sym_kind();
        let s = self.add_sym(Some(name), Span::new(0, 0), kind);
        self.scopes.last_mut().unwrap().insert(name, s);
        b.push((name, binding));
    }

    /// A pointer pattern's non-polymorphic struct pointee that `e` reaches through `using`
    /// fields: `^Expr` matches `$T/^Node` (M5.5 hardening, upstream `subst_unify` with
    /// `check_is_assignable_to_using_subtype`; test poly_using_subtype).
    fn pointee_subtype(&mut self, pat: &'a Expr, e: TypeId) -> PResult<bool> {
        if self.has_poly(pat) {
            return Ok(false);
        }
        let p = self.resolve_type(pat)?;
        Ok(p.core() == Core::Struct && !self.out.tt.identical(p, e) && e.core() == Core::Struct && self.out.tt.using_path(e, p).is_some())
    }

    /// [`Self::poly_match`] for the pointee of a pointer pattern.
    fn poly_match_pointee(&mut self, pat: &'a Expr, t: TypeId, b: &mut Bindings) -> PResult<bool> {
        self.poly_pointee += 1;
        let r = self.poly_match(pat, t, b);
        self.poly_pointee -= 1;
        r
    }

    /// An array length (or `#simd` lane count, `[dynamic; N]` capacity) pattern against
    /// the count `n`: `$N` binds it (or must equal its binding), a constant must equal it.
    fn poly_count(&mut self, le: &'a Expr, n: u64, b: &mut Bindings) -> PResult<bool> {
        match le.kind {
            ExprKind::PolyType { name, .. } => {
                let v = ConstVal::Int(BigInt::from_i128(n as i128));
                Ok(match b.iter().find(|(x, _)| *x == name.sym) {
                    Some((_, Binding::Const(_, pv))) => *pv == v,
                    Some(_) => false,
                    None => {
                        self.bind(b, name.sym, Binding::Const(TypeId::int(IntTy::Int), v));
                        true
                    }
                })
            }
            _ => Ok(self.const_count(le, "array length")? == n),
        }
    }

    /// Match type pattern `pat` against type `t`, binding polymorphic names.
    pub(super) fn poly_match(&mut self, pat: &'a Expr, t: TypeId, b: &mut Bindings) -> PResult<bool> {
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
                TypeKind::Pointer(e) => Ok(self.pointee_subtype(self.ex(x), e)? || self.poly_match_pointee(self.ex(x), e, b)?),
                _ => Ok(false),
            },
            ExprKind::MultiPointerType(x) => match kind {
                TypeKind::MultiPointer(e) => Ok(self.pointee_subtype(self.ex(x), e)? || self.poly_match_pointee(self.ex(x), e, b)?),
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
            // `[dynamic; $N]$E` (M7): the capacity binds or matches like an array count
            // (upstream `subst_unify`).
            ExprKind::FixedDynArrayType { cap, elem } => match kind {
                TypeKind::FixedDynArray { cap: n, elem: e } => {
                    let ce = self.ex(cap);
                    let cap_ok = self.poly_count(ce, n, b)?;
                    Ok(cap_ok && self.poly_match(self.ex(elem), e, b)?)
                }
                _ => Ok(false),
            },
            ExprKind::ArrayType { len: Some(len), elem } => match kind {
                TypeKind::Array { len: n, elem: e } => {
                    let le = self.ex(len);
                    let len_ok = self.poly_count(le, n, b)?;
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
            // `Name(args)` of a polymorphic record (M5): `t` must be an instance of it, and
            // each argument pattern matches the instance's binding.
            ExprKind::Call { callee, args } if self.has_poly(pat) => {
                let Some(ti) = self.record_template_of(self.ex(callee))? else {
                    return err(at(pat.span), Category::Unsupported, format!("the polymorphic pattern '{}' is not supported by Vili yet", self.text(pat)));
                };
                // A distinct type of an instance matches as the instance (M7, core:odin/doc-format
                // `String :: distinct Array(byte)`; upstream `base_type`).
                let mut inst = t;
                let mut steps = 0;
                while self.record_instance_info(inst).is_none()
                    && steps < super::limits::MAX_DISTINCT_STEPS
                    && let Some(&d) = self.out.distinct_of.get(&inst)
                {
                    inst = d;
                    steps += 1;
                }
                let Some((it, ib)) = self.record_instance_info(inst).cloned() else { return Ok(false) };
                if it != ti {
                    return Ok(false);
                }
                let args = self.ls(args);
                for (k, &a) in args.iter().enumerate() {
                    let ae = strip_parens(self.file, self.ex(a));
                    let (ae, slot) = match ae.kind {
                        ExprKind::FieldValue { field, value } => {
                            let fname = self.text(self.ex(field));
                            match ib.iter().position(|(n, _)| self.sym_str(*n) == fname) {
                                Some(i) => (strip_parens(self.file, self.ex(value)), i),
                                None => return Ok(false),
                            }
                        }
                        _ => (ae, k),
                    };
                    let Some((_, binding)) = ib.get(slot).cloned() else { return Ok(false) };
                    match binding {
                        Binding::Type(bt) => {
                            if !self.poly_match(ae, bt, b)? {
                                return Ok(false);
                            }
                        }
                        Binding::Agg(..) => return Ok(false),
                        Binding::Const(ct, v) => match ae.kind {
                            ExprKind::PolyType { name, .. } => match b.iter().find(|(x, _)| *x == name.sym) {
                                Some((_, Binding::Const(_, pv))) => {
                                    if *pv != v {
                                        return Ok(false);
                                    }
                                }
                                Some(_) => return Ok(false),
                                None => self.bind(b, name.sym, Binding::Const(ct, v)),
                            },
                            _ => {
                                // The parameter's type is the hint (M5.5 hardening: `E(.A, $T)`,
                                // upstream test 7708).
                                let op = self.expr(ae, Some(ct))?;
                                if op.val.as_ref().map(|x| self.coerce_untyped(x, op.ty, ct)) != Some(v) {
                                    return Ok(false);
                                }
                            }
                        },
                    }
                }
                Ok(true)
            }
            // `proc(T) -> $U` (M5): an argument of a procedure type with as many parameters
            // and results, each matching (upstream `is_polymorphic_type_assignable`).
            ExprKind::Proc(i) if self.has_poly(pat) => {
                let lit = &self.file.procs[i as usize];
                let TypeKind::Proc(sig) = kind else { return Ok(false) };
                if lit.params.len() != sig.params.len() || lit.results.len() != sig.results.len() {
                    return Ok(false);
                }
                for (p, &pt) in lit.params.iter().zip(sig.params.iter()) {
                    let Some(pty) = p.ty else {
                        return err(at(pat.span), Category::Unsupported, format!("the polymorphic pattern '{}' is not supported by Vili yet", self.text(pat)));
                    };
                    if !self.poly_match(self.ex(pty), pt, b)? {
                        return Ok(false);
                    }
                }
                for (&(_, r), &rt) in lit.results.iter().zip(sig.results.iter()) {
                    if !self.poly_match(self.ex(r), rt, b)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            // `#soa[]$E`, `#soa[dynamic]$E`, `#soa[$N]$E` (M7, upstream `subst_unify` on
            // `soa_elem`): the kind must agree, the element (and the length) bind.
            ExprKind::TypeDirective { name, arg: None, ty } if self.nm(&name) == "soa" => {
                let TypeKind::Struct(crate::types::StructType { soa: Some(s), .. }) = kind else { return Ok(false) };
                use crate::types::SoaKind;
                match (self.ex(ty).kind, s.kind) {
                    (ExprKind::SliceType(x), SoaKind::Slice) | (ExprKind::DynArrayType(x), SoaKind::Dynamic) => self.poly_match(self.ex(x), s.elem, b),
                    (ExprKind::ArrayType { len: Some(len), elem }, SoaKind::Fixed)
                    | (ExprKind::FixedDynArrayType { cap: len, elem }, SoaKind::FixedDynamic) => {
                        let le = self.ex(len);
                        let n = s.count;
                        let len_ok = self.poly_count(le, n, b)?;
                        Ok(len_ok && self.poly_match(self.ex(elem), s.elem, b)?)
                    }
                    _ => Ok(false),
                }
            }
            // `#simd[$N]$E` (M7, core:simd `to_array`): like an array pattern.
            ExprKind::TypeDirective { name, arg: None, ty } if self.nm(&name) == "simd" => match (self.ex(ty).kind, kind) {
                (ExprKind::ArrayType { len: Some(len), elem }, TypeKind::Simd { len: n, elem: e }) => {
                    Ok(self.poly_count(self.ex(len), n, b)? && self.poly_match(self.ex(elem), e, b)?)
                }
                _ => Ok(false),
            },
            // `#sparse`/... types are not supported, so no argument has one.
            ExprKind::TypeDirective { name, .. } if self.nm(&name) != "simd" => Ok(false),
            _ if self.has_poly(pat) => {
                err(at(pat.span), Category::Unsupported, format!("the polymorphic pattern '{}' is not supported by Vili yet", self.text(pat)))
            }
            // `$T/Maybe`: a specialization by a polymorphic record matches any of its
            // instances (M5).
            ExprKind::Ident(_) | ExprKind::Selector { .. } if self.record_template_of(pat)?.is_some() => {
                let ti = self.record_template_of(pat)?;
                Ok(self.record_instance_info(t).is_some_and(|(it, _)| Some(*it) == ti))
            }
            _ => {
                // A plain type (possibly naming earlier bindings): `t` must be it.
                let p = self.resolve_type(pat)?;
                let pb = self.out.tt.base(p).unwrap_or(p);
                // Two different named types never match, even with the same fields (M5.5
                // hardening: `^Other` satisfied `$T/^Node`; upstream "does not satisfy the
                // polymorphic constraint").
                // A `distinct` copy of `p` (at any depth) satisfies it by value, but not
                // behind a pointer (official: `Bar` is a `Foo`, `^Bar` is not a `^Foo`;
                // test_issue_distinct_constraint).
                let named = |x: TypeId| self.out.tt.base(x).is_some_and(|b| b != x);
                if named(p) && named(t) && !self.out.tt.identical(p, t) {
                    if self.poly_pointee == 0 {
                        let mut d = t;
                        while let Some(&up) = self.out.distinct_of.get(&d) {
                            if self.out.tt.identical(up, p) {
                                return Ok(true);
                            }
                            d = up;
                        }
                    }
                    return Ok(false);
                }
                // M7 (odin-http `cb: $C/proc(op: ^Operation, p: T)`): procedure types are
                // identical whatever their parameter names (upstream `are_types_identical`),
                // though the names are part of the interned type.
                Ok(p == t || pb == base || (pb.core() == Core::Proc && self.out.tt.identical(pb, base)))
            }
        }
    }

    /// The instance of template `pid` for bindings `b` (created and its body queued on
    /// first use).
    /// The file a template is declared in and the scopes (beyond the universe) it sees:
    /// none but its file's for a top-level template, the enclosing constants for a nested one.
    fn template_env(&self, pid: usize) -> (usize, Vec<Scope>) {
        match self.nested_templates.get(&pid) {
            Some(t) => (t.file, t.scopes.clone()),
            None => {
                let di = self.out.procs[pid].decl.expect("template declaration");
                (self.file.decl_file[di] as usize, Vec::new())
            }
        }
    }

    /// An instance of a nested template (M5): its signature with the bindings in scope, then
    /// its body, both in the template's captured scopes.
    fn instantiate_nested(&mut self, pid: usize, b: Bindings, key: (usize, String)) -> PResult<usize> {
        let t = self.nested_templates[&pid].clone();
        let file: &'a File = self.file;
        let lit: &'a ProcLit = &file.procs[t.lit as usize];
        let prev = self.enter_file(t.file);
        let saved = self.scopes.split_off(1);
        let saved_proc = self.cur_proc.take();
        let saved_deferred = std::mem::take(&mut self.deferred_lits);
        self.scopes.extend(t.scopes);
        // The template's own name, declared after its scopes were captured: its body may
        // call it (M5.5).
        let mut own = Scope::default();
        let s = self.add_sym(Some(t.name.sym), Span::new(0, 0), SymKind::Proc(pid));
        own.insert(t.name.sym, s);
        self.scopes.push(own);
        let mut sc = Scope::default();
        for (n, binding) in &b {
            let kind = binding.sym_kind();
            let s = self.add_sym(Some(*n), Span::new(0, 0), kind);
            sc.insert(*n, s);
        }
        self.scopes.push(sc.clone());
        self.instantiating = true;
        let id = self.next_inst;
        self.next_inst += 1;
        let saved_inst = self.out.inst.replace(id);
        // The body is checked after the instance is registered, so that a recursive call
        // with the same bindings finds it (M5.5).
        self.deferred_lits.push(Vec::new());
        let r = self.where_clauses(&lit.where_clauses).and_then(|_| self.proc_literal(Some(&t.name), t.lit, lit, true));
        let pending = self.deferred_lits.pop().unwrap_or_default();
        let r = r.and_then(|inst| {
            let p = &mut self.out.procs[inst];
            p.instance = Some(Rc::new(sc));
            p.inst = id;
            self.poly_instances.insert(key, inst);
            self.inst_depth.insert(inst, self.nested_depth);
            self.instantiating = false;
            for (pid, lit) in pending {
                self.nested_body(pid, lit)?;
            }
            Ok(inst)
        });
        self.out.inst.set(saved_inst);
        self.instantiating = false;
        self.scopes.truncate(1);
        self.scopes.extend(saved);
        self.cur_proc = saved_proc;
        self.deferred_lits = saved_deferred;
        self.leave(prev);
        r
    }

    /// Debug builds: an instance key (the bindings' `Debug` text) must name one set of
    /// bindings, so a cached instance is never reused for different bindings (M7.5,
    /// INVARIANTS §9 item 7).
    pub(super) fn check_instance_key(&mut self, record: bool, key: &(usize, String), b: &Bindings) {
        if cfg!(debug_assertions) {
            let k = (record, key.0, key.1.clone());
            match self.instance_bindings.get(&k) {
                Some(old) => assert!(old == b, "two sets of polymorphic bindings with the instance key {}", key.1),
                None => {
                    self.instance_bindings.insert(k, b.clone());
                }
            }
        }
    }

    /// The instance of template `pid` for bindings `b`, created by a call at `at` (the
    /// callee) in the procedure being checked. A new instance is one level deeper than that
    /// procedure; beyond [`MAX_INSTANTIATION_DEPTH`] levels the template instantiates itself
    /// with new bindings forever, reported as upstream `check_polymorphic_instantiation_depth`
    /// (M5.5, audit A-04: Vili kept instantiating until it ran out of memory).
    pub(super) fn instantiate(&mut self, pid: usize, b: Bindings, at: Span) -> PResult<usize> {
        let key = (pid, format!("{b:?}"));
        self.check_instance_key(false, &key, &b);
        if let Some(&i) = self.poly_instances.get(&key) {
            return Ok(i);
        }
        let depth = self.cur_proc.and_then(|p| self.inst_depth.get(&p).copied()).unwrap_or(0).max(self.nested_depth) + 1;
        if depth > MAX_INSTANTIATION_DEPTH {
            let name = self.out.procs[pid].name.clone();
            return Err(too_deep(at, &name));
        }
        let inst = if self.nested_templates.contains_key(&pid) {
            let saved = std::mem::replace(&mut self.nested_depth, depth);
            let r = self.instantiate_nested(pid, b, key);
            self.nested_depth = saved;
            r?
        } else {
            self.instantiate_global(pid, b, key)?
        };
        self.inst_depth.insert(inst, depth);
        Ok(inst)
    }

    fn instantiate_global(&mut self, pid: usize, b: Bindings, key: (usize, String)) -> PResult<usize> {
        let di = self.out.procs[pid].decl.expect("template declaration");
        let Decl::Proc { name, lit, attrs } = &self.file.decls[di] else { unreachable!() };
        let prev = self.enter_file(self.file.decl_file[di] as usize);
        let saved = self.scopes.split_off(1);
        let saved_proc = self.cur_proc.take();
        let mut sc = Scope::default();
        for (n, binding) in &b {
            let kind = binding.sym_kind();
            let s = self.add_sym(Some(*n), Span::new(0, 0), kind);
            sc.insert(*n, s);
        }
        self.scopes.push(sc.clone());
        self.instantiating = true;
        let id = self.next_inst;
        self.next_inst += 1;
        let saved_inst = self.out.inst.replace(id);
        let r = self.proc_signature(name, lit, attrs, Some(di), false);
        // `where` clauses, with the bindings in scope (upstream `evaluate_where_clauses`).
        let r = r.and_then(|inst| self.where_clauses(&lit.where_clauses).map(|_| inst));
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

    /// The record template `e` names (an identifier or `pkg.Name`), if any.
    pub(super) fn record_template_of(&mut self, e: &'a Expr) -> PResult<Option<usize>> {
        let e = strip_parens(self.file, e);
        let s = match e.kind {
            ExprKind::Ident(sym) => self.lookup(sym),
            ExprKind::Selector { x, name } => self.package_selector(self.ex(x), &name)?,
            _ => None,
        };
        let Some(s) = s else { return Ok(None) };
        self.resolve_sym(s)?;
        Ok(match self.out.syms[s].kind {
            SymKind::RecordTemplate(i) => Some(i),
            _ => None,
        })
    }

    /// Do the `where` clauses of template `pid` hold for bindings `b`? A procedure group
    /// drops a member whose clauses do not (upstream `check_proc_group`; M5.5:
    /// `big.set(x, "12")` chose `int_set_from_integer` with `T = string`). A clause that is
    /// not a constant boolean is left to the instantiation to report.
    pub(super) fn where_holds(&mut self, pid: usize, b: &Bindings) -> PResult<bool> {
        let file: &'a File = self.file;
        let Some(lit) = self.out.proc_lit(file, pid) else { return Ok(true) };
        if lit.where_clauses.is_empty() {
            return Ok(true);
        }
        let (f, outer) = self.template_env(pid);
        let prev = self.enter_file(f);
        let saved = self.scopes.split_off(1);
        self.scopes.extend(outer);
        let mut sc = Scope::default();
        for (n, binding) in b {
            let kind = binding.sym_kind();
            let s = self.add_sym(Some(*n), Span::new(0, 0), kind);
            sc.insert(*n, s);
        }
        self.scopes.push(sc);
        let id = self.next_inst;
        self.next_inst += 1;
        let saved_inst = self.out.inst.replace(id);
        let mut holds = Ok(true);
        for &w in &lit.where_clauses {
            match self.expr(self.ex(w), None) {
                Ok(op) if matches!(op.val, Some(ConstVal::Bool(false))) => {
                    holds = Ok(false);
                    break;
                }
                Ok(_) => {}
                Err(e) if e.cat == Category::Unsupported => {
                    holds = Err(e);
                    break;
                }
                Err(_) => {}
            }
        }
        self.out.inst.set(saved_inst);
        self.scopes.truncate(1);
        self.scopes.extend(saved);
        self.leave(prev);
        holds
    }

    /// Upstream `evaluate_where_clauses`: each clause must be a constant `true`.
    pub(super) fn where_clauses(&mut self, clauses: &[ExprId]) -> PResult<()> {
        for &w in clauses {
            let we = self.ex(w);
            let op = self.expr(we, None)?;
            match op.val {
                Some(ConstVal::Bool(true)) => {}
                Some(ConstVal::Bool(false)) => {
                    return err(at(we.span), Category::TypeMismatch, format!("'where' clause evaluated to false:\n\t{}", self.text(we)));
                }
                _ => return err(at(we.span), Category::TypeMismatch, "'where' clauses expect a constant boolean evaluation"),
            }
        }
        Ok(())
    }

    /// Whether a value of type `from` is assigned to an array `to` by broadcasting to each
    /// element (upstream `check_is_assignable_to` on `is_type_array`; M7.5: `expect_value(t,
    /// soa[i], [2]u16{..})` with `T = [3][2]u16`).
    fn broadcasts_to(&mut self, from: TypeId, to: TypeId) -> bool {
        match self.base_kind(to) {
            Some(TypeKind::Array { elem, .. }) => self.implicitly(from, elem) || self.broadcasts_to(from, elem),
            _ => false,
        }
    }
}

/// Upstream `MAX_POLYMORPHIC_INSTANTIATION_DEPTH` ("instantiations within core, vendor, examples,
/// and tests nest at most 9 deep").
pub(super) const MAX_INSTANTIATION_DEPTH: u32 = 100;

/// Upstream's diagnostic for a polymorphic procedure or record instantiating itself with new
/// bindings at every level.
pub(super) fn too_deep(at: Span, name: &str) -> Diag {
    Diag::new(
        at,
        Category::InvalidOp,
        format!(
            "Polymorphic instantiations are nested too deeply: the limit is {MAX_INSTANTIATION_DEPTH} levels. '{name}' probably instantiates itself with a new type each time"
        ),
    )
}
