//! Declaration collection (order-independent package scope), on-demand resolution of
//! package-level declarations with cycle detection, constants and procedure signatures.

use super::attrs::Attrs;
use super::*;
use crate::types::TypeKind;

impl<'a> Checker<'a> {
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
            if self.prog.library.get(pkg).copied().unwrap_or(false) {
                // Library packages: only the roots (`@(init)`, `@(fini)`, `@(require)`,
                // `@(export)`) are resolved now; the rest when the program reaches them.
                let mut syms: Vec<SymId> = self.pkg_scopes[pkg].values().copied().collect();
                syms.sort();
                for s in syms {
                    if self.is_root_decl(s)? {
                        self.resolve_sym(s)?;
                    }
                }
                continue;
            }
            let mut syms: Vec<SymId> = self.pkg_scopes[pkg].values().copied().collect();
            syms.sort();
            for s in syms {
                self.resolve_sym(s)?;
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
        for pid in 0..self.out.procs.len() {
            if self.out.procs[pid].decl.is_some() && !self.prog.library.get(self.out.procs[pid].pkg).copied().unwrap_or(false) {
                self.check_proc_body(pid)?;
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
        let main_name = self.file.names.lookup("main");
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
            _ => err(at(cond.span), Category::InvalidOp, format!("Non-constant boolean 'when' condition: '{}'", self.text(cond))),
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
                if self.has_builtin_attr(attrs) {
                    // `@(builtin)` (runtime): visible in every package, like a predeclared name.
                    self.scopes[0].insert(name.sym, id);
                }
            }
            Decl::Var { names, attrs, .. } => {
                let fp = self.is_file_private(attrs);
                for nm in self.ls(*names) {
                    self.declare_at(nm, SymKind::Pending(di), fp)?;
                }
            }
            Decl::ForeignImport { name, paths, attrs } => {
                let a = self.attrs(attrs)?;
                let _ = a;
                let mut libs = Vec::new();
                for (path, path_span) in paths {
                    let ok = path.starts_with("system:") || path.ends_with(".o") || path.ends_with(".a") || path.ends_with(".dylib");
                    if !ok {
                        return err(at(*path_span), Category::Unsupported, format!("foreign import path {path:?} is not supported by Vili yet"));
                    }
                    self.out.foreign_libs.push(path.clone());
                    libs.push(self.out.foreign_libs.len() - 1);
                }
                if let Some(name) = name {
                    self.declare(name, SymKind::ForeignLib(libs.first().copied().unwrap_or(0)))?;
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
                        let last = self.prog.pkg_dirs[*p].trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string();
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
            let branch = if self.when_condition(self.ex(*cond))? { then_ } else { else_ };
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
                self.declare_at(name, SymKind::Pending(FOREIGN), self.is_file_private(attrs))?;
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
        if let Some(lib) = lib.as_ref().filter(|l| self.nm(l) != "_") {
            match self.lookup(lib.sym).map(|s| &self.out.syms[s].kind) {
                Some(SymKind::ForeignLib(_)) => {}
                Some(_) => return err(at(lib.span), Category::TypeMismatch, format!("'{}' is not a foreign library", self.nm(lib))),
                None => return err(at(lib.span), Category::Undeclared, format!("Undeclared name: {}", self.nm(lib))),
            }
        }
        let block = self.attrs(battrs)?;
        match self.foreign_item(di, path) {
            ForeignItem::Proc { name, lit, attrs } => {
                let pid = self.proc_signature_with(name, lit, attrs, None, Some(&block))?;
                Ok(SymKind::Proc(pid))
            }
            ForeignItem::Var { name, .. } => err(at(name.span), Category::Unsupported, "foreign variables are not supported by Vili yet"),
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
        if self.reresolving.contains(&s) {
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
                            init_expr = Some((v.id, self.out.inst.get()));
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
                    let link_name = a.link_name.clone().unwrap_or_else(|| if a.export { name.clone() } else { format!("{pkg_name}.{name}") });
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
            return err(at(value.span), Category::TypeMismatch, "Expected a constant value for this constant declaration");
        }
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

    /// `value` as a constant compound literal of type `t`, if it is one.
    fn const_compound(&self, value: &Expr, t: TypeId) -> Option<SymKind> {
        let v = strip_parens(self.file, value);
        if let ExprKind::Ident(_) | ExprKind::Selector { .. } = v.kind
            && let Some(s) = self.out.ident(v.id)
            && let SymKind::ConstExpr { expr, inst, .. } = self.out.syms[s].kind
        {
            return Some(SymKind::ConstExpr { ty: t, expr, inst });
        }
        if !self.is_const_compound(v) {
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
            return match v {
                ConstVal::Str(_) => matches!(t.core(), Core::String | Core::Cstring),
                _ => !crate::abi::is_aggregate_in(&self.out.tt, t) && !matches!(t.core(), Core::Union | Core::Any | Core::Typeid),
            };
        }
        match e.kind {
            ExprKind::Ident(_) | ExprKind::Selector { .. } => match self.out.ident(e.id).map(|s| &self.out.syms[s].kind) {
                Some(SymKind::Nil) => TypeTable::nillable(t.core()) && !matches!(t.core(), Core::Union | Core::Any),
                Some(SymKind::ConstExpr { ty, .. }) => *ty == t,
                Some(SymKind::Proc(p)) => t.core() == Core::Proc && !self.out.procs[*p].poly,
                _ => false,
            },
            ExprKind::Compound { elems, .. } => {
                let value = |el: ExprId| match self.ex(el).kind {
                    ExprKind::FieldValue { value, .. } => self.ex(value),
                    _ => self.ex(el),
                };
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

    /// Is `e` a compound literal whose elements are all constants?
    fn is_const_compound(&self, e: &Expr) -> bool {
        let ExprKind::Compound { elems, .. } = e.kind else { return false };
        self.ls(elems).iter().all(|&el| {
            let mut x = self.ex(el);
            if let ExprKind::FieldValue { value, .. } = x.kind {
                x = self.ex(value);
            }
            let x = strip_parens(self.file, x);
            self.out.const_of(x.id).is_some()
                || self.is_const_compound(x)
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
        let libm = match a.link_name.as_deref().filter(|l| foreign && l.starts_with("llvm.")) {
            Some(l) => match llvm_libm_name(l) {
                Some(n) => Some(n),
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
        let named = |n: &str| if n == "none" && libm.is_some() { Some(Cc::C) } else { cc_named(n) };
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
            return Ok(self.poly_template(name, lit, decl, cc));
        }
        let sig = self.signature(lit, cc, foreign)?;
        let SigInfo { params, names, results, result_names, c_vararg, c_vararg_elem, defaults, variadic, ty } = sig;
        if foreign {
            let ln = link_name.clone().unwrap_or_else(|| self.nm(name).to_string());
            let prev = self.foreign_links.get(&ln).copied();
            match prev {
                Some(prev) if !self.foreign_signatures_similar(prev, ty) => {
                    return err(at(lit.span), Category::Redeclared, format!("Redeclaration of foreign procedure '{ln}' with different type signatures"));
                }
                Some(_) => {}
                None => {
                    self.foreign_links.insert(ln, ty);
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
            None => link_name.unwrap_or_else(|| format!("{pkg_name}.{pname}")),
        };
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
        for p in &lit.params {
            if p.has(pflag::POLY_CONST) {
                continue; // bound at compile time (polymorphic instance)
            }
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
                    ) || is_wide(t)
                    {
                        return err(
                            at(p.name.span),
                            Category::Unsupported,
                            format!("#c_vararg parameters of type '..{}' are not supported by Vili yet", self.tname(t)),
                        );
                    }
                    c_vararg_elem = Some(t);
                }
                c_vararg = true;
                continue;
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
                variadic = Some(params.len());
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
                && variadic != Some(params.len())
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
        let mut results = Vec::new();
        let mut result_names = Vec::new();
        for (rn, r) in &lit.results {
            let r = self.ex(*r);
            let t = self.resolve_type(r)?;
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
            names: Some(Box::new(pnames)),
        }));
        if cc == Cc::C && params.iter().chain(&results).any(|t| t.core() == Core::Simd) {
            // Upstream passes vectors in SIMD registers; Vili keeps them in memory.
            return err(at(lit.span), Category::Unsupported, "#simd parameters and results of \"c\" procedures are not supported by Vili yet");
        }
        Ok(SigInfo { params, names, results, result_names, c_vararg, c_vararg_elem, defaults, variadic, ty })
    }

    /// A polymorphic template: no signature until instantiated.
    pub(super) fn poly_template(&mut self, name: &Name, lit: &ProcLit, decl: Option<usize>, cc: Cc) -> usize {
        let pkg_name = self.nm(&self.file.packages.get(self.cur_pkg).map_or(self.file.package, |p| p.name)).to_string();
        let pname = self.nm(name).to_string();
        self.out.procs.push(ProcInfo {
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

    fn parameter_similar(&mut self, x: TypeId, y: TypeId) -> bool {
        if self.out.tt.identical(x, y) {
            return true;
        }
        #[derive(PartialEq)]
        enum Class {
            Ptr,
            Int(u64),
            Struct(u64, u64, bool),
            Slice(TypeId),
            Other,
        }
        let class = |s: &mut Self, t: TypeId| -> Class {
            let size = s.out.tt.size_of(t).unwrap_or(u64::MAX);
            match (t.core(), s.base_kind(t)) {
                (Core::Pointer | Core::MultiPointer | Core::Proc | Core::Rawptr | Core::Cstring | Core::Cstring16 | Core::Int(IntTy::Uintptr), _) => Class::Ptr,
                (Core::Int(_) | Core::Enum | Core::BitSet | Core::Bool | Core::B8 | Core::B16 | Core::B32 | Core::B64, _) => Class::Int(size),
                (Core::Struct, Some(TypeKind::Struct(st))) => Class::Struct(size, s.out.tt.align_of(t).unwrap_or(0), st.raw_union),
                (Core::Slice, Some(TypeKind::Slice(e))) => Class::Slice(e),
                _ => Class::Other,
            }
        };
        match (class(self, x), class(self, y)) {
            (Class::Slice(a), Class::Slice(b)) => self.parameter_similar(a, b),
            (Class::Other, _) | (_, Class::Other) => false,
            (a, b) => a == b,
        }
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
