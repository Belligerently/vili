//! Declaration collection (order-independent package scope), on-demand resolution of
//! package-level declarations with cycle detection, constants and procedure signatures.

use super::*;

impl<'a> Checker<'a> {
    pub(super) fn run(&mut self) -> PResult<()> {
        self.universe();
        self.scopes.push(Scope::default());
        if self.nm(&self.file.package) != "main" {
            return err(at(self.file.package.span), Category::Unsupported, "only 'package main' is supported by Vili (M1 subset)");
        }
        self.out.tt.names.intern("_");
        // Pass 1: declare every package-level name (order independent, as in Odin).
        let mut foreign_procs: Vec<(usize, usize)> = Vec::new();
        // `foreign import` names are file-scoped (upstream: the file's scope), so a package
        // of several files may import the same name in each file: (file, name, symbol).
        let mut file_libs: Vec<(usize, crate::intern::Sym, SymId)> = Vec::new();
        let file_of = |off: u32| self.file.file_starts.partition_point(|&s| s <= off).max(1) - 1;
        for (di, d) in self.file.decls.iter().enumerate() {
            match d {
                Decl::Const { name, .. } => {
                    self.declare(name, SymKind::Pending(di))?;
                }
                Decl::Proc { name, .. } => {
                    self.declare(name, SymKind::Pending(di))?;
                }
                Decl::Var { names, .. } => {
                    for nm in self.ls(*names) {
                        self.declare(nm, SymKind::Pending(di))?;
                    }
                }
                Decl::ForeignImport { name, path, path_span } => {
                    let ok = path == "system:System" || path == "system:c" || path.ends_with(".o") || path.ends_with(".a");
                    if !ok {
                        return err(at(*path_span), Category::Unsupported, format!("foreign import path {path:?} is not supported by Vili (M1 subset)"));
                    }
                    let fi = file_of(name.span.lo);
                    if file_libs.iter().any(|&(f, n, _)| f == fi && n == name.sym) {
                        return err(at(name.span), Category::Redeclared, format!("Redeclaration of '{}' in this scope", self.nm(name)));
                    }
                    self.out.foreign_libs.push(path.clone());
                    let lib = self.out.foreign_libs.len() - 1;
                    let id = self.add_sym(Some(name.sym), name.span, SymKind::ForeignLib(lib));
                    file_libs.push((fi, name.sym, id));
                }
                Decl::ForeignBlock { procs, .. } => {
                    for (pi, (name, _)) in procs.iter().enumerate() {
                        self.declare(name, SymKind::Pending(usize::MAX))?;
                        foreign_procs.push((di, pi));
                    }
                }
            }
        }
        // Foreign procedures: check the library name and signatures.
        for (di, pi) in foreign_procs {
            let Decl::ForeignBlock { lib, procs } = &self.file.decls[di] else { unreachable!() };
            let fi = file_of(lib.span.lo);
            let local = file_libs.iter().any(|&(f, n, _)| f == fi && n == lib.sym);
            match self.lookup(lib.sym).map(|s| &self.out.syms[s].kind) {
                _ if local => {}
                Some(_) => return err(at(lib.span), Category::TypeMismatch, format!("'{}' is not a foreign library", self.nm(lib))),
                None => return err(at(lib.span), Category::Undeclared, format!("Undeclared name: {}", self.nm(lib))),
            }
            let (name, lit) = &procs[pi];
            let pid = self.proc_signature(name, lit, &[], None, true)?;
            let sym = self.lookup(name.sym).unwrap();
            self.out.syms[sym].kind = SymKind::Proc(pid);
        }
        // Pass 2: resolve all remaining package-level declarations.
        let pkg: Vec<SymId> = self.scopes[1].values().copied().collect();
        let mut pkg_sorted = pkg;
        pkg_sorted.sort();
        for s in pkg_sorted {
            self.resolve_sym(s)?;
        }
        // Every type is complete: check layouts, then lower each signature to the machine ABI.
        self.check_layouts()?;
        for pid in 0..self.out.procs.len() {
            let p = &self.out.procs[pid];
            let (params, results, cc, span) = (p.params.clone(), p.results.clone(), p.cc, p.span);
            for &t in params.iter().chain(&results) {
                self.layout_of(t, span)?;
            }
            let mode = if cc == Cc::C { crate::abi::Mode::C } else { crate::abi::Mode::Odin };
            let l = crate::abi::lower_sig(&mut self.out.tt, &params, &results, mode);
            self.out.procs[pid].abi = Some(l);
        }
        // Pass 3: procedure bodies, in declaration order.
        for pid in 0..self.out.procs.len() {
            if let Some(di) = self.out.procs[pid].decl {
                self.check_body(pid, di)?;
            }
        }
        self.check_value_sizes()?;
        let main_name = self.file.names.lookup("main");
        match main_name.and_then(|m| self.scopes[1].get(&m)).map(|s| &self.out.syms[*s].kind) {
            Some(SymKind::Proc(p)) => {
                let p = &self.out.procs[*p];
                if !p.params.is_empty() || !p.results.is_empty() || p.cc != Cc::Odin || p.c_vararg {
                    return err(at(p.span), Category::TypeMismatch, "'main' must be 'proc()' with no parameters or results");
                }
            }
            _ => return err(Span::new(0, 1), Category::Undeclared, "Undefined entry point procedure 'main'"),
        }
        let main_sym = self.scopes[1][&main_name.unwrap()];
        let SymKind::Proc(mp) = self.out.syms[main_sym].kind else { unreachable!() };
        self.out.main_proc = mp;
        Ok(())
    }

    /// Every type lowering lays out (variables and expression values) must have a layout
    /// within `MAX_SIZE`. Named types were checked by `check_layouts`; a type used only
    /// here (for example `x: [1 << 40]u8`, or `p^` for such a pointer) is refused now, at
    /// its first use, instead of being truncated to a 32-bit OIR size.
    fn check_value_sizes(&mut self) -> PResult<()> {
        use crate::types::layout::LayoutError;
        for s in 0..self.out.syms.len() {
            if let SymKind::Var { ty, .. } = self.out.syms[s].kind
                && let Err(LayoutError::TooLarge(_)) = self.out.tt.layout(ty)
            {
                let span = self.out.syms[s].span;
                self.layout_of(ty, span)?;
            }
        }
        for i in 0..self.out.types.len().min(self.file.exprs.len()) {
            let ty = self.out.types[i];
            if let Err(LayoutError::TooLarge(_)) = self.out.tt.layout(ty) {
                let span = self.file.exprs[i].span;
                self.layout_of(ty, span)?;
            }
        }
        Ok(())
    }

    /// Resolve a package-level symbol on demand (constants may refer to later constants).
    pub(super) fn resolve_sym(&mut self, s: SymId) -> PResult<()> {
        let di = match self.out.syms[s].kind {
            SymKind::Pending(di) => di,
            SymKind::InProgress => {
                let sp = self.out.syms[s].span;
                let name = self.out.syms[s].name.map_or("", |n| self.sym_str(n));
                return err(at(sp), Category::InvalidOp, format!("Cyclic reference to '{name}'"));
            }
            _ => return Ok(()),
        };
        self.out.syms[s].kind = SymKind::InProgress;
        // Package-level declarations are resolved in the package scope only.
        let saved = self.scopes.split_off(2);
        let saved_breaks = std::mem::take(&mut self.breakables);
        let saved_proc = self.cur_proc.take();
        let r = self.resolve_decl(s, di);
        self.scopes.extend(saved);
        self.breakables = saved_breaks;
        self.cur_proc = saved_proc;
        r
    }

    pub(super) fn resolve_decl(&mut self, s: SymId, di: usize) -> PResult<()> {
        let file = self.file;
        match &file.decls[di] {
            Decl::Const { name, ty, value } => {
                if ty.is_none() && self.named_type_decl(s, name, self.ex(*value))? {
                    return Ok(());
                }
                if let ExprKind::ProcGroup(procs) = self.ex(*value).kind {
                    let kind = self.proc_group(self.ls(procs))?;
                    self.out.syms[s].kind = kind;
                    return Ok(());
                }
                let kind = self.const_decl(ty.map(|t| self.ex(t)), self.ex(*value))?;
                self.out.syms[s].kind = kind;
            }
            Decl::Proc { name, attrs, lit } => {
                let pid = self.proc_signature(name, lit, attrs, Some(di), false)?;
                self.out.syms[s].kind = SymKind::Proc(pid);
            }
            Decl::Var { names, ty, values, span } => {
                let (names, values) = (self.ls(*names), self.ls(*values));
                // All names of one declaration are resolved together.
                let syms: Vec<SymId> = names.iter().map(|n| self.scopes[1].get(&n.sym).copied().unwrap_or(s)).collect();
                for &os in &syms {
                    self.out.syms[os].kind = SymKind::InProgress;
                }
                let declared = match ty {
                    Some(t) => Some(self.resolve_type(self.ex(*t))?),
                    None => None,
                };
                if !values.is_empty() && values.len() != names.len() {
                    return err(at(names[0].span), Category::ArgCount, format!("Assignment count mismatch '{}' = '{}'", names.len(), values.len()));
                }
                if values.is_empty() && declared.is_none() {
                    return err(at(*span), Category::Syntax, "Expected a type or a value in the declaration");
                }
                for (i, nm) in names.iter().enumerate() {
                    let (gty, init) = if let Some(&v) = values.get(i) {
                        let v = self.ex(v);
                        let op = self.expr(v, declared)?;
                        let t = match declared {
                            Some(t) => t,
                            None => self.default_type_of(v, &op)?,
                        };
                        self.convert(v, &op, t, "variable declaration")?;
                        let cv = self.out.const_of(v.id).cloned();
                        let is_nil = matches!(self.sym_kind_of(v), Some(SymKind::Nil));
                        if cv.is_none() && !is_nil {
                            return err(at(v.span), Category::Unsupported, "global variable initializers that are not constant are not supported by Vili yet");
                        }
                        (t, cv)
                    } else {
                        (declared.unwrap(), None)
                    };
                    self.check_storable(gty, nm.span)?;
                    let name = self.nm(nm).to_string();
                    self.out.globals.push(GlobalInfo { link_name: format!("main.{name}"), name, ty: gty, init });
                    let gi = self.out.globals.len() - 1;
                    self.out.syms[syms[i]].kind = SymKind::Var { ty: gty, storage: Storage::Global(gi), mutable: true, is_param: false };
                }
            }
            _ => unreachable!("not a pending declaration"),
        }
        Ok(())
    }

    pub(super) fn const_decl(&mut self, ty: Option<&Expr>, value: &Expr) -> PResult<SymKind> {
        let declared = match ty {
            Some(t) => Some(self.resolve_type(t)?),
            None => None,
        };
        let op = self.expr(value, declared)?;
        match op.kind {
            OpKind::TypeExpr(t) if declared.is_none() => return Ok(SymKind::TypeName(t)),
            OpKind::TypeExpr(_) => return err(at(value.span), Category::TypeMismatch, "a type cannot be the value of a typed constant"),
            OpKind::ProcRef | OpKind::Builtin(_) => {
                return err(at(value.span), Category::Unsupported, "procedure aliases are not supported by Vili (M1 subset)");
            }
            OpKind::NoValue | OpKind::Tuple(_) => return err(at(value.span), Category::TypeMismatch, "Expected a constant value"),
            OpKind::Value => {}
        }
        let Some(_) = op.val else {
            return err(at(value.span), Category::TypeMismatch, "Expected a constant value for this constant declaration");
        };
        let t = match declared {
            Some(t) => {
                self.convert(value, &op, t, "constant declaration")?;
                t
            }
            None => op.ty,
        };
        let val = self.out.const_of(value.id).cloned().or(op.val).unwrap();
        Ok(SymKind::Const { ty: t, val })
    }

    /// `proc{a, b, ...}`: every member must be a procedure.
    pub(super) fn proc_group(&mut self, procs: &'a [ExprId]) -> PResult<SymKind> {
        let mut pids = Vec::new();
        for &p in procs {
            let pe = self.ex(p);
            let ExprKind::Ident(sym) = pe.kind else {
                return err(at(pe.span), Category::TypeMismatch, "Expected a procedure in a procedure group");
            };
            let Some(s) = self.lookup(sym) else {
                return err(at(pe.span), Category::Undeclared, format!("Undeclared name: {}", self.sym_str(sym)));
            };
            self.resolve_sym(s)?;
            self.out.set_ident(pe.id, s);
            match &self.out.syms[s].kind {
                SymKind::Proc(pid) => {
                    if pids.contains(pid) {
                        return err(at(pe.span), Category::Redeclared, format!("'{}' appears more than once in the procedure group", self.sym_str(sym)));
                    }
                    pids.push(*pid);
                }
                SymKind::ProcGroup(_) => return err(at(pe.span), Category::Unsupported, "nested procedure groups are not supported by Vili"),
                _ => return err(at(pe.span), Category::TypeMismatch, format!("'{}' is not a procedure", self.sym_str(sym))),
            }
        }
        Ok(SymKind::ProcGroup(pids))
    }

    pub(super) fn sym_kind_of(&self, e: &Expr) -> Option<&SymKind> {
        self.out.ident(strip_parens(self.file, e).id).map(|s| &self.out.syms[s].kind)
    }

    pub(super) fn check_storable(&self, t: TypeId, span: Span) -> PResult<()> {
        if t == TypeId::CSTRING {
            return err(at(span), Category::Unsupported, "cstring variables are not supported by Vili (M1 subset)");
        }
        Ok(())
    }

    pub(super) fn proc_signature(&mut self, name: &Name, lit: &ProcLit, attrs: &[Attribute], decl: Option<usize>, foreign: bool) -> PResult<usize> {
        let cc = match &lit.cc {
            None => Cc::Odin,
            Some((s, _)) if s == "odin" => Cc::Odin,
            Some((s, _)) if s == "c" || s == "cdecl" => Cc::C,
            Some((s, sp)) => return err(at(*sp), Category::Unsupported, format!("calling convention {s:?} is not supported by Vili (M1 subset)")),
        };
        if foreign && cc != Cc::C {
            return err(at(lit.span), Category::Unsupported, "foreign procedures must use the \"c\" calling convention in Vili (M1 subset)");
        }
        let mut export = false;
        let mut link_name = None;
        for a in attrs {
            match self.nm(&a.name) {
                "export" if a.value.is_none() => export = true,
                "link_name" => match a.value.map(|v| self.ex(v).kind) {
                    Some(ExprKind::Str(s)) => link_name = Some(String::from_utf8_lossy(self.file.lit(s)).into_owned()),
                    _ => return err(at(a.name.span), Category::Syntax, "link_name expects a string"),
                },
                other => return err(at(a.name.span), Category::Unsupported, format!("attribute '{other}' is not supported by Vili (M1 subset)")),
            }
        }
        if export && cc != Cc::C {
            return err(at(name.span), Category::Unsupported, "exported procedures must use the \"c\" calling convention in Vili (M1 subset)");
        }
        let mut params = Vec::new();
        let mut names = Vec::new();
        let mut c_vararg = false;
        for p in &lit.params {
            let pty = self.ex(p.ty);
            if p.c_vararg {
                if !matches!(pty.kind, ExprKind::Ident(n) if self.sym_str(n) == "any") || cc != Cc::C {
                    return err(at(pty.span), Category::Unsupported, "#c_vararg is only supported as '..any' on \"c\" procedures");
                }
                c_vararg = true;
                continue;
            }
            let t = self.resolve_type(pty)?;
            self.check_storable(t, pty.span).or_else(|e| if foreign { Ok(()) } else { Err(e) })?;
            params.push(t);
            names.push(self.nm(&p.name).to_string());
        }
        let mut results = Vec::new();
        let mut result_names = Vec::new();
        for (rn, r) in &lit.results {
            let r = self.ex(*r);
            let t = self.resolve_type(r)?;
            if t == TypeId::CSTRING && !foreign {
                return err(at(r.span), Category::Unsupported, "cstring results are not supported by Vili (M1 subset)");
            }
            results.push(t);
            if let Some(n) = rn {
                result_names.push(*n);
            }
        }
        if foreign && results.len() > 1 {
            return err(at(lit.span), Category::Unsupported, "foreign procedures with several results are not supported by Vili");
        }
        let mut seen: Vec<Sym> = Vec::new();
        for n in params_names_and(&lit.params, &result_names) {
            if self.nm(&n) != "_" && seen.contains(&n.sym) {
                return err(at(n.span), Category::Redeclared, format!("Redeclaration of '{}' in this scope", self.nm(&n)));
            }
            seen.push(n.sym);
        }
        if lit.diverging && !foreign {
            return err(at(lit.span), Category::Unsupported, "diverging ('-> !') Odin procedures are not supported by Vili (M1 subset)");
        }
        if c_vararg && cc != Cc::C {
            return err(at(lit.span), Category::Unsupported, "#c_vararg on non-\"c\" procedures");
        }
        let pname = self.nm(name);
        let link = if foreign || export { link_name.unwrap_or_else(|| pname.to_string()) } else { link_name.unwrap_or_else(|| format!("main.{pname}")) };
        self.out.procs.push(ProcInfo {
            name: pname.to_string(),
            link_name: link,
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
            foreign,
            export,
            decl,
            span: name.span,
        });
        Ok(self.out.procs.len() - 1)
    }

    // ------------------------------------------------------------- statements
}

/// Parameter names followed by result names (for redeclaration checks).
fn params_names_and(params: &[Param], results: &[Name]) -> Vec<Name> {
    params.iter().filter(|p| !p.c_vararg).map(|p| p.name).chain(results.iter().copied()).collect()
}
