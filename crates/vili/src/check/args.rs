//! Call arguments (M4): positional and named arguments, default values (including
//! `#caller_location`), Odin variadic parameters and C variadic arguments, following the
//! official compiler (dev-2026-12, `check_call_arguments_internal`).
//!
//! The result is one [`ArgSrc`] per parameter (then the C variadic extras), recorded for
//! the lowering in `Checked::call_args`. Arguments are evaluated in parameter order.

use super::decl::SigInfo;
use super::*;
use crate::types::TypeKind;

/// Where the value of one parameter of a call comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum ArgSrc {
    /// An argument expression.
    Expr(ExprId),
    /// The parameter's default value expression (checked in the callee's declaration).
    Default(ExprId),
    /// The default value of a parameter of a polymorphic instance, which may name its
    /// bindings (`x: $T = T(3)`): checked and evaluated in the instance's context (M5.5
    /// hardening, upstream test 4578).
    InstDefault { expr: ExprId, inst: u32 },
    /// `#caller_location`: the location of the call (the start of the callee
    /// expression) and the calling procedure's name.
    Location(Rc<Location>),
    /// `#caller_expression`: the rendered text of the call or of one argument (upstream
    /// `expr_to_string_exact`).
    CallerExpr(Rc<str>),
    /// The arguments collected by an Odin variadic parameter `..T` (a slice of `T`):
    /// `Expr` or `Tuple` sources.
    Variadic(Vec<ArgSrc>),
    /// Result `index` of a call with several results passed as several arguments (M5,
    /// upstream `check_unpack_arguments`: `fmt.println(f())`). The call is evaluated once.
    Tuple { call: ExprId, index: u32 },
    /// A C variadic argument (after the fixed parameters).
    CVararg(ExprId),
}

/// A `runtime.Source_Code_Location` value known at compile time.
#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    pub file_path: String,
    pub line: i32,
    pub column: i32,
    pub procedure: String,
    /// The `Source_Code_Location` type.
    pub ty: TypeId,
}

/// What argument checking needs to know about a callee.
#[derive(Debug, PartialEq)]
pub(super) struct CalleeView {
    pub name: String,
    pub params: Vec<TypeId>,
    pub names: Vec<String>,
    pub defaults: Vec<Option<ExprId>>,
    pub variadic: Option<usize>,
    pub c_vararg: bool,
    /// The element type of a typed `#c_vararg ..T` (None: `..any`).
    pub c_vararg_elem: Option<TypeId>,
    /// Compile-time (`$`) parameters of a polymorphic instance: their arguments are
    /// checked by inference and not passed (M4).
    pub consts: Vec<bool>,
    /// `#any_int` parameters (M5.5): any integer or enum argument converts to them.
    pub any_int: Vec<bool>,
    /// The callee, when it is an instance of a polymorphic procedure.
    pub instance: Option<usize>,
}

impl<'a> Checker<'a> {
    /// `#caller_expression(..)`, parsed as a directive with arguments or as a call of one.
    fn is_caller_expression(&self, de: &Expr) -> bool {
        match de.kind {
            ExprKind::Directive { name, .. } => self.nm(&name) == "caller_expression",
            ExprKind::Call { callee, .. } => matches!(self.ex(callee).kind, ExprKind::Directive { name, .. } if self.nm(&name) == "caller_expression"),
            _ => false,
        }
    }

    /// The view of procedure `pid` for checking a call's arguments, built on first use.
    /// A view depends only on the procedure's checked signature and declaration, which do
    /// not change once the procedure can be called.
    pub(super) fn callee_view(&mut self, pid: usize) -> std::rc::Rc<CalleeView> {
        if let Some(v) = self.callee_views.get(&pid) {
            debug_assert_eq!(**v, self.build_callee_view(pid), "callee view of procedure {pid} changed");
            return v.clone();
        }
        let v = std::rc::Rc::new(self.build_callee_view(pid));
        self.callee_views.insert(pid, v.clone());
        v
    }

    fn build_callee_view(&self, pid: usize) -> CalleeView {
        let p = &self.out.procs[pid];
        let mut cv = CalleeView {
            name: p.name.clone(),
            params: p.params.clone(),
            names: p.param_names.clone(),
            defaults: p.defaults.clone(),
            variadic: p.variadic,
            c_vararg: p.c_vararg,
            c_vararg_elem: self.out.c_vararg_elems.get(&pid).copied(),
            consts: vec![false; p.params.len()],
            any_int: self.any_int_params(pid),
            instance: p.instance.is_some().then_some(pid),
        };
        if p.instance.is_some()
            && let Some(lit) = self.out.proc_lit(self.file, pid)
            && lit.params.iter().any(|x| x.has(pflag::POLY_CONST))
        {
            // Re-align with the template's parameter list.
            let (mut params, mut names, mut defaults, mut consts) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let mut variadic = None;
            let mut k = 0;
            for x in lit.params.iter().filter(|x| !x.c_vararg) {
                if x.has(pflag::POLY_CONST) {
                    params.push(TypeId::INVALID);
                    names.push(self.nm(&x.name).to_string());
                    defaults.push(None);
                    consts.push(true);
                } else {
                    if p.variadic == Some(k) {
                        variadic = Some(params.len());
                    }
                    params.push(p.params[k]);
                    names.push(p.param_names[k].clone());
                    defaults.push(p.defaults[k]);
                    consts.push(false);
                    k += 1;
                }
            }
            cv.params = params;
            cv.names = names;
            cv.defaults = defaults;
            cv.any_int = lit.params.iter().filter(|x| !x.c_vararg).map(|x| x.has(pflag::ANY_INT)).collect();
            cv.consts = consts;
            cv.variadic = variadic;
        }
        cv
    }

    /// Which parameters of `pid` are `#any_int` (one entry per parameter of `params`).
    pub(super) fn any_int_params(&self, pid: usize) -> Vec<bool> {
        let n = self.out.procs[pid].params.len();
        match self.out.proc_lit(self.file, pid) {
            Some(lit) if lit.params.iter().any(|x| x.has(pflag::ANY_INT)) => {
                let v: Vec<bool> = lit.params.iter().filter(|x| !x.c_vararg && !x.has(pflag::POLY_CONST)).map(|x| x.has(pflag::ANY_INT)).collect();
                if v.len() == n { v } else { vec![false; n] }
            }
            _ => vec![false; n],
        }
    }

    /// Does argument `o` (of expression `x`) fit `#any_int` parameter type `t`? Upstream
    /// `eval_param_and_score`: an integer or enum value converts to an integer parameter; a
    /// constant must be representable.
    pub(super) fn any_int_fits(&self, x: &Expr, ty: TypeId, val: Option<&ConstVal>, is_type: bool, t: TypeId) -> bool {
        if is_type || !t.native().is_integer() {
            return false;
        }
        let from_ok = ty.native().is_integer() || ty.core() == Core::Enum || matches!(ty, TypeId::UNTYPED_INT | TypeId::UNTYPED_RUNE);
        if !from_ok {
            return false;
        }
        match val {
            Some(v) => self.represent(x, v, ty, t, false).is_ok(),
            None => true,
        }
    }

    /// Check the arguments of call `e` against `cv` and record their sources.
    pub(super) fn check_args(&mut self, e: &Expr, callee: &Expr, cv: &CalleeView, args: &'a [ExprId]) -> PResult<()> {
        let n = cv.params.len();
        let mut src: Vec<Option<ArgSrc>> = vec![None; n];
        let mut extras = Vec::new();
        let mut variadic_args: Vec<ArgSrc> = Vec::new();
        // Positional call arguments already checked (to find calls with several results).
        let mut prechecked: FxHashSet<ExprId> = FxHashSet::default();
        let mut tuple_tys: FxHashMap<ExprId, Vec<TypeId>> = FxHashMap::default();
        let mut spread = false;
        let mut named_seen = false;
        let mut pos = 0usize;
        for &a in args {
            let ae = self.ex(a);
            if let ExprKind::FieldValue { field: name, value } = ae.kind {
                named_seen = true;
                let pname = self.text(self.ex(name));
                let Some(i) = cv.names.iter().position(|n| *n == pname) else {
                    return err(at(self.ex(name).span), Category::Undeclared, format!("No parameter named '{pname}' for this procedure type"));
                };
                if src[i].is_some() || (Some(i) == cv.variadic && !variadic_args.is_empty()) {
                    return err(at(self.ex(name).span), Category::Redeclared, format!("Duplicate parameter '{pname}' in procedure call"));
                }
                // A named variadic argument is the slice itself, as `..s` (M7: upstream;
                // ols `cons(elems = {lhs, rhs})`; Vili took it as one element).
                src[i] = Some(ArgSrc::Expr(value));
                continue;
            }
            if named_seen {
                return err(at(ae.span), Category::Syntax, "Positional arguments are not allowed after named arguments");
            }
            if Some(pos) == cv.variadic
                && let ExprKind::Spread(x) = ae.kind
            {
                // `..s` passes a slice as the variadic parameter itself.
                src[pos] = Some(ArgSrc::Expr(x));
                spread = true;
                pos += 1;
                continue;
            }
            // A call with several results passes each result as an argument (M5,
            // upstream `check_unpack_arguments`); `#optional_ok` calls pass one value.
            let inner = strip_parens(self.file, ae);
            let several = match inner.kind {
                // `f(**s)` and `f(expand_values(s))` (M7): one argument per field.
                ExprKind::Unary { op: UnaryOp::ExpandValues, .. } => true,
                ExprKind::Call { callee: c, .. } if self.is_expand_values(self.ex(c)) => true,
                ExprKind::Call { callee: c, .. } => self.may_have_several_results(self.ex(c)) && self.optional_results(inner).is_none(),
                _ => false,
            };
            let items: Vec<ArgSrc> = if several {
                let o = self.expr(ae, None)?;
                prechecked.insert(a);
                match o.kind {
                    OpKind::Tuple(ts) => {
                        tuple_tys.insert(a, ts.to_vec());
                        (0..ts.len()).map(|j| ArgSrc::Tuple { call: a, index: j as u32 }).collect()
                    }
                    _ => vec![ArgSrc::Expr(a)],
                }
            } else {
                vec![ArgSrc::Expr(a)]
            };
            for item in items {
                if Some(pos) == cv.variadic {
                    variadic_args.push(item);
                } else if pos < n {
                    src[pos] = Some(item);
                    pos += 1;
                } else if cv.c_vararg {
                    match item {
                        ArgSrc::Expr(x) => extras.push(x),
                        _ => {
                            return err(
                                at(ae.span),
                                Category::Unsupported,
                                "a call with several results passed as #c_vararg arguments is not supported by Vili yet",
                            );
                        }
                    }
                } else {
                    return err(
                        at(callee.span),
                        Category::ArgCount,
                        format!("Too many arguments for '{}', expected {} arguments, got {}", cv.name, n, args.len()),
                    );
                }
            }
        }
        if let Some(v) = cv.variadic
            && !spread
            && src[v].is_none()
        {
            src[v] = Some(ArgSrc::Variadic(std::mem::take(&mut variadic_args)));
        }
        // Missing parameters take their defaults.
        for i in 0..n {
            if src[i].is_some() || cv.consts[i] {
                continue;
            }
            match cv.defaults[i] {
                Some(d) => {
                    let de = self.ex(d);
                    src[i] = Some(match de.kind {
                        ExprKind::Directive { name, .. } if self.nm(&name) == "caller_location" => ArgSrc::Location(Rc::new(self.location_of(callee.span)?)),
                        ExprKind::Directive { name, args: da } if self.nm(&name) == "caller_expression" && self.ls(da).is_empty() => {
                            ArgSrc::CallerExpr(Rc::from(self.text(e)))
                        }
                        // `#caller_expression(param)`: the argument passed for the named
                        // parameter (M5.5: the directive's own arguments were ignored, so
                        // core:testing `expect_value` reported the whole call).
                        ExprKind::Directive { args: da, .. } | ExprKind::Call { args: da, .. } if self.is_caller_expression(de) => {
                            let target = self.ls(da).first().map(|&x| self.text(self.ex(x))).unwrap_or_default();
                            let k = cv.names.iter().position(|n| *n == target);
                            let text = match k.and_then(|k| src[k].clone()) {
                                Some(ArgSrc::Expr(x)) => self.text(self.ex(x)),
                                _ => String::new(),
                            };
                            ArgSrc::CallerExpr(Rc::from(text))
                        }
                        _ if cv.instance.is_some() => {
                            // A package-level template's instance: in its file and scopes. A
                            // local template's: in the caller's scopes, which hold the
                            // template's (it is only visible there).
                            let ip = cv.instance.unwrap();
                            let decl = self.out.procs[ip].decl;
                            let inst = self.out.procs[ip].inst;
                            let prev = decl.map(|di| self.enter_file(self.file.decl_file[di] as usize));
                            let saved = self.scopes.split_off(if decl.is_some() { 1 } else { self.scopes.len() });
                            if let Some(sc) = self.out.procs[ip].instance.clone() {
                                self.scopes.push((*sc).clone());
                            }
                            let saved_proc = if decl.is_some() { self.cur_proc.take() } else { self.cur_proc };
                            let saved_inst = self.out.inst.replace(inst);
                            let r = if self.out.ty(de.id) == TypeId::INVALID {
                                self.expr(de, Some(cv.params[i])).and_then(|o| self.convert(de, &o, cv.params[i], "default parameter"))
                            } else {
                                Ok(())
                            };
                            self.out.inst.set(saved_inst);
                            self.cur_proc = saved_proc;
                            let keep = if decl.is_some() { 1 } else { self.scopes.len() - 1 };
                            self.scopes.truncate(keep);
                            self.scopes.extend(saved);
                            if let Some(prev) = prev {
                                self.leave(prev);
                            }
                            r?;
                            ArgSrc::InstDefault { expr: d, inst }
                        }
                        _ => {
                            // The default is checked once, at the first call; its names
                            // resolve where the procedure is declared (upstream checks it
                            // with the parameter list; M5.5: `perm := Permissions_Read_All
                            // + {...}` in `core:os`, called from another package). The
                            // caller's local scopes are hidden when it is in another file.
                            if self.out.ty(de.id) == TypeId::INVALID {
                                let fi = self.file.file_of(de.span.lo);
                                let other = fi != self.cur_file;
                                let prev = self.enter_file(fi);
                                let saved = if other { Some(self.scopes.split_off(1)) } else { None };
                                let r = self.expr(de, Some(cv.params[i])).and_then(|o| self.convert(de, &o, cv.params[i], "default parameter"));
                                if let Some(sv) = saved {
                                    self.scopes.truncate(1);
                                    self.scopes.extend(sv);
                                }
                                self.leave(prev);
                                r?;
                            }
                            ArgSrc::Default(d)
                        }
                    });
                }
                None => {
                    return err(
                        at(callee.span),
                        Category::ArgCount,
                        format!("Parameter '{}' of type '{}' is missing in procedure call", cv.names[i], self.tname(cv.params[i])),
                    );
                }
            }
        }
        // Check the argument expressions against their parameter types.
        for i in 0..n {
            if cv.consts[i] {
                continue;
            }
            match src[i].clone().unwrap() {
                ArgSrc::Variadic(list) => {
                    let Some(TypeKind::Slice(elem)) = self.base_kind(cv.params[i]) else { unreachable!() };
                    for a in list {
                        self.check_arg_src(&a, elem, &prechecked, &tuple_tys, false)?;
                    }
                }
                a => self.check_arg_src(&a, cv.params[i], &prechecked, &tuple_tys, cv.any_int.get(i).copied().unwrap_or(false))?,
            }
        }
        let mut out: Vec<ArgSrc> = src.into_iter().zip(&cv.consts).filter(|(_, c)| !**c).map(|(s, _)| s.unwrap()).collect();
        for a in extras {
            self.c_vararg_arg(self.ex(a), cv.c_vararg_elem)?;
            out.push(ArgSrc::CVararg(a));
        }
        self.out.call_args.insert(self.out.key(e.id.0), out);
        Ok(())
    }

    /// Whether a call through `callee` may have several results: not a builtin procedure
    /// (whose results Vili types from the argument's context) or an intrinsic.
    /// Is `callee` the builtin `expand_values` (M7)?
    pub(super) fn is_expand_values(&self, callee: &Expr) -> bool {
        matches!(strip_parens(self.file, callee).kind, ExprKind::Ident(n)
            if self.lookup(n).is_some_and(|id| matches!(self.out.syms[id].kind, SymKind::Builtin(Builtin::ExpandValues))))
    }

    pub(super) fn may_have_several_results(&self, callee: &Expr) -> bool {
        let callee = strip_parens(self.file, callee);
        let kind_of = |s: &Self, n: Sym| s.lookup(n).map(|id| s.out.syms[id].kind.clone());
        match callee.kind {
            ExprKind::Ident(n) => !matches!(kind_of(self, n), Some(SymKind::Builtin(_) | SymKind::TypeName(_))),
            ExprKind::Selector { x, .. } => match self.ex(x).kind {
                ExprKind::Ident(p) => !matches!(kind_of(self, p), Some(SymKind::Intrinsics | SymKind::BuiltinPkg)),
                _ => true,
            },
            _ => true,
        }
    }

    /// Check one argument (an expression or one result of a call) against its parameter.
    fn check_arg_src(
        &mut self,
        a: &ArgSrc,
        t: TypeId,
        prechecked: &FxHashSet<ExprId>,
        tuple_tys: &FxHashMap<ExprId, Vec<TypeId>>,
        any_int: bool,
    ) -> PResult<()> {
        match *a {
            ArgSrc::Expr(x) => {
                let xe = self.ex(x);
                let o = if prechecked.contains(&x) { Operand::value(self.out.ty(x), self.out.const_of(x).cloned()) } else { self.expr(xe, Some(t))? };
                self.expect_value_for(xe, &o, t)?;
                if any_int && !self.out.tt.identical(o.ty, t) && !self.implicitly(o.ty, t) && self.any_int_fits(xe, o.ty, o.val.as_ref(), false, t) {
                    // The lowering converts the integer (`coerce`); an untyped constant
                    // takes the parameter's type.
                    if o.ty.is_untyped() {
                        return self.convert(xe, &o, t, "procedure argument");
                    }
                    return Ok(());
                }
                self.convert(xe, &o, t, "procedure argument")
            }
            ArgSrc::Tuple { call, index } => {
                let from = tuple_tys[&call][index as usize];
                if t.core() == Core::Any && from.core() != Core::Any {
                    // Boxed: the value's type needs its type info.
                    self.need_type_info(from);
                    Ok(())
                } else if from == t || self.out.tt.identical(from, t) || self.implicitly(from, t) {
                    Ok(())
                } else {
                    err(
                        at(self.ex(call).span),
                        Category::TypeMismatch,
                        format!(
                            "Cannot assign value '{}' of type '{}' to '{}' in a procedure argument",
                            self.text(self.ex(call)),
                            self.tname(from),
                            self.tname(t)
                        ),
                    )
                }
            }
            _ => Ok(()),
        }
    }

    /// The source location of `span` within the current procedure.
    pub(super) fn location_of(&mut self, span: Span) -> PResult<Location> {
        let ty = self.runtime_type("Source_Code_Location", span)?;
        let fi = self.file.file_of(span.lo);
        let (line, column) = self.line_col_of(span.lo);
        Ok(Location { file_path: self.file_path(fi), line: line as i32, column: column as i32, procedure: self.cur_proc_name(), ty })
    }

    /// A C variadic argument: untyped constants take their default type (an untyped
    /// string becomes a cstring); the lowering applies the C promotions.
    fn c_vararg_arg(&mut self, a: &Expr, elem: Option<TypeId>) -> PResult<()> {
        let o = self.expr(a, elem)?;
        self.expect_value(a, &o)?;
        if let Some(t) = elem {
            return self.convert(a, &o, t, "procedure argument");
        }
        if o.ty == TypeId::UNTYPED_STRING {
            return err(at(a.span), Category::Unsupported, "string literals as #c_vararg arguments (passed as an Odin 'string') are not supported by Vili yet");
        }
        let t = self.default_type_of(a, &o)?;
        if is_wide(t) {
            return no_wide(a.span, "passing as a #c_vararg argument");
        }
        if !matches!(
            t.core(),
            Core::Int(_) | Core::Bool | Core::F32 | Core::F64 | Core::Cstring | Core::Rawptr | Core::Pointer | Core::MultiPointer | Core::Enum | Core::BitSet
        ) {
            return err(at(a.span), Category::Unsupported, format!("#c_vararg arguments of type '{}' are not supported by Vili", self.tname(t)));
        }
        self.convert(a, &o, t, "procedure argument")
    }
}

impl<'a> Checker<'a> {
    /// A procedure type `proc(...)` (M4).
    pub(super) fn proc_type(&mut self, lit: &'a ProcLit) -> PResult<TypeId> {
        let cc = self.calling_convention(&lit.cc, Cc::Odin)?;
        let sig = self.signature(lit, cc, false)?;
        self.out.proc_types.entry(sig.ty).or_insert_with(|| Rc::new(ProcTypeInfo { names: sig.names, defaults: sig.defaults, variadic: sig.variadic }));
        Ok(sig.ty)
    }

    /// A constant declaration whose value is a procedure: a procedure literal (a nested
    /// procedure) or an alias of a procedure or procedure group. `None` otherwise.
    pub(super) fn proc_const(&mut self, name: &Name, value: &'a Expr) -> PResult<Option<SymKind>> {
        let v = strip_parens(self.file, value);
        match v.kind {
            ExprKind::Proc(i) => {
                let lit = &self.file.procs[i as usize];
                if lit.body.is_none() {
                    return Ok(None);
                }
                let pid = self.proc_literal(Some(name), i, lit, true)?;
                self.out.proc_lits.insert(self.out.key(v.id.0), pid);
                Ok(Some(SymKind::Proc(pid)))
            }
            ExprKind::Ident(_) | ExprKind::Selector { .. } => {
                let s = match v.kind {
                    ExprKind::Ident(sym) => self.lookup(sym),
                    // `trap :: intrinsics.trap`: an alias of an intrinsic.
                    ExprKind::Selector { x, name } if matches!(self.ex(x).kind, ExprKind::Ident(xs) if self.lookup(xs).is_some_and(|s| matches!(self.out.syms[s].kind, SymKind::Intrinsics))) => {
                        Some(self.intrinsic_sym(&name)?)
                    }
                    ExprKind::Selector { x, name } => self.package_selector(self.ex(x), &name)?,
                    _ => unreachable!(),
                };
                let Some(s) = s else { return Ok(None) };
                self.resolve_sym(s)?;
                match &self.out.syms[s].kind {
                    k @ (SymKind::Proc(_) | SymKind::ProcGroup(_) | SymKind::Builtin(_)) => {
                        let k = k.clone();
                        self.out.set_ident(v.id, s);
                        Ok(Some(k))
                    }
                    _ => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    /// A procedure literal with a body: a new procedure, whose body is checked now. It
    /// sees the enclosing scopes' constants, types and procedures, but not their variables
    /// (upstream: nested procedures do not capture).
    pub(super) fn proc_literal(&mut self, name: Option<&Name>, i: u32, lit: &'a ProcLit, defer_body: bool) -> PResult<usize> {
        let cc = self.calling_convention(&lit.cc, Cc::Odin)?;
        // M5: a polymorphic procedure declared in a body is a template instantiated, like a
        // top-level one, per call; it sees the enclosing constants, types and procedures.
        if !self.instantiating
            && let Some(n) = name
            && self.lit_is_poly(lit)
        {
            let pid = self.poly_template(n, lit, None, cc);
            self.out.procs[pid].lit = Some(i);
            let scopes = self.scopes[1..]
                .iter()
                .map(|sc| {
                    sc.iter().filter(|(_, v)| !matches!(self.out.syms[**v].kind, SymKind::Var { storage: Storage::Local, .. })).map(|(k, v)| (*k, *v)).collect()
                })
                .collect();
            self.nested_templates.insert(pid, NestedTemplate { lit: i, name: *n, file: self.cur_file, scopes });
            return Ok(pid);
        }
        let sig = self.signature(lit, cc, false)?;
        self.out
            .proc_types
            .entry(sig.ty)
            .or_insert_with(|| Rc::new(ProcTypeInfo { names: sig.names.clone(), defaults: sig.defaults.clone(), variadic: sig.variadic }));
        let pname = name.map_or_else(|| "proc".to_string(), |n| self.nm(n).to_string());
        let outer = self.cur_proc.map(|p| self.out.procs[p].link_name.clone());
        let pkg_name = self.nm(&self.file.packages.get(self.cur_pkg).map_or(self.file.package, |p| p.name)).to_string();
        let pid = self.out.procs.len();
        let link_name = match outer {
            Some(o) => format!("{o}.{pname}-{pid}"),
            None => format!("{pkg_name}.{pname}-{pid}"),
        };
        let SigInfo { params, names, results, result_names, c_vararg, c_vararg_elem, defaults, variadic, ty } = sig;
        if let Some(t) = c_vararg_elem {
            self.out.c_vararg_elems.insert(self.out.procs.len(), t);
        }
        self.out.procs.push(ProcInfo {
            target_op: None,
            features: self.pending_features.take(),
            force_inline: lit.inline == Some(true),
            name: pname,
            link_name,
            cc,
            params,
            param_names: names,
            param_syms: Vec::new(),
            results,
            result_names,
            result_syms: Vec::new(),
            abi: None,
            diverging: lit.diverging,
            c_vararg,
            foreign: false,
            export: false,
            decl: None,
            lit: Some(i),
            defaults,
            variadic,
            ty,
            poly: false,
            instance: None,
            inst: self.out.inst.get(),
            gen_ctx: false,
            optional_second: lit.tags.iter().any(|t| matches!(self.nm(t), "optional_ok" | "optional_allocator_error")),
            deps: Vec::new(),
            span: name.map_or(lit.span, |n| n.span),
            pkg: self.cur_pkg,
            body_checked: true,
            disabled: false,
            deferred: None,
        });
        if let Some(top) = self.dep_stack.last_mut() {
            top.push(Dep::Proc(pid));
        }
        if defer_body && let Some(pending) = self.deferred_lits.last_mut() {
            // A named local procedure: its body is checked at the end of the enclosing
            // block, so it sees the block's later constants and procedures (upstream checks
            // nested procedure bodies after the enclosing body).
            pending.push((pid, lit));
            return Ok(pid);
        }
        let was = std::mem::replace(&mut self.instantiating, false);
        let r = self.nested_body(pid, lit);
        self.instantiating = was;
        r?;
        Ok(pid)
    }

    /// Check the body of nested procedure `pid` with the enclosing procedure's state saved.
    pub(super) fn nested_body(&mut self, pid: usize, lit: &'a ProcLit) -> PResult<()> {
        let saved_scopes = self.scopes.split_off(1);
        for sc in &saved_scopes {
            let mut f = Scope::default();
            for (k, &v) in sc.iter() {
                if !matches!(self.out.syms[v].kind, SymKind::Var { storage: Storage::Local, .. }) {
                    f.insert(*k, v);
                }
            }
            self.scopes.push(f);
        }
        let saved_breakables = std::mem::take(&mut self.breakables);
        let saved_proc = self.cur_proc;
        let saved_defer = std::mem::replace(&mut self.defer_depth, 0);
        let r = self.check_body_lit(pid, lit);
        self.scopes.truncate(1);
        self.scopes.extend(saved_scopes);
        self.breakables = saved_breakables;
        self.cur_proc = saved_proc;
        self.defer_depth = saved_defer;
        r
    }
}
