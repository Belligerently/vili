//! Statement lowering: blocks and scopes, `defer`, `context` writes, assignments,
//! `if`/`for`/`switch`, range and `for in` loops (moved from `lower.rs`, M4).

use super::*;

impl<'a> Lower<'a> {
    /// A block scope: its deferred statements run when control leaves it normally.
    pub(super) fn scoped(&mut self, stmts: StmtList) {
        self.defers.push(Vec::new());
        for &s in self.ls(stmts) {
            self.stmt(self.st(s));
        }
        self.close_scope();
    }

    /// Close the innermost scope, running its deferred statements (last first) when
    /// control reaches its end.
    pub(super) fn close_scope(&mut self) {
        let depth = self.defers.len();
        let ds = self.defers.pop().unwrap();
        if self.b.is_open() {
            for d in ds.iter().rev() {
                self.run_deferred(d);
            }
        }
        // A context replaced in this scope reverts at its end.
        while let Some(&(prev, owned, d)) = self.ctx_stack.last()
            && d == depth
        {
            self.ctx = prev;
            self.ctx_owned = owned;
            self.ctx_stack.pop();
        }
    }

    /// Run the non-constant initializers of package-level globals, in order.
    pub(super) fn global_inits(&mut self) {
        for &g in &self.ck.global_init_order {
            let gi = &self.ck.globals[g];
            let Some((e, inst)) = gi.dyn_init else { continue };
            let saved = self.ck.inst.replace(inst);
            let t = gi.ty;
            let x = self.ex(e);
            let v = self.val_as(x, t);
            self.store_place(Place::Var(self.globals[g]), t, v);
            self.ck.inst.set(saved);
            if !self.b.is_open() {
                return; // a diverging initializer
            }
        }
    }

    /// Call each procedure (no arguments) in turn.
    pub(super) fn call_all(&mut self, procs: &[usize]) {
        for &q in procs {
            if !self.b.is_open() {
                return;
            }
            self.call_with(CallKind::Direct(q), Vec::new(), Vec::new());
        }
    }

    /// The current context pointer.
    pub(super) fn ctx_ptr(&mut self) -> ValueId {
        let l = self.ctx.expect("a context (checked)");
        self.local_get(l, Ty::Ptr)
    }

    /// Before a write to `context`: the current scope gets its own copy (upstream copies on
    /// assignment, and the copy is current until the scope ends).
    pub(super) fn context_for_write(&mut self) {
        let depth = self.defers.len();
        if self.ctx_owned == Some(depth) {
            return;
        }
        let ct = self.ck.context_ty.expect("context type");
        let s = self.temp(ct);
        let d = self.slot_addr(s);
        let src = self.ctx_ptr();
        let size = self.size(ct);
        self.copy(d, src, size);
        self.ctx_stack.push((self.ctx, self.ctx_owned, depth));
        self.ctx = Some(self.local_of(d));
        self.ctx_owned = Some(depth);
    }

    /// Is `e` a place inside `context` itself (not through a pointer)?
    pub(super) fn writes_context(&self, e: &Expr) -> bool {
        match e.kind {
            ExprKind::Context => true,
            ExprKind::Paren(x) | ExprKind::Selector { x, .. } => {
                let x = self.ex(x);
                // A selector through a pointer field leaves the context.
                !matches!(self.ty(x).core(), Core::Pointer) && self.writes_context(x)
            }
            ExprKind::Index { x, .. } => {
                let x = self.ex(x);
                matches!(self.ty(x).core(), Core::Array | Core::EnumArray | Core::FixedDynArray) && self.writes_context(x)
            }
            _ => false,
        }
    }

    /// Run the deferred statements of the scopes at index `depth` and above (innermost
    /// first), for a `return`, `break` or `continue` leaving them. The scopes stay open.
    pub(super) fn run_defers(&mut self, depth: usize) {
        let saved = std::mem::take(&mut self.defers);
        for (i, scope) in saved.iter().enumerate().skip(depth).rev() {
            self.defers = saved[..i].to_vec();
            for d in scope.iter().rev() {
                self.ensure_open();
                self.run_deferred(d);
            }
        }
        self.defers = saved;
    }

    /// Run one deferred statement or `deferred_*` call (in a scope of its own), with the
    /// context of its registration. The context state is saved and restored around it:
    /// `run_defers` shortens `defers` while it runs, so a deferred statement's scope can
    /// share a depth with an enclosing scope's `context` write, and closing it popped that
    /// write for the rest of the procedure (M7, found by upstream `tests/core/net`:
    /// `net.resolve` freed temp-allocator memory with the heap allocator).
    fn run_deferred(&mut self, d: &Deferred) {
        let saved = (self.ctx, self.ctx_owned, std::mem::take(&mut self.ctx_stack));
        self.ctx_owned = None;
        match d {
            Deferred::Stmt(s, ctx) => {
                self.ctx = *ctx;
                self.defers.push(Vec::new());
                self.stmt(self.st(*s));
                self.close_scope();
            }
            Deferred::Call(pid, vals, ctx) => {
                self.ctx = *ctx;
                let mut args = Vec::with_capacity(vals.len());
                let mut tys = Vec::with_capacity(vals.len());
                for &(s, t) in vals {
                    let p = self.slot_addr(s);
                    args.push(self.load_mem(p, t));
                    tys.push(t);
                }
                self.call_with(CallKind::Direct(*pid), args, tys);
            }
        }
        (self.ctx, self.ctx_owned, self.ctx_stack) = saved;
    }

    pub(super) fn stmt(&mut self, s: &'a Stmt) {
        let prev = guard::enter(s.span.lo);
        self.stmt_at(s);
        guard::leave(prev);
    }

    pub(super) fn stmt_at(&mut self, s: &'a Stmt) {
        self.ensure_open();
        match s.kind {
            StmtKind::Expr(e) => {
                let e = self.strip(self.ex(e));
                if let ExprKind::Call { .. } = e.kind
                    && let Some(CallTarget::Proc(_) | CallTarget::Indirect(_) | CallTarget::Builtin(Builtin::Intr(_))) = self.ck.call(e.id)
                {
                    self.call_expr(e);
                } else {
                    self.val_any(e);
                }
            }
            StmtKind::Const { .. } => {}
            StmtKind::Var { names, values, .. } => {
                let names = self.ls(names);
                let refs = self.exprs(values);
                if refs.len() == 1 && names.len() > 1 {
                    let vs = self.multi(refs[0]);
                    for (n, (v, t)) in names.iter().zip(vs) {
                        if let Some((var, vt)) = self.sym_var(n) {
                            let v = self.coerce(v, t, vt);
                            self.store_place(Place::Var(var), vt, v);
                        }
                    }
                    return;
                }
                if refs.is_empty() || refs.iter().all(|e| matches!(e.kind, ExprKind::Uninit)) {
                    for n in names {
                        if let Some((var, t)) = self.sym_var(n) {
                            self.zero_var(var, t);
                        }
                    }
                    return;
                }
                // All values are evaluated before any variable is initialised. A `---` among
                // them leaves its variable zeroed, as when all are `---` (M7: core:crypto
                // `t0, t1, xx: T = ---, ---, arg1^` was an internal error).
                let tys: Vec<TypeId> = names.iter().zip(&refs).map(|(n, r)| self.decl_sym(n).map_or_else(|| self.ty(r), |x| x.1)).collect();
                let live: Vec<usize> = (0..refs.len()).filter(|&i| !matches!(refs[i].kind, ExprKind::Uninit)).collect();
                let live_refs: Vec<&'a Expr> = live.iter().map(|&i| refs[i]).collect();
                let live_tys: Vec<TypeId> = live.iter().map(|&i| tys[i]).collect();
                let mut vals = self.vals_list(&live_refs, Some(&live_tys)).into_iter();
                for (i, (n, &t)) in names.iter().zip(&tys).enumerate() {
                    let Some((var, _)) = self.sym_var(n) else {
                        if live.contains(&i) {
                            vals.next();
                        }
                        continue;
                    };
                    if live.contains(&i) {
                        let v = vals.next().expect("one value per live initializer");
                        self.store_place(Place::Var(var), t, v);
                    } else {
                        self.zero_var(var, t);
                    }
                }
            }
            // Order (M7.5, upstream `lb_build_assign_stmt`): every target's address, left to
            // right (index expressions, map keys and the pointers they go through), then the
            // values, then the stores. Vili evaluated the values first, so assignments whose
            // two sides both have side effects (`a[next()] = next()`) differed.
            StmtKind::Assign { lhs, op: None, rhs, .. } => {
                if let (&[l], &[r]) = (self.ls(lhs), self.ls(rhs)) {
                    // `x = y`, the common case, without the list machinery below.
                    let (l, r) = (self.ex(l), self.ex(r));
                    if self.writes_context(l) {
                        self.context_for_write();
                    }
                    let t = if self.is_discard(l) { self.ty(r) } else { self.ty(l) };
                    // The target's address is held across the value, which may create
                    // blocks (OIR values are block-local).
                    let h = self.place(l);
                    let h = self.hold_place(h);
                    let v = self.val_as(r, t);
                    let p = self.unhold_place(h);
                    self.store_place(p, t, v);
                    return;
                }
                let lhs = self.exprs(lhs);
                if lhs.iter().any(|l| self.writes_context(l)) {
                    self.context_for_write();
                }
                let refs = self.exprs(rhs);
                // The targets, each held across the later targets and the values.
                let mut held = Vec::with_capacity(lhs.len());
                for l in &lhs {
                    let p = self.place(l);
                    held.push(self.hold_place(p));
                }
                if refs.len() == 1 && lhs.len() > 1 {
                    let vs = self.multi(refs[0]);
                    let kept = self.keep(&vs);
                    for ((l, (_, t)), (k, h)) in lhs.into_iter().zip(vs).zip(kept.into_iter().zip(held)) {
                        let lt = self.ty(l);
                        let p = self.unhold_place(h);
                        let v = self.restore(k);
                        let v = self.coerce(v, t, lt);
                        self.store_place(p, lt, v);
                    }
                    return;
                }
                let tys: Vec<TypeId> = lhs.iter().zip(&refs).map(|(l, r)| if self.is_discard(l) { self.ty(r) } else { self.ty(l) }).collect();
                let vals = self.vals_list(&refs, Some(&tys));
                // Parallel assignment: every value is read before any store (`keep` copies
                // aggregates, which are otherwise references to memory a store may change:
                // `a, b = b, a`).
                let pairs: Vec<(V, TypeId)> = vals.into_iter().zip(tys.iter().copied()).collect();
                let kept = self.keep(&pairs);
                for ((h, k), &t) in held.into_iter().zip(kept).zip(&tys) {
                    let p = self.unhold_place(h);
                    let v = self.restore(k);
                    self.store_place(p, t, v);
                }
            }
            // `x &&= y` (M5): as upstream `lb_build_assign_stmt`, the short-circuit value of
            // `x && y`, then a store to `x` (whose address is evaluated after the value).
            StmtKind::Assign { lhs, op: Some(op @ (BinaryOp::CmpAnd | BinaryOp::CmpOr)), rhs, .. } => {
                let target = self.ex(self.ls(lhs)[0]);
                let r = self.ex(self.ls(rhs)[0]);
                let t = self.ty(target);
                let ty = self.sty(t);
                let res = self.b.new_local(ty);
                let lv = self.expr(target);
                self.b.ins_void(InstKind::LocalSet(res, lv));
                let rhs_b = self.b.new_block();
                let done = self.b.new_block();
                let (then_, else_) = if op == BinaryOp::CmpAnd { (rhs_b, done) } else { (done, rhs_b) };
                self.b.terminate(Term::Br { cond: lv, then_, else_ });
                self.b.switch_to(rhs_b);
                let rv = self.val_as(r, t);
                let rv = Self::scalar(rv);
                self.b.ins_void(InstKind::LocalSet(res, rv));
                self.jump(done);
                self.b.switch_to(done);
                if self.writes_context(target) {
                    self.context_for_write();
                }
                let p = self.place(target);
                let v = self.local_get(res, ty);
                self.store_place(p, t, V::S(v));
            }
            StmtKind::Assign { lhs, op: Some(op), rhs, .. } => {
                let target = self.ex(self.ls(lhs)[0]);
                if self.writes_context(target) {
                    self.context_for_write();
                }
                let rhs0 = self.ex(self.ls(rhs)[0]);
                let t = self.ty(target);
                // As upstream: the target's address, then the right-hand side, then the load
                // of the target (`g += f()` sees f's write to g; M7.5: `a[next()] += next()`
                // takes the index first).
                let rt = self.ty(rhs0);
                let h = self.place(target);
                let h = self.hold_place(h);
                let b = self.val(rhs0);
                let p = self.unhold_place(h);
                let a = self.load_place(p, t);
                let v = if self.vector_parts(t).is_some() {
                    // Element by element (M7): `b` is of type `t` or broadcast.
                    let rt = if rt.is_untyped() { self.innermost(t) } else { rt };
                    let b = if self.ty(rhs0).is_untyped() { self.coerce(b, self.ty(rhs0), rt) } else { b };
                    self.elementwise(op, t, (a, t), (b, rt))
                } else if t.is_complex_like() {
                    // M7: an untyped right-hand side converts to the target's type.
                    let b = if self.tt.identical(rt, t) { b } else { self.coerce(b, rt, t) };
                    self.complex_arith(op, t, a, b)
                } else if t.is_endian() && !matches!(op, BinaryOp::Shl | BinaryOp::Shr) {
                    self.endian_arith(op, t, a, b)
                } else if matches!(op, BinaryOp::Shl | BinaryOp::Shr) && (t.is_endian() || rt.is_endian()) {
                    self.endian_shift(op, t, rt, a, b)
                } else if self.tt.is_wide_bit_set(t) {
                    self.wbs_arith(op, t, a, b)
                } else if is_wide(t) {
                    self.wide_arith(op, t, rt, a, b)
                } else if is_wide(rt) {
                    let n = self.shift_amount(rt, b);
                    V::S(self.arith_any(op, t, TypeId::int(IntTy::Uint), Self::scalar(a), n))
                } else {
                    V::S(self.arith_any(op, t, rt, Self::scalar(a), Self::scalar(b)))
                };
                self.store_place(p, t, v);
            }
            StmtKind::If { init, cond, then_, else_ } => {
                self.defers.push(Vec::new());
                if let Some(i) = init {
                    self.stmt(self.st(i));
                }
                let then_b = self.b.new_block();
                let else_b = self.b.new_block();
                let done = self.b.new_block();
                self.branch(self.ex(cond), then_b, else_b);
                self.b.switch_to(then_b);
                self.scoped(then_.stmts);
                self.jump(done);
                self.b.switch_to(else_b);
                if let Some(e) = else_ {
                    self.stmt(self.st(e));
                }
                self.jump(done);
                self.b.switch_to(done);
                self.close_scope();
            }
            StmtKind::For { label, init, cond, post, body } => {
                self.defers.push(Vec::new());
                if let Some(i) = init {
                    self.stmt(self.st(i));
                }
                let head = self.b.new_block();
                let body_b = self.b.new_block();
                let post_b = self.b.new_block();
                let done = self.b.new_block();
                self.jump(head);
                self.b.switch_to(head);
                match cond {
                    Some(c) => self.branch(self.ex(c), body_b, done),
                    None => self.b.terminate(Term::Jump(body_b)),
                }
                self.b.switch_to(body_b);
                let depth = self.defers.len();
                self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(post_b), unlabeled: true, defer_depth: depth });
                self.scoped(body.stmts);
                self.targets.pop();
                self.jump(post_b);
                self.b.switch_to(post_b);
                if let Some(p) = post {
                    self.stmt(self.st(p));
                }
                self.jump(head);
                self.b.switch_to(done);
                self.close_scope();
            }
            StmtKind::ForRange { label, var, index, lo, hi, inclusive, body } => self.range_loop(label, var, index, self.ex(lo), self.ex(hi), inclusive, body),
            StmtKind::ForIn { label, vals, by_ref, second_ref, x, body, .. } => self.for_in(label, self.ls(vals), (by_ref, second_ref), self.ex(x), body),
            StmtKind::Switch { label, init, tag, clauses, .. } => {
                self.defers.push(Vec::new());
                if let Some(i) = init {
                    self.stmt(self.st(i));
                }
                self.switch(label, tag.map(|t| self.ex(t)), self.ls(clauses));
                self.close_scope();
            }
            StmtKind::TypeSwitch { label, by_ref, x, clauses, .. } => self.type_switch(label, by_ref, self.ex(x), self.ls(clauses)),
            StmtKind::Defer(d) => {
                self.defers.last_mut().expect("defer inside a scope").push(Deferred::Stmt(d, self.ctx));
            }
            StmtKind::Return(vs) => {
                let es = self.exprs(vs);
                let results = self.ck.procs[self.pid].results.clone();
                let vals: Vec<V> = if es.is_empty() {
                    Vec::new()
                } else if es.len() == 1 && results.len() > 1 {
                    let vs = self.multi(es[0]);
                    vs.into_iter().zip(&results).map(|((v, t), &rt)| self.coerce(v, t, rt)).collect()
                } else {
                    self.vals_list(&es, Some(&results))
                };
                self.finish_return(vals);
            }
            StmtKind::Break(label) | StmtKind::Continue(label) => {
                let is_break = matches!(s.kind, StmtKind::Break(_));
                let t = self
                    .targets
                    .iter()
                    .rev()
                    .find(|t| match label {
                        Some(l) => t.label == Some(l.sym),
                        None => t.unlabeled && (is_break || t.cont.is_some()),
                    })
                    .expect("checked branch target");
                let to = if is_break { t.brk } else { t.cont.unwrap() };
                let depth = t.defer_depth;
                self.run_defers(depth);
                self.ensure_open();
                self.b.terminate(Term::Jump(to));
            }
            StmtKind::Fallthrough => unreachable!("fallthrough is handled by the switch lowering"),
            StmtKind::Block(b) => self.scoped(b.stmts),
            StmtKind::Labeled { label, stmt } => {
                let done = self.b.new_block();
                let depth = self.defers.len();
                self.targets.push(Target { label: Some(label.sym), brk: done, cont: None, unlabeled: false, defer_depth: depth });
                self.stmt(self.st(stmt));
                self.targets.pop();
                self.jump(done);
                self.b.switch_to(done);
            }
            StmtKind::When { cond, then_, else_ } => {
                // No scope of its own (see the checker): defers run with the enclosing block.
                let body = if matches!(self.ck.const_of(cond), Some(ConstVal::Bool(true))) {
                    Some(then_.stmts)
                } else {
                    match else_.map(|e| self.st(e)) {
                        Some(Stmt { kind: StmtKind::Block(b), .. }) => Some(b.stmts),
                        Some(e) => {
                            self.stmt(e);
                            None
                        }
                        None => None,
                    }
                };
                for &st in body.map_or(&[][..], |b| self.ls(b)) {
                    self.stmt(self.st(st));
                }
            }
            StmtKind::BoundsCheck { on, stmt } => {
                // M6.5: `#no_bounds_check` / `#bounds_check` for the statement (and the
                // deferred statements it runs, as upstream).
                let prev = std::mem::replace(&mut self.no_bc, !on || self.ck.no_bounds_check);
                self.stmt(self.st(stmt));
                self.no_bc = prev;
            }
            // Local foreign blocks declare procedures only.
            StmtKind::LocalDecl(_) => {}
            StmtKind::Attributed { stmt, .. } if matches!(self.st(stmt).kind, StmtKind::LocalDecl(_)) => {}
            // Static locals are globals; attributed constants are hints.
            StmtKind::Attributed { stmt, .. } if matches!(self.st(stmt).kind, StmtKind::Const { .. }) => self.stmt(self.st(stmt)),
            StmtKind::Attributed { stmt, .. } if matches!(self.st(stmt).kind, StmtKind::Var { .. }) => {}
            // Run as an ordinary loop (see the checker).
            StmtKind::Unroll(inner, _) => self.stmt(self.st(inner)),
            StmtKind::Using(_) | StmtKind::Attributed { .. } => {
                guard::fail(s.span.lo, "Vili cannot lower this statement yet".into());
            }
        }
    }

    pub(super) fn is_discard(&self, e: &Expr) -> bool {
        matches!(self.strip_ref(e).kind, ExprKind::Ident(_)) && self.ck.ident(self.strip_ref(e).id).is_none()
    }
    pub(super) fn strip_ref<'e>(&self, e: &'e Expr) -> &'e Expr
    where
        'a: 'e,
    {
        match e.kind {
            ExprKind::Paren(x) => self.strip_ref(self.ex(x)),
            _ => e,
        }
    }

    /// Mirrors the official `lb_build_range_interval`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn range_loop(&mut self, label: Option<Name>, var: Option<Name>, index: Option<Name>, lo: &'a Expr, hi: &'a Expr, inclusive: bool, body: Block) {
        let t = self.ty(lo);
        // An endian-specific integer (M7) is iterated natively and stored in its byte order.
        let endian = t.is_endian();
        let mt = if endian { t.native() } else { self.mt(t) };
        let ty = self.sty(t);
        let lov = self.expr(lo);
        let lov = if endian { Self::scalar(self.endian_to_native(t, V::S(lov))) } else { lov };
        let value = self.b.new_local(ty);
        let upper = self.b.new_local(ty);
        self.b.ins_void(InstKind::LocalSet(value, lov));
        // The iteration count of `for v, i in lo..<hi` (M5.5; upstream
        // `lb_build_range_interval`).
        let count = index.map(|_| {
            let c = self.b.new_local(Ty::I64);
            let zero = self.iconst(Ty::I64, 0);
            self.b.ins_void(InstKind::LocalSet(c, zero));
            c
        });
        let head = self.b.new_block();
        let body_b = self.b.new_block();
        let check = self.b.new_block();
        let post = self.b.new_block();
        let done = self.b.new_block();
        self.jump(head);
        self.b.switch_to(head);
        let up = self.expr(hi);
        let up = if endian { Self::scalar(self.endian_to_native(t, V::S(up))) } else { up };
        self.b.ins_void(InstKind::LocalSet(upper, up));
        let cur = self.local_get(value, ty);
        let cc = match (inclusive, mt.signed()) {
            (false, true) => IntCC::Slt,
            (false, false) => IntCC::Ult,
            (true, true) => IntCC::Sle,
            (true, false) => IntCC::Ule,
        };
        let c = self.b.ins(InstKind::Icmp { cc, ty, a: cur, b: up }, Ty::I8);
        self.b.terminate(Term::Br { cond: c, then_: body_b, else_: done });
        self.b.switch_to(body_b);
        self.defers.push(Vec::new());
        if let Some(v) = var
            && let Some((var, vt)) = self.sym_var(&v)
        {
            let cur = self.local_get(value, ty);
            let cur = if endian { self.native_to_endian(t, V::S(cur)) } else { V::S(cur) };
            self.store_place(Place::Var(var), vt, cur);
        }
        if let (Some(i), Some(c)) = (index, count)
            && let Some((var, vt)) = self.sym_var(&i)
        {
            let cur = self.local_get(c, Ty::I64);
            self.store_place(Place::Var(var), vt, V::S(cur));
        }
        let cont = if inclusive { check } else { post };
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(cont), unlabeled: true, defer_depth: depth });
        self.scoped(body.stmts);
        self.targets.pop();
        self.close_scope();
        self.jump(cont);
        // `..=`: stop when the value reached the bound, so the increment cannot wrap.
        self.b.switch_to(check);
        if inclusive {
            let cur = self.local_get(value, ty);
            let up = self.local_get(upper, ty);
            let ne = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty, a: cur, b: up }, Ty::I8);
            self.b.terminate(Term::Br { cond: ne, then_: post, else_: done });
        } else {
            self.b.terminate(Term::Unreachable);
        }
        self.b.switch_to(post);
        let cur = self.local_get(value, ty);
        let one = self.iconst(ty, 1);
        let next = self.b.ins(InstKind::Bin { op: BinOp::Add, ty, a: cur, b: one }, ty);
        self.b.ins_void(InstKind::LocalSet(value, next));
        if let Some(c) = count {
            let cur = self.local_get(c, Ty::I64);
            let one = self.iconst(Ty::I64, 1);
            let next = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: cur, b: one }, Ty::I64);
            self.b.ins_void(InstKind::LocalSet(c, next));
        }
        self.b.terminate(Term::Jump(head));
        self.b.switch_to(done);
    }

    /// `for v, i in x` over an array or a slice (`x` evaluated once; the official
    /// `lb_build_range_indexed`).
    /// `for r, i in s` over the runes of a string (upstream `lb_build_range_string`):
    /// ASCII bytes inline, other runes through `runtime.string_decode_rune`; `i` is the
    /// byte offset of the rune.
    pub(super) fn for_in_string(&mut self, label: Option<Name>, names: &'a [Name], x: &'a Expr, body: Block) {
        // A string, `string16` (UTF-16 code units, M5.5) or a pointer to either, read once.
        let xt = self.ty(x);
        let (via_ptr, st) = match self.base_kind(xt) {
            Some(TypeKind::Pointer(inner)) => (true, inner),
            _ => (false, xt),
        };
        let wide = st.core() == Core::String16;
        let st = if wide { st } else { TypeId::STRING };
        let unit: i32 = if wide { 2 } else { 1 };
        let sp = if via_ptr {
            Self::scalar(self.val(x))
        } else {
            let sv = self.val_as(x, st);
            self.mem_of(sv, st)
        };
        let data = self.load(Ty::Ptr, sp, 0);
        let count = self.load(Ty::I64, sp, 8);
        let (data_l, count_l) = (self.local_of(data), self.local_of(count));
        // `#reverse` (M5, upstream `lb_build_range_string`): from the end, decoding the rune
        // that ends at the offset.
        let reverse = self.ck.reverse_loops.contains(&self.ck.key(x.id.0));
        let z = self.iconst(Ty::I64, 0);
        let off_l = self.local_of(if reverse { count } else { z });
        let rune_t = TypeId::int(IntTy::Rune);
        let rune_l = self.b.new_local(Ty::I32);
        let width_l = self.b.new_local(Ty::I64);
        let idx_l = self.b.new_local(Ty::I64);
        let (head, body_b, ascii, decode, decoded, done) =
            (self.b.new_block(), self.b.new_block(), self.b.new_block(), self.b.new_block(), self.b.new_block(), self.b.new_block());
        self.jump(head);
        self.b.switch_to(head);
        let off = self.local_get(off_l, Ty::I64);
        let c = if reverse {
            let z = self.iconst(Ty::I64, 0);
            self.b.ins(InstKind::Icmp { cc: IntCC::Sgt, ty: Ty::I64, a: off, b: z }, Ty::I8)
        } else {
            let n = self.local_get(count_l, Ty::I64);
            self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: off, b: n }, Ty::I8)
        };
        self.b.terminate(Term::Br { cond: c, then_: body_b, else_: done });
        self.b.switch_to(body_b);
        let off = self.local_get(off_l, Ty::I64);
        let d = self.local_get(data_l, Ty::Ptr);
        let p = self.b.ins(InstKind::PtrAdd { ptr: d, idx: Some(off), scale: unit as u32, off: if reverse { -unit } else { 0 } }, Ty::Ptr);
        let uty = if wide { Ty::I16 } else { Ty::I8 };
        let byte = self.load(uty, p, 0);
        let byte_l = self.local_of(byte);
        // One unit is a whole rune: an ASCII byte, or a UTF-16 unit that is not a surrogate
        // (`unit - 0xD800 >= 0x800` in 16 bits, upstream `lb_build_range_string16`).
        let is_ascii = if wide {
            let base = self.iconst(Ty::I16, 0xD800);
            let so = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I16, a: byte, b: base }, Ty::I16);
            let lim = self.iconst(Ty::I16, 0x800);
            self.b.ins(InstKind::Icmp { cc: IntCC::Uge, ty: Ty::I16, a: so, b: lim }, Ty::I8)
        } else {
            let lim = self.iconst(Ty::I8, 0x80);
            self.b.ins(InstKind::Icmp { cc: IntCC::Ult, ty: Ty::I8, a: byte, b: lim }, Ty::I8)
        };
        self.b.terminate(Term::Br { cond: is_ascii, then_: ascii, else_: decode });
        self.b.switch_to(ascii);
        let byte = self.local_get(byte_l, uty);
        let r = self.b.ins(InstKind::Cast { op: CastOp::Zext, from: uty, to: Ty::I32, a: byte }, Ty::I32);
        self.b.ins_void(InstKind::LocalSet(rune_l, r));
        let one = self.iconst(Ty::I64, 1);
        self.b.ins_void(InstKind::LocalSet(width_l, one));
        self.jump(decoded);
        self.b.switch_to(decode);
        let off = self.local_get(off_l, Ty::I64);
        let d = self.local_get(data_l, Ty::Ptr);
        let s = if reverse {
            self.make_string(d, off)
        } else {
            let p = self.b.ins(InstKind::PtrAdd { ptr: d, idx: Some(off), scale: unit as u32, off: 0 }, Ty::Ptr);
            let n = self.local_get(count_l, Ty::I64);
            let rest = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: n, b: off }, Ty::I64);
            self.make_string(p, rest)
        };
        let decode = match (wide, reverse) {
            (false, false) => "string_decode_rune",
            (false, true) => "string_decode_last_rune",
            (true, false) => "string16_decode_rune",
            (true, true) => "string16_decode_last_rune",
        };
        let pid = *self.ck.runtime_procs.get(decode).expect("checked: runtime string decoder");
        let res = self.call_with(CallKind::Direct(pid), vec![s], vec![st]);
        let r = Self::scalar(res[0].0);
        self.b.ins_void(InstKind::LocalSet(rune_l, r));
        let w = Self::scalar(res[1].0);
        self.b.ins_void(InstKind::LocalSet(width_l, w));
        self.jump(decoded);
        self.b.switch_to(decoded);
        let off = self.local_get(off_l, Ty::I64);
        let w = self.local_get(width_l, Ty::I64);
        if reverse {
            let next = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: off, b: w }, Ty::I64);
            self.b.ins_void(InstKind::LocalSet(off_l, next));
            self.b.ins_void(InstKind::LocalSet(idx_l, next));
        } else {
            self.b.ins_void(InstKind::LocalSet(idx_l, off));
            let next = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: off, b: w }, Ty::I64);
            self.b.ins_void(InstKind::LocalSet(off_l, next));
        }
        self.defers.push(Vec::new());
        if let Some(n0) = names.first()
            && let Some((var, _)) = self.sym_var(n0)
        {
            let r = self.local_get(rune_l, Ty::I32);
            self.store_place(Place::Var(var), rune_t, V::S(r));
        }
        if let Some(n1) = names.get(1)
            && let Some((var, _)) = self.sym_var(n1)
        {
            let i = self.local_get(idx_l, Ty::I64);
            self.store_place(Place::Var(var), TypeId::int(IntTy::Int), V::S(i));
        }
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(head), unlabeled: true, defer_depth: depth });
        self.scoped(body.stmts);
        self.targets.pop();
        self.close_scope();
        self.jump(head);
        self.b.switch_to(done);
    }

    /// `for e in s` over a bit_set (M5), as upstream: the set is read once and masked to its
    /// range; each iteration takes the lowest remaining member (`count_trailing_zeros` plus
    /// the lower bound) and clears it. The set is kept as two 64-bit words, the second
    /// zero for sets of at most 64 bits.
    pub(super) fn for_in_bit_set(&mut self, label: Option<Name>, names: &'a [Name], x: &'a Expr, body: Block) {
        let t = self.ty(x);
        if self.agg(t) && self.size(t) != 16 {
            return self.for_in_wide_bit_set(label, names, x, body);
        }
        let Some(TypeKind::BitSet { elem, lo, hi, .. }) = self.base_kind(t) else { unreachable!("checked bit_set") };
        let v = self.val(x);
        let (w0, w1) = if self.agg(t) {
            let p = self.mem_of(v, t);
            (self.load(Ty::I64, p, 0), self.load(Ty::I64, p, 8))
        } else {
            let w = self.widen_i64(t, Self::scalar(v));
            (w, self.iconst(Ty::I64, 0))
        };
        let nbits = (hi - lo + 1) as u32;
        let m0 = if nbits >= 64 { u64::MAX } else { (1u64 << nbits) - 1 };
        let m1 = if nbits >= 128 {
            u64::MAX
        } else if nbits > 64 {
            (1u64 << (nbits - 64)) - 1
        } else {
            0
        };
        let bin = |s: &mut Self, op: BinOp, a: ValueId, b: ValueId| s.b.ins(InstKind::Bin { op, ty: Ty::I64, a, b }, Ty::I64);
        let (m0, m1) = (self.iconst(Ty::I64, m0), self.iconst(Ty::I64, m1));
        let (w0, w1) = (bin(self, BinOp::And, w0, m0), bin(self, BinOp::And, w1, m1));
        let (l0, l1) = (self.local_of(w0), self.local_of(w1));
        let (head, body_b, done) = (self.b.new_block(), self.b.new_block(), self.b.new_block());
        self.jump(head);
        self.b.switch_to(head);
        let (w0, w1) = (self.local_get(l0, Ty::I64), self.local_get(l1, Ty::I64));
        let any = bin(self, BinOp::Or, w0, w1);
        let z = self.iconst(Ty::I64, 0);
        let c = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::I64, a: any, b: z }, Ty::I8);
        self.b.terminate(Term::Br { cond: c, then_: body_b, else_: done });
        self.b.switch_to(body_b);
        let (w0, w1) = (self.local_get(l0, Ty::I64), self.local_get(l1, Ty::I64));
        // k = ctz(w0) + (w0 == 0 ? ctz(w1) : 0) (a zero word counts 64).
        let c0 = self.b.ins(InstKind::Un { op: UnOp::Ctz, ty: Ty::I64, a: w0 }, Ty::I64);
        let c1 = self.b.ins(InstKind::Un { op: UnOp::Ctz, ty: Ty::I64, a: w1 }, Ty::I64);
        let z = self.iconst(Ty::I64, 0);
        let is0 = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: w0, b: z }, Ty::I8);
        let is0 = self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: is0 }, Ty::I64);
        let zmask = bin(self, BinOp::Sub, z, is0);
        let hi_part = bin(self, BinOp::And, c1, zmask);
        let k = bin(self, BinOp::Add, c0, hi_part);
        // Clear the member: w0 &= w0 - 1; w1 &= (w1 - 1) | ~zmask.
        let one = self.iconst(Ty::I64, 1);
        let d0 = bin(self, BinOp::Sub, w0, one);
        let n0 = bin(self, BinOp::And, w0, d0);
        let d1 = bin(self, BinOp::Sub, w1, one);
        let keep = self.b.ins(InstKind::Un { op: UnOp::Not, ty: Ty::I64, a: zmask }, Ty::I64);
        let d1 = bin(self, BinOp::Or, d1, keep);
        let n1 = bin(self, BinOp::And, w1, d1);
        self.b.ins_void(InstKind::LocalSet(l0, n0));
        self.b.ins_void(InstKind::LocalSet(l1, n1));
        let lov = self.iconst(Ty::I64, lo as u64);
        let val = bin(self, BinOp::Add, k, lov);
        self.defers.push(Vec::new());
        if let Some(n0) = names.first()
            && let Some((var, _)) = self.sym_var(n0)
        {
            let em = self.mt(elem);
            let ev = self.convert(TypeId::int(IntTy::Int), em, val);
            self.store_place(Place::Var(var), elem, V::S(ev));
        }
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(head), unlabeled: true, defer_depth: depth });
        self.scoped(body.stmts);
        self.targets.pop();
        self.close_scope();
        self.jump(head);
        self.b.switch_to(done);
    }

    /// `for e, i in Enum` (M7): the enum's field values in declaration order, read from a
    /// constant table of `i64`s (upstream `lb_build_range_enum` reads them from the type
    /// info's `values`), the index counting from 0.
    fn for_in_enum(&mut self, label: Option<Name>, names: &'a [Name], x: &'a Expr, body: Block) {
        let t = self.ty(x);
        let Some(TypeKind::Enum(e)) = self.base_kind(t) else { unreachable!("checked enum") };
        let n = e.fields.len() as u64;
        let mut init: Vec<u8> = e.fields.iter().flat_map(|&(_, v)| (v as i64).to_le_bytes()).collect();
        // An enum without fields gets one unused entry: the body is never entered, but it is
        // still lowered (M7 maintainability review: `for e in Empty` was an internal error).
        if init.is_empty() {
            init = vec![0; 8];
        }
        let tab = self.new_static("enum_values", init, Vec::new());
        let z = self.iconst(Ty::I64, 0);
        let il = self.local_of(z);
        let (head, body_b, done) = (self.b.new_block(), self.b.new_block(), self.b.new_block());
        self.jump(head);
        self.b.switch_to(head);
        let i = self.local_get(il, Ty::I64);
        let nn = self.iconst(Ty::I64, n);
        let c = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: i, b: nn }, Ty::I8);
        self.b.terminate(Term::Br { cond: c, then_: body_b, else_: done });
        self.b.switch_to(body_b);
        let i = self.local_get(il, Ty::I64);
        let one = self.iconst(Ty::I64, 1);
        let i1 = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: i, b: one }, Ty::I64);
        self.b.ins_void(InstKind::LocalSet(il, i1));
        self.defers.push(Vec::new());
        if let Some(n0) = names.first()
            && let Some((var, _)) = self.sym_var(n0)
        {
            let base = self.b.ins(InstKind::StaticAddr(tab), Ty::Ptr);
            let p = self.b.ins(InstKind::PtrAdd { ptr: base, idx: Some(i), scale: 8, off: 0 }, Ty::Ptr);
            let raw = self.load(Ty::I64, p, 0);
            let em = self.mt(t);
            let v = self.convert(TypeId::int(IntTy::I64), em, raw);
            self.store_place(Place::Var(var), t, V::S(v));
        }
        if let Some(n1) = names.get(1)
            && let Some((var, _)) = self.sym_var(n1)
        {
            self.store_place(Place::Var(var), TypeId::int(IntTy::Int), V::S(i));
        }
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(head), unlabeled: true, defer_depth: depth });
        self.scoped(body.stmts);
        self.targets.pop();
        self.close_scope();
        self.jump(head);
        self.b.switch_to(done);
    }

    /// `for a, b in next(&it)` (M5): call, stop when the last result is false, else bind the
    /// other results and run the body (upstream `lb_build_range_tuple`).
    pub(super) fn for_in_iter(&mut self, label: Option<Name>, names: &'a [Name], x: &'a Expr, body: Block) {
        let (head, body_b, done) = (self.b.new_block(), self.b.new_block(), self.b.new_block());
        self.jump(head);
        self.b.switch_to(head);
        let vals = self.multi(x);
        let (ok, _) = *vals.last().expect("a tuple");
        let kept = self.keep(&vals[..vals.len() - 1]);
        let tys: Vec<TypeId> = vals.iter().map(|v| v.1).collect();
        let c = Self::scalar(ok);
        self.b.terminate(Term::Br { cond: c, then_: body_b, else_: done });
        self.b.switch_to(body_b);
        self.defers.push(Vec::new());
        for ((n, k), &t) in names.iter().zip(kept).zip(&tys) {
            let v = self.restore(k);
            if let Some((var, _)) = self.sym_var(n) {
                self.store_place(Place::Var(var), t, v);
            }
        }
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(head), unlabeled: true, defer_depth: depth });
        self.scoped(body.stmts);
        self.targets.pop();
        self.close_scope();
        self.jump(head);
        self.b.switch_to(done);
    }

    pub(super) fn for_in(&mut self, label: Option<Name>, names: &'a [Name], (by_ref, second_ref): (bool, bool), x: &'a Expr, body: Block) {
        if self.ck.iter_calls.contains(&self.ck.key(x.id.0)) {
            return self.for_in_iter(label, names, x, body);
        }
        if self.ck.enum_iters.contains(&self.ck.key(x.id.0)) {
            return self.for_in_enum(label, names, x, body);
        }
        let xt = self.ty(x);
        if xt.core() == Core::BitSet {
            return self.for_in_bit_set(label, names, x, body);
        }
        let str_t = match self.base_kind(xt) {
            Some(TypeKind::Pointer(inner)) => inner,
            _ => xt,
        };
        if matches!(str_t.core(), Core::String | Core::UntypedString | Core::String16) {
            return self.for_in_string(label, names, x, body);
        }
        let mt = match self.base_kind(xt) {
            Some(TypeKind::Pointer(inner)) => inner,
            _ => xt,
        };
        if mt.core() == Core::Map {
            return self.for_in_map(label, names, second_ref, x, body);
        }
        if self.soa_info(mt).is_some() {
            return self.for_in_soa(label, names, by_ref, x, body);
        }
        // The lanes of an `#soa` element of an array type, in place (M7.5): each read when
        // its iteration starts, as for an ordinary array.
        if xt.core() == Core::SoaPointer || self.is_soa_elem(x) {
            return self.for_in_soa_lanes(label, names, by_ref, x, body);
        }
        // A pointer to an array or a slice is iterated through.
        let (xt, via_ptr) = match self.base_kind(xt) {
            Some(TypeKind::Pointer(inner)) => (inner, true),
            _ => (xt, false),
        };
        // An enumerated array's index variable is its enum: `min + i` (M5.5).
        let mut enum_index = None;
        // `[dynamic; N]T` (M7): the offset of its inline `len`.
        let mut fixed_len = None;
        let (elem, len_const, dynamic) = match self.base_kind(xt) {
            Some(TypeKind::FixedDynArray { cap, elem }) => {
                fixed_len = Some(self.fixed_len_at(cap, elem) as u32);
                (elem, None, true)
            }
            Some(TypeKind::Array { elem, len }) => (elem, Some(len), false),
            Some(TypeKind::EnumArray { elem, index, min, len, .. }) => {
                enum_index = Some((index, min));
                (elem, Some(len), false)
            }
            Some(TypeKind::Slice(elem)) => (elem, None, false),
            Some(TypeKind::DynArray(elem)) => (elem, None, true),
            _ => unreachable!("checked for-in operand"),
        };
        let esize = self.size(elem);
        let xp = if via_ptr {
            self.expr(x)
        } else if dynamic && !self.ck.dyn_array_values.contains(&self.ck.key(x.id.0)) {
            self.addr_of_place(x)
        } else {
            let xv = self.val(x);
            self.mem_of(xv, xt)
        };
        let len_off = fixed_len.unwrap_or(8);
        let (base, n) = match len_const {
            Some(n) => (xp, self.iconst(Ty::I64, n)),
            None if fixed_len.is_some() => (xp, self.load(Ty::I64, xp, len_off)),
            None => (self.load(Ty::Ptr, xp, 0), self.load(Ty::I64, xp, 8)),
        };
        // A dynamic array is iterated in place: its length and data are read again on
        // every iteration (upstream `lb_build_range_indexed` with a count pointer), so a
        // loop body that appends or removes sees the change. A slice behind a pointer
        // re-reads its length the same way.
        let live = (dynamic || via_ptr && len_const.is_none()).then(|| self.local_of(xp));
        let base_l = self.local_of(base);
        let len_l = self.local_of(n);
        // `#reverse` (M5, upstream `lb_build_range_indexed`): the index starts at the length,
        // read once, and is decremented before each iteration until it is negative.
        let reverse = self.ck.reverse_loops.contains(&self.ck.key(x.id.0));
        let z = self.iconst(Ty::I64, 0);
        let idx = self.local_of(if reverse { n } else { z });
        let head = self.b.new_block();
        let body_b = self.b.new_block();
        let post = self.b.new_block();
        let done = self.b.new_block();
        self.jump(head);
        self.b.switch_to(head);
        if reverse {
            let i = self.local_get(idx, Ty::I64);
            let one = self.iconst(Ty::I64, 1);
            let i1 = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: i, b: one }, Ty::I64);
            self.b.ins_void(InstKind::LocalSet(idx, i1));
            let z = self.iconst(Ty::I64, 0);
            let c = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: i1, b: z }, Ty::I8);
            self.b.terminate(Term::Br { cond: c, then_: done, else_: body_b });
        } else {
            let i = self.local_get(idx, Ty::I64);
            let n = match live {
                Some(l) => {
                    let p = self.local_get(l, Ty::Ptr);
                    self.load(Ty::I64, p, len_off)
                }
                None => self.local_get(len_l, Ty::I64),
            };
            let c = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: i, b: n }, Ty::I8);
            self.b.terminate(Term::Br { cond: c, then_: body_b, else_: done });
        }
        self.b.switch_to(body_b);
        self.defers.push(Vec::new());
        let i = self.local_get(idx, Ty::I64);
        let base = match live {
            Some(l) if dynamic && fixed_len.is_none() => {
                let p = self.local_get(l, Ty::Ptr);
                self.load(Ty::Ptr, p, 0)
            }
            _ => self.local_get(base_l, Ty::Ptr),
        };
        let ep = self.b.ins(InstKind::PtrAdd { ptr: base, idx: Some(i), scale: esize, off: 0 }, Ty::Ptr);
        if let Some(n0) = names.first()
            && let Some((sid, _)) = self.decl_sym(n0)
        {
            if by_ref {
                let l = self.local_of(ep);
                self.vars.insert(sid, Var::Ind(l));
            } else {
                let var = self.new_var(sid, elem);
                let v = self.load_mem(ep, elem);
                self.store_place(Place::Var(var), elem, v);
            }
        }
        if let Some(n1) = names.get(1)
            && let Some((var, _)) = self.sym_var(n1)
        {
            let i = self.local_get(idx, Ty::I64);
            match enum_index {
                Some((et, min)) => {
                    let m = self.iconst(Ty::I64, min as i64 as u64);
                    let v = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: i, b: m }, Ty::I64);
                    let ety = self.sty(et);
                    let v = self.resize_int(v, Ty::I64, ety);
                    self.store_place(Place::Var(var), et, V::S(v));
                }
                None => self.store_place(Place::Var(var), TypeId::int(IntTy::Int), V::S(i)),
            }
        }
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(post), unlabeled: true, defer_depth: depth });
        self.scoped(body.stmts);
        self.targets.pop();
        self.close_scope();
        self.jump(post);
        self.b.switch_to(post);
        if !reverse {
            let i = self.local_get(idx, Ty::I64);
            let one = self.iconst(Ty::I64, 1);
            let i1 = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: i, b: one }, Ty::I64);
            self.b.ins_void(InstKind::LocalSet(idx, i1));
        }
        self.b.terminate(Term::Jump(head));
        self.b.switch_to(done);
    }

    pub(super) fn switch(&mut self, label: Option<Name>, tag: Option<&'a Expr>, clauses: &'a [CaseClause]) {
        // An endian-specific tag (M7) is compared natively.
        let endian = tag.is_some_and(|t| self.ty(t).is_endian());
        let tag_info = tag.map(|t| {
            let ty = self.ty(t);
            let v = self.val(t);
            let (v, ty) = if endian { (self.endian_to_native(ty, v), ty.native()) } else { (v, ty) };
            (ty, self.keep(&[(v, ty)])[0])
        });
        let tag_ty = tag.map(|t| self.ty(t));
        let bodies: Vec<BlockId> = clauses.iter().map(|_| self.b.new_block()).collect();
        let done = self.b.new_block();
        let default = clauses.iter().position(|c| c.items.is_empty());
        for (ci, cl) in clauses.iter().enumerate() {
            for &item in self.ls(cl.items) {
                let next = self.b.new_block();
                let cond = match (item, tag_info) {
                    (CaseItem::Single(e), None) => self.expr(self.ex(e)),
                    (CaseItem::Single(e), Some((t, kept))) => {
                        let v = match tag_ty {
                            Some(et) if endian => {
                                let v = self.val_as(self.ex(e), et);
                                self.endian_to_native(et, v)
                            }
                            _ => self.val_as(self.ex(e), t),
                        };
                        let tv = self.restore(kept);
                        self.compare_v(BinaryOp::Eq, t, tv, v)
                    }
                    (CaseItem::Range { lo, hi, inclusive }, Some((t, kept))) => {
                        // lo <= tag && tag < hi (or <= hi); both bounds are evaluated.
                        let mut bounds = self.eval_list(&[self.ex(lo), self.ex(hi)]);
                        if let Some(et) = tag_ty.filter(|_| endian) {
                            for b in bounds.iter_mut() {
                                *b = Self::scalar(self.endian_to_native(et, V::S(*b)));
                            }
                        }
                        let tv = Self::scalar(self.restore(kept));
                        let mt = self.mt(t);
                        let c1 = self.compare(BinaryOp::LtEq, mt, bounds[0], tv);
                        let c2 = self.compare(if inclusive { BinaryOp::LtEq } else { BinaryOp::Lt }, mt, tv, bounds[1]);
                        self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: c1, b: c2 }, Ty::I8)
                    }
                    (CaseItem::Range { .. }, None) => unreachable!("checked"),
                };
                self.b.terminate(Term::Br { cond, then_: bodies[ci], else_: next });
                self.b.switch_to(next);
            }
        }
        self.jump(default.map_or(done, |d| bodies[d]));
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: None, unlabeled: true, defer_depth: depth });
        for (ci, cl) in clauses.iter().enumerate() {
            self.b.switch_to(bodies[ci]);
            let body = self.ls(cl.body);
            let falls = matches!(body.last().map(|&s| self.st(s).kind), Some(StmtKind::Fallthrough));
            let n = if falls { body.len() - 1 } else { body.len() };
            self.defers.push(Vec::new());
            for &st in &body[..n] {
                self.stmt(self.st(st));
            }
            self.close_scope();
            // `fallthrough` in the last clause leaves the switch (accepted upstream).
            let to = if falls { bodies.get(ci + 1).copied().unwrap_or(done) } else { done };
            self.jump(to);
        }
        self.targets.pop();
        self.b.switch_to(done);
    }
}
