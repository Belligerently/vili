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
    /// `#caller_location`: the location of the call (the start of the callee
    /// expression) and the calling procedure's name.
    Location(Rc<Location>),
    /// `#caller_expression`: the rendered text of the call or of one argument (upstream
    /// `expr_to_string_exact`).
    CallerExpr(Rc<str>),
    /// The arguments collected by an Odin variadic parameter `..T` (a slice of `T`).
    Variadic(Vec<ExprId>),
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
pub(super) struct CalleeView {
    pub name: String,
    pub params: Vec<TypeId>,
    pub names: Vec<String>,
    pub defaults: Vec<Option<ExprId>>,
    pub variadic: Option<usize>,
    pub c_vararg: bool,
    /// Compile-time (`$`) parameters of a polymorphic instance: their arguments are
    /// checked by inference and not passed (M4).
    pub consts: Vec<bool>,
}

impl<'a> Checker<'a> {
    pub(super) fn callee_view(&self, pid: usize) -> CalleeView {
        let p = &self.out.procs[pid];
        let mut cv = CalleeView {
            name: p.name.clone(),
            params: p.params.clone(),
            names: p.param_names.clone(),
            defaults: p.defaults.clone(),
            variadic: p.variadic,
            c_vararg: p.c_vararg,
            consts: vec![false; p.params.len()],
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
            cv.consts = consts;
            cv.variadic = variadic;
        }
        cv
    }

    /// Check the arguments of call `e` against `cv` and record their sources.
    pub(super) fn check_args(&mut self, e: &Expr, callee: &Expr, cv: &CalleeView, args: &'a [ExprId]) -> PResult<()> {
        let n = cv.params.len();
        let mut src: Vec<Option<ArgSrc>> = vec![None; n];
        let mut extras = Vec::new();
        let mut variadic_args: Vec<ExprId> = Vec::new();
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
                src[i] = Some(if Some(i) == cv.variadic { ArgSrc::Variadic(vec![value]) } else { ArgSrc::Expr(value) });
                continue;
            }
            if named_seen {
                return err(at(ae.span), Category::Syntax, "Positional arguments are not allowed after named arguments");
            }
            if Some(pos) == cv.variadic {
                if let ExprKind::Spread(x) = ae.kind {
                    // `..s` passes a slice as the variadic parameter itself.
                    src[pos] = Some(ArgSrc::Expr(x));
                    spread = true;
                    pos += 1;
                    continue;
                }
                variadic_args.push(a);
                continue;
            }
            if pos < n {
                src[pos] = Some(ArgSrc::Expr(a));
                pos += 1;
            } else if cv.c_vararg {
                extras.push(a);
            } else {
                return err(at(callee.span), Category::ArgCount, format!("Too many arguments for '{}', expected {} arguments, got {}", cv.name, n, args.len()));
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
                        ExprKind::Directive { name, .. } if self.nm(&name) == "caller_expression" => ArgSrc::CallerExpr(Rc::from(self.text(e))),
                        ExprKind::Call { callee: dc, args: da } if matches!(self.ex(dc).kind, ExprKind::Directive { name, .. } if self.nm(&name) == "caller_expression") =>
                        {
                            // The argument passed for the named parameter.
                            let target = self.ls(da).first().map(|&x| self.text(self.ex(x))).unwrap_or_default();
                            let k = cv.names.iter().position(|n| *n == target);
                            let text = match k.and_then(|k| src[k].clone()) {
                                Some(ArgSrc::Expr(x)) => self.text(self.ex(x)),
                                _ => String::new(),
                            };
                            ArgSrc::CallerExpr(Rc::from(text))
                        }
                        _ => {
                            // The default is checked once, in the context of the call
                            // (upstream evaluates it at the call site).
                            if self.out.ty(de.id) == TypeId::INVALID {
                                let o = self.expr(de, Some(cv.params[i]))?;
                                self.convert(de, &o, cv.params[i], "default parameter")?;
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
                ArgSrc::Expr(a) => {
                    let a = self.ex(a);
                    let o = self.expr(a, Some(cv.params[i]))?;
                    self.expect_value_for(a, &o, cv.params[i])?;
                    self.convert(a, &o, cv.params[i], "procedure argument")?;
                }
                ArgSrc::Variadic(list) => {
                    let Some(TypeKind::Slice(elem)) = self.base_kind(cv.params[i]) else { unreachable!() };
                    for a in list {
                        let a = self.ex(a);
                        let o = self.expr(a, Some(elem))?;
                        self.expect_value_for(a, &o, elem)?;
                        self.convert(a, &o, elem, "procedure argument")?;
                    }
                }
                _ => {}
            }
        }
        let mut out: Vec<ArgSrc> = src.into_iter().zip(&cv.consts).filter(|(_, c)| !**c).map(|(s, _)| s.unwrap()).collect();
        for a in extras {
            self.c_vararg_arg(self.ex(a))?;
            out.push(ArgSrc::CVararg(a));
        }
        self.out.call_args.insert(self.out.key(e.id.0), out);
        Ok(())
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
    fn c_vararg_arg(&mut self, a: &Expr) -> PResult<()> {
        let o = self.expr(a, None)?;
        self.expect_value(a, &o)?;
        if o.ty == TypeId::UNTYPED_STRING {
            return err(
                at(a.span),
                Category::Unsupported,
                "string literals as #c_vararg arguments (passed as an Odin 'string') are not supported by Vili (M1 subset)",
            );
        }
        let t = self.default_type_of(a, &o)?;
        if is_wide(t) {
            return no_wide(a.span, "passing as a #c_vararg argument");
        }
        if !matches!(
            t.core(),
            Core::Int(_) | Core::Bool | Core::F32 | Core::F64 | Core::Cstring | Core::Rawptr | Core::Pointer | Core::MultiPointer | Core::Enum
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
        let SigInfo { params, names, results, result_names, c_vararg, defaults, variadic, ty } = sig;
        self.out.procs.push(ProcInfo {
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
        self.nested_body(pid, lit)?;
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
