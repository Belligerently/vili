//! Declaration collection (order-independent package scope), on-demand resolution of
//! package-level declarations with cycle detection, constants and procedure signatures.

use super::attrs::Attrs;
use super::*;
use crate::types::TypeKind;

impl<'a> Checker<'a> {
    /// `--check-all` (M5.5): an unsupported feature is recorded and checking goes on with
    /// the next declaration; any other error stops checking.
    fn tolerate(&mut self, r: PResult<()>) -> PResult<()> {
        match r {
            Err(d) if self.prog.check_all && d.cat == Category::Unsupported => {
                if !self.out.unchecked.iter().any(|u| u.span == d.span && u.msg == d.msg) {
                    self.out.unchecked.push(d);
                }
                Ok(())
            }
            r => r,
        }
    }

    /// Records a foreign library path (Vili links system libraries and object, archive and
    /// dynamic library files).
    fn add_foreign_lib(&mut self, path: &str, span: Span) -> Result<(), Diag> {
        let ok = path.starts_with("system:") || path.ends_with(".o") || path.ends_with(".a") || path.ends_with(".dylib");
        if !ok {
            return err(at(span), Category::Unsupported, format!("foreign import path {path:?} is not supported by Vili yet"));
        }
        // A relative object or library path names a file next to the declaring source file
        // (M5.5 final audit: it was joined to the main input's directory, so an import in an
        // imported package failed to link, or linked a file of the same name next to the main
        // file; upstream resolves it against the declaring file's directory).
        let mut resolved = path.to_string();
        if !path.starts_with("system:") && !std::path::Path::new(path).is_absolute() && self.prog.source.is_some() {
            let file = self.file_path(self.file.file_of(span.lo));
            if let Some(dir) = std::path::Path::new(&file).parent().filter(|d| !d.as_os_str().is_empty()) {
                resolved = dir.join(path).to_string_lossy().into_owned();
            }
        }
        self.out.foreign_libs.push(resolved);
        Ok(())
    }

    pub(super) fn run(&mut self) -> PResult<()> {
        self.universe();
        // Package names are unique in a program (upstream `check_unique_package_names`: they
        // prefix link names). Any name is allowed for the initial package (M5; Vili required
        // `package main` since M1).
        let mut seen: FxHashMap<&str, usize> = FxHashMap::default();
        for (i, p) in self.file.packages.iter().enumerate() {
            let name = self.nm(&p.name);
            if seen.insert(name, i).is_some() {
                // Reported at the `package` keyword of the clause (upstream `pkg_decl`).
                let mut span = p.name.span;
                if let Some(src) = &self.prog.source {
                    let lo = span.lo as usize;
                    if let Some(k) = src.text.as_bytes()[..lo].iter().rposition(|&c| c == b'p')
                        && src.text[k..lo].starts_with("package")
                        && src.text[k + 7..lo].trim().is_empty()
                    {
                        span = Span::new(k, lo);
                    }
                }
                return err(at(span), Category::Redeclared, format!("Duplicate declaration of 'package {name}'"));
            }
        }
        self.out.tt.names.intern("_");
        // Pass 1: declare every package-level name (order independent, as in Odin), package
        // by package; file-scope `when` blocks are decided once the plain declarations of
        // every package are known (their conditions may name package constants).
        let mut foreign_procs: Vec<(usize, Vec<usize>)> = Vec::new();
        let mut whens: Vec<(usize, Vec<usize>)> = Vec::new();
        for &di in &self.file.top {
            self.collect_decl(di as usize, &mut foreign_procs, &mut whens)?;
        }
        // A condition naming a constant that a `when` not yet decided declares is decided
        // after it (M5: karl2d's `when AUDIO_BACKEND_NAME == ...` follows the `when` chain
        // that declares the name's value in an `else when` branch); an undeclared name is
        // reported once no other `when` can be decided.
        // Cycles of `when`s naming each other's declarations are decided first (M5.5
        // hardening).
        self.decide_when_cycles()?;
        let mut k = 0;
        let mut deferred = 0usize;
        while k < whens.len() {
            let (di, path) = whens[k].clone();
            k += 1;
            let prev = self.enter_file(self.file.decl_file[di] as usize);
            let r = self.collect_when(di, &path, &mut foreign_procs, &mut whens);
            self.leave(prev);
            match r {
                Err(d) if d.cat == Category::Undeclared && deferred <= whens.len() - k => {
                    deferred += 1;
                    whens.push((di, path));
                }
                Err(d) => return Err(d),
                Ok(()) => deferred = 0,
            }
        }
        if self.prog.when_trial.is_some() {
            self.trial_consistent = self.finish_when_trial();
            return Ok(());
        }
        // `@(extra_linker_flags="...")` (M5.5 hardening, R-76): passed to the linker before
        // the library, as upstream's `linker.cpp`. Vili runs the linker without a shell, so
        // the flags are split at whitespace and shell quoting is refused.
        for (di, e) in std::mem::take(&mut self.linker_flag_exprs) {
            let prev = self.enter_file(self.file.decl_file[di] as usize);
            let x = self.ex(e);
            let r = self.expr(x, None).and_then(|o| match o.val {
                Some(ConstVal::Str(s)) => {
                    let s = String::from_utf8_lossy(&s).into_owned();
                    if s.contains(['"', '\'', '\\', '$', '`']) {
                        return err(
                            at(x.span),
                            Category::Unsupported,
                            "'extra_linker_flags' with shell quoting or expansion is not supported by Vili (the linker is not run through a shell)",
                        );
                    }
                    self.out.foreign_import_flags.entry(di).or_default().extend(s.split_whitespace().map(str::to_string));
                    Ok(())
                }
                _ => err(at(x.span), Category::TypeMismatch, "Expected a string value for 'extra_linker_flags'"),
            });
            self.leave(prev);
            r?;
        }
        // `foreign import x { LIB_PATH, "a" when X else "b" }` (M5.5): constant strings.
        for (di, e) in std::mem::take(&mut self.foreign_path_exprs) {
            let prev = self.enter_file(self.file.decl_file[di] as usize);
            let x = self.ex(e);
            let r = self.expr(x, None).and_then(|o| match o.val {
                Some(ConstVal::Str(s)) if o.ty.core() == Core::String || o.ty == TypeId::UNTYPED_STRING => {
                    self.add_foreign_lib(&String::from_utf8_lossy(&s), x.span)?;
                    let i = self.out.foreign_libs.len() - 1;
                    self.out.foreign_import_libs.entry(di).or_default().push(i);
                    Ok(())
                }
                Some(ConstVal::Str(_)) => {
                    err(at(x.span), Category::TypeMismatch, format!("Expected a constant string value, got value of type '{}'", self.tname(o.ty)))
                }
                _ => err(at(x.span), Category::TypeMismatch, format!("Expected a constant string value, got '{}'", self.text(x))),
            });
            self.leave(prev);
            r?;
        }
        // Foreign items are resolved on demand (like library declarations).
        for (di, path) in foreign_procs {
            let (ForeignItem::Proc { name, .. } | ForeignItem::Var { name, .. }) = self.foreign_item(di, &path) else { unreachable!() };
            let fi = self.file.decl_file[di] as usize;
            let sym = self.file_scopes[fi].get(&name.sym).or_else(|| self.pkg_scopes[self.file.file_pkg[fi] as usize].get(&name.sym)).copied();
            if let Some(sym) = sym {
                self.foreign_syms.insert(sym, (di, path));
            }
        }
        // Pass 2: resolve the package-level declarations of every non-library package
        // (library packages are resolved on demand).
        for pkg in 0..self.pkg_scopes.len() {
            // `--check-all` (M5.5): library packages are checked like the initial one.
            if !self.prog.check_all && self.prog.library.get(pkg).copied().unwrap_or(false) {
                // Library packages: only the roots (`@(init)`, `@(fini)`, `@(require)`,
                // `@(export)`) are resolved now; the rest when the program reaches them.
                // File-private roots too (M7.5: `@(init, private="file")` procedures of
                // library packages never ran; core:image/jpeg's `init_zigzag_masks` left its
                // table zero and progressive JPEGs decoded wrongly).
                let mut syms: Vec<SymId> = self.pkg_scopes[pkg].values().copied().collect();
                for fi in 0..self.file_scopes.len() {
                    if self.file.file_pkg.get(fi).is_some_and(|&p| p as usize == pkg) {
                        syms.extend(self.file_scopes[fi].values().copied());
                    }
                }
                syms.sort();
                syms.dedup();
                for s in syms {
                    if self.is_root_decl(s)? {
                        self.resolve_sym(s)?;
                    }
                }
                continue;
            }
            // Every declaration of the package, the file-private ones included (M5.5: an
            // unused `@(private="file")` declaration was never checked; upstream checks them).
            let mut syms: Vec<SymId> = self.pkg_scopes[pkg].values().copied().collect();
            for fi in 0..self.file_scopes.len() {
                if self.file.file_pkg.get(fi).is_some_and(|&p| p as usize == pkg) {
                    syms.extend(self.file_scopes[fi].values().copied());
                }
            }
            syms.sort();
            syms.dedup();
            for s in syms {
                // An inline assembly template is reported only when used (M5.5): upstream
                // compiles an unused one, which Vili cannot.
                if !self.prog.check_all
                    && let SymKind::Pending(di) = self.out.syms[s].kind
                    && let Some(Decl::Const { value, .. }) = self.file.decls.get(di)
                    && matches!(self.ex(*value).kind, ExprKind::Asm)
                {
                    continue;
                }
                let r = self.resolve_sym(s);
                self.tolerate(r)?;
            }
        }
        // File-scope `#assert`s of every package (upstream checks them all).
        for di in std::mem::take(&mut self.file_asserts) {
            let Decl::Directive(e) = &self.file.decls[di] else { unreachable!() };
            let prev = self.enter_file(self.file.decl_file[di] as usize);
            let r = self.expr(self.ex(*e), None);
            self.leave(prev);
            r?;
        }
        // The runtime procedures failed bounds and slice checks call (upstream
        // `lb_emit_bounds_check_handler_call`; both variants, chosen per procedure). Upstream
        // forces these into every program (`FORCE_ADD_RUNTIME_ENTITIES`); the type assertion
        // handlers are added only by a type assertion (`check_type_assertion`).
        if self.prog.runtime.is_some() {
            for name in [
                "bounds_check_error_with_context",
                "bounds_check_error_contextless",
                "slice_expr_error_hi_with_context",
                "slice_expr_error_hi_contextless",
                "slice_expr_error_lo_hi_with_context",
                "slice_expr_error_lo_hi_contextless",
                "multi_pointer_slice_expr_error_with_context",
                "multi_pointer_slice_expr_error_contextless",
                // Also always kept by upstream (`FORCE_ADD_RUNTIME_ENTITIES(true, ...)` and
                // `(!no_rtti, ...)`). Not kept: `matrix_bounds_check_error_*`, since Vili has no
                // matrix types.
                "memset",
                "memory_equal",
                "memory_compare",
                "memory_compare_zero",
                "__type_info_of",
            ] {
                self.runtime_proc(name, Span::default())?;
            }
        }
        // Pass 3: procedure bodies, in declaration order; then every library procedure
        // they reach (transitively).
        // The bound is read on every iteration: checking a body can register more procedures
        // of these packages (a `@(private="file")` procedure is registered when first
        // resolved; M5.5 fix, it was never checked or emitted, an internal error).
        let mut pid = 0;
        while pid < self.out.procs.len() {
            if self.out.procs[pid].decl.is_some() && (self.prog.check_all || !self.prog.library.get(self.out.procs[pid].pkg).copied().unwrap_or(false)) {
                let r = self.check_proc_body(pid);
                self.tolerate(r)?;
            }
            pid += 1;
        }
        // `--check-all`: declarations with unsupported features were recorded; the program
        // is incomplete, so it is neither laid out nor lowered.
        if self.prog.check_all {
            while let Some(pid) = self.work.pop() {
                let r = self.check_proc_body(pid);
                self.tolerate(r)?;
            }
            if !self.out.unchecked.is_empty() {
                return Ok(());
            }
        }
        // Type information can reach more runtime procedures (map hashers), whose bodies
        // can need more type information: until both settle.
        loop {
            while let Some(pid) = self.work.pop() {
                self.check_proc_body(pid)?;
            }
            self.finish_type_info()?;
            if self.work.is_empty() {
                break;
            }
        }
        self.global_init_order()?;
        // Every type is complete: check layouts, then lower each signature to the machine ABI.
        self.check_layouts()?;
        for pid in 0..self.out.procs.len() {
            let p = &self.out.procs[pid];
            let (params, results, cc, span) = (p.params.clone(), p.results.clone(), p.cc, p.span);
            for &t in params.iter().chain(&results) {
                self.layout_of(t, span)?;
            }
            let mode = if cc == Cc::C { crate::abi::Mode::C } else { crate::abi::Mode::Odin };
            let l = crate::abi::lower_sig_ctx(&mut self.out.tt, &params, &results, mode, cc == Cc::Odin);
            self.out.procs[pid].abi = Some(l);
        }
        self.check_value_sizes()?;
        if self.prog.no_entry_point {
            return Ok(());
        }
        let entry = self.prog.entry.clone().unwrap_or_else(|| "main".to_string());
        let main_name = self.file.names.lookup(&entry);
        match main_name.and_then(|m| self.pkg_scopes[0].get(&m)).map(|s| &self.out.syms[*s].kind) {
            Some(SymKind::Proc(p)) => {
                let p = &self.out.procs[*p];
                if !p.params.is_empty() || !p.results.is_empty() || p.cc != Cc::Odin || p.c_vararg {
                    return err(at(p.span), Category::TypeMismatch, "'main' must be 'proc()' with no parameters or results");
                }
            }
            _ => return err(Span::new(0, 1), Category::Undeclared, "Undefined entry point procedure 'main'"),
        }
        let main_sym = self.pkg_scopes[0][&main_name.unwrap()];
        let SymKind::Proc(mp) = self.out.syms[main_sym].kind else { unreachable!() };
        self.out.main_proc = mp;
        Ok(())
    }

    /// Whether symbol `s` is a pending declaration with a root attribute (a `require`
    /// or `export` value is evaluated: the runtime writes `require=RUNTIME_REQUIRE`).
    fn is_root_decl(&mut self, s: SymId) -> PResult<bool> {
        let SymKind::Pending(di) = self.out.syms[s].kind else { return Ok(false) };
        let attrs = match self.file.decls.get(di) {
            Some(Decl::Proc { attrs, .. } | Decl::Var { attrs, .. }) => attrs,
            _ => return Ok(false),
        };
        for a in attrs {
            match self.nm(&a.name) {
                "init" | "fini" => return Ok(true),
                "require" | "export" => {
                    let Some(v) = a.value else { return Ok(true) };
                    let prev = self.enter_file(self.file.decl_file[di] as usize);
                    let o = self.expr(self.ex(v), None);
                    self.leave(prev);
                    if matches!(o?.val, Some(ConstVal::Bool(true))) {
                        return Ok(true);
                    }
                }
                _ => {}
            }
        }
        Ok(false)
    }

    /// Check a procedure's body once (in its package and file).
    fn check_proc_body(&mut self, pid: usize) -> PResult<()> {
        let Some(di) = self.out.procs[pid].decl else { return Ok(()) };
        if self.out.procs[pid].body_checked || self.out.procs[pid].poly {
            return Ok(());
        }
        self.out.procs[pid].body_checked = true;
        let prev = self.enter_file(self.file.decl_file[di] as usize);
        let saved = self.scopes.split_off(1);
        if let Some(sc) = self.out.procs[pid].instance.clone() {
            self.scopes.push((*sc).clone());
        }
        let saved_inst = self.out.inst.replace(self.out.procs[pid].inst);
        let r = self.check_body(pid, di);
        self.out.inst.set(saved_inst);
        self.scopes.truncate(1);
        self.scopes.extend(saved);
        self.leave(prev);
        r
    }

    /// Package order (upstream `check_import_entities`): a package after the packages it
    /// imports; among those ready, fewer imports first, then by directory.
    fn package_order(&self) -> Vec<usize> {
        let n = self.pkg_scopes.len();
        let mut deps: Vec<FxHashSet<usize>> = vec![FxHashSet::default(); n];
        for (&di, t) in &self.prog.imports {
            if let crate::loader::ImportTarget::Package(t) = t {
                let from = self.file.file_pkg[self.file.decl_file[di as usize] as usize] as usize;
                if from != *t {
                    deps[from].insert(*t);
                }
            }
        }
        let dir = |p: usize| self.prog.pkg_dirs.get(p).cloned().unwrap_or_default();
        let mut left: Vec<usize> = deps.iter().map(|d| d.len()).collect();
        let mut done = vec![false; n];
        let mut rank = vec![0; n];
        for r in 0..n {
            let next = (0..n).filter(|&p| !done[p]).min_by(|&a, &b| left[a].cmp(&left[b]).then_with(|| dir(a).cmp(&dir(b)))).unwrap();
            done[next] = true;
            rank[next] = r;
            for p in 0..n {
                if deps[p].contains(&next) {
                    left[p] = left[p].saturating_sub(1);
                }
            }
        }
        rank
    }

    /// The order package-level globals are initialized in (upstream
    /// `calculate_global_init_order`): a global after the globals its initializer
    /// reaches (through procedures, transitively); otherwise by source order.
    fn global_init_order(&mut self) -> PResult<()> {
        let nodes: Vec<usize> = (0..self.out.globals.len()).filter(|&g| self.out.globals[g].decl_off.is_some()).collect();
        if nodes.is_empty() {
            return Ok(());
        }
        let rank = self.package_order();
        let key = |c: &Self, g: usize| {
            let off = c.out.globals[g].decl_off.unwrap();
            let pkg = c.file.file_pkg[c.file.file_of(off)] as usize;
            (rank.get(pkg).copied().unwrap_or(0), off)
        };
        // Edges: the globals each global's initializer reaches.
        let mut succ: FxHashMap<usize, FxHashSet<usize>> = FxHashMap::default();
        for &g in &nodes {
            let mut out = FxHashSet::default();
            let mut seen = FxHashSet::default();
            let mut stack: Vec<Dep> = self.out.globals[g].deps.clone();
            while let Some(d) = stack.pop() {
                match d {
                    Dep::Global(h) => {
                        if h != g && self.out.globals[h].decl_off.is_some() {
                            out.insert(h);
                        }
                    }
                    Dep::Proc(p) => {
                        if seen.insert(p) {
                            stack.extend(self.out.procs[p].deps.iter().copied());
                        }
                    }
                }
            }
            succ.insert(g, out);
        }
        let mut left: FxHashMap<usize, usize> = nodes.iter().map(|&g| (g, succ[&g].len())).collect();
        let mut order = Vec::with_capacity(nodes.len());
        let mut done: FxHashSet<usize> = FxHashSet::default();
        while order.len() < nodes.len() {
            let ready = nodes.iter().copied().filter(|g| !done.contains(g) && left[g] == 0).min_by_key(|&g| key(self, g));
            let Some(g) = ready else {
                // A cycle (upstream reports it, naming the path).
                let g = nodes.iter().copied().filter(|g| !done.contains(g)).min_by_key(|&g| key(self, g)).unwrap();
                let off = self.out.globals[g].decl_off.unwrap();
                return err(Span::new(off as usize, off as usize), Category::InvalidOp, format!("Cyclic initialization of '{}'", self.out.globals[g].name));
            };
            done.insert(g);
            order.push(g);
            for &p in &nodes {
                if succ[&p].contains(&g) {
                    *left.get_mut(&p).unwrap() -= 1;
                }
            }
        }
        self.out.global_init_order = order;
        Ok(())
    }

    /// Record that checked code refers to procedure `pid`: a library procedure's body is
    /// then checked too.
    pub(super) fn reach_proc(&mut self, pid: usize) {
        if let Some(top) = self.dep_stack.last_mut() {
            top.push(Dep::Proc(pid));
        }
        let p = &self.out.procs[pid];
        if p.decl.is_some() && !p.body_checked && self.prog.library.get(p.pkg).copied().unwrap_or(false) && !self.work.contains(&pid) {
            self.work.push(pid);
        }
    }

    /// A file-scope `when` condition: a constant boolean.
    pub(super) fn when_condition(&mut self, cond: &'a Expr) -> PResult<bool> {
        let op = self.expr(cond, Some(TypeId::BOOL))?;
        match op.val {
            Some(ConstVal::Bool(b)) if op.ty.is_boolean() => Ok(b),
            _ => self.not_constant(cond, cond.span, Category::InvalidOp, format!("Non-constant boolean 'when' condition: '{}'", self.text(cond))),
        }
    }

    /// Declare the names of one file-scope declaration (pass 1).
    fn collect_decl(&mut self, di: usize, foreign_procs: &mut Vec<(usize, Vec<usize>)>, whens: &mut Vec<(usize, Vec<usize>)>) -> PResult<()> {
        let prev = self.enter_file(self.file.decl_file[di] as usize);
        let r = self.collect_decl_in(di, foreign_procs, whens);
        self.leave(prev);
        r
    }

    fn collect_decl_in(&mut self, di: usize, foreign_procs: &mut Vec<(usize, Vec<usize>)>, whens: &mut Vec<(usize, Vec<usize>)>) -> PResult<()> {
        let d = &self.file.decls[di];
        match d {
            Decl::Const { name, attrs, .. } | Decl::Proc { name, attrs, .. } => {
                let id = self.declare_at(name, SymKind::Pending(di), self.is_file_private(attrs))?;
                if self.is_not_exported(attrs) {
                    self.not_exported.insert(id);
                }
                if self.has_builtin_attr(attrs) {
                    // `@(builtin)` (runtime): visible in every package, like a predeclared name.
                    self.scopes[0].insert(name.sym, id);
                }
            }
            Decl::Var { names, attrs, .. } => {
                let fp = self.is_file_private(attrs);
                let hidden = self.is_not_exported(attrs);
                for nm in self.ls(*names) {
                    let id = self.declare_at(nm, SymKind::Pending(di), fp)?;
                    if hidden {
                        self.not_exported.insert(id);
                    }
                }
            }
            Decl::ForeignImport { name, paths, exprs, attrs } => {
                let a = self.attrs(attrs)?;
                let mut libs = Vec::new();
                for (path, path_span) in paths {
                    self.add_foreign_lib(path, *path_span)?;
                    libs.push(self.out.foreign_libs.len() - 1);
                }
                for &e in exprs.iter() {
                    self.foreign_path_exprs.push((di, e));
                }
                // `@(extra_linker_flags=...)` (M5.5 hardening, R-76): evaluated with the
                // library paths, after the file-scope `when`s.
                let flag_attrs: Vec<&Attribute> = attrs.iter().filter(|x| self.nm(&x.name) == "extra_linker_flags").collect();
                for a in flag_attrs {
                    match a.value {
                        Some(v) => self.linker_flag_exprs.push((di, v)),
                        None => return err(at(a.name.span), Category::Syntax, "Expected a string value for 'extra_linker_flags'"),
                    }
                }
                // File-scoped, unless `@(export)` declares it for the whole package
                // (upstream `check_add_foreign_import_decl`; M5.5: `foreign system` in
                // `core:sys/darwin`'s other files).
                self.out.foreign_import_libs.insert(di, libs);
                if a.require {
                    self.out.foreign_import_required.push(di);
                }
                if let Some(name) = name {
                    self.declare_at(name, SymKind::ForeignLib(di), !a.export)?;
                }
            }
            Decl::ForeignBlock { items, .. } => {
                for (pi, item) in items.iter().enumerate() {
                    self.collect_foreign_item(di, vec![pi], item, foreign_procs, whens)?;
                }
            }
            Decl::Import { name, path, path_span, attrs, .. } => {
                // Upstream `import_decl_attribute`: `@(require)` only marks the import as used
                // (for `-vet`), and `@(tag="...")` is a user tag; neither affects the program.
                for a in attrs.iter() {
                    match (self.nm(&a.name), a.value) {
                        ("require", None) => {}
                        ("require", Some(v)) => return err(at(self.ex(v).span), Category::InvalidOp, "Expected no parameter for 'require'"),
                        ("tag", _) => {}
                        (n, _) => return err(at(a.name.span), Category::Unsupported, format!("attribute '{n}' on imports is not supported by Vili yet")),
                    }
                }
                let kind = match self.prog.imports.get(&(di as u32)) {
                    Some(crate::loader::ImportTarget::Package(p)) => SymKind::Package(*p),
                    Some(crate::loader::ImportTarget::Intrinsics) => SymKind::Intrinsics,
                    Some(crate::loader::ImportTarget::Builtin) => SymKind::BuiltinPkg,
                    None => return err(at(*path_span), Category::Unsupported, format!("import {path:?} was not loaded")),
                };
                // Upstream (`check_add_import_decl`, `path_to_entity_name`): the import name is
                // the alias, else the last element of the imported directory's path when that
                // is an identifier (`import "core:math/bits"` declares `bits`, although the
                // package is `math_bits`), else `_`. M5: Vili used the package's own name.
                let name = match (name, &kind) {
                    (Some(n), _) => *n,
                    (None, SymKind::Package(p)) => {
                        // The path as written, `.` and `..` resolved lexically (upstream
                        // `path_spelled`; M7: a symlinked directory is named by the link, not
                        // its target, `tests/issues/test_paths_identity`).
                        let written = path.rsplit_once(':').map_or(path.as_str(), |p| p.1).trim_end_matches('/');
                        let last = match written.rsplit('/').next() {
                            Some(l) if !matches!(l, "" | "." | "..") => l.to_string(),
                            _ => self.prog.pkg_dirs[*p].trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string(),
                        };
                        let ident = last.chars().next().is_some_and(|c| c == '_' || c.is_alphabetic()) && last.chars().all(|c| c == '_' || c.is_alphanumeric());
                        match self.file.names.lookup(&last) {
                            Some(sym) if ident && last != "_" => Name { sym, span: *path_span },
                            // Not an identifier, or never spelled in the source: nothing can
                            // refer to it.
                            _ => return Ok(()),
                        }
                    }
                    (None, _) => {
                        let last = path.rsplit([':', '/']).next().unwrap_or(path);
                        match self.file.names.lookup(last) {
                            Some(sym) => Name { sym, span: *path_span },
                            // The name never occurs in the source, so nothing can refer to it.
                            None => return Ok(()),
                        }
                    }
                };
                if self.nm(&name) == "_" {
                    return Ok(());
                }
                // A package importing itself (the runtime does, inside a `when`) binds the name too.
                if self.file_scopes[self.cur_file].contains_key(&name.sym) {
                    return err(at(name.span), Category::Redeclared, format!("Redeclaration of '{}' in this scope", self.nm(&name)));
                }
                let id = self.add_sym(Some(name.sym), name.span, kind);
                self.file_scopes[self.cur_file].insert(name.sym, id);
            }
            Decl::When { .. } => whens.push((di, Vec::new())),
            Decl::Directive(_) => self.file_asserts.push(di),
        }
        Ok(())
    }

    /// Decide one `when` (a file-scope declaration, or one inside a foreign block when
    /// `path` is not empty) and collect the chosen branch.
    fn collect_when(&mut self, di: usize, path: &[usize], foreign_procs: &mut Vec<(usize, Vec<usize>)>, whens: &mut Vec<(usize, Vec<usize>)>) -> PResult<()> {
        if path.is_empty() {
            let Decl::When { cond, then_, else_, .. } = &self.file.decls[di] else { unreachable!() };
            let taken = match self.forced_whens.get(&di) {
                Some(&b) => b,
                None => self.when_condition(self.ex(*cond))?,
            };
            let branch = if taken { then_ } else { else_ };
            for &d in branch {
                self.collect_decl(d as usize, foreign_procs, whens)?;
            }
            return Ok(());
        }
        let ForeignItem::When { cond, then_, else_, .. } = self.foreign_item(di, path) else { unreachable!() };
        let (b, items) = if self.when_condition(self.ex(*cond))? { (0, then_) } else { (1, else_) };
        for (i, item) in items.iter().enumerate() {
            let mut p = path.to_vec();
            p.extend([b, i]);
            self.collect_foreign_item(di, p, item, foreign_procs, whens)?;
        }
        Ok(())
    }

    fn collect_foreign_item(
        &mut self,
        di: usize,
        path: Vec<usize>,
        item: &'a ForeignItem,
        foreign_procs: &mut Vec<(usize, Vec<usize>)>,
        whens: &mut Vec<(usize, Vec<usize>)>,
    ) -> PResult<()> {
        match item {
            ForeignItem::Proc { name, attrs, .. } | ForeignItem::Var { name, attrs, .. } => {
                let id = self.declare_at(name, SymKind::Pending(FOREIGN), self.is_file_private(attrs))?;
                if self.is_not_exported(attrs) {
                    self.not_exported.insert(id);
                }
                foreign_procs.push((di, path));
            }
            ForeignItem::When { .. } => whens.push((di, path)),
        }
        Ok(())
    }

    /// The foreign-block item at `path` (item index, then branch and index per `when`).
    fn foreign_item(&self, di: usize, path: &[usize]) -> &'a ForeignItem {
        let Decl::ForeignBlock { items, .. } = &self.file.decls[di] else { unreachable!() };
        let mut item = &items[path[0]];
        let mut k = 1;
        while k < path.len() {
            let ForeignItem::When { then_, else_, .. } = item else { unreachable!() };
            item = if path[k] == 0 { &then_[path[k + 1]] } else { &else_[path[k + 1]] };
            k += 2;
        }
        item
    }

    fn foreign_proc(&mut self, di: usize, path: &[usize]) -> PResult<SymKind> {
        let Decl::ForeignBlock { lib, attrs: battrs, .. } = &self.file.decls[di] else { unreachable!() };
        // `foreign _ { ... }` names no library (core:math's LLVM intrinsics).
        let mut import = None;
        if let Some(lib) = lib.as_ref().filter(|l| self.nm(l) != "_") {
            // An alias (`lib :: lib_`), possibly declared later (M5.5 hardening, upstream
            // test `decl_order`).
            if let Some(s) = self.lookup(lib.sym)
                && matches!(self.out.syms[s].kind, SymKind::Pending(_))
            {
                self.resolve_sym(s)?;
            }
            match self.lookup(lib.sym).map(|s| &self.out.syms[s].kind) {
                Some(&SymKind::ForeignLib(d)) => import = Some(d),
                Some(_) => return err(at(lib.span), Category::TypeMismatch, format!("'{}' is not a foreign library", self.nm(lib))),
                None => return err(at(lib.span), Category::Undeclared, format!("Undeclared name: {}", self.nm(lib))),
            }
        }
        let block = self.attrs(battrs)?;
        match self.foreign_item(di, path) {
            ForeignItem::Proc { name, lit, attrs } => {
                let pid = self.proc_signature_with(name, lit, attrs, None, Some(&block))?;
                if let Some(d) = import {
                    self.out.foreign_proc_import.insert(pid, d);
                }
                Ok(SymKind::Proc(pid))
            }
            // `foreign lib { name: T }` (M7, upstream `check_global_variable_decl` with
            // `is_foreign`): an external symbol, named as a foreign procedure is.
            ForeignItem::Var { name, attrs, ty } => {
                let a = self.attrs(attrs)?;
                if a.thread_local || block.thread_local {
                    return err(at(name.span), Category::Unsupported, "thread-local foreign variables are not supported by Vili yet");
                }
                let t = self.resolve_type(self.ex(*ty))?;
                let link = a.link_name.clone().unwrap_or_else(|| {
                    let prefix = a.link_prefix.as_deref().or(block.link_prefix.as_deref()).unwrap_or("");
                    let suffix = a.link_suffix.as_deref().or(block.link_suffix.as_deref()).unwrap_or("");
                    format!("{prefix}{}{suffix}", self.nm(name))
                });
                self.out.foreign_vars.push(link);
                Ok(SymKind::Var { ty: t, storage: Storage::Foreign(self.out.foreign_vars.len() - 1), mutable: true, is_param: false })
            }
            ForeignItem::When { .. } => unreachable!(),
        }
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
        let inst: Vec<TypeId> = self.out.inst_types().collect();
        for ty in inst {
            if let Err(LayoutError::TooLarge(_)) = self.out.tt.layout(ty) {
                self.layout_of(ty, Span::new(0, 0))?;
            }
        }
        Ok(())
    }

    /// Check the block constant declaration `stmt` of symbol `s` where it is declared: in
    /// its block's scopes (not those of blocks nested since), its procedure literals'
    /// bodies deferred to the end of that block (M7).
    fn resolve_local_const(&mut self, s: SymId, stmt: StmtId, depth: usize, lits: usize) -> PResult<()> {
        self.out.syms[s].kind = SymKind::InProgress;
        let inner_scopes = self.scopes.split_off(depth);
        let inner_lits = self.deferred_lits.split_off(lits);
        let r = self.stmt(self.st(stmt));
        self.scopes.extend(inner_scopes);
        self.deferred_lits.extend(inner_lits);
        if r.is_err() && matches!(self.out.syms[s].kind, SymKind::InProgress) {
            self.out.syms[s].kind = SymKind::LocalPending { stmt, depth: depth as u32, lits: lits as u32 };
        }
        r
    }

    /// Resolve a package-level symbol on demand (constants may refer to later constants).
    pub(super) fn resolve_sym(&mut self, s: SymId) -> PResult<()> {
        let di = match self.out.syms[s].kind {
            SymKind::Pending(di) => di,
            SymKind::LocalPending { stmt, depth, lits } => return self.resolve_local_const(s, stmt, depth as usize, lits as usize),
            SymKind::InProgress => {
                let sp = self.out.syms[s].span;
                let name = self.out.syms[s].name.map_or("", |n| self.sym_str(n));
                return err(at(sp), Category::InvalidOp, format!("Cyclic reference to '{name}'"));
            }
            _ => return Ok(()),
        };
        // A foreign procedure declared in a `when` of a `foreign` block, used before that
        // `when` is decided (M5.5: tests/issues/test_issue_global_when_order was a panic).
        if di == FOREIGN && !self.foreign_syms.contains_key(&s) {
            let sp = self.out.syms[s].span;
            return err(
                at(sp),
                Category::Unsupported,
                "a foreign procedure declared in a 'when' of a 'foreign' block and used before that 'when' is decided is not supported by Vili yet",
            );
        }
        self.out.syms[s].kind = SymKind::InProgress;
        self.in_progress_decls.insert(s, di);
        // Package-level declarations are resolved in their package and file scope only.
        let saved = self.scopes.split_off(1);
        let saved_breaks = std::mem::take(&mut self.breakables);
        let saved_proc = self.cur_proc.take();
        let saved_defer = std::mem::take(&mut self.defer_depth);
        let foreign = if di == FOREIGN { self.foreign_syms.get(&s).cloned() } else { None };
        let fdi = foreign.as_ref().map_or(di, |f| f.0);
        let prev = self.enter_file(self.file.decl_file[fdi] as usize);
        let saved_inst = self.out.inst.replace(0);
        let saved_lits = std::mem::take(&mut self.deferred_lits);
        let saved_deps = std::mem::take(&mut self.dep_stack);
        let r = match foreign {
            Some((fdi, path)) => self.foreign_proc(fdi, &path).map(|k| self.out.syms[s].kind = k),
            None => self.resolve_decl(s, di),
        };
        self.in_progress_decls.remove(&s);
        // A failed resolution can be retried (a `when` condition decided later, above).
        if r.is_err() && matches!(self.out.syms[s].kind, SymKind::InProgress) {
            self.out.syms[s].kind = SymKind::Pending(di);
        }
        self.out.inst.set(saved_inst);
        self.deferred_lits = saved_lits;
        self.dep_stack = saved_deps;
        self.leave(prev);
        self.scopes.extend(saved);
        self.breakables = saved_breaks;
        self.cur_proc = saved_proc;
        self.defer_depth = saved_defer;
        r
    }

    /// A package-level type alias referred to from inside its own value (M5, upstream
    /// `tests/issues/test_issue_5097`): `Node_Ptr :: ^Node` with `Node :: struct { next:
    /// Node_Ptr }`, resolved from `Node_Ptr`, reaches `Node_Ptr` again while it is in
    /// progress. Its value is a type expression whose named types are already declared
    /// (a struct's name is declared before its fields), so it is resolved again in its own
    /// scope; types are hash-consed, so both resolutions give the same type. A real cycle
    /// (`A :: B; B :: A`, `P :: ^P`) reaches the alias again while it is re-resolved and is
    /// refused. Returns `None` when `s` is not such an alias.
    pub(super) fn reresolve_alias(&mut self, s: SymId) -> PResult<Option<TypeId>> {
        let Some(&di) = self.in_progress_decls.get(&s) else { return Ok(None) };
        // A foreign procedure has no declaration of its own (M5.5 fuzzing: a panic).
        if di == FOREIGN || self.reresolving.contains(&s) {
            return Ok(None);
        }
        let file = self.file;
        let Decl::Const { ty: None, value, .. } = &file.decls[di] else { return Ok(None) };
        let value = self.ex(*value);
        let is_type = |k: &ExprKind| {
            matches!(
                k,
                ExprKind::PointerType(_)
                    | ExprKind::MultiPointerType(_)
                    | ExprKind::SliceType(_)
                    | ExprKind::DynArrayType(_)
                    | ExprKind::MapType { .. }
                    | ExprKind::Ident(_)
                    | ExprKind::Selector { .. }
            )
        };
        if !is_type(&super::strip_parens(file, value).kind) {
            return Ok(None);
        }
        self.reresolving.push(s);
        let saved = self.scopes.split_off(1);
        let saved_proc = self.cur_proc.take();
        let prev = self.enter_file(file.decl_file[di] as usize);
        let r = self.resolve_type(value);
        self.leave(prev);
        self.scopes.extend(saved);
        self.cur_proc = saved_proc;
        self.reresolving.pop();
        r.map(Some)
    }

    pub(super) fn resolve_decl(&mut self, s: SymId, di: usize) -> PResult<()> {
        let file = self.file;
        match &file.decls[di] {
            Decl::Const { name, ty, value, attrs } => {
                self.attrs(attrs)?;
                if ty.is_none() && self.named_type_decl(s, name, self.ex(*value))? {
                    return Ok(());
                }
                if let ExprKind::ProcGroup(procs) = self.ex(*value).kind {
                    let kind = self.proc_group(self.ls(procs))?;
                    self.out.syms[s].kind = kind;
                    return Ok(());
                }
                if ty.is_none()
                    && let Some(kind) = self.proc_const(name, self.ex(*value))?
                {
                    self.out.syms[s].kind = kind;
                    return Ok(());
                }
                let kind = self.const_decl(ty.map(|t| self.ex(t)), self.ex(*value))?;
                self.out.syms[s].kind = kind;
            }
            Decl::Proc { name, attrs, lit } => {
                if lit.body.is_none() {
                    return err(at(lit.span), Category::Syntax, "Procedures declared with '---' must be inside a foreign block");
                }
                let pid = self.proc_signature(name, lit, attrs, Some(di), false)?;
                self.out.syms[s].kind = SymKind::Proc(pid);
            }
            Decl::Var { names, ty, values, span, attrs } => {
                let a = self.attrs(attrs)?;
                let (names, values) = (self.ls(*names), self.ls(*values));
                if let Some(tl) = a.thread_local_at {
                    if !values.is_empty() {
                        return err(at(tl), Category::InvalidOp, "A thread local variable declaration cannot have initialization values");
                    }
                    if a.export {
                        return err(at(tl), Category::InvalidOp, "An exported variable cannot be thread local");
                    }
                }
                // All names of one declaration are resolved together.
                let syms: Vec<SymId> = names
                    .iter()
                    .map(|n| self.file_scopes[self.cur_file].get(&n.sym).or_else(|| self.pkg_scopes[self.cur_pkg].get(&n.sym)).copied().unwrap_or(s))
                    .collect();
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
                    let mut init_expr = None;
                    let mut dyn_init = None;
                    self.dep_stack.push(Vec::new());
                    let (gty, init) = if let Some(&v) = values.get(i) {
                        let v = self.ex(v);
                        let op = self.expr(v, declared)?;
                        let t = match declared {
                            Some(t) => t,
                            None => self.default_type_of(v, &op)?,
                        };
                        self.convert(v, &op, t, "variable declaration")?;
                        let mut cv = self.out.const_of(v.id).cloned();
                        let is_nil = matches!(self.sym_kind_of(v), Some(SymKind::Nil));
                        // A constant stored in a union (M5): written by the static
                        // initializer, which adds the variant's tag.
                        if cv.is_some() && t.core() == Core::Union && op.ty.core() != Core::Union {
                            // Broadcast into an array variant (M5.5): built at startup.
                            if self.union_broadcast_variant(t, self.out.ty(v.id)).is_none() {
                                init_expr = Some((v.id, self.out.inst.get()));
                            }
                            cv = None;
                        }
                        // A constant real part of a complex or quaternion value (M5.5): built
                        // at startup. A constant in an `any` (M7.5; was an internal error):
                        // written by the static initializer when it can be.
                        if cv.is_some() && (t.is_complex_like() || t.core() == Core::Any) {
                            cv = None;
                        }
                        if cv.is_none() && !is_nil && init_expr.is_none() {
                            if self.static_foldable(v, t) {
                                init_expr = Some((v.id, self.out.inst.get()));
                            } else {
                                // Run at startup, in the global initialization order.
                                if matches!(op.kind, OpKind::Tuple(_)) {
                                    return err(at(v.span), Category::ArgCount, format!("Assignment count mismatch '1' = '{}'", self.text(v)));
                                }
                                dyn_init = Some((v.id, self.out.inst.get()));
                            }
                        }
                        (t, cv)
                    } else {
                        (declared.unwrap(), None)
                    };
                    self.check_storable(gty, nm.span)?;
                    let name = self.nm(nm).to_string();
                    let pkg_name = self.nm(&self.file.packages.get(self.cur_pkg).map_or(self.file.package, |p| p.name)).to_string();
                    // A file-private name may repeat in other files (M5.5): its file makes it unique.
                    let file_tag = if self.is_file_private(attrs) { format!("-file{}", self.cur_file) } else { String::new() };
                    let link_name = a.link_name.clone().unwrap_or_else(|| if a.export { name.clone() } else { format!("{pkg_name}.{name}{file_tag}") });
                    let deps = self.dep_stack.pop().unwrap_or_default();
                    self.out.globals.push(GlobalInfo {
                        link_name,
                        name,
                        ty: gty,
                        init,
                        init_expr,
                        thread_local: a.thread_local,
                        dyn_init,
                        deps,
                        decl_off: Some(nm.span.lo),
                    });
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
        // An alias of a foreign library (M5.5 hardening: `lib :: lib_`).
        if declared.is_none()
            && let ExprKind::Ident(name) = strip_parens(self.file, value).kind
            && let Some(s) = self.lookup(name)
            && let SymKind::ForeignLib(d) = self.out.syms[s].kind
        {
            return Ok(SymKind::ForeignLib(d));
        }
        let op = self.expr(value, declared)?;
        match op.kind {
            OpKind::TypeExpr(t) if declared.is_none() => return Ok(SymKind::TypeName(t)),
            // An alias of a polymorphic record (M5).
            OpKind::RecordTemplate(i) if declared.is_none() => return Ok(SymKind::RecordTemplate(i)),
            OpKind::RecordTemplate(_) => return err(at(value.span), Category::TypeMismatch, "a type cannot be the value of a typed constant"),
            OpKind::TypeExpr(_) => return err(at(value.span), Category::TypeMismatch, "a type cannot be the value of a typed constant"),
            // Aliases of built-in procedures, intrinsics and procedures (M5: upstream
            // `log2 :: intrinsics.constant_log2` in `core:sys/posix`).
            OpKind::Builtin(b) if declared.is_none() => return Ok(SymKind::Builtin(b)),
            OpKind::ProcRef if declared.is_none() => {
                let aliased = self.out.ident(strip_parens(self.file, value).id).map(|s| self.out.syms[s].kind.clone());
                match aliased {
                    Some(k @ (SymKind::Proc(_) | SymKind::ProcGroup(_))) => return Ok(k),
                    _ => return err(at(value.span), Category::Unsupported, "this procedure alias is not supported by Vili yet"),
                }
            }
            OpKind::ProcRef | OpKind::Builtin(_) => {
                return err(at(value.span), Category::TypeMismatch, "a procedure cannot be the value of a typed constant");
            }
            OpKind::NoValue | OpKind::Tuple(_) => return err(at(value.span), Category::TypeMismatch, "Expected a constant value"),
            OpKind::Value => {}
        }
        if op.val.is_none() {
            // A constant compound literal, or an alias of one.
            let t = match declared {
                Some(t) => {
                    self.convert(value, &op, t, "constant declaration")?;
                    t
                }
                None => op.ty,
            };
            if let Some(k) = self.const_compound(value, t) {
                return Ok(k);
            }
            // A conversion of a constant to a union, `UC :: U(7)` (M7.5 final audit: refused as
            // not constant; upstream keeps it constant): kept as its expression, which
            // lowering evaluates where the constant is used.
            let v = strip_parens(self.file, value);
            if t.core() == Core::Union
                && let ExprKind::Call { args, .. } = v.kind
                && matches!(self.out.call(v.id), Some(CallTarget::Convert(_)))
                && let [a] = self.ls(args)
                && self.out.const_of(strip_parens(self.file, self.ex(*a)).id).is_some()
            {
                return Ok(SymKind::ConstExpr { ty: t, expr: v.id, inst: self.out.inst.get() });
            }
            // A value stored in an `any` is not constant upstream (M7.5: was reported as
            // unsupported).
            if self.compound_stores_any(strip_parens(self.file, value)) {
                return err(at(value.span), Category::InvalidOp, format!("'{}' is not a compile-time known constant", self.text(value)));
            }
            // A compound literal Vili cannot hold as a constant (procedure values, union
            // conversions of fields): a missing feature, not an error in the program (M5.5).
            if matches!(strip_parens(self.file, value).kind, ExprKind::Compound { .. }) {
                return err(
                    at(value.span),
                    Category::Unsupported,
                    "this constant compound literal (with procedure values or union conversions) is not supported by Vili yet",
                );
            }
            return self.not_constant(value, value.span, Category::TypeMismatch, "Expected a constant value for this constant declaration".into());
        }
        let t = match declared {
            Some(t) => {
                self.convert(value, &op, t, "constant declaration")?;
                t
            }
            None => op.ty,
        };
        // A constant of a union type, `UC : U : 7` (M7.5 final audit: an internal error in
        // lowering, which makes scalar constants only): kept as its expression, whose type is
        // the variant the checker chose, and converted to the union where it is used.
        if t.core() == Core::Union {
            return Ok(SymKind::ConstExpr { ty: t, expr: strip_parens(self.file, value).id, inst: self.out.inst.get() });
        }
        let val = self.out.const_of(value.id).cloned().or(op.val).unwrap();
        Ok(SymKind::Const { ty: t, val })
    }

    /// `value` as a constant compound literal of type `t`, if it is one.
    fn const_compound(&self, value: &Expr, t: TypeId) -> Option<SymKind> {
        let v = strip_parens(self.file, value);
        if let ExprKind::Ident(_) | ExprKind::Selector { .. } = v.kind
            && let Some(s) = self.out.ident(v.id)
            && let SymKind::ConstExpr { expr, inst, .. } = self.out.syms[s].kind
        {
            return Some(SymKind::ConstExpr { ty: t, expr, inst });
        }
        // An integer constant transmuted to a `bit_set` (upstream `check_transmute` keeps it
        // constant; M5.5: `core:sys/kqueue`).
        let transmuted = matches!(v.kind, ExprKind::Transmute { x, .. }
            if matches!(self.out.const_of(strip_parens(self.file, self.ex(x)).id), Some(ConstVal::Int(_))))
            && matches!(self.base_kind(t), Some(TypeKind::BitSet { .. }));
        if !transmuted && !self.is_const_compound(v) {
            return None;
        }
        Some(SymKind::ConstExpr { ty: t, expr: v.id, inst: self.out.inst.get() })
    }

    /// Can the initializer `e` of a variable of type `t` be emitted as static data
    /// (see `lower::statics`)? Constants of scalar, string and cstring types, `nil`,
    /// procedure addresses, and struct and array compound literals of those.
    pub(super) fn static_foldable(&self, e: &Expr, t: TypeId) -> bool {
        let e = strip_parens(self.file, e);
        if let Some(v) = self.out.const_of(e.id) {
            // A constant stored in an `any` (M7.5): written as a static of the value's
            // default type (`StaticInit::fill`), except complex and quaternion values.
            if t.core() == Core::Any {
                let vt = self.out.ty(e.id);
                let vt = if vt.is_untyped() { vt.default_type() } else { vt };
                return !vt.is_complex_like()
                    && !matches!(vt.core(), Core::Any | Core::Union)
                    && (!matches!(v, ConstVal::Str(_)) || matches!(vt.core(), Core::String | Core::Cstring));
            }
            return match v {
                ConstVal::Str(_) => matches!(t.core(), Core::String | Core::Cstring),
                // A complex or quaternion value is built at run time from its real part (M5.5).
                _ => !crate::abi::is_aggregate_in(&self.out.tt, t) && !matches!(t.core(), Core::Union | Core::Any | Core::Typeid) && !t.is_complex_like(),
            };
        }
        match e.kind {
            ExprKind::Ident(_) | ExprKind::Selector { .. } => match self.out.ident(e.id).map(|s| &self.out.syms[s].kind) {
                Some(SymKind::Nil) => self.out.tt.has_nil(t) && !matches!(t.core(), Core::Union | Core::Any),
                // Not a literal of a `using` subtype (`C: Tile : Ground{..}`; M5.5 hardening:
                // its fields were written with the subtype's indices into `t`'s layout).
                // The constant's own value must be serializable too (M7.5: `infos := INFOS`
                // with `INFOS :: []Info{..}` reached the static writer with a slice literal,
                // an internal error; it is now initialized at startup).
                Some(&SymKind::ConstExpr { ty, expr, inst }) => {
                    let saved = self.out.inst.replace(inst);
                    let et = self.out.ty(expr);
                    let ok = ty == t && self.out.tt.identical(et, t) && self.static_foldable(self.ex(expr), t);
                    self.out.inst.set(saved);
                    ok
                }
                Some(SymKind::Proc(p)) => t.core() == Core::Proc && !self.out.procs[*p].poly,
                _ => false,
            },
            // A procedure literal inside a compound literal is a constant upstream
            // (`check_is_operand_compound_lit_constant`; M7.5: `tests/core/text/edit`).
            ExprKind::Proc(_) => t.core() == Core::Proc && self.out.proc_lits.get(&self.out.key(e.id.0)).is_some_and(|&p| !self.out.procs[p].poly),
            // The literal's own type, not a `using` subtype of `t` (M5.5 hardening).
            ExprKind::Compound { .. } if !self.out.tt.identical(self.out.ty(e.id), t) => false,
            ExprKind::Compound { elems, .. } => {
                let value = |el: ExprId| match self.ex(el).kind {
                    ExprKind::FieldValue { value, .. } => self.ex(value),
                    _ => self.ex(el),
                };
                if let Some(TypeKind::Struct(st)) = self.base_kind(t)
                    && let Some(soa) = st.soa
                {
                    // An `#soa[N]T` literal (M7.5): elements of `T`, as an array literal.
                    return soa.kind == crate::types::SoaKind::Fixed && self.ls(elems).iter().all(|&el| self.static_foldable(value(el), soa.elem));
                }
                match self.base_kind(t) {
                    Some(TypeKind::Struct(st)) => self
                        .ls(elems)
                        .iter()
                        .all(|&el| self.out.field_elems.get(&self.out.key(el.0)).is_some_and(|&i| self.static_foldable(value(el), st.fields[i as usize].ty))),
                    Some(TypeKind::Array { elem, .. } | TypeKind::Simd { elem, .. } | TypeKind::EnumArray { elem, .. }) => {
                        self.ls(elems).iter().all(|&el| self.static_foldable(value(el), elem))
                    }
                    _ => false,
                }
            }
            _ => false,
        }
    }

    /// The type element `el` of a compound literal of kind `lit` is stored as.
    fn compound_elem_ty(&self, lit: Option<&TypeKind>, el: ExprId) -> Option<TypeId> {
        match lit {
            // An `#soa[N]T` literal's elements are `T`s.
            Some(TypeKind::Struct(st)) if let Some(soa) = st.soa => Some(soa.elem),
            Some(TypeKind::Struct(st)) => self.out.field_elems.get(&self.out.key(el.0)).and_then(|&i| st.fields.get(i as usize)).map(|f| f.ty),
            Some(
                TypeKind::Array { elem, .. }
                | TypeKind::Slice(elem)
                | TypeKind::DynArray(elem)
                | TypeKind::EnumArray { elem, .. }
                | TypeKind::Simd { elem, .. },
            ) => Some(*elem),
            _ => None,
        }
    }

    /// Does the compound literal `e`, or one nested in it, store a value other than `nil`
    /// in an `any`? Such a literal is never constant upstream.
    fn compound_stores_any(&self, e: &Expr) -> bool {
        let ExprKind::Compound { elems, .. } = e.kind else { return false };
        let lit = self.base_kind(self.out.ty(e.id));
        self.ls(elems).iter().any(|&el| {
            let mut x = self.ex(el);
            if let ExprKind::FieldValue { value, .. } = x.kind {
                x = self.ex(value);
            }
            let x = strip_parens(self.file, x);
            let is_nil = matches!(x.kind, ExprKind::Ident(_) | ExprKind::Selector { .. })
                && self.out.ident(x.id).is_some_and(|s| matches!(self.out.syms[s].kind, SymKind::Nil));
            !is_nil && self.compound_elem_ty(lit.as_ref(), el).is_some_and(|t| t.core() == Core::Any) || self.compound_stores_any(x)
        })
    }

    /// Is `e` a compound literal whose elements are all constants?
    pub(super) fn is_const_compound(&self, e: &Expr) -> bool {
        let ExprKind::Compound { elems, .. } = e.kind else { return false };
        let lit = self.base_kind(self.out.ty(e.id));
        self.ls(elems).iter().all(|&el| {
            let mut x = self.ex(el);
            if let ExprKind::FieldValue { value, .. } = x.kind {
                x = self.ex(value);
            }
            let x = strip_parens(self.file, x);
            let is_nil = matches!(x.kind, ExprKind::Ident(_) | ExprKind::Selector { .. })
                && self.out.ident(x.id).is_some_and(|s| matches!(self.out.syms[s].kind, SymKind::Nil));
            // An element stored in an `any` is never constant, `nil` aside (upstream
            // `check_is_operand_compound_lit_constant`; M7.5: Vili accepted
            // `P :: [2]Pair{{"a", 1}}` with an `any` field).
            if !is_nil && self.compound_elem_ty(lit.as_ref(), el).is_some_and(|t| t.core() == Core::Any) {
                return false;
            }
            self.out.const_of(x.id).is_some()
                || self.is_const_compound(x)
                || matches!(x.kind, ExprKind::Proc(_))
                || matches!(x.kind, ExprKind::Ident(_) | ExprKind::Selector { .. })
                    && self.out.ident(x.id).is_some_and(|s| match self.out.syms[s].kind {
                        SymKind::ConstExpr { .. } | SymKind::Nil => true,
                        // A procedure is a constant (M5, karl2d's backend tables).
                        SymKind::Proc(p) => !self.out.procs[p].poly,
                        _ => false,
                    })
        })
    }

    /// `proc{a, b, ...}`: every member must be a procedure.
    pub(super) fn proc_group(&mut self, procs: &'a [ExprId]) -> PResult<SymKind> {
        let mut pids = Vec::new();
        for &p in procs {
            let mut pe = self.ex(p);
            if let ExprKind::GroupWhere { x, cond } = pe.kind {
                // `p where cond`: a member only when the constant condition holds.
                if !self.when_condition(self.ex(cond))? {
                    continue;
                }
                pe = self.ex(x);
            }
            // A procedure name, or `pkg.name` (M5.5: `core:crypto/_weierstrass`).
            let (s, sym) = match pe.kind {
                ExprKind::Ident(sym) => match self.lookup(sym) {
                    Some(s) => (s, sym),
                    None => return err(at(pe.span), Category::Undeclared, format!("Undeclared name: {}", self.sym_str(sym))),
                },
                ExprKind::Selector { x, name } if matches!(self.ex(x).kind, ExprKind::Ident(_)) => {
                    let xe = self.ex(x);
                    let ExprKind::Ident(psym) = xe.kind else { unreachable!() };
                    match self.lookup(psym).map(|p| &self.out.syms[p].kind) {
                        Some(SymKind::Package(_)) => {}
                        _ => return err(at(pe.span), Category::TypeMismatch, "Expected a procedure in a procedure group"),
                    }
                    self.out.set_ident(xe.id, self.lookup(psym).unwrap());
                    match self.package_selector(xe, &name)? {
                        Some(s) => (s, name.sym),
                        None => return err(at(name.span), Category::Undeclared, format!("Undeclared name: {}", self.nm(&name))),
                    }
                }
                _ => return err(at(pe.span), Category::TypeMismatch, "Expected a procedure in a procedure group"),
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

    /// Whether a value of type `t` may be stored in a variable or parameter. Every type
    /// Vili can lay out can be (M4: `cstring` variables and results are supported).
    pub(super) fn check_storable(&self, _t: TypeId, _span: Span) -> PResult<()> {
        Ok(())
    }

    pub(super) fn proc_signature(&mut self, name: &Name, lit: &ProcLit, attrs: &[Attribute], decl: Option<usize>, foreign: bool) -> PResult<usize> {
        let block = foreign.then(Attrs::default);
        self.proc_signature_with(name, lit, attrs, decl, block.as_ref())
    }

    /// The calling convention named by a procedure type (`default` when it names none).
    pub(super) fn calling_convention(&self, cc: &Option<(String, Span)>, default: Cc) -> PResult<Cc> {
        match cc {
            None => Ok(default),
            Some((s, sp)) => cc_named(s).ok_or_else(|| Diag::new(*sp, Category::Unsupported, format!("calling convention {s:?} is not supported by Vili yet"))),
        }
    }

    /// A procedure signature; `block` holds the attributes of the enclosing foreign block.
    pub(super) fn proc_signature_with(
        &mut self,
        name: &Name,
        lit: &ProcLit,
        attrs: &[Attribute],
        decl: Option<usize>,
        block: Option<&Attrs>,
    ) -> PResult<usize> {
        let foreign = block.is_some();
        let a = self.attrs(attrs)?;
        // M5: a foreign `llvm.*` name is an LLVM intrinsic, not a symbol. The scalar math
        // ones that LLVM lowers to a libm call or to one exact instruction call libm here;
        // any other is refused when a program reaches its declaration.
        // M7.5: a few AArch64 ones (`core:hash`) expand inline (`TargetOp`).
        let mut target_op = None;
        let libm = match a.link_name.as_deref().filter(|l| foreign && l.starts_with("llvm.")) {
            Some(l) => match llvm_libm_name(l) {
                Some(n) => Some(n),
                None if crate::check::intrinsics::llvm_target_op(l).is_some() => {
                    target_op = crate::check::intrinsics::llvm_target_op(l);
                    None
                }
                None => {
                    return err(
                        at(name.span),
                        Category::Unsupported,
                        format!("the LLVM intrinsic '{l}' (foreign procedure '{}') is not supported by Vili yet", self.nm(name)),
                    );
                }
            },
            None => None,
        };
        // Upstream's "none" convention passes every argument directly; for the scalar
        // signatures of the libm-mapped intrinsics that is the C convention.
        let named = |n: &str| if n == "none" && (libm.is_some() || target_op.is_some()) { Some(Cc::C) } else { cc_named(n) };
        let default = match block.and_then(|b| b.default_cc.as_deref()) {
            Some(n) => named(n).ok_or_else(|| Diag::new(lit.span, Category::Unsupported, format!("calling convention {n:?} is not supported by Vili yet")))?,
            None if foreign => Cc::C,
            None => Cc::Odin,
        };
        let cc = match &lit.cc {
            Some((s, sp)) if s == "none" => {
                named(s).ok_or_else(|| Diag::new(*sp, Category::Unsupported, format!("calling convention {s:?} is not supported by Vili yet")))?
            }
            _ => self.calling_convention(&lit.cc, default)?,
        };
        // `linkage="strong"` (the runtime's C `main`) makes the symbol visible to the linker.
        let export = a.export || a.linkage.as_deref() == Some("strong");
        let link_name = a.link_name.clone().or_else(|| {
            let prefix = a.link_prefix.as_deref().or(block.and_then(|b| b.link_prefix.as_deref()));
            let suffix = a.link_suffix.as_deref().or(block.and_then(|b| b.link_suffix.as_deref()));
            (prefix.is_some() || suffix.is_some()).then(|| format!("{}{}{}", prefix.unwrap_or(""), self.nm(name), suffix.unwrap_or("")))
        });
        if !self.instantiating && !foreign && self.lit_is_poly(lit) {
            self.constant_params(lit)?;
            let pid = self.poly_template(name, lit, decl, cc);
            // Its instances are disabled too (upstream `check_polymorphic_params`).
            self.out.procs[pid].disabled = a.disabled;
            return Ok(pid);
        }
        let sig = self.signature(lit, cc, foreign)?;
        let SigInfo { params, names, results, result_names, c_vararg, c_vararg_elem, defaults, variadic, ty } = sig;
        if a.disabled && !results.is_empty() {
            return err(at(name.span), Category::InvalidOp, "Procedure with the 'disabled' attribute may not have any return values");
        }
        if let Some(op) = target_op
            && !self.target_op_signature(op, &params, &results)
        {
            let l = a.link_name.as_deref().unwrap_or_default();
            return err(
                at(name.span),
                Category::Unsupported,
                format!("the LLVM intrinsic '{l}' (foreign procedure '{}') with this signature is not supported by Vili yet", self.nm(name)),
            );
        }
        if foreign {
            let ln = link_name.clone().unwrap_or_else(|| self.nm(name).to_string());
            let prev = self.foreign_links.get(&ln).copied();
            // Upstream `are_signatures_similar_enough`: the `#c_vararg` elements too, unless
            // either is `any` (M7: an accepted-invalid program).
            let similar = |s: &mut Self, (pt, pe): (TypeId, Option<TypeId>)| {
                s.foreign_signatures_similar(pt, ty)
                    && match (pe, c_vararg_elem) {
                        (Some(a), Some(b)) => s.parameter_similar(a, b),
                        _ => true,
                    }
            };
            match prev {
                Some(prev) if !similar(self, prev) => {
                    return err(at(lit.span), Category::Redeclared, format!("Redeclaration of foreign procedure '{ln}' with different type signatures"));
                }
                Some(_) => {}
                None => {
                    self.foreign_links.insert(ln, (ty, c_vararg_elem));
                }
            }
        }
        if let Some(t) = c_vararg_elem {
            self.out.c_vararg_elems.insert(self.out.procs.len(), t);
        }
        let pname = self.nm(name);
        let pkg_name = self.nm(&self.file.packages.get(self.cur_pkg).map_or(self.file.package, |p| p.name));
        let link = match libm {
            Some(n) => n,
            None if foreign || export => link_name.unwrap_or_else(|| pname.to_string()),
            // A file-private name may repeat in other files (M5.5): its file makes it unique.
            None if self.is_file_private(attrs) => link_name.unwrap_or_else(|| format!("{pkg_name}.{pname}-file{}", self.cur_file)),
            None => link_name.unwrap_or_else(|| format!("{pkg_name}.{pname}")),
        };
        self.out.procs.push(ProcInfo {
            target_op,
            features: a.enable_target_feature.clone(),
            force_inline: lit.inline == Some(true),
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
            lit: None,
            defaults,
            variadic,
            ty,
            poly: false,
            instance: None,
            inst: self.out.inst.get(),
            gen_ctx: false,
            optional_second: lit.tags.iter().any(|t| matches!(self.nm(t), "optional_ok" | "optional_allocator_error")),
            deps: Vec::new(),
            span: name.span,
            pkg: self.cur_pkg,
            body_checked: false,
            disabled: a.disabled,
            deferred: None,
        });
        let pid = self.out.procs.len() - 1;
        if let Some((kind, x)) = a.deferred {
            self.resolve_deferred(pid, kind, x)?;
        }
        if a.init {
            self.out.init_procs.push(pid);
        }
        if a.fini {
            self.out.fini_procs.push(pid);
        }
        // Roots of the program (upstream `generate_minimum_dependency_set_internal`).
        if a.init || a.fini || a.require || export {
            self.reach_proc(pid);
        }
        Ok(pid)
    }

    /// The types of a procedure signature (shared by declarations, literals and
    /// procedure types).
    pub(super) fn signature(&mut self, lit: &ProcLit, cc: Cc, foreign: bool) -> PResult<SigInfo> {
        let mut params = Vec::new();
        let mut names = Vec::new();
        let mut defaults = Vec::new();
        let mut c_vararg = false;
        let mut c_vararg_elem = None;
        let mut variadic = None;
        // `where` clauses: evaluated per instance (`poly::instantiate`); a procedure without
        // polymorphic parameters evaluates them once, here.
        if !lit.where_clauses.is_empty() && !self.instantiating && !self.lit_is_poly(lit) {
            self.where_clauses(&lit.where_clauses)?;
        }
        // In an instance, parameter `i`'s type sees only the polymorphic names declared by
        // parameters `0..=i` (upstream checks the parameters in order; M5.5: in
        // `expect_value :: proc(t: ^T, value, expected: $T)` of core:testing, `^T` is the
        // package's `T`, not the later `$T`).
        let declared_at: Vec<Vec<Sym>> = if self.instantiating {
            lit.params
                .iter()
                .map(|p| {
                    let mut v = Vec::new();
                    if p.has(pflag::POLY_CONST) {
                        v.push(p.name.sym);
                    }
                    if let Some(t) = p.ty {
                        self.poly_names(self.ex(t), &mut v);
                    }
                    v
                })
                .collect()
        } else {
            Vec::new()
        };
        for (pi, p) in lit.params.iter().enumerate() {
            if p.has(pflag::POLY_CONST) {
                continue; // bound at compile time (polymorphic instance)
            }
            let hidden: Vec<(Sym, SymId)> = if self.instantiating {
                let later: Vec<Sym> =
                    declared_at[pi + 1..].iter().flatten().copied().filter(|s| !declared_at[..=pi].iter().flatten().any(|e| e == s)).collect();
                let top = self.scopes.last_mut().expect("instance scope");
                later.iter().filter_map(|s| top.remove(s).map(|id| (*s, id))).collect()
            } else {
                Vec::new()
            };
            let r = self.signature_param(p, cc, foreign, &mut params, &mut names, &mut defaults, &mut c_vararg, &mut c_vararg_elem, &mut variadic);
            if !hidden.is_empty() {
                let top = self.scopes.last_mut().expect("instance scope");
                for (s, id) in hidden {
                    top.insert(s, id);
                }
            }
            r?;
        }
        self.signature_rest(lit, cc, foreign, params, names, defaults, c_vararg, c_vararg_elem, variadic)
    }

    #[allow(clippy::too_many_arguments)]
    fn signature_param(
        &mut self,
        p: &Param,
        cc: Cc,
        foreign: bool,
        params: &mut Vec<TypeId>,
        names: &mut Vec<String>,
        defaults: &mut Vec<Option<ExprId>>,
        c_vararg: &mut bool,
        c_vararg_elem: &mut Option<TypeId>,
        variadic: &mut Option<usize>,
    ) -> PResult<()> {
        {
            // `#no_broadcast` forbids broadcasting a scalar argument to an array parameter;
            // Vili never broadcasts arguments, so it holds without further checks.
            let allowed = pflag::C_VARARG | pflag::VARIADIC | pflag::UNNAMED | pflag::ANY_INT | pflag::NO_ALIAS | pflag::CONST | pflag::NO_BROADCAST;
            if p.flags & !allowed != 0 {
                return err(
                    at(p.name.span),
                    Category::Unsupported,
                    "this parameter form (polymorphic, 'using' or a parameter directive) is not supported by Vili yet",
                );
            }
            if p.c_vararg {
                // `#c_vararg args: ..any`, or (M5) a typed `..T` (core:sys/posix
                // `open :: proc(path: cstring, flags: O_Flags, #c_vararg mode: ..mode_t)`):
                // each argument converts to `T`, then takes the C promotions.
                let pty = p.ty.map(|t| self.ex(t));
                let is_any = pty.is_some_and(|pty| matches!(pty.kind, ExprKind::Ident(n) if self.sym_str(n) == "any"));
                if cc != Cc::C {
                    return err(at(p.name.span), Category::Unsupported, "#c_vararg is only supported on \"c\" procedures");
                }
                if !is_any {
                    let Some(pty) = pty else { return err(at(p.name.span), Category::Syntax, "Expected a type for the parameter") };
                    let t = self.resolve_type(pty)?;
                    if !matches!(
                        t.core(),
                        Core::Int(_)
                            | Core::Bool
                            | Core::F32
                            | Core::F64
                            | Core::Cstring
                            | Core::Rawptr
                            | Core::Pointer
                            | Core::MultiPointer
                            | Core::Enum
                            | Core::BitSet
                    ) && !(t.core() == Core::Struct && self.small_vararg_record(t, pty.span)?)
                        || is_wide(t)
                    {
                        return err(
                            at(p.name.span),
                            Category::Unsupported,
                            format!("#c_vararg parameters of type '..{}' are not supported by Vili yet", self.tname(t)),
                        );
                    }
                    *c_vararg_elem = Some(t);
                }
                *c_vararg = true;
                return Ok(());
            }
            let t = match (p.ty, p.default) {
                (Some(pty), _) => self.resolve_type(self.ex(pty))?,
                (None, Some(d)) => {
                    // `name := default`: the parameter takes the default's type.
                    let d = self.ex(d);
                    let o = self.default_param_operand(d)?;
                    if o.ty.is_untyped() { self.default_type_of(d, &o)? } else { o.ty }
                }
                (None, None) => return err(at(p.name.span), Category::Syntax, "Expected a type for the parameter"),
            };
            let t = if p.has(pflag::VARIADIC) {
                *variadic = Some(params.len());
                self.out.tt.slice(t)
            } else {
                t
            };
            if !foreign {
                self.check_storable(t, p.name.span)?;
            }
            // A default value is resolved in the declaration's scope (M5, upstream
            // `handle_parameter_value`): `access :: proc(..., amode: Mode_Flags = F_OK)` in
            // core:sys/posix is called from core:os, where `F_OK` is not visible. Calls only
            // reuse it. (Polymorphic instances keep checking at the call, as before.)
            if let Some(d) = p.default
                && !self.instantiating
                && *variadic != Some(params.len())
            {
                let de = self.ex(d);
                let caller_directive = match de.kind {
                    ExprKind::Directive { .. } => true,
                    ExprKind::Call { callee, .. } => matches!(self.ex(callee).kind, ExprKind::Directive { .. }),
                    _ => false,
                };
                if !caller_directive {
                    let o = if self.out.ty(de.id) == TypeId::INVALID {
                        self.expr(de, Some(t))?
                    } else {
                        Operand::value(self.out.ty(de.id), self.out.const_of(de.id).cloned())
                    };
                    self.convert(de, &o, t, "default parameter")?;
                }
            }
            params.push(t);
            names.push(self.nm(&p.name).to_string());
            defaults.push(p.default);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn signature_rest(
        &mut self,
        lit: &ProcLit,
        cc: Cc,
        foreign: bool,
        params: Vec<TypeId>,
        names: Vec<String>,
        defaults: Vec<Option<ExprId>>,
        c_vararg: bool,
        c_vararg_elem: Option<TypeId>,
        variadic: Option<usize>,
    ) -> PResult<SigInfo> {
        let mut results = Vec::new();
        let mut result_names = Vec::new();
        for (ri, (rn, r)) in lit.results.iter().enumerate() {
            let r = self.ex(*r);
            let t = if lit.result_inferred(ri) {
                // `-> (ok := true)` (M5.5): the result takes its default value's type.
                let o = self.default_param_operand(r)?;
                if o.ty.is_untyped() { self.default_type_of(r, &o)? } else { o.ty }
            } else {
                self.resolve_type(r)?
            };
            results.push(t);
            if let Some(n) = rn {
                result_names.push(*n);
            }
        }
        if foreign && results.len() > 1 && cc == Cc::C {
            return err(at(lit.span), Category::Unsupported, "foreign procedures with several results are not supported by Vili");
        }
        let mut seen: Vec<Sym> = Vec::new();
        for n in params_names_and(&lit.params, &result_names) {
            if self.nm(&n) != "_" && seen.contains(&n.sym) {
                return err(at(n.span), Category::Redeclared, format!("Redeclaration of '{}' in this scope", self.nm(&n)));
            }
            seen.push(n.sym);
        }
        if c_vararg && cc != Cc::C {
            return err(at(lit.span), Category::Unsupported, "#c_vararg on non-\"c\" procedures");
        }
        let tcc = match cc {
            Cc::C => crate::types::table::CallConv::C,
            Cc::Contextless => crate::types::table::CallConv::Contextless,
            Cc::Odin => crate::types::table::CallConv::Odin,
        };
        let c_vararg_name = lit.params.iter().find(|p| p.c_vararg).map(|p| self.nm(&p.name).into());
        let rnames: Box<[Box<str>]> = lit.results.iter().map(|(n, _)| n.as_ref().map_or("", |n| self.nm(n)).into()).collect();
        let pnames =
            crate::types::canon::ProcNames { params: names.iter().map(|n| n.as_str().into()).collect(), results: rnames, variadic, c_vararg: c_vararg_name };
        let ty = self.out.tt.intern(TypeKind::Proc(crate::types::ProcSig {
            params: params.clone().into(),
            results: results.clone().into(),
            cc: tcc,
            variadic: c_vararg,
            odin_variadic: variadic.is_some(),
            names: Some(std::rc::Rc::new(pnames)),
        }));
        if cc == Cc::C && results.iter().any(|&t| t.core() == Core::Simd && self.out.tt.size_of(t).is_ok_and(|s| s < 8)) {
            // M7.5: vectors of 8 or 16 bytes travel in SIMD registers and larger ones by
            // address (`abi::hva`). Upstream returns a narrower vector in v0 as LLVM
            // legalizes it, which Vili does not model.
            return err(at(lit.span), Category::Unsupported, "#simd results of fewer than 8 bytes of \"c\" procedures are not supported by Vili yet");
        }
        // Upstream passes an enum with a big-endian base in its byte order; Vili keeps such
        // values native outside memory (M7).
        if cc == Cc::C && params.iter().chain(&results).any(|&t| self.swapped_in_memory(t)) {
            return err(
                at(lit.span),
                Category::Unsupported,
                "enums and bit_sets of big-endian types as parameters and results of \"c\" procedures are not supported by Vili yet",
            );
        }
        Ok(SigInfo { params, names, results, result_names, c_vararg, c_vararg_elem, defaults, variadic, ty })
    }

    /// A polymorphic template: no signature until instantiated.
    /// Upstream `check_constant_parameter_value`: the type of a constant parameter (`$p: T`
    /// with `T` not itself polymorphic) must be a constant type, even when nothing calls the
    /// procedure (M7.5: a struct type was accepted).
    fn constant_params(&mut self, lit: &ProcLit) -> PResult<()> {
        // The names the parameters declare polymorphically (`$T`, `Box($T)`): a later
        // parameter's type may use them, and is checked once they are bound (M7.5,
        // tests/issues/test_issue_poly_proc_dollar_param: `box: Box($T), $f: proc(^T) -> i32`
        // was "Undeclared name: T" at the template).
        let mut declared: Vec<Sym> = Vec::new();
        for p in &lit.params {
            if p.has(pflag::POLY_CONST) {
                declared.push(p.name.sym);
            }
            if let Some(t) = p.ty {
                self.poly_names(self.ex(t), &mut declared);
            }
        }
        for p in &lit.params {
            let Some(t) = p.ty else { continue };
            let te = self.ex(t);
            if !p.has(pflag::POLY_CONST) || self.has_poly(te) || matches!(strip_parens(self.file, te).kind, ExprKind::TypeidType(_)) {
                continue;
            }
            let ty = match self.resolve_type(te) {
                Ok(ty) => ty,
                Err(d) if d.cat == Category::Undeclared && declared.iter().any(|&n| d.msg == format!("Undeclared name: {}", self.sym_str(n))) => continue,
                Err(d) => return Err(d),
            };
            if ty != TypeId::TYPEID && !self.is_constant_type(ty) {
                // At the `$` that starts the parameter, as upstream.
                let span = Span::new(p.name.span.lo.saturating_sub(1) as usize, p.name.span.hi as usize);
                return err(at(span), Category::TypeMismatch, format!("A parameter must be a valid constant type, got {}", self.tname(ty)));
            }
        }
        Ok(())
    }

    pub(super) fn poly_template(&mut self, name: &Name, lit: &ProcLit, decl: Option<usize>, cc: Cc) -> usize {
        let pkg_name = self.nm(&self.file.packages.get(self.cur_pkg).map_or(self.file.package, |p| p.name)).to_string();
        let pname = self.nm(name).to_string();
        self.out.procs.push(ProcInfo {
            target_op: None,
            features: None,
            force_inline: lit.inline == Some(true),
            name: pname.clone(),
            link_name: format!("{pkg_name}.{pname}"),
            cc,
            params: Vec::new(),
            param_names: Vec::new(),
            param_syms: Vec::new(),
            results: Vec::new(),
            result_names: Vec::new(),
            result_syms: Vec::new(),
            abi: None,
            diverging: lit.diverging,
            c_vararg: false,
            foreign: false,
            export: false,
            decl,
            lit: None,
            defaults: Vec::new(),
            variadic: None,
            ty: TypeId::INVALID,
            poly: true,
            instance: None,
            inst: 0,
            gen_ctx: false,
            optional_second: false,
            deps: Vec::new(),
            span: name.span,
            pkg: self.cur_pkg,
            body_checked: false,
            disabled: false,
            deferred: None,
        });
        self.out.procs.len() - 1
    }

    /// The value of a default parameter expression (`#caller_location` and friends are
    /// evaluated at each call).
    /// Upstream `are_signatures_similar_enough`: two foreign declarations of one link name
    /// must agree in counts and variadic-ness, and parameter by parameter (results too) be
    /// identical or interchangeable at the machine level (M5, approximated: pointer-like
    /// types with each other, integer-like types of one size, structs of one size and
    /// alignment, slices of similar elements).
    fn foreign_signatures_similar(&mut self, a: TypeId, b: TypeId) -> bool {
        let (Some(TypeKind::Proc(x)), Some(TypeKind::Proc(y))) = (self.base_kind(a), self.base_kind(b)) else {
            return self.out.tt.identical(a, b);
        };
        if x.params.len() != y.params.len() || x.results.len() != y.results.len() || x.variadic != y.variadic || x.odin_variadic != y.odin_variadic {
            return false;
        }
        let pairs: Vec<(TypeId, TypeId)> = x.params.iter().zip(y.params.iter()).chain(x.results.iter().zip(y.results.iter())).map(|(&p, &q)| (p, q)).collect();
        pairs.into_iter().all(|(p, q)| self.parameter_similar(p, q))
    }

    /// Upstream `signature_parameter_similar_enough` (M7: rewritten to follow it rule by
    /// rule; the earlier classes accepted `bool`/`b8` and structs of dissimilar fields, and
    /// rejected `u32le`/`u32`).
    fn parameter_similar(&mut self, x: TypeId, y: TypeId) -> bool {
        // A bit_set is its underlying integer (upstream `bit_set_to_int`); an enum its base.
        let as_int = |s: &mut Self, t: TypeId| -> TypeId {
            match s.base_kind(t) {
                Some(TypeKind::BitSet { underlying: Some(u), .. }) => u,
                Some(TypeKind::BitSet { .. }) => match s.out.tt.size_of(t).unwrap_or(0) {
                    1 => TypeId::int(IntTy::U8),
                    2 => TypeId::int(IntTy::U16),
                    4 => TypeId::int(IntTy::U32),
                    8 => TypeId::int(IntTy::U64),
                    _ => TypeId::int(IntTy::U128),
                },
                Some(TypeKind::Enum(e)) => e.declared,
                _ => t,
            }
        };
        let (x, y) = (as_int(self, x), as_int(self, y));
        if self.out.tt.identical(x, y) {
            return true;
        }
        let (cx, cy) = (x.core(), y.core());
        // `is_type_pointer` includes `rawptr`; pointers, multi-pointers and procedures all
        // pair with each other.
        let ptrish = |c: Core| matches!(c, Core::Pointer | Core::Rawptr | Core::MultiPointer | Core::Proc);
        if ptrish(cx) && ptrish(cy) {
            return true;
        }
        let int = |c: Core| matches!(c, Core::Int(_) | Core::EndianInt(..));
        let boolean = |c: Core| matches!(c, Core::Bool | Core::B8 | Core::B16 | Core::B32 | Core::B64);
        let size = |s: &mut Self, t: TypeId| s.out.tt.size_of(t).unwrap_or(u64::MAX);
        if ((int(cx) && (int(cy) || boolean(cy))) || (boolean(cx) && int(cy))) && size(self, x) == size(self, y) {
            return true;
        }
        let elem = |s: &mut Self, t: TypeId| match s.base_kind(t) {
            Some(TypeKind::Pointer(e) | TypeKind::MultiPointer(e)) => Some(e.core()),
            _ => None,
        };
        for (a, b) in [(x, y), (y, x)] {
            match (a.core(), elem(self, b)) {
                (Core::Cstring, Some(Core::Int(IntTy::U8))) | (Core::Cstring16, Some(Core::Int(IntTy::U16))) => return true,
                _ => {}
            }
            if a.core() == Core::Int(IntTy::Uintptr) && b.core() == Core::Rawptr {
                return true;
            }
        }
        match (self.base_kind(x), self.base_kind(y)) {
            (Some(TypeKind::Slice(a)), Some(TypeKind::Slice(b))) if self.parameter_similar(a, b) => return true,
            (Some(TypeKind::Struct(a)), Some(TypeKind::Struct(b))) => {
                let (xs, ys) = (size(self, x), size(self, y));
                let (xa, ya) = (self.out.tt.align_of(x).unwrap_or(0), self.out.tt.align_of(y).unwrap_or(0));
                if a.raw_union == b.raw_union && xs == ys && xa == ya {
                    if xs > 16 || a.raw_union || a.fields.len() != b.fields.len() {
                        return true;
                    }
                    let pairs: Vec<(TypeId, TypeId)> = a.fields.iter().zip(b.fields.iter()).map(|(f, g)| (f.ty, g.ty)).collect();
                    if pairs.into_iter().all(|(f, g)| self.parameter_similar(f, g)) {
                        return true;
                    }
                }
            }
            _ => {}
        }
        false
    }

    pub(super) fn default_param_operand(&mut self, d: &Expr) -> PResult<Operand> {
        if let ExprKind::Directive { name, .. } = d.kind {
            match self.nm(&name) {
                "caller_location" => {
                    let t = self.runtime_type("Source_Code_Location", d.span)?;
                    return Ok(Operand::value(t, None));
                }
                "caller_expression" => return Ok(Operand::value(TypeId::STRING, None)),
                _ => {}
            }
        }
        // `#caller_expression(param)` parses as a call of the directive.
        if let ExprKind::Call { callee, .. } = d.kind
            && let ExprKind::Directive { name, .. } = self.ex(callee).kind
            && self.nm(&name) == "caller_expression"
        {
            return Ok(Operand::value(TypeId::STRING, None));
        }
        self.expr(d, None)
    }

    // ------------------------------------------------------------- statements
}

/// A checked procedure signature.
pub(super) struct SigInfo {
    pub params: Vec<TypeId>,
    pub names: Vec<String>,
    pub results: Vec<TypeId>,
    pub result_names: Vec<Name>,
    pub c_vararg: bool,
    /// The element type of a typed `#c_vararg ..T` (None: `..any`).
    pub c_vararg_elem: Option<TypeId>,
    pub defaults: Vec<Option<ExprId>>,
    pub variadic: Option<usize>,
    pub ty: TypeId,
}

/// `SymKind::Pending` marker of a foreign-block item (see `Checker::foreign_syms`).
pub(super) const FOREIGN: usize = usize::MAX;

/// The calling convention with this name (upstream `string_to_calling_convention`, the
/// conventions meaningful on darwin/arm64).
fn cc_named(s: &str) -> Option<Cc> {
    match s {
        "odin" => Some(Cc::Odin),
        "contextless" => Some(Cc::Contextless),
        "c" | "cdecl" | "system" => Some(Cc::C),
        _ => None,
    }
}

/// Parameter names followed by result names (for redeclaration checks).
fn params_names_and(params: &[Param], results: &[Name]) -> Vec<Name> {
    params.iter().filter(|p| !p.c_vararg).map(|p| p.name).chain(results.iter().copied()).collect()
}

/// The libm function equal to a scalar LLVM math intrinsic, `llvm.sin.f64` -> `sin`,
/// `llvm.sin.f32` -> `sinf`. At `-o:none` LLVM lowers each of these to that call or to an
/// instruction with the same correctly rounded or exact result (`llvm.fmuladd` fuses on
/// AArch64, so it is `fma`). `f16` and vector forms have no libm equivalent.
fn llvm_libm_name(link: &str) -> Option<String> {
    let rest = link.strip_prefix("llvm.")?;
    let (op, ty) = match rest.strip_suffix(".i32") {
        Some(r) => r.rsplit_once('.')?,
        None => rest.rsplit_once('.')?,
    };
    let suffix = match ty {
        "f64" => "",
        "f32" => "f",
        _ => return None,
    };
    let int_arg = rest.ends_with(".i32");
    let base = match op {
        "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "atan2" | "sinh" | "cosh" | "tanh" | "exp" | "exp2" | "log" | "log2" | "log10" | "pow" | "sqrt"
        | "floor" | "ceil" | "trunc" | "round" | "rint" | "nearbyint" | "copysign" | "fma"
            if !int_arg =>
        {
            op
        }
        "fabs" if !int_arg => "fabs",
        "fmuladd" if !int_arg => "fma",
        "maxnum" if !int_arg => "fmax",
        "minnum" if !int_arg => "fmin",
        "ldexp" if int_arg => "ldexp",
        _ => return None,
    };
    Some(format!("{base}{suffix}"))
}

impl<'a> Checker<'a> {
    /// A `#raw_union` of 1, 2, 4 or 8 bytes, aligned to at most 8, as a `#c_vararg` element
    /// (M7, core:sys/posix `semctl(.., #c_vararg args: ..semun)`): passed as one integer of
    /// its bytes, in its own 8-byte stack slot, as official's binaries do. Other structs stay
    /// refused: official passes each of their fields in its own promoted slot (`W{1, 2}` as
    /// two `int` slots), which is not the C ABI, so neither behaviour is copied.
    fn small_vararg_record(&mut self, t: TypeId, span: Span) -> PResult<bool> {
        if !matches!(self.base_kind(t), Some(TypeKind::Struct(s)) if s.raw_union && s.soa.is_none()) {
            return Ok(false);
        }
        let l = self.layout_of(t, span)?;
        Ok(matches!(l.size, 1 | 2 | 4 | 8) && l.align <= 8)
    }
}
