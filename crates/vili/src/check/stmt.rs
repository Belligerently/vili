//! Procedure bodies and statements, including missing-return (termination) analysis.

use super::*;

impl<'a> Checker<'a> {
    pub(super) fn check_body(&mut self, pid: usize, di: usize) -> PResult<()> {
        let file = self.file;
        let Decl::Proc { lit, .. } = &file.decls[di] else { unreachable!() };
        let body = lit.body.as_ref().unwrap();
        self.scopes.push(Scope::default());
        let mut syms = Vec::new();
        let mut pi = 0;
        for p in &lit.params {
            if p.c_vararg {
                continue;
            }
            let ty = self.out.procs[pid].params[pi];
            pi += 1;
            let s = self.declare(&p.name, SymKind::Var { ty, storage: Storage::Local, mutable: false, is_param: true })?;
            self.out.decl_syms.insert(p.name.span.lo, s);
            syms.push(s);
        }
        self.out.procs[pid].param_syms = syms;
        // Named results are variables of the parameter scope, initialised to zero.
        let (rnames, rtys) = (self.out.procs[pid].result_names.clone(), self.out.procs[pid].results.clone());
        let mut rsyms = Vec::new();
        for (n, &t) in rnames.iter().zip(&rtys) {
            let s = self.declare(n, SymKind::Var { ty: t, storage: Storage::Local, mutable: true, is_param: false })?;
            self.out.decl_syms.insert(n.span.lo, s);
            rsyms.push(s);
        }
        self.out.procs[pid].result_syms = rsyms;
        self.cur_proc = Some(pid);
        // The body is a new scope nested inside the parameter scope
        // (the official compiler accepts `proc(x: int) { x := 2 }`).
        self.block(body.stmts)?;
        self.scopes.pop();
        if !rtys.is_empty() && !self.block_terminates(body.stmts) {
            let close = Span::new(body.span.hi as usize - 1, body.span.hi as usize);
            return err(close, Category::MissingReturn, format!("Missing return statement at the end of the procedure '{}'", self.out.procs[pid].name));
        }
        self.cur_proc = None;
        Ok(())
    }

    pub(super) fn block(&mut self, stmts: StmtList) -> PResult<()> {
        self.scopes.push(Scope::default());
        for &s in self.ls(stmts) {
            self.stmt(self.st(s))?;
        }
        self.scopes.pop();
        Ok(())
    }

    pub(super) fn stmt(&mut self, s: &'a Stmt) -> PResult<()> {
        match s.kind {
            StmtKind::Expr(e) => {
                let e = self.ex(e);
                let is_call = matches!(strip_parens(self.file, e).kind, ExprKind::Call { .. });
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
                    tys = self.multi_value(self.ex(values[0]), names.len(), names[0].span)?;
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
                    self.out.decl_syms.insert(nm.span.lo, sid);
                }
                Ok(())
            }
            StmtKind::Const { names, ty, values } => {
                let (names, values) = (self.ls(names), self.ls(values));
                if names.len() != 1 || values.len() != 1 {
                    return err(at(s.span), Category::Unsupported, "multiple constant declarations are not supported by Vili (M1 subset)");
                }
                let value = self.ex(values[0]);
                if ty.is_none() && matches!(strip_parens(self.file, value).kind, ExprKind::TypeLit(_) | ExprKind::DistinctType(_)) {
                    let sid = self.declare(&names[0], SymKind::InProgress)?;
                    self.out.decl_syms.insert(names[0].span.lo, sid);
                    self.named_type_decl(sid, &names[0], value)?;
                    return Ok(());
                }
                if let ExprKind::ProcGroup(_) = value.kind {
                    return err(at(value.span), Category::Unsupported, "local procedure groups are not supported by Vili");
                }
                let kind = self.const_decl(ty.map(|t| self.ex(t)), self.ex(values[0]))?;
                let sid = self.declare(&names[0], kind)?;
                self.out.decl_syms.insert(names[0].span.lo, sid);
                Ok(())
            }
            StmtKind::Assign { lhs, op, op_span, rhs } => self.assign(self.ls(lhs), op, op_span, self.ls(rhs)),
            StmtKind::If { init, cond, then_, else_ } => {
                self.scopes.push(Scope::default());
                if let Some(i) = init {
                    self.simple_init(self.st(i))?;
                }
                self.condition(self.ex(cond), "if")?;
                self.block(then_.stmts)?;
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
                let r = self.block(body.stmts);
                self.breakables.pop();
                self.scopes.pop();
                r
            }
            StmtKind::ForRange { label, var, lo, hi, inclusive, body } => {
                let (lo, hi) = (self.ex(lo), self.ex(hi));
                let lop = self.expr(lo, None)?;
                let hop = self.expr(hi, None)?;
                let t = self.unify(lo, &lop, hi, &hop, at(lo.span))?;
                let t = if t.is_untyped() { t.default_type() } else { t };
                if t.int_ty().is_none() {
                    return err(at(lo.span), Category::Unsupported, "only integer ranges are supported by Vili (M1 subset)");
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
                    self.out.decl_syms.insert(v.span.lo, sid);
                }
                self.breakables.push(Breakable { label: label.map(|l| l.sym), kind: BreakKind::Loop });
                let r = self.block(body.stmts);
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
                        if !(matches!(ty.core(), Core::Int(_) | Core::F32 | Core::F64 | Core::Bool | Core::Enum | Core::String)) {
                            return err(at(t.span), Category::Unsupported, "switch on this type is not supported by Vili (M1 subset)");
                        }
                        Some(ty)
                    }
                    None => None,
                };
                let mut defaults = 0;
                let mut seen: Vec<BigInt> = Vec::new();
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
                                let op = self.expr(e, Some(t))?;
                                self.convert(e, &op, t, "case")?;
                                if let Some(ConstVal::Int(v)) = self.out.const_of(e.id) {
                                    if seen.contains(v) {
                                        return err(at(e.span), Category::InvalidOp, format!("Duplicate case '{}'", v.to_decimal()));
                                    }
                                    seen.push(v.clone());
                                }
                            }
                            (CaseItem::Single(e), None) => {
                                self.condition(self.ex(e), "case")?;
                            }
                            (CaseItem::Range { lo, .. }, Some(t)) if t.core() == Core::Enum => {
                                return err(at(self.ex(lo).span), Category::Unsupported, "enum ranges in 'case' are not supported by Vili");
                            }
                            (CaseItem::Range { lo, hi, .. }, Some(t)) => {
                                if !matches!(t.core(), Core::Int(_) | Core::F32 | Core::F64) {
                                    return err(at(self.ex(lo).span), Category::InvalidOp, "Ranges are only allowed for numeric switch tags");
                                }
                                for e in [lo, hi] {
                                    let e = self.ex(e);
                                    let op = self.expr(e, Some(t))?;
                                    self.convert(e, &op, t, "case")?;
                                }
                            }
                            (CaseItem::Range { lo, .. }, None) => {
                                return err(at(self.ex(lo).span), Category::InvalidOp, "Ranges require a switch tag");
                            }
                        }
                    }
                }
                if let (Some(t), StmtKind::Switch { partial: false, .. }) = (tag_ty, &s.kind)
                    && t.core() == Core::Enum
                    && defaults == 0
                {
                    let Some(crate::types::TypeKind::Enum(en)) = self.base_kind(t) else { unreachable!() };
                    let missing: Vec<String> = en
                        .fields
                        .iter()
                        .filter(|f| !seen.iter().any(|v| v.to_i128() == Some(f.1)))
                        .map(|f| format!(".{}", self.out.tt.names.get(f.0)))
                        .collect();
                    if !missing.is_empty() {
                        return err(at(s.span), Category::InvalidOp, format!("Unhandled switch case: {}", missing.join(", ")));
                    }
                }
                self.breakables.push(Breakable { label: label.map(|l| l.sym), kind: BreakKind::Switch });
                for cl in clauses {
                    self.scopes.push(Scope::default());
                    let body = self.ls(cl.body);
                    for (si, &st) in body.iter().enumerate() {
                        let st = self.st(st);
                        // Upstream accepts `fallthrough` even in the last clause (it then exits the switch).
                        if matches!(st.kind, StmtKind::Fallthrough) && si + 1 == body.len() {
                            continue;
                        }
                        self.stmt(st)?;
                    }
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
            StmtKind::ForIn { label, vals, by_ref, x, body } => self.for_in(label, self.ls(vals), by_ref, self.ex(x), body),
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
            StmtKind::Block(b) => self.block(b.stmts),
            StmtKind::Labeled { label, stmt } => {
                self.breakables.push(Breakable { label: Some(label.sym), kind: BreakKind::Block });
                let r = self.stmt(self.st(stmt));
                self.breakables.pop();
                r
            }
        }
    }

    pub(super) fn simple_init(&mut self, s: &'a Stmt) -> PResult<()> {
        match s.kind {
            StmtKind::Var { .. } | StmtKind::Assign { .. } | StmtKind::Expr(_) | StmtKind::Const { .. } => self.stmt(s),
            _ => err(at(s.span), Category::Syntax, "Expected a simple statement"),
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
        self.convert(e, &op, TypeId::BOOL, what)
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
                    match &self.out.syms[s].kind {
                        SymKind::Var { ty, mutable: true, .. } => {
                            self.out.types[l.id.index()] = *ty;
                            targets.push(Some(*ty));
                        }
                        SymKind::Var { is_param: true, .. } => {
                            return err(at(l.span), Category::NotAssignable, format!("Cannot assign to '{n}' which is a procedure parameter"));
                        }
                        SymKind::Unsupported => return err(at(l.span), Category::Unsupported, format!("'{n}' is not supported by Vili (M1 subset)")),
                        _ => return err(at(l.span), Category::NotAssignable, format!("Cannot assign to '{n}'")),
                    }
                }
                ExprKind::Call { .. } | ExprKind::Binary { .. } | ExprKind::Unary { .. } | ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::HexFloat(_) => {
                    return err(at(l.span), Category::NotAssignable, "Cannot assign to this expression");
                }
                ExprKind::Deref(_) | ExprKind::Index { .. } | ExprKind::Selector { .. } => {
                    let o = self.expr(l, None)?;
                    self.expect_value(l, &o)?;
                    if !o.addr {
                        return err(at(l.span), Category::NotAssignable, format!("Cannot assign to '{}'", self.text(l)));
                    }
                    targets.push(Some(o.ty));
                }
                _ => return err(at(l.span), Category::NotAssignable, format!("Cannot assign to '{}'", self.text(l))),
            }
        }
        if tuple {
            let tys = self.multi_value(self.ex(rhs[0]), lhs.len(), self.ex(lhs[0]).span)?;
            for ((t, rt), &l) in targets.iter().zip(&tys).zip(lhs) {
                if let Some(t) = t
                    && t != rt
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
        for (&r, t) in rhs.iter().zip(targets) {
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

    pub(super) fn block_terminates(&self, stmts: StmtList) -> bool {
        self.ls(stmts).last().is_some_and(|&s| self.terminates(self.st(s)))
    }

    pub(super) fn terminates(&self, s: &Stmt) -> bool {
        let f = self.file;
        match s.kind {
            StmtKind::Return(_) => true,
            StmtKind::Expr(e) => match self.out.call(strip_parens(f, self.ex(e)).id) {
                Some(CallTarget::Proc(p)) => self.out.procs[p].diverging,
                _ => false,
            },
            StmtKind::Block(b) => self.block_terminates(b.stmts),
            StmtKind::Labeled { label, stmt } => self.terminates(self.st(stmt)) && !has_break(f, &[stmt], Some(label.sym), false),
            StmtKind::If { then_, else_: Some(e), .. } => self.block_terminates(then_.stmts) && self.terminates(self.st(e)),
            StmtKind::For { cond: None, label, body, .. } => !has_break(f, self.ls(body.stmts), label.map(|l| l.sym), true),
            StmtKind::Switch { label, clauses, .. } | StmtKind::TypeSwitch { label, clauses, .. } => {
                let clauses = self.ls(clauses);
                clauses.iter().any(|c| c.items.is_empty())
                    && clauses.iter().all(|c| {
                        let body = self.ls(c.body);
                        !has_break(f, body, label.map(|l| l.sym), true)
                            && (matches!(body.last().map(|&s| self.st(s).kind), Some(StmtKind::Fallthrough)) || self.block_terminates(c.body))
                    })
            }
            _ => false,
        }
    }

    // ------------------------------------------------------------- expressions
}

/// Does `stmts` contain a `break` that targets the enclosing statement?
pub(super) fn has_break(f: &File, stmts: &[StmtId], label: Option<Sym>, top: bool) -> bool {
    stmts.iter().any(|&s| stmt_has_break(f, f.stmt(s), label, top))
}

pub(super) fn stmt_has_break(f: &File, s: &Stmt, label: Option<Sym>, top: bool) -> bool {
    match s.kind {
        StmtKind::Break(None) => top,
        StmtKind::Break(Some(l)) => Some(l.sym) == label,
        StmtKind::Block(b) => has_break(f, f.list(b.stmts), label, top),
        StmtKind::Labeled { stmt, .. } => stmt_has_break(f, f.stmt(stmt), label, top),
        StmtKind::If { then_, else_, .. } => has_break(f, f.list(then_.stmts), label, top) || else_.is_some_and(|e| stmt_has_break(f, f.stmt(e), label, top)),
        // Unlabeled breaks inside nested loops/switches target those instead.
        StmtKind::For { body, .. } | StmtKind::ForRange { body, .. } | StmtKind::ForIn { body, .. } => has_break(f, f.list(body.stmts), label, false),
        StmtKind::Switch { clauses, .. } | StmtKind::TypeSwitch { clauses, .. } => f.list(clauses).iter().any(|c| has_break(f, f.list(c.body), label, false)),
        _ => false,
    }
}

impl<'a> Checker<'a> {
    /// The types of a multi-value expression (a call with several results, or the
    /// two-value type assertion `u.(T)`) assigned to `n` targets.
    pub(super) fn multi_value(&mut self, v: &Expr, n: usize, span: Span) -> PResult<Vec<TypeId>> {
        let inner = strip_parens(self.file, v);
        if let ExprKind::TypeAssert { .. } = inner.kind
            && n == 2
        {
            let op = self.expr(v, None)?;
            self.out.ok_asserts.insert(inner.id.0);
            return Ok(vec![op.ty, TypeId::BOOL]);
        }
        let op = self.expr(v, None)?;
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
            let tys = self.multi_value(v, results.len(), v.span)?;
            if tys != results {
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
            self.expect_value(v, &op)?;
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

    fn for_in(&mut self, label: Option<Name>, names: &'a [Name], by_ref: bool, x: &Expr, body: Block) -> PResult<()> {
        let o = self.expr(x, None)?;
        if let OpKind::TypeExpr(_) = o.kind {
            // Upstream iterates over an enum type's values (`for e in Enum`); Vili does not yet.
            return err(at(x.span), Category::Unsupported, "iterating over the values of a type is not supported by Vili yet");
        }
        self.expect_value(x, &o)?;
        // A pointer to an array or a slice is iterated through (upstream `type_deref`).
        let (ty, addr) = match self.base_kind(o.ty) {
            Some(crate::types::TypeKind::Pointer(inner)) if matches!(inner.core(), Core::Array | Core::Slice) => (inner, true),
            _ => (o.ty, o.addr),
        };
        let elem = match self.base_kind(ty) {
            Some(crate::types::TypeKind::Array { elem, .. }) => {
                if by_ref && !addr {
                    return err(at(x.span), Category::NotAssignable, format!("Cannot iterate by reference over '{}', value is not addressable", self.text(x)));
                }
                elem
            }
            Some(crate::types::TypeKind::Slice(elem)) => elem,
            _ if o.ty.core() == Core::String || o.ty == TypeId::UNTYPED_STRING => {
                return err(at(x.span), Category::Unsupported, "iterating over the runes of a string is not supported by Vili yet");
            }
            _ => return err(at(x.span), Category::InvalidOp, format!("Cannot iterate over '{}' of type '{}'", self.text(x), self.tname(o.ty))),
        };
        if names.len() > 2 {
            return err(at(names[2].span), Category::ArgCount, "Too many variables in a 'for in' loop");
        }
        self.scopes.push(Scope::default());
        for (k, n) in names.iter().enumerate() {
            let (ty, mutable) = if k == 0 { (elem, by_ref) } else { (TypeId::int(IntTy::Int), false) };
            let sid = self.declare(n, SymKind::Var { ty, storage: Storage::Local, mutable, is_param: false })?;
            self.out.decl_syms.insert(n.span.lo, sid);
        }
        self.breakables.push(Breakable { label: label.map(|l| l.sym), kind: BreakKind::Loop });
        let r = self.block(body.stmts);
        self.breakables.pop();
        self.scopes.pop();
        r
    }

    #[allow(clippy::too_many_arguments)]
    fn type_switch(&mut self, s: &Stmt, label: Option<Name>, var: Name, by_ref: bool, x: &Expr, clauses: &'a [CaseClause], partial: bool) -> PResult<()> {
        let o = self.expr(x, None)?;
        self.expect_value(x, &o)?;
        if o.ty.core() != Core::Union {
            return err(at(x.span), Category::InvalidOp, format!("Type switch requires a union, got '{}'", self.tname(o.ty)));
        }
        if by_ref && !o.addr {
            return err(at(x.span), Category::NotAssignable, format!("Cannot switch by reference on '{}', value is not addressable", self.text(x)));
        }
        let variants = self.union_variants(o.ty);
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
                    if !variants.contains(&t) {
                        return err(at(te.span), Category::TypeMismatch, format!("Invalid type for this type switch '{}'", self.tname(t)));
                    }
                    self.set_final(te, t, None);
                    Some(t)
                };
                if seen.contains(&t) {
                    return err(at(te.span), Category::InvalidOp, "Duplicate type case in a type switch");
                }
                seen.push(t);
                single = if items.len() == 1 { t } else { None };
            }
            clause_tys.push(single.unwrap_or(o.ty));
        }
        if !partial && defaults == 0 {
            let missing: Vec<String> = variants.iter().filter(|v| !seen.contains(&Some(**v))).map(|&v| self.tname(v)).collect();
            if !missing.is_empty() {
                return err(at(s.span), Category::InvalidOp, format!("Unhandled switch case: {}", missing.join(", ")));
            }
        }
        self.breakables.push(Breakable { label: label.map(|l| l.sym), kind: BreakKind::Switch });
        for (cl, &ty) in clauses.iter().zip(&clause_tys) {
            self.scopes.push(Scope::default());
            let sid = self.declare(&var, SymKind::Var { ty, storage: Storage::Local, mutable: by_ref, is_param: false })?;
            self.out.clause_syms.insert(cl.span.lo, sid);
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
