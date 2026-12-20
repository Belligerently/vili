//! Procedure bodies and statements, including missing-return (termination) analysis.

use super::*;

/// A constant `case` value, for the duplicate check of tagged switches.
#[derive(PartialEq)]
enum CaseKey {
    Value(ConstVal),
    FloatBits(u64),
}

impl<'a> Checker<'a> {
    /// Records a constant `case` value of a tagged switch and reports a duplicate
    /// (upstream `add_constant_switch_case`). A union tag keys on the variant type, so
    /// variants may share values.
    fn seen_case(&self, seen: &mut Vec<(TypeId, CaseKey)>, e: &Expr, tag: TypeId, ty: TypeId) -> PResult<()> {
        let Some(v) = self.out.const_of(e.id) else { return Ok(()) };
        // Floats compare by their bits, as upstream hashes them: `0.0` and `-0.0` differ.
        let v = match v {
            ConstVal::Float(f) => CaseKey::FloatBits(f.to_f64().to_bits()),
            v => CaseKey::Value(v.clone()),
        };
        let key = (if tag.core() == Core::Union { ty } else { tag }, v);
        if seen.contains(&key) {
            // Upstream reports an implicit selector at its name (M5.5).
            let sp = match strip_parens(self.file, e).kind {
                ExprKind::ImplicitSel(n) => n.span,
                _ => e.span,
            };
            return err(at(sp), Category::InvalidOp, format!("Duplicate case '{}'", self.text(e)));
        }
        seen.push(key);
        Ok(())
    }

    pub(super) fn check_body(&mut self, pid: usize, di: usize) -> PResult<()> {
        let file = self.file;
        let Decl::Proc { lit, .. } = &file.decls[di] else { unreachable!() };
        self.check_body_lit(pid, lit)
    }

    pub(super) fn check_body_lit(&mut self, pid: usize, lit: &'a ProcLit) -> PResult<()> {
        let body = lit.body.as_ref().unwrap();
        self.scopes.push(Scope::default());
        let mut syms = Vec::new();
        let mut pi = 0;
        for p in &lit.params {
            if p.c_vararg || p.has(pflag::POLY_CONST) {
                continue;
            }
            let ty = self.out.procs[pid].params[pi];
            pi += 1;
            let s = self.declare(&p.name, SymKind::Var { ty, storage: Storage::Local, mutable: false, is_param: true })?;
            self.out.decl_syms.insert(self.out.key(p.name.span.lo), s);
            syms.push(s);
        }
        self.out.procs[pid].param_syms = syms;
        // Named results are variables of the parameter scope, initialised to zero or to
        // their default value (M5: `-> (hash: u32 = 0, pow: u32 = 1)`; upstream
        // `handle_parameter_value`, checked before the results are in scope). Vili supports
        // constant and `nil` defaults.
        let (rnames, rtys) = (self.out.procs[pid].result_names.clone(), self.out.procs[pid].results.clone());
        for (&d, &t) in lit.result_defaults.iter().zip(&rtys) {
            let Some(d) = d else { continue };
            let d = self.ex(d);
            let o = self.expr(d, Some(t))?;
            self.expect_value(d, &o)?;
            // A procedure name is also allowed (upstream `handle_parameter_value`; M5.5:
            // `-> (filter := default_filter)`); a variable is addressable.
            let proc_name = o.ty.core() == Core::Proc && !o.addr && matches!(strip_parens(self.file, d).kind, ExprKind::Ident(_) | ExprKind::Selector { .. });
            if o.val.is_none() && o.ty != TypeId::UNTYPED_NIL && !proc_name {
                return err(at(d.span), Category::Unsupported, "non-constant default values of named results are not supported by Vili yet");
            }
            self.convert(d, &o, t, "parameter value")?;
        }
        let mut rsyms = Vec::new();
        for (n, &t) in rnames.iter().zip(&rtys) {
            let s = self.declare(n, SymKind::Var { ty: t, storage: Storage::Local, mutable: true, is_param: false })?;
            self.out.decl_syms.insert(self.out.key(n.span.lo), s);
            rsyms.push(s);
        }
        self.out.procs[pid].result_syms = rsyms;
        self.cur_proc = Some(pid);
        // The body is a new scope nested inside the parameter scope
        // (the official compiler accepts `proc(x: int) { x := 2 }`).
        self.dep_stack.push(Vec::new());
        let outer_blocks = std::mem::take(&mut self.scope_lo);
        let outer_or_breaks = std::mem::take(&mut self.or_breaks);
        // A procedure starts with bounds checks on unless its own tag turns them off
        // (upstream resets the state flags per procedure body; `-no-bounds-check` does not
        // change the checker).
        let tagged = lit.tags.iter().any(|t| self.nm(t) == "no_bounds_check");
        let outer_no_bc = std::mem::replace(&mut self.no_bc, tagged);
        let r = self.block_of(*body);
        self.no_bc = outer_no_bc;
        self.scope_lo = outer_blocks;
        let or_breaks = std::mem::replace(&mut self.or_breaks, outer_or_breaks);
        let deps = self.dep_stack.pop().unwrap_or_default();
        self.out.procs[pid].deps.extend(deps);
        r?;
        self.scopes.pop();
        // The body's `or_break`s, for the termination checks below (M5.5 hardening, #7938).
        let outer_or_breaks = std::mem::replace(&mut self.or_breaks, or_breaks);
        let terminates = self.block_terminates(body.stmts);
        self.or_breaks = outer_or_breaks;
        if !rtys.is_empty() && !terminates {
            let close = Span::new(body.span.hi as usize - 1, body.span.hi as usize);
            return err(close, Category::MissingReturn, format!("Missing return statement at the end of the procedure '{}'", self.out.procs[pid].name));
        }
        // Upstream `check_proc_body` (M5.5 fuzzing).
        if self.out.procs[pid].diverging && !terminates {
            let close = Span::new(body.span.hi as usize - 1, body.span.hi as usize);
            return err(close, Category::MissingReturn, format!("Missing diverging call at the end of the procedure '{}'", self.out.procs[pid].name));
        }
        self.cur_proc = None;
        Ok(())
    }

    /// A `{ ... }` block: its scope's index for canonical names is its brace's offset.
    pub(super) fn block_of(&mut self, b: Block) -> PResult<()> {
        self.scope_lo.push(b.span.lo);
        let r = self.block(b.stmts);
        self.scope_lo.pop();
        r
    }

    pub(super) fn block(&mut self, stmts: StmtList) -> PResult<()> {
        self.scopes.push(Scope::default());
        self.deferred_lits.push(Vec::new());
        let r = self.block_stmts(stmts);
        let pending = self.deferred_lits.pop().unwrap_or_default();
        r?;
        for (pid, lit) in pending {
            self.nested_body(pid, lit)?;
        }
        self.scopes.pop();
        Ok(())
    }

    /// The end of a `case` clause, which is a scope like a block: the bodies of the named
    /// procedures it declares are checked while its declarations are visible (M5.5:
    /// `core:encoding/json`'s `marshal_struct_fields` calls its sibling `is_omitempty`,
    /// both declared in a `case`).
    fn clause_lits(&mut self) -> PResult<()> {
        let pending = self.deferred_lits.pop().unwrap_or_default();
        for (pid, lit) in pending {
            self.nested_body(pid, lit)?;
        }
        Ok(())
    }

    fn block_stmts(&mut self, stmts: StmtList) -> PResult<()> {
        // A block's constant, type and procedure declarations are checked first, in source
        // order, so that the block's statements can use them before they are declared
        // (upstream `check_scope_decls`, M5). Like upstream, they cannot see the block's
        // variables. (Vili does not yet resolve forward references among them.)
        // A `when` whose branches hold only constant declarations is one of them (M5,
        // upstream collects the chosen branch's entities: core:slice declares `K :: E` /
        // `K :: u32` in a `when`, then `SIGN :: K(0) ...`).
        fn is_const(c: &Checker<'_>, s: &Stmt) -> bool {
            match s.kind {
                StmtKind::Const { .. } => true,
                StmtKind::Attributed { stmt, .. } => matches!(c.st(stmt).kind, StmtKind::Const { .. }),
                StmtKind::When { then_, else_, .. } => {
                    c.ls(then_.stmts).iter().all(|&x| is_const(c, c.st(x)))
                        && else_.is_none_or(|e| match c.st(e).kind {
                            StmtKind::Block(b) => c.ls(b.stmts).iter().all(|&x| is_const(c, c.st(x))),
                            _ => is_const(c, c.st(e)),
                        })
                }
                _ => false,
            }
        }
        // M7: a single-name constant declaration is declared first and checked when it is
        // first named (or in order below), so it may name one declared later in the block.
        let (depth, lits) = (self.scopes.len() as u32, self.deferred_lits.len() as u32);
        for &s in self.ls(stmts) {
            if let StmtKind::Const { names, values, .. } = self.st(s).kind
                && let [name] = self.ls(names)
                && self.ls(values).len() == 1
            {
                let sid = self.declare(name, SymKind::LocalPending { stmt: s, depth, lits })?;
                self.local_consts.insert(name.span.lo, sid);
            }
        }
        for &s in self.ls(stmts) {
            let st = self.st(s);
            if is_const(self, st) {
                let pre = match st.kind {
                    StmtKind::Const { names, .. } => self.ls(names).first().and_then(|n| self.local_consts.get(&n.span.lo).copied()),
                    _ => None,
                };
                if let Some(sid) = pre {
                    if !matches!(self.out.syms[sid].kind, SymKind::LocalPending { .. }) {
                        continue; // already checked where it was first named
                    }
                    self.out.syms[sid].kind = SymKind::InProgress;
                }
                self.stmt(st)?;
            }
        }
        for &s in self.ls(stmts) {
            let st = self.st(s);
            if !is_const(self, st) {
                self.stmt(st)?;
            }
        }
        Ok(())
    }

    /// Declare a block constant, or give its kind to the symbol declared ahead of it (M7).
    fn declare_const(&mut self, name: &Name, kind: SymKind) -> PResult<SymId> {
        match self.local_consts.get(&name.span.lo) {
            Some(&sid) => {
                self.out.syms[sid].kind = kind;
                Ok(sid)
            }
            None => self.declare(name, kind),
        }
    }

    pub(super) fn stmt(&mut self, s: &'a Stmt) -> PResult<()> {
        match s.kind {
            StmtKind::Expr(e) => {
                let e = self.ex(e);
                let is_call = match strip_parens(self.file, e).kind {
                    ExprKind::Call { .. } | ExprKind::OrReturn(_) | ExprKind::OrBranch { .. } => true,
                    // `#assert(...)` and `#panic(...)` are statements too.
                    ExprKind::Directive { name, .. } => matches!(self.nm(&name), "assert" | "panic"),
                    _ => false,
                };
                let op = self.expr(e, None)?;
                let is_conversion = matches!(self.out.call(strip_parens(self.file, e).id), Some(CallTarget::Convert(_)));
                if !is_call || is_conversion {
                    return err(at(e.span), Category::InvalidOp, "Expression is not used");
                }
                let _ = op;
                Ok(())
            }
            StmtKind::Var { names, ty, values } => {
                let (names, values) = (self.ls(names), self.ls(values));
                let declared = match ty {
                    Some(t) => Some(self.resolve_type(self.ex(t))?),
                    None => None,
                };
                let mut tys = Vec::new();
                if values.len() == 1 && names.len() > 1 {
                    tys = self.multi_value(self.ex(values[0]), names.len(), names[0].span, declared)?;
                    if let Some(d) = declared
                        && tys.iter().any(|&t| t != d)
                    {
                        return err(at(names[0].span), Category::TypeMismatch, "Mismatched types in a multi-value declaration");
                    }
                } else if !values.is_empty() && values.len() != names.len() {
                    return err(at(names[0].span), Category::ArgCount, format!("Assignment count mismatch '{}' = '{}'", names.len(), values.len()));
                }
                for (i, _) in names.iter().enumerate() {
                    if !tys.is_empty() && values.len() == 1 && names.len() > 1 {
                        break;
                    }
                    let uninit = values.get(i).is_some_and(|&v| matches!(self.ex(v).kind, ExprKind::Uninit));
                    if uninit && declared.is_none() {
                        return err(at(self.ex(values[i]).span), Category::TypeMismatch, "'---' requires an explicit type");
                    }
                    let t = if let Some(&v) = values.get(i).filter(|_| !uninit) {
                        let v = self.ex(v);
                        let op = self.expr(v, declared)?;
                        let t = match declared {
                            Some(t) => t,
                            None => self.default_type_of(v, &op)?,
                        };
                        self.convert(v, &op, t, "variable declaration")?;
                        t
                    } else {
                        declared.unwrap()
                    };
                    tys.push(t);
                }
                for (nm, t) in names.iter().zip(tys) {
                    self.check_storable(t, nm.span)?;
                    let sid = self.declare(nm, SymKind::Var { ty: t, storage: Storage::Local, mutable: true, is_param: false })?;
                    self.out.decl_syms.insert(self.out.key(nm.span.lo), sid);
                }
                Ok(())
            }
            StmtKind::Const { names, ty, values } => {
                let (names, values) = (self.ls(names), self.ls(values));
                if names.len() != values.len() {
                    // Upstream `parse_value_decl`, at the token after the values.
                    let end = values.last().map_or(s.span.hi, |&v| self.ex(v).span.hi) as usize;
                    let msg = if values.len() > names.len() {
                        "Too many values on the right hand side of the declaration"
                    } else {
                        "All constant declarations must be defined"
                    };
                    return err(at(Span::new(end, end)), Category::Syntax, msg);
                }
                if names.len() > 1 {
                    // `a, b :: x, y` (M5.5): plain constants, declared after every value is
                    // checked (none can name another).
                    let mut kinds = Vec::new();
                    for &v in values.iter() {
                        let v = self.ex(v);
                        if matches!(
                            strip_parens(self.file, v).kind,
                            ExprKind::TypeLit(_) | ExprKind::DistinctType(_) | ExprKind::ProcGroup(_) | ExprKind::Proc(_)
                        ) {
                            return err(
                                at(v.span),
                                Category::Unsupported,
                                "types and procedures in a list of local constant declarations are not supported by Vili yet",
                            );
                        }
                        kinds.push(self.const_decl(ty.map(|t| self.ex(t)), v)?);
                    }
                    for (nm, kind) in names.iter().zip(kinds) {
                        let sid = self.declare(nm, kind)?;
                        self.out.decl_syms.insert(self.out.key(nm.span.lo), sid);
                    }
                    return Ok(());
                }
                let value = self.ex(values[0]);
                if ty.is_none() && matches!(strip_parens(self.file, value).kind, ExprKind::TypeLit(_) | ExprKind::DistinctType(_)) {
                    let sid = self.declare_const(&names[0], SymKind::InProgress)?;
                    self.out.decl_syms.insert(self.out.key(names[0].span.lo), sid);
                    // Not a named type (a `bit_set` literal is an alias): an ordinary
                    // constant (M5.5 hardening: it stayed in progress, "Cyclic reference";
                    // upstream test 7598).
                    if !self.named_type_decl(sid, &names[0], value)? {
                        let kind = self.const_decl(None, value)?;
                        self.out.syms[sid].kind = kind;
                    }
                    return Ok(());
                }
                if let ExprKind::ProcGroup(_) = value.kind {
                    return err(at(value.span), Category::Unsupported, "local procedure groups are not supported by Vili");
                }
                if ty.is_none()
                    && let Some(kind) = self.proc_const(&names[0], value)?
                {
                    let sid = self.declare_const(&names[0], kind)?;
                    self.out.decl_syms.insert(self.out.key(names[0].span.lo), sid);
                    return Ok(());
                }
                let kind = self.const_decl(ty.map(|t| self.ex(t)), self.ex(values[0]))?;
                let sid = self.declare_const(&names[0], kind)?;
                self.out.decl_syms.insert(self.out.key(names[0].span.lo), sid);
                Ok(())
            }
            StmtKind::Assign { lhs, op, op_span, rhs } => self.assign(self.ls(lhs), op, op_span, self.ls(rhs)),
            StmtKind::If { init, cond, then_, else_ } => {
                self.scopes.push(Scope::default());
                if let Some(i) = init {
                    self.simple_init(self.st(i))?;
                }
                self.condition(self.ex(cond), "if")?;
                self.block_of(then_)?;
                if let Some(e) = else_ {
                    self.stmt(self.st(e))?;
                }
                self.scopes.pop();
                Ok(())
            }
            StmtKind::For { label, init, cond, post, body } => {
                self.scopes.push(Scope::default());
                if let Some(i) = init {
                    self.simple_init(self.st(i))?;
                }
                if let Some(c) = cond {
                    self.condition(self.ex(c), "for")?;
                }
                if let Some(p) = post {
                    let p = self.st(p);
                    if matches!(p.kind, StmtKind::Var { .. } | StmtKind::Const { .. }) {
                        return err(at(p.span), Category::Syntax, "Cannot declare variables in the post statement of a 'for' loop");
                    }
                    self.stmt(p)?;
                }
                self.breakables.push(Breakable { label: label.map(|l| l.sym), kind: BreakKind::Loop });
                let r = self.block_of(body);
                self.breakables.pop();
                self.scopes.pop();
                r
            }
            StmtKind::ForRange { label, var, index, lo, hi, inclusive, body } => {
                let (lo, hi) = (self.ex(lo), self.ex(hi));
                let lop = self.expr(lo, None)?;
                let hop = self.expr(hi, None)?;
                let t = self.unify(lo, &lop, hi, &hop, at(lo.span), "..")?;
                let t = if t.is_untyped() { t.default_type() } else { t };
                // Integers, and enums (M5: their integer values from lo to hi, typed as the enum).
                // Endian-specific integers too (M7, core:image/tga): iterated natively.
                let endian = matches!(t.core(), Core::EndianInt(i, _) if !i.is_wide());
                if t.int_ty().is_none() && t.core() != Core::Enum && !endian {
                    return err(at(lo.span), Category::Unsupported, "only integer and enum ranges are supported by Vili");
                }
                self.convert(lo, &lop, t, "range")?;
                self.convert(hi, &hop, t, "range")?;
                if let (Some(ConstVal::Int(a)), Some(ConstVal::Int(b))) = (self.out.const_of(lo.id), self.out.const_of(hi.id)) {
                    let ok = if inclusive { a <= b } else { a < b };
                    if !ok {
                        return err(at(lo.span.to(hi.span)), Category::InvalidOp, "Invalid interval range");
                    }
                }
                self.scopes.push(Scope::default());
                if let Some(v) = var {
                    let sid = self.declare(&v, SymKind::Var { ty: t, storage: Storage::Local, mutable: false, is_param: false })?;
                    self.out.decl_syms.insert(self.out.key(v.span.lo), sid);
                }
                if let Some(i) = index {
                    let sid = self.declare(&i, SymKind::Var { ty: TypeId::int(IntTy::Int), storage: Storage::Local, mutable: false, is_param: false })?;
                    self.out.decl_syms.insert(self.out.key(i.span.lo), sid);
                }
                self.breakables.push(Breakable { label: label.map(|l| l.sym), kind: BreakKind::Loop });
                let r = self.block_of(body);
                self.breakables.pop();
                self.scopes.pop();
                r
            }
            StmtKind::Switch { label, init, tag, clauses, .. } => {
                let clauses = self.ls(clauses);
                self.scopes.push(Scope::default());
                if let Some(i) = init {
                    self.simple_init(self.st(i))?;
                }
                let tag_ty = match tag {
                    Some(t) => {
                        let t = self.ex(t);
                        let op = self.expr(t, None)?;
                        let ty = self.default_type_of(t, &op)?;
                        self.convert(t, &op, ty, "switch")?;
                        // M5: pointer-like and procedure tags too (upstream accepts any type
                        // whose case values compare with `==`).
                        if !(matches!(
                            ty.core(),
                            Core::Int(_)
                                | Core::EndianInt(..)
                                | Core::F32
                                | Core::F64
                                | Core::Bool
                                | Core::Enum
                                | Core::String
                                | Core::Typeid
                                | Core::Pointer
                                | Core::MultiPointer
                                | Core::Rawptr
                                | Core::Proc
                        ) || (ty.core() == Core::Union && self.out.tt.comparable(ty)))
                        {
                            return err(at(t.span), Category::Unsupported, "switch on this type is not supported by Vili yet");
                        }
                        Some(ty)
                    }
                    None => None,
                };
                let mut defaults = 0;
                // Constant case values seen, with their type (a union's variants may share
                // values; M5.5).
                // Every constant kind counts, as upstream's `add_constant_switch_case`
                // (M5.5 hardening: booleans, strings and floats were not checked).
                let mut seen: Vec<(TypeId, CaseKey)> = Vec::new();
                for cl in clauses {
                    if cl.items.is_empty() {
                        defaults += 1;
                        if defaults > 1 {
                            return err(at(cl.span), Category::InvalidOp, "Multiple default cases in a switch statement");
                        }
                    }
                    for item in self.ls(cl.items) {
                        match (*item, tag_ty) {
                            (CaseItem::Single(e), Some(t)) => {
                                let e = self.ex(e);
                                let mark = self.deferred_calls.len();
                                let op = self.expr(e, Some(t))?;
                                self.no_deferred_call(mark, e, "within case clauses")?;
                                self.convert(e, &op, t, "case")?;
                                self.seen_case(&mut seen, e, t, op.ty)?;
                            }
                            (CaseItem::Single(e), None) => {
                                let mark = self.deferred_calls.len();
                                self.condition(self.ex(e), "case")?;
                                self.no_deferred_call(mark, self.ex(e), "within case clauses")?;
                            }
                            // `case .A ..= .B` (M7, upstream `add_to_seen_map`): every value in
                            // the range counts as seen (duplicates and unhandled cases).
                            (CaseItem::Range { lo, hi, inclusive }, Some(t)) if t.core() == Core::Enum => {
                                let mut ends = [0i128; 2];
                                for (k, e) in [lo, hi].into_iter().enumerate() {
                                    let e = self.ex(e);
                                    let op = self.expr(e, Some(t))?;
                                    self.convert(e, &op, t, "case")?;
                                    match self.out.const_of(e.id) {
                                        // Enums are at most 64 bits (128-bit bases are invalid).
                                        Some(ConstVal::Int(v)) => ends[k] = v.to_i128().expect("an enum value of at most 64 bits"),
                                        _ => return err(at(e.span), Category::InvalidOp, "Expected a constant enum value in a case range"),
                                    }
                                }
                                if ends[1] - ends[0] > super::limits::MAX_ENUM_CASE_RANGE {
                                    return err(
                                        at(self.ex(lo).span),
                                        Category::Unsupported,
                                        format!("an enum case range of more than {} values is not supported by Vili", super::limits::MAX_ENUM_CASE_RANGE),
                                    );
                                }
                                let end = if inclusive { ends[1] } else { ends[1] - 1 };
                                for v in ends[0]..=end {
                                    let key = (t, CaseKey::Value(ConstVal::Int(crate::bignum::BigInt::from_i128(v))));
                                    if seen.contains(&key) {
                                        return err(at(self.ex(lo).span), Category::InvalidOp, format!("Duplicate case '{v}'"));
                                    }
                                    seen.push(key);
                                }
                            }
                            (CaseItem::Range { lo, hi, inclusive }, Some(t)) => {
                                if !matches!(t.core(), Core::Int(_) | Core::EndianInt(..) | Core::F32 | Core::F64) {
                                    return err(at(self.ex(lo).span), Category::InvalidOp, "Ranges are only allowed for numeric switch tags");
                                }
                                for (i, e) in [lo, hi].into_iter().enumerate() {
                                    let e = self.ex(e);
                                    let op = self.expr(e, Some(t))?;
                                    self.convert(e, &op, t, "case")?;
                                    // Upstream adds the low end, and the high end of `..=`.
                                    if i == 0 || inclusive {
                                        self.seen_case(&mut seen, e, t, op.ty)?;
                                    }
                                }
                            }
                            (CaseItem::Range { lo, .. }, None) => {
                                return err(at(self.ex(lo).span), Category::InvalidOp, "Ranges require a switch tag");
                            }
                        }
                    }
                }
                // Upstream requires `#partial` for missing cases even with a default case.
                if let (Some(t), StmtKind::Switch { partial: false, .. }) = (tag_ty, &s.kind)
                    && t.core() == Core::Enum
                {
                    let Some(crate::types::TypeKind::Enum(en)) = self.base_kind(t) else { unreachable!() };
                    let missing: Vec<String> = en
                        .fields
                        .iter()
                        .filter(|f| !seen.iter().any(|v| matches!(&v.1, CaseKey::Value(ConstVal::Int(b)) if b.to_i128() == Some(f.1))))
                        .map(|f| format!(".{}", self.out.tt.names.get(f.0)))
                        .collect();
                    if !missing.is_empty() {
                        return err(at(s.span), Category::InvalidOp, format!("Unhandled switch case: {}", missing.join(", ")));
                    }
                }
                self.breakables.push(Breakable { label: label.map(|l| l.sym), kind: BreakKind::Switch });
                for cl in clauses {
                    self.scopes.push(Scope::default());
                    self.deferred_lits.push(Vec::new());
                    let body = self.ls(cl.body);
                    for (si, &st) in body.iter().enumerate() {
                        let st = self.st(st);
                        // Upstream accepts `fallthrough` even in the last clause (it then exits the switch).
                        if matches!(st.kind, StmtKind::Fallthrough) && si + 1 == body.len() {
                            continue;
                        }
                        self.stmt(st)?;
                    }
                    self.clause_lits()?;
                    self.scopes.pop();
                }
                self.breakables.pop();
                self.scopes.pop();
                Ok(())
            }
            StmtKind::Defer(st) => {
                let st = self.st(st);
                if matches!(st.kind, StmtKind::Var { .. } | StmtKind::Const { .. }) {
                    return err(at(st.span), Category::InvalidOp, "Declarations are not allowed in a defer statement");
                }
                self.defer_depth += 1;
                let saved = std::mem::take(&mut self.breakables);
                let r = self.stmt(st);
                self.breakables = saved;
                self.defer_depth -= 1;
                r?;
                self.defer_named_result_assign(st)
            }
            StmtKind::ForIn { label, vals, by_ref, second_ref, x, body, reverse: false } => {
                self.for_in(label, self.ls(vals), (by_ref, second_ref), self.ex(x), body)
            }
            StmtKind::TypeSwitch { label, var, by_ref, x, clauses, partial } => self.type_switch(s, label, var, by_ref, self.ex(x), self.ls(clauses), partial),
            StmtKind::Return(vs) => self.return_stmt(s, self.ls(vs)),
            StmtKind::Break(label) | StmtKind::Continue(label) => {
                let is_break = matches!(s.kind, StmtKind::Break(_));
                match label {
                    Some(l) => match self.breakables.iter().rev().find(|b| b.label == Some(l.sym)) {
                        None => err(at(l.span), Category::Undeclared, format!("Undeclared name: {}", self.nm(&l))),
                        Some(b) if !is_break && b.kind == BreakKind::Block => {
                            err(at(l.span), Category::Branch, format!("Label '{}' can only be used with 'break'", self.nm(&l)))
                        }
                        Some(b) if !is_break && b.kind != BreakKind::Loop => err(at(s.span), Category::Branch, "'continue' only allowed in non-inline loops"),
                        _ => Ok(()),
                    },
                    None => {
                        if is_break && !self.breakables.iter().any(|b| b.kind != BreakKind::Block) {
                            err(at(s.span), Category::Branch, "'break' only allowed in non-inline loops or 'switch' statements")
                        } else if !is_break && !self.breakables.iter().any(|b| b.kind == BreakKind::Loop) {
                            err(at(s.span), Category::Branch, "'continue' only allowed in non-inline loops")
                        } else {
                            Ok(())
                        }
                    }
                }
            }
            StmtKind::Fallthrough => err(at(s.span), Category::Branch, "'fallthrough' statement in illegal position, expected at the end of a 'case' block"),
            StmtKind::Block(b) => self.block_of(b),
            StmtKind::Labeled { label, stmt } => {
                self.breakables.push(Breakable { label: Some(label.sym), kind: BreakKind::Block });
                let r = self.stmt(self.st(stmt));
                self.breakables.pop();
                r
            }
            // `#reverse for` (M5): arrays, slices, dynamic arrays and strings, last first.
            StmtKind::ForIn { label, vals, by_ref, second_ref, x, body, reverse: true } => {
                let xe = self.ex(x);
                self.out.reverse_loops.insert(self.out.key(xe.id.0));
                self.for_in(label, self.ls(vals), (by_ref, second_ref), xe, body)
            }
            StmtKind::When { cond, then_, else_ } => {
                // Only the chosen branch is checked (upstream `check_when_stmt`). A `when`
                // body opens no scope: its declarations belong to the enclosing block.
                let body = if self.when_condition(self.ex(cond))? {
                    Some(then_.stmts)
                } else {
                    match else_.map(|e| self.st(e)) {
                        Some(Stmt { kind: StmtKind::Block(b), .. }) => Some(b.stmts),
                        Some(e) => return self.stmt(e),
                        None => None,
                    }
                };
                // M7: its constants may be named before they are declared, as in a block
                // (core:nbio calls `sendfile_exec_native` above its declaration).
                match body {
                    Some(b) => self.block_stmts(b),
                    None => Ok(()),
                }
            }
            StmtKind::Using(_) => err(at(s.span), Category::Unsupported, "'using' is not supported by Vili yet"),
            // `#bounds_check`/`#no_bounds_check` (M6.5): lowering omits the checks; the
            // checker skips constant range errors (upstream `StateFlag_no_bounds_check`).
            StmtKind::BoundsCheck { on, stmt } => {
                let prev = std::mem::replace(&mut self.no_bc, !on);
                let r = self.stmt(self.st(stmt));
                self.no_bc = prev;
                r
            }
            // `#unroll for` (M5): upstream unrolls the loop, but its variables are ordinary
            // (immutable) variables, so running it as a loop is observably the same. The
            // iterated range or value must be known at compile time, as upstream requires.
            StmtKind::Unroll(inner, count) => {
                // `#unroll(N)` (M7.5, upstream `check_unroll_range_stmt`): a constant integer
                // in 1..=1024; it also allows a slice or a dynamic array.
                let mut counted = false;
                if let Some(c) = count {
                    let ce = self.ex(c);
                    let o = self.expr(ce, None)?;
                    let v = match &o.val {
                        Some(ConstVal::Int(v)) if o.ty.native().is_integer() || o.ty == TypeId::UNTYPED_INT => v.to_i128(),
                        _ => None,
                    };
                    let Some(v) = v else {
                        return err(at(ce.span), Category::TypeMismatch, format!("Expected a constant integer for #unroll, got '{}'", self.text(ce)));
                    };
                    if v < 1 {
                        return err(at(ce.span), Category::InvalidOp, format!("Expected a constant integer >= 1 for #unroll, got {v}"));
                    }
                    if v > 1024 {
                        return err(at(ce.span), Category::InvalidOp, format!("Too large of a value for #unroll, got {v}, expected <= 1024"));
                    }
                    if o.ty.is_untyped() {
                        self.set_final(ce, TypeId::int(IntTy::Int), o.val.clone());
                    }
                    counted = true;
                }
                let st = self.st(inner);
                self.stmt(st)?;
                match st.kind {
                    StmtKind::ForRange { lo, hi, .. } => {
                        if self.out.const_of(lo).is_none() || self.out.const_of(hi).is_none() {
                            return err(at(self.ex(lo).span), Category::InvalidOp, "An '#unroll for' expression must be known at compile time");
                        }
                        Ok(())
                    }
                    StmtKind::ForIn { x, reverse: false, .. } => {
                        let xe = self.ex(x);
                        let t = self.out.ty(xe.id);
                        if counted {
                            let what = match self.base_kind(t) {
                                Some(crate::types::TypeKind::EnumArray { .. }) => Some("enumerated arrays"),
                                _ if matches!(t.core(), Core::String | Core::String16 | Core::UntypedString) => Some("strings"),
                                _ => None,
                            };
                            if let (Some(what), Some(c)) = (what, count) {
                                let n = self.out.const_of(c).and_then(|v| if let ConstVal::Int(v) = v { v.to_i128() } else { None }).unwrap_or(0);
                                return err(at(s.span), Category::InvalidOp, format!("#unroll({n}) does not support {what}"));
                            }
                        }
                        let ok = match self.base_kind(t) {
                            Some(crate::types::TypeKind::Array { .. } | crate::types::TypeKind::EnumArray { .. }) => true,
                            Some(crate::types::TypeKind::Slice(_) | crate::types::TypeKind::DynArray(_) | crate::types::TypeKind::FixedDynArray { .. }) => {
                                counted
                            }
                            _ => t.core() == Core::String && self.out.const_of(x).is_some(),
                        };
                        if !ok {
                            return err(
                                at(xe.span),
                                Category::InvalidOp,
                                format!("Cannot iterate over '{}' of type '{}' in an '#unroll for' statement", self.text(xe), self.tname(t)),
                            );
                        }
                        Ok(())
                    }
                    _ => err(at(s.span), Category::Syntax, "#unroll can only be applied to a 'for' loop"),
                }
            }
            StmtKind::Attributed { attrs, stmt } => {
                let inner = self.st(stmt);
                match inner.kind {
                    StmtKind::LocalDecl(i) => self.local_foreign_block(&self.file.local_decls[i as usize], self.ls(attrs)),
                    StmtKind::Var { names, ty, values } => self.local_static(self.ls(attrs), names, ty, values, inner.span),
                    // Hints only (`@(cold) inner :: proc ...`).
                    StmtKind::Const { .. } if self.attrs_ignorable(self.ls(attrs)) => {
                        self.pending_features = self.attrs(self.ls(attrs))?.enable_target_feature;
                        let r = self.stmt(inner);
                        self.pending_features = None;
                        r
                    }
                    _ => err(at(s.span), Category::Unsupported, "attributes on local declarations are not supported by Vili yet"),
                }
            }
            StmtKind::LocalDecl(i) => self.local_foreign_block(&self.file.local_decls[i as usize], &[]),
        }
    }

    /// Is a static initializer a procedure itself (a value upstream, not a constant)?
    fn is_proc_value(&self, e: &Expr) -> bool {
        let e = strip_parens(self.file, e);
        match e.kind {
            ExprKind::Ident(_) | ExprKind::Selector { .. } => {
                matches!(self.out.ident(e.id).map(|s| &self.out.syms[s].kind), Some(SymKind::Proc(_)))
            }
            ExprKind::Proc(_) => true,
            _ => false,
        }
    }

    /// A local variable with `@(static)` or `@(thread_local)` (which implies static):
    /// global storage visible in this scope, initialised once with a constant.
    fn local_static(&mut self, attrs: &[Attribute], names: NameList, ty: Option<ExprId>, values: ExprList, span: Span) -> PResult<()> {
        let a = self.attrs(attrs)?;
        if !a.static_ && !a.thread_local {
            return err(at(span), Category::Unsupported, "attributes on local declarations are not supported by Vili yet");
        }
        let (names, values) = (self.ls(names), self.ls(values));
        let declared = match ty {
            Some(t) => Some(self.resolve_type(self.ex(t))?),
            None => None,
        };
        if !values.is_empty() && values.len() != names.len() {
            return err(at(names[0].span), Category::ArgCount, format!("Assignment count mismatch '{}' = '{}'", names.len(), values.len()));
        }
        if a.static_ && a.thread_local {
            return err(at(names[0].span), Category::InvalidOp, "The 'static' attribute is not needed if 'thread_local' is applied");
        }
        let owner = self.cur_proc.map(|p| self.out.procs[p].link_name.clone()).unwrap_or_default();
        for (i, nm) in names.iter().enumerate() {
            let mut init_expr = None;
            let (gty, init) = match values.get(i) {
                Some(&v) => {
                    let v = self.ex(v);
                    let op = self.expr(v, declared)?;
                    let t = match declared {
                        Some(t) => t,
                        None => self.default_type_of(v, &op)?,
                    };
                    self.convert(v, &op, t, "variable declaration")?;
                    let mut cv = self.out.const_of(v.id).cloned();
                    // A constant in an `any` (M7.5; was an internal error): written by the
                    // static initializer.
                    let in_any = cv.is_some() && t.core() == Core::Any;
                    if in_any {
                        cv = None;
                    }
                    if cv.is_none() && !matches!(self.sym_kind_of(v), Some(SymKind::Nil)) {
                        if self.is_proc_value(v) {
                            // A procedure is a value, not a constant, upstream; inside a
                            // compound literal it is a constant element (M7.5).
                            return err(at(nm.span), Category::InvalidOp, "A static variable declaration with a default value must be constant");
                        }
                        if !self.static_foldable(v, t) {
                            // Upstream requires a constant (`Addressing_Constant`). Only a
                            // compound literal can be constant there without Vili folding it.
                            if !in_any && !matches!(strip_parens(self.file, v).kind, ExprKind::Compound { .. }) {
                                return err(at(nm.span), Category::InvalidOp, "A static variable declaration with a default value must be constant");
                            }
                            return err(at(v.span), Category::Unsupported, "static local initializers that are not constant are not supported by Vili yet");
                        }
                        init_expr = Some((v.id, self.out.inst.get()));
                    }
                    (t, cv)
                }
                None => match declared {
                    Some(t) => (t, None),
                    None => return err(at(span), Category::Syntax, "Expected a type or a value in the declaration"),
                },
            };
            let name = self.nm(nm).to_string();
            let link_name = format!("{owner}.{name}-{}", self.out.globals.len());
            self.out.globals.push(GlobalInfo {
                link_name,
                name,
                ty: gty,
                init,
                init_expr,
                thread_local: a.thread_local,
                dyn_init: None,
                deps: Vec::new(),
                decl_off: None,
            });
            let gi = self.out.globals.len() - 1;
            let sid = self.declare(nm, SymKind::Var { ty: gty, storage: Storage::Global(gi), mutable: true, is_param: false })?;
            self.out.decl_syms.insert(self.out.key(nm.span.lo), sid);
        }
        Ok(())
    }

    pub(super) fn simple_init(&mut self, s: &'a Stmt) -> PResult<()> {
        match s.kind {
            StmtKind::Var { .. } | StmtKind::Assign { .. } | StmtKind::Expr(_) | StmtKind::Const { .. } => self.stmt(s),
            _ => err(at(s.span), Category::Syntax, "Expected a simple statement"),
        }
    }

    /// For a `for in` operand: Some(false) for a string or a pointer to one, Some(true) for
    /// a `string16` or a pointer to one.
    pub(super) fn string_iter_kind(&self, t: TypeId) -> Option<bool> {
        let t = match self.base_kind(t) {
            Some(crate::types::TypeKind::Pointer(inner)) => inner,
            _ => t,
        };
        match t.core() {
            Core::String => Some(false),
            Core::String16 => Some(true),
            _ => None,
        }
    }

    pub(super) fn condition(&mut self, e: &Expr, what: &str) -> PResult<()> {
        let op = self.expr(e, Some(TypeId::BOOL))?;
        if op.ty == TypeId::INVALID {
            return Ok(());
        }
        if !op.ty.is_boolean() || !matches!(op.kind, OpKind::Value) {
            return err(at(e.span), Category::TypeMismatch, format!("Non-boolean condition in '{what}' statement"));
        }
        // Any boolean type (M5.5: `if b` with `b: b32`); an untyped one becomes `bool`.
        if op.ty.is_untyped() {
            return self.convert(e, &op, TypeId::BOOL, what);
        }
        Ok(())
    }

    pub(super) fn assign(&mut self, lhs: &'a [ExprId], op: Option<BinaryOp>, op_span: Span, rhs: &'a [ExprId]) -> PResult<()> {
        let tuple = op.is_none() && rhs.len() == 1 && lhs.len() > 1;
        if lhs.len() != rhs.len() && !tuple {
            return err(at(self.ex(lhs[0]).span), Category::ArgCount, format!("Assignment count mismatch '{}' = '{}'", lhs.len(), rhs.len()));
        }
        if op.is_some() && lhs.len() != 1 {
            return err(at(op_span), Category::Syntax, "Compound assignment requires exactly one operand on each side");
        }
        // Targets first (to resolve them), then values.
        let mut targets: Vec<Option<TypeId>> = Vec::new();
        for &l in lhs {
            let l = strip_parens(self.file, self.ex(l));
            match l.kind {
                ExprKind::Ident(n) if self.sym_str(n) == "_" => {
                    if op.is_some() {
                        return err(at(l.span), Category::NotAssignable, "Cannot assign to '_' with a compound operator");
                    }
                    targets.push(None);
                }
                ExprKind::Ident(sym) => {
                    let n = self.sym_str(sym);
                    let Some(s) = self.lookup(sym) else {
                        return err(at(l.span), Category::Undeclared, format!("Undeclared name: {n}"));
                    };
                    self.resolve_sym(s)?;
                    self.out.set_ident(l.id, s);
                    match self.out.syms[s].kind.clone() {
                        SymKind::Var { ty, mutable: true, .. } => {
                            self.out.set_ty(l.id, ty);
                            targets.push(Some(ty));
                        }
                        SymKind::Var { is_param: true, .. } => {
                            return err(at(l.span), Category::NotAssignable, format!("Cannot assign to '{n}' which is a procedure parameter"));
                        }
                        SymKind::Unsupported => return err(at(l.span), Category::Unsupported, format!("'{n}' is not supported by Vili yet")),
                        _ => return err(at(l.span), Category::NotAssignable, format!("Cannot assign to '{n}'")),
                    }
                }
                ExprKind::Call { .. } | ExprKind::Binary { .. } | ExprKind::Unary { .. } | ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::HexFloat(_) => {
                    return err(at(l.span), Category::NotAssignable, "Cannot assign to this expression");
                }
                ExprKind::Deref(_) | ExprKind::Index { .. } | ExprKind::Selector { .. } | ExprKind::Context => {
                    let o = self.expr(l, None)?;
                    self.expect_value(l, &o)?;
                    if self.is_map_index(l) {
                        self.map_insert_target(l)?;
                        targets.push(Some(o.ty));
                        continue;
                    }
                    if !o.addr && !self.out.swizzle_vars.contains(&self.out.key(l.id.0)) {
                        return err(at(l.span), Category::NotAssignable, format!("Cannot assign to '{}'", self.text(l)));
                    }
                    targets.push(Some(o.ty));
                }
                _ => return err(at(l.span), Category::NotAssignable, format!("Cannot assign to '{}'", self.text(l))),
            }
        }
        if tuple {
            let tys = self.multi_value(self.ex(rhs[0]), lhs.len(), self.ex(lhs[0]).span, targets[0])?;
            for ((t, rt), &l) in targets.iter().zip(&tys).zip(lhs) {
                // Each result converts implicitly, as in a single assignment (M5.5: a
                // variant to its union, `core:encoding/base64`).
                if let Some(t) = t
                    && t != rt
                    && !self.out.tt.identical(*rt, *t)
                    && !self.implicitly(*rt, *t)
                {
                    let l = self.ex(l);
                    return err(
                        at(l.span),
                        Category::TypeMismatch,
                        format!("Cannot assign value of type '{}' to '{}' in a multi-value assignment", self.tname(*rt), self.tname(*t)),
                    );
                }
            }
            return Ok(());
        }
        for ((&r, t), &l) in rhs.iter().zip(targets).zip(lhs) {
            let r = self.ex(r);
            match (op, t) {
                (None, None) => {
                    let o = self.expr(r, None)?;
                    if matches!(o.kind, OpKind::NoValue) {
                        return err(at(r.span), Category::TypeMismatch, "Expression does not produce a value");
                    }
                    let dt = self.default_type_of(r, &o)?;
                    self.convert(r, &o, dt, "assignment")?;
                }
                (None, Some(t)) => {
                    let o = self.expr(r, Some(t))?;
                    self.convert(r, &o, t, "assignment")?;
                    if let Some(bits) = self.bit_field_bits(self.ex(l)) {
                        self.bit_field_fits(r, &o, t, bits)?;
                    }
                }
                // `x &&= y`, `x ||= y` (M5): boolean target and operand.
                (Some(bop), Some(t)) if bop.is_logical() => {
                    if matches!(t.core(), Core::Array | Core::EnumArray) {
                        return err(at(op_span), Category::InvalidOp, format!("Array programming is not allowed with the operator '{}='", bop.symbol()));
                    }
                    if !t.is_boolean() {
                        return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with boolean expressions", bop.symbol()));
                    }
                    let o = self.expr(r, Some(t))?;
                    self.expect_value(r, &o)?;
                    if !o.ty.is_boolean() {
                        return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with boolean expressions", bop.symbol()));
                    }
                    self.convert(r, &o, t, "assignment")?;
                }
                (Some(bop), Some(t)) => {
                    let lop = Operand::value(t, None);
                    let res = self.binary_typed(bop, op_span, self.ex(lhs[0]), lop, r, Some(t))?;
                    if res.ty != t && res.ty != TypeId::INVALID {
                        return err(at(r.span), Category::TypeMismatch, format!("Cannot assign value of type '{}' to '{}'", self.tname(res.ty), self.tname(t)));
                    }
                }
                (Some(_), None) => unreachable!(),
            }
        }
        Ok(())
    }

    /// Upstream `check_is_terminating_list`: the last statement that is not a constant,
    /// type or procedure declaration decides (M5.5: `core:debug/trace` declares a nested
    /// procedure after its final `return`).
    pub(super) fn block_terminates(&self, stmts: StmtList) -> bool {
        let is_decl = |k: &StmtKind| matches!(k, StmtKind::Const { .. } | StmtKind::LocalDecl(_));
        self.ls(stmts)
            .iter()
            .rev()
            .find(|&&s| match &self.st(s).kind {
                StmtKind::Attributed { stmt, .. } => !is_decl(&self.st(*stmt).kind),
                k => !is_decl(k),
            })
            .is_some_and(|&s| self.terminates(self.st(s)))
    }

    pub(super) fn terminates(&self, s: &Stmt) -> bool {
        let f = self.file;
        match s.kind {
            StmtKind::Return(_) => true,
            StmtKind::Expr(e) => match self.out.call(strip_parens(f, self.ex(e)).id) {
                Some(CallTarget::Proc(p)) => self.out.procs[p].diverging,
                // `unreachable()` and `intrinsics.trap()` diverge (M5).
                Some(CallTarget::Builtin(Builtin::Intr(super::intrinsics::Intr::Trap))) => true,
                // Vili's procedure types do not record `-> !`, so a call through a procedure
                // value may diverge: in a diverging procedure it is taken to (lenient: the
                // "Missing diverging call" check never refuses a valid procedure; M5.5,
                // `base:runtime` calls `context.assertion_failure_proc`).
                Some(CallTarget::Indirect(_)) => self.cur_proc.is_some_and(|p| self.out.procs[p].diverging),
                _ => false,
            },
            StmtKind::Block(b) => self.block_terminates(b.stmts),
            StmtKind::Labeled { label, stmt } => self.terminates(self.st(stmt)) && !has_break(f, &[stmt], Some(label.sym), false, &self.or_breaks),
            // A `when` terminates when its chosen branch does (M5, upstream
            // `check_is_terminating`: the constant condition decides).
            StmtKind::When { cond, then_, else_ } if matches!(self.out.const_of(cond), Some(ConstVal::Bool(_))) => {
                if matches!(self.out.const_of(cond), Some(ConstVal::Bool(true))) {
                    self.block_terminates(then_.stmts)
                } else {
                    else_.is_some_and(|e| self.terminates(self.st(e)))
                }
            }
            StmtKind::If { then_, else_: Some(e), .. } | StmtKind::When { then_, else_: Some(e), .. } => {
                self.block_terminates(then_.stmts) && self.terminates(self.st(e))
            }
            StmtKind::BoundsCheck { stmt, .. } => self.terminates(self.st(stmt)),
            StmtKind::For { cond: None, label, body, .. } => !has_break(f, self.ls(body.stmts), label.map(|l| l.sym), true, &self.or_breaks),
            StmtKind::Switch { label, clauses, .. } | StmtKind::TypeSwitch { label, clauses, .. } => {
                let clauses = self.ls(clauses);
                clauses.iter().any(|c| c.items.is_empty())
                    && clauses.iter().all(|c| {
                        let body = self.ls(c.body);
                        !has_break(f, body, label.map(|l| l.sym), true, &self.or_breaks)
                            && (matches!(body.last().map(|&s| self.st(s).kind), Some(StmtKind::Fallthrough)) || self.block_terminates(c.body))
                    })
            }
            _ => false,
        }
    }

    // ------------------------------------------------------------- expressions
}

/// Does `stmts` contain a `break` that targets the enclosing statement? `ob` holds the
/// offsets of the procedure's `or_break` expressions.
pub(super) fn has_break(f: &File, stmts: &[StmtId], label: Option<Sym>, top: bool, ob: &[u32]) -> bool {
    stmts.iter().any(|&s| stmt_has_break(f, f.stmt(s), label, top, ob))
}

/// Upstream `check_has_break`, which counts any `or_break` in an expression statement, a
/// variable declaration, an assignment or a loop or `if` header as a break, whatever it
/// targets; and which looks into nested loops and switches only for a labelled break.
pub(super) fn stmt_has_break(f: &File, s: &Stmt, label: Option<Sym>, top: bool, ob: &[u32]) -> bool {
    let has_ob = |sp: Span| ob.iter().any(|&o| sp.lo <= o && o < sp.hi);
    match s.kind {
        StmtKind::Break(None) => top,
        StmtKind::Break(Some(l)) => Some(l.sym) == label,
        StmtKind::Expr(_) | StmtKind::Var { .. } | StmtKind::Assign { .. } => has_ob(s.span),
        StmtKind::Block(b) => has_break(f, f.list(b.stmts), label, top, ob),
        StmtKind::Labeled { stmt, .. } => stmt_has_break(f, f.stmt(stmt), label, top, ob),
        StmtKind::If { init, cond, then_, else_ } => {
            init.is_some_and(|i| stmt_has_break(f, f.stmt(i), label, top, ob))
                || has_ob(f.expr(cond).span)
                || has_break(f, f.list(then_.stmts), label, top, ob)
                || else_.is_some_and(|e| stmt_has_break(f, f.stmt(e), label, top, ob))
        }
        // Unlabeled breaks inside nested loops/switches target those instead.
        StmtKind::For { init, cond, post, body, .. } => {
            init.is_some_and(|i| stmt_has_break(f, f.stmt(i), label, top, ob))
                || cond.is_some_and(|c| has_ob(f.expr(c).span))
                || post.is_some_and(|p| stmt_has_break(f, f.stmt(p), label, top, ob))
                || (label.is_some() && has_break(f, f.list(body.stmts), label, false, ob))
        }
        StmtKind::ForRange { body, .. } | StmtKind::ForIn { body, .. } => label.is_some() && has_break(f, f.list(body.stmts), label, false, ob),
        StmtKind::Switch { clauses, .. } | StmtKind::TypeSwitch { clauses, .. } => {
            label.is_some() && f.list(clauses).iter().any(|c| has_break(f, f.list(c.body), label, false, ob))
        }
        _ => false,
    }
}

impl<'a> Checker<'a> {
    /// Both results of a checked `#optional_ok`/`#optional_allocator_error` call.
    pub(super) fn optional_results(&self, call: &Expr) -> Option<Vec<TypeId>> {
        if !self.out.optional_calls.contains(&self.out.key(call.id.0)) {
            return None;
        }
        match self.out.call(call.id) {
            Some(CallTarget::Proc(p)) => Some(self.out.procs[p].results.clone()),
            // M7: `atomic_compare_exchange_*` gives the value read and whether it exchanged.
            Some(CallTarget::Builtin(Builtin::Intr(super::intrinsics::Intr::AtomicCas { .. }))) => Some(vec![self.out.ty(call.id), TypeId::BOOL]),
            _ => None,
        }
    }

    /// The types of a single expression giving `n` values (a call with several results, or
    /// a two-value form such as `u.(T)`, `m[k]` or `&m[k]`). `hint` is the first target's
    /// type, if known (upstream `check_unpack_arguments`: M7, core:net `return res.?` with a
    /// `union{IP4_Address, IP6_Address}` names the variant through the first result).
    pub(super) fn multi_value(&mut self, v: &Expr, n: usize, span: Span, hint: Option<TypeId>) -> PResult<Vec<TypeId>> {
        let inner = strip_parens(self.file, v);
        let op = self.expr(v, hint)?;
        if (matches!(inner.kind, ExprKind::TypeAssert { .. } | ExprKind::MaybeUnwrap(_)) || self.is_map_index(inner) || self.is_two_value_addr_of(inner))
            && n == 2
        {
            self.out.ok_asserts.insert(self.out.key(inner.id.0));
            return Ok(vec![op.ty, TypeId::BOOL]);
        }
        if let Some(ts) = self.optional_results(inner) {
            if n == 2 {
                return Ok(ts);
            }
            return err(at(span), Category::ArgCount, format!("Assignment count mismatch '{n}' = '2'"));
        }
        match op.kind {
            OpKind::Tuple(ts) if ts.len() == n => Ok(ts.to_vec()),
            OpKind::Tuple(ts) => err(at(span), Category::ArgCount, format!("Assignment count mismatch '{n}' = '{}'", ts.len())),
            _ => err(at(span), Category::ArgCount, format!("Assignment count mismatch '{n}' = '1'")),
        }
    }

    fn return_stmt(&mut self, s: &Stmt, vs: &'a [ExprId]) -> PResult<()> {
        if self.defer_depth > 0 {
            return err(at(s.span), Category::Branch, "'return' is not allowed within a defer statement");
        }
        let pid = self.cur_proc.expect("return inside a procedure");
        // Upstream `check_return_stmt` (M5.5 fuzzing: a `-> !` procedure that returned was an
        // internal error in the lowering).
        if self.out.procs[pid].diverging {
            return err(at(s.span), Category::Branch, "Diverging procedures may not return");
        }
        let results = self.out.procs[pid].results.clone();
        let named = !self.out.procs[pid].result_names.is_empty();
        if vs.is_empty() {
            if results.is_empty() || named {
                return Ok(());
            }
            let n = results.len();
            return err(at(s.span), Category::ArgCount, format!("Expected {n} return value{}, got 0", if n == 1 { "" } else { "s" }));
        }
        if results.is_empty() {
            return err(at(self.ex(vs[0]).span), Category::ArgCount, "No return values expected");
        }
        if vs.len() == 1 && results.len() > 1 {
            let v = self.ex(vs[0]);
            let tys = self.multi_value(v, results.len(), v.span, results.first().copied())?;
            // Each value must be assignable to its result (M5: `return io.query_utility(..)`
            // returns an `io.Error` as an `os.Error` union).
            if tys.iter().zip(&results).any(|(&t, &r)| t != r && !self.implicitly(t, r)) {
                return err(at(v.span), Category::TypeMismatch, "Mismatched result types in return statement");
            }
            return Ok(());
        }
        if vs.len() != results.len() {
            let n = results.len();
            return err(at(s.span), Category::ArgCount, format!("Expected {n} return value{}, got {}", if n == 1 { "" } else { "s" }, vs.len()));
        }
        for (&v, &t) in vs.iter().zip(&results) {
            let v = self.ex(v);
            let op = self.expr(v, Some(t))?;
            self.expect_value_for(v, &op, t)?;
            self.convert(v, &op, t, "return statement")?;
        }
        Ok(())
    }

    /// Upstream rejects `defer r = x` (also inside a block holding only that statement)
    /// when `r` is a named result: the deferred store cannot change the returned value.
    fn defer_named_result_assign(&self, mut st: &'a Stmt) -> PResult<()> {
        while let StmtKind::Block(b) = st.kind {
            match self.ls(b.stmts) {
                [one] => st = self.st(*one),
                _ => return Ok(()),
            }
        }
        let StmtKind::Assign { lhs, op: None, .. } = st.kind else { return Ok(()) };
        let Some(pid) = self.cur_proc else { return Ok(()) };
        for &l in self.ls(lhs) {
            let le = self.ex(l);
            if let Some(sid) = self.out.ident(le.id)
                && self.out.procs[pid].result_syms.contains(&sid)
            {
                return err(at(le.span), Category::InvalidOp, "Assignments to named return values within 'defer' will not affect the value that is returned");
            }
        }
        Ok(())
    }

    fn for_in(&mut self, label: Option<Name>, names: &'a [Name], (by_ref, second_ref): (bool, bool), x: &Expr, body: Block) -> PResult<()> {
        let o = self.expr(x, None)?;
        // At most two identifiers, or one fewer than an iterator call's results (upstream
        // `check_range_stmt`: reported at the first identifier too many).
        let max = match &o.kind {
            OpKind::Tuple(ts) => ts.len().saturating_sub(1),
            _ => 2,
        };
        if names.len() > max {
            return err(
                at(names[max].span),
                Category::ArgCount,
                format!("Expected a maximum of {max} identifier{}, got {}", if max == 1 { "" } else { "s" }, names.len()),
            );
        }
        // `for a, b in next(&it)` (M5, upstream `check_range_stmt`'s tuple case): the call
        // runs before every iteration; the loop ends when its last (boolean) result is false.
        let reverse = self.out.reverse_loops.contains(&self.out.key(x.id.0));
        if let OpKind::Tuple(ref ts) = o.kind {
            if reverse {
                return err(at(x.span), Category::InvalidOp, "#reverse for is not supported for multiple return valued parameters");
            }
            let n = ts.len();
            if !ts[n - 1].is_boolean() {
                return err(
                    at(x.span),
                    Category::TypeMismatch,
                    format!("The final type of {n}-valued expression must be a boolean, got {}", self.tname(ts[n - 1])),
                );
            }
            if names.len() > n - 1 {
                return err(at(x.span), Category::ArgCount, format!("Expected a {}-valued expression on the rhs, got {n} values", names.len() + 1));
            }
            if by_ref || second_ref {
                return err(at(x.span), Category::NotAssignable, format!("Cannot iterate by reference over '{}'", self.text(x)));
            }
            self.out.iter_calls.insert(self.out.key(x.id.0));
            self.scopes.push(Scope::default());
            for (n, &t) in names.iter().zip(ts.iter()) {
                let sid = self.declare(n, SymKind::Var { ty: t, storage: Storage::Local, mutable: false, is_param: false })?;
                self.out.decl_syms.insert(self.out.key(n.span.lo), sid);
            }
            self.breakables.push(Breakable { label: label.map(|l| l.sym), kind: BreakKind::Loop });
            let r = self.block_of(body);
            self.breakables.pop();
            self.scopes.pop();
            return r;
        }
        if let OpKind::TypeExpr(t) = o.kind {
            // M7 (odin-http `for r in Method`): an enum type's values in declaration order,
            // duplicates included, and their index (upstream `check_range_stmt`,
            // `lb_build_range_enum`).
            if t.core() != Core::Enum {
                return err(at(x.span), Category::InvalidOp, format!("Cannot iterate over the type '{}'", self.tname(t)));
            }
            if reverse {
                return err(at(x.span), Category::InvalidOp, "#reverse for is not supported for enum types");
            }
            if by_ref || second_ref {
                let n = if by_ref { &names[0] } else { &names[1] };
                return err(at(n.span), Category::NotAssignable, format!("The element variable '{}' cannot be made addressable", self.nm(n)));
            }
            self.need_type_info(t);
            self.out.enum_iters.insert(self.out.key(x.id.0));
            self.scopes.push(Scope::default());
            for (n, ty) in names.iter().zip([t, TypeId::int(IntTy::Int)]) {
                let sid = self.declare(n, SymKind::Var { ty, storage: Storage::Local, mutable: false, is_param: false })?;
                self.out.decl_syms.insert(self.out.key(n.span.lo), sid);
            }
            self.breakables.push(Breakable { label: label.map(|l| l.sym), kind: BreakKind::Loop });
            let r = self.block_of(body);
            self.breakables.pop();
            self.scopes.pop();
            return r;
        }
        self.expect_value(x, &o)?;
        // A pointer to an array or a slice is iterated through (upstream `type_deref`).
        let (ty, addr) = match self.base_kind(o.ty) {
            Some(crate::types::TypeKind::Pointer(inner))
                if matches!(inner.core(), Core::Array | Core::EnumArray | Core::Slice | Core::DynArray | Core::FixedDynArray | Core::Map)
                    || self.soa_of(inner).is_some() =>
            {
                (inner, true)
            }
            // `for v in p` of an `#soa` pointer to an array element (M7.5, upstream
            // auto-deref): its lanes.
            Some(crate::types::TypeKind::SoaPointer(st))
                if self.soa_of(st).is_some_and(|(s, _)| matches!(self.base_kind(s.elem), Some(crate::types::TypeKind::Array { .. }))) =>
            {
                (self.soa_of(st).expect("an #soa type").0.elem, true)
            }
            _ => (o.ty, o.addr),
        };
        if reverse && self.map_parts(ty).is_some() {
            return err(at(x.span), Category::InvalidOp, "#reverse for is not supported for map types, as maps are unordered");
        }
        if reverse && ty.core() == Core::BitSet {
            return err(at(x.span), Category::Unsupported, "#reverse for over a bit_set is not supported by Vili yet");
        }
        if let Some((k, v)) = self.map_parts(ty) {
            // `for k, v in m` (upstream `lb_build_range_map`); only the value may be taken by
            // reference.
            if self.prog.runtime.is_none() {
                return err(at(x.span), Category::Unsupported, "maps need the runtime ('--runtime')");
            }
            if by_ref {
                return err(at(names[0].span), Category::NotAssignable, "Cannot iterate a map's keys by reference");
            }
            if second_ref && !addr {
                return err(at(x.span), Category::NotAssignable, format!("Cannot iterate by reference over '{}', value is not addressable", self.text(x)));
            }
            if names.len() > 2 {
                return err(at(names[2].span), Category::ArgCount, "Too many variables in a 'for in' loop");
            }
            self.scopes.push(Scope::default());
            for (n, (t, mutable)) in names.iter().zip([(k, false), (v, second_ref)]) {
                let sid = self.declare(n, SymKind::Var { ty: t, storage: Storage::Local, mutable, is_param: false })?;
                self.out.decl_syms.insert(self.out.key(n.span.lo), sid);
            }
            self.breakables.push(Breakable { label: label.map(|l| l.sym), kind: BreakKind::Loop });
            let r = self.block_of(body);
            self.breakables.pop();
            self.scopes.pop();
            return r;
        }
        if second_ref {
            return err(at(names[1].span), Category::NotAssignable, "Only a map's value can be taken by reference as the second loop variable");
        }
        // The second variable: the index (`int`), or an enumerated array's enum.
        let mut index_ty = TypeId::int(IntTy::Int);
        let mut soa_ref = None;
        let elem = match self.base_kind(ty) {
            // An `#soa` array (M7): each element gathered from the columns, by value.
            Some(crate::types::TypeKind::Struct(crate::types::StructType { soa: Some(soa), .. })) => {
                // By reference (M7.5): an `#soa` pointer to each element (upstream
                // `alloc_type_soa_pointer`). Only an `#soa[N]T` must be addressable: the
                // others hold pointers to their columns.
                if by_ref {
                    if matches!(soa.kind, crate::types::SoaKind::Fixed | crate::types::SoaKind::FixedDynamic) && !addr {
                        let n = &names[0];
                        return err(at(n.span), Category::NotAssignable, format!("The element variable '{}' cannot be made addressable", self.nm(n)));
                    }
                    soa_ref = Some(ty);
                }
                soa.elem
            }
            Some(crate::types::TypeKind::Array { elem, .. }) => {
                if by_ref && !addr {
                    return err(at(x.span), Category::NotAssignable, format!("Cannot iterate by reference over '{}', value is not addressable", self.text(x)));
                }
                elem
            }
            // M5.5 (`core:unicode/tools/ucd`): its elements in order, the index being the
            // enum value `min + i` (upstream `lb_build_range_indexed`).
            Some(crate::types::TypeKind::EnumArray { elem, index, .. }) => {
                if by_ref && !addr {
                    return err(at(x.span), Category::NotAssignable, format!("Cannot iterate by reference over '{}', value is not addressable", self.text(x)));
                }
                index_ty = index;
                elem
            }
            Some(crate::types::TypeKind::Slice(elem)) => elem,
            // M5: the members of a bit_set, lowest first (upstream `lb_build_range_tuple`'s
            // bit_set case); one variable, not by reference.
            Some(crate::types::TypeKind::BitSet { elem, .. }) => {
                if by_ref {
                    return err(at(x.span), Category::NotAssignable, format!("Cannot iterate by reference over '{}', value is not addressable", self.text(x)));
                }
                if names.len() > 1 {
                    return err(at(names[1].span), Category::ArgCount, "Too many variables in a 'for in' loop over a bit_set");
                }
                self.need_type_info(o.ty);
                elem
            }
            // `[dynamic; N]T` (M7): iterated in place over `0..<len`, `len` read on every
            // iteration (upstream `lb_build_range_indexed` with a count pointer); a value
            // that is not addressable through a copy, by value only.
            Some(crate::types::TypeKind::FixedDynArray { elem, .. }) => {
                if !addr {
                    if by_ref {
                        return err(
                            at(x.span),
                            Category::NotAssignable,
                            format!("Cannot iterate by reference over '{}', value is not addressable", self.text(x)),
                        );
                    }
                    self.out.dyn_array_values.insert(self.out.key(x.id.0));
                }
                elem
            }
            Some(crate::types::TypeKind::DynArray(elem)) => {
                // Iterated in place (upstream `lb_build_addr`); a value that is not
                // addressable is iterated through a copy of its header, by value only.
                if !addr {
                    if by_ref {
                        return err(
                            at(x.span),
                            Category::NotAssignable,
                            format!("Cannot iterate by reference over '{}', value is not addressable", self.text(x)),
                        );
                    }
                    self.out.dyn_array_values.insert(self.out.key(x.id.0));
                }
                elem
            }
            // A string, a `string16` or a pointer to either (M5.5: `core:strings` iterates a
            // `^string`, `core:unicode/utf16` a `string16`; upstream loads the string once).
            _ if self.string_iter_kind(o.ty).is_some() || o.ty == TypeId::UNTYPED_STRING => {
                // Runes, decoded by `runtime.string_decode_rune` (upstream
                // `lb_build_range_string`/`lb_build_range_string16`); the subset mode has no
                // runtime to call.
                if self.prog.runtime.is_none() {
                    return err(at(x.span), Category::Unsupported, "iterating over the runes of a string needs the runtime ('--runtime')");
                }
                if by_ref {
                    return err(at(x.span), Category::NotAssignable, format!("Cannot iterate by reference over the runes of '{}'", self.text(x)));
                }
                if o.ty == TypeId::UNTYPED_STRING {
                    self.convert(x, &o, TypeId::STRING, "range")?;
                }
                let wide = self.string_iter_kind(o.ty) == Some(true);
                let decode = match (wide, reverse) {
                    (false, false) => "string_decode_rune",
                    (false, true) => "string_decode_last_rune",
                    (true, false) => "string16_decode_rune",
                    (true, true) => "string16_decode_last_rune",
                };
                self.runtime_proc(decode, x.span)?;
                TypeId::int(IntTy::Rune)
            }
            _ => return err(at(x.span), Category::InvalidOp, format!("Cannot iterate over '{}' of type '{}'", self.text(x), self.tname(o.ty))),
        };
        if names.len() > 2 {
            return err(at(names[2].span), Category::ArgCount, "Too many variables in a 'for in' loop");
        }
        self.scopes.push(Scope::default());
        for (k, n) in names.iter().enumerate() {
            // An `#soa` pointer loop variable (M7.5) is an ordinary value; its element's fields
            // are assigned through it.
            let (ty, mutable) = if k == 0 { (elem, by_ref) } else { (index_ty, false) };
            let sid = self.declare(n, SymKind::Var { ty, storage: Storage::Local, mutable, is_param: false })?;
            if k == 0
                && let Some(st) = soa_ref
            {
                self.out.soa_ref_vars.insert(sid, st);
            }
            self.out.decl_syms.insert(self.out.key(n.span.lo), sid);
        }
        self.breakables.push(Breakable { label: label.map(|l| l.sym), kind: BreakKind::Loop });
        let r = self.block_of(body);
        self.breakables.pop();
        self.scopes.pop();
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn type_switch(&mut self, s: &Stmt, label: Option<Name>, var: Name, by_ref: bool, x: &Expr, clauses: &'a [CaseClause], partial: bool) -> PResult<()> {
        let mut o = self.expr(x, None)?;
        self.expect_value(x, &o)?;
        // A pointer to a union or `any` switches on what it points to, which is addressable
        // (M7: upstream `check_valid_type_switch_type` takes `type_deref`; ols's printer).
        if let Some(crate::types::TypeKind::Pointer(inner)) = self.base_kind(o.ty)
            && matches!(inner.core(), Core::Union | Core::Any)
        {
            o = Operand { ty: inner, val: None, kind: OpKind::Value, addr: true };
            self.out.switch_derefs.insert(self.out.key(x.id.0));
        }
        let is_any = o.ty.core() == Core::Any;
        if o.ty.core() != Core::Union && !is_any {
            return err(at(x.span), Category::InvalidOp, format!("Type switch requires a union, got '{}'", self.tname(o.ty)));
        }
        // An `any` refers to its value through `data`, addressable or not.
        if by_ref && !o.addr && !is_any {
            return err(at(x.span), Category::NotAssignable, format!("Cannot switch by reference on '{}', value is not addressable", self.text(x)));
        }
        let variants = if is_any { Vec::new() } else { self.union_variants(o.ty) };
        let no_nil = matches!(self.base_kind(o.ty), Some(crate::types::TypeKind::Union(ref u)) if u.no_nil);
        let mut seen: Vec<Option<TypeId>> = Vec::new();
        let mut defaults = 0;
        let mut clause_tys: Vec<TypeId> = Vec::new();
        for cl in clauses {
            let items = self.ls(cl.items);
            if items.is_empty() {
                defaults += 1;
                if defaults > 1 {
                    return err(at(cl.span), Category::InvalidOp, "Multiple default cases in a switch statement");
                }
            }
            let mut single = None;
            let mut single_ty = None;
            for item in items {
                let CaseItem::Single(te) = *item else {
                    return err(at(cl.span), Category::Syntax, "Ranges are not allowed in a type switch");
                };
                let te = self.ex(te);
                let is_nil = matches!(te.kind, ExprKind::Ident(n) if self.lookup(n).is_some_and(|s| matches!(self.out.syms[s].kind, SymKind::Nil)));
                let t = if is_nil {
                    if no_nil {
                        return err(at(te.span), Category::InvalidOp, "'nil' is not a case of a #no_nil union");
                    }
                    // The lowering reads each case item's type (`nil`: untyped nil).
                    self.set_final(te, TypeId::UNTYPED_NIL, None);
                    None
                } else {
                    let t = self.resolve_type(te)?;
                    // The item's type is the tag it tests (`^Type_Info_X` for a by-value case
                    // on `Type_Info.variant`); a single item's clause binds `t`, which the
                    // lowering reads through the pointer when the two differ.
                    let mut tag = t;
                    if is_any {
                        self.need_type_info(t);
                    } else if !variants.contains(&t) {
                        match self.variant_shim(o.ty, t) {
                            Some(p) => tag = p,
                            None => return err(at(te.span), Category::TypeMismatch, format!("Invalid type for this type switch '{}'", self.tname(t))),
                        }
                    }
                    self.set_final(te, tag, None);
                    if items.len() == 1 {
                        single_ty = Some(t);
                    }
                    Some(tag)
                };
                if seen.contains(&t) {
                    return err(at(te.span), Category::InvalidOp, "Duplicate type case in a type switch");
                }
                seen.push(t);
                single = if items.len() == 1 { t } else { None };
            }
            clause_tys.push(single.and(single_ty).unwrap_or(o.ty));
        }
        if !partial && !is_any {
            let missing: Vec<String> = variants.iter().filter(|v| !seen.contains(&Some(**v))).map(|&v| self.tname(v)).collect();
            if !missing.is_empty() {
                return err(at(s.span), Category::InvalidOp, format!("Unhandled switch case: {}", missing.join(", ")));
            }
        }
        self.breakables.push(Breakable { label: label.map(|l| l.sym), kind: BreakKind::Switch });
        for (cl, &ty) in clauses.iter().zip(&clause_tys) {
            self.scopes.push(Scope::default());
            self.deferred_lits.push(Vec::new());
            let sid = self.declare(&var, SymKind::Var { ty, storage: Storage::Local, mutable: by_ref, is_param: false })?;
            self.out.clause_syms.insert(self.out.key(cl.span.lo), sid);
            let body = self.ls(cl.body);
            let mut r = Ok(());
            for (si, &st) in body.iter().enumerate() {
                let st = self.st(st);
                if matches!(st.kind, StmtKind::Fallthrough) {
                    if si + 1 == body.len() {
                        continue;
                    }
                    r = err(at(st.span), Category::Branch, "'fallthrough' is not allowed in a type switch");
                    break;
                }
                if let Err(e) = self.stmt(st) {
                    r = Err(e);
                    break;
                }
            }
            if r.is_ok() {
                r = self.clause_lits();
            } else {
                self.deferred_lits.pop();
            }
            self.scopes.pop();
            if r.is_err() {
                self.breakables.pop();
                return r;
            }
        }
        self.breakables.pop();
        Ok(())
    }
}

impl<'a> Checker<'a> {
    /// A foreign block inside a procedure body: its procedures are declared in the
    /// current (local) scope. `outer` are attributes written before the block statement.
    fn local_foreign_block(&mut self, d: &'a Decl, outer: &'a [Attribute]) -> PResult<()> {
        let Decl::ForeignBlock { lib, items, attrs, .. } = d else {
            return err(Span::default(), Category::Unsupported, "unsupported local declaration");
        };
        // `foreign _` names no library (as at package level).
        if let Some(lib) = lib.as_ref().filter(|l| self.nm(l) != "_") {
            match self.lookup(lib.sym).map(|s| &self.out.syms[s].kind) {
                Some(SymKind::ForeignLib(_)) => {}
                Some(_) => return err(at(lib.span), Category::TypeMismatch, format!("'{}' is not a foreign library", self.nm(lib))),
                None => return err(at(lib.span), Category::Undeclared, format!("Undeclared name: {}", self.nm(lib))),
            }
        }
        let all: Vec<Attribute> = outer.iter().chain(attrs.iter()).copied().collect();
        let block = self.attrs(&all)?;
        self.local_foreign_items(items, &block)
    }

    fn local_foreign_items(&mut self, items: &'a [ForeignItem], block: &super::attrs::Attrs) -> PResult<()> {
        for item in items {
            match item {
                ForeignItem::Proc { name, attrs, lit } => {
                    let pid = self.proc_signature_with(name, lit, attrs, None, Some(block))?;
                    self.declare(name, SymKind::Proc(pid))?;
                }
                ForeignItem::Var { name, .. } => return err(at(name.span), Category::Unsupported, "foreign variables are not supported by Vili yet"),
                ForeignItem::When { cond, then_, else_, .. } => {
                    let branch = if self.when_condition(self.ex(*cond))? { then_ } else { else_ };
                    self.local_foreign_items(branch, block)?;
                }
            }
        }
        Ok(())
    }
}
