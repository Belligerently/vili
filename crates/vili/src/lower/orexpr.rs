//! Lowering of `or_return`, `or_else`, `or_break` and `or_continue` (M4), as upstream
//! `lb_emit_or_return`/`lb_emit_or_else`: the last value "has a value" when it is `true`
//! (booleans) or `nil` (everything else); otherwise control leaves (`or_return` stores it in
//! the last named result, or returns it as the only result) or takes the alternative.

use super::*;

impl<'a> Lower<'a> {
    /// Is `v` (of type `t`) nil? An `I8` 0 or 1.
    pub(super) fn is_nil(&mut self, v: V, t: TypeId) -> ValueId {
        match t.core() {
            Core::Union => {
                let p = self.mem_of(v, t);
                let tag = self.read_tag(t, p);
                let z = self.iconst(Ty::I64, 0);
                self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: tag, b: z }, Ty::I8)
            }
            Core::Slice | Core::DynArray | Core::Map | Core::Any => {
                let p = self.mem_of(v, t);
                let d = self.load(Ty::Ptr, p, 0);
                let z = self.iconst(Ty::Ptr, 0);
                self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::Ptr, a: d, b: z }, Ty::I8)
            }
            _ => {
                let ty = self.sty(t);
                let x = Self::scalar(v);
                let z = self.iconst(ty, 0);
                self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty, a: x, b: z }, Ty::I8)
            }
        }
    }

    /// Does the last value of an `or_*` operand let the expression continue?
    fn or_has_value(&mut self, v: V, t: TypeId) -> ValueId {
        if t.is_boolean() {
            let ty = self.sty(t);
            let x = Self::scalar(v);
            let z = self.iconst(ty, 0);
            return self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty, a: x, b: z }, Ty::I8);
        }
        self.is_nil(v, t)
    }

    /// Evaluate an `or_*` operand: the kept leading values, the kept last value and the
    /// continue condition (evaluated in the current block).
    fn or_operand(&mut self, x: &'a Expr) -> (Vec<(Kept, TypeId)>, (Kept, TypeId), ValueId) {
        let inner = self.strip(x);
        let mut vals = match inner.kind {
            ExprKind::Call { .. } | ExprKind::TypeAssert { .. } | ExprKind::MaybeUnwrap(_) => self.multi(x),
            ExprKind::Index { .. } | ExprKind::AddrOf(_) if self.ck.ok_asserts.contains(&self.ck.key(inner.id.0)) => self.multi(x),
            _ => {
                let t = self.ty(x);
                vec![(self.val(x), t)]
            }
        };
        let (rv, rt) = vals.pop().expect("an n-valued operand");
        let cond = self.or_has_value(rv, rt);
        let cl = self.local_of(cond);
        let kept_l = self.keep(&vals);
        let kept_r = self.keep(&[(rv, rt)]).pop().unwrap();
        let cond = self.local_get(cl, Ty::I8);
        (kept_l.into_iter().zip(vals.iter().map(|v| v.1)).collect(), (kept_r, rt), cond)
    }

    fn or_continue_values(&mut self, lhs: Vec<(Kept, TypeId)>) -> Vec<(V, TypeId)> {
        lhs.into_iter().map(|(k, t)| (self.restore(k), t)).collect()
    }

    pub(super) fn or_return(&mut self, x: &'a Expr) -> Vec<(V, TypeId)> {
        let (lhs, (rk, rt), cond) = self.or_operand(x);
        let (ret, cont) = (self.b.new_block(), self.b.new_block());
        self.b.terminate(Term::Br { cond, then_: cont, else_: ret });
        self.b.switch_to(ret);
        let p = &self.ck.procs[self.pid];
        let (end, rsym) = (*p.results.last().expect("checked results"), p.result_syms.last().copied());
        let rv = self.restore(rk);
        let rv = self.or_end_value(rv, rt, end);
        if let Some(s) = rsym {
            let var = self.var_of(s);
            self.store_place(Place::Var(var), end, rv);
            self.finish_return(Vec::new());
        } else {
            self.finish_return(vec![rv]);
        }
        self.b.switch_to(cont);
        self.or_continue_values(lhs)
    }

    /// The last value converted to the procedure's last result type.
    fn or_end_value(&mut self, v: V, from: TypeId, to: TypeId) -> V {
        if from.is_boolean() && to.is_boolean() {
            let (f, t) = (self.sty(from), self.sty(to));
            let x = Self::scalar(v);
            if f == t {
                return V::S(x);
            }
            let op = if t.bits() > f.bits() { CastOp::Zext } else { CastOp::Trunc };
            return V::S(self.b.ins(InstKind::Cast { op, from: f, to: t, a: x }, t));
        }
        self.coerce(v, from, to)
    }

    pub(super) fn or_else(&mut self, x: &'a Expr, y: &'a Expr, t: TypeId) -> V {
        let (mut lhs, _, cond) = self.or_operand(x);
        let (lk, lt) = lhs.pop().expect("one value");
        let s = self.temp(t);
        let (yes, no, done) = (self.b.new_block(), self.b.new_block(), self.b.new_block());
        self.b.terminate(Term::Br { cond, then_: yes, else_: no });
        self.b.switch_to(yes);
        let v = self.restore(lk);
        let v = self.coerce(v, lt, t);
        let d = self.slot_addr(s);
        self.store_mem(d, t, v);
        self.b.terminate(Term::Jump(done));
        self.b.switch_to(no);
        if self.ty(y) == TypeId::INVALID {
            // A diverging right operand (checked: `panic(...)`, a `-> !` call) gives no
            // value and ends the block (M7).
            let _ = self.val_any(y);
            if self.b.is_open() {
                self.b.terminate(Term::Unreachable);
            }
        } else {
            let yv = self.val_as(y, t);
            if self.b.is_open() {
                let d = self.slot_addr(s);
                self.store_mem(d, t, yv);
                self.b.terminate(Term::Jump(done));
            }
        }
        self.b.switch_to(done);
        let d = self.slot_addr(s);
        self.load_mem(d, t)
    }

    /// `or_else` of an expression with several values before its last (M7): the values, or
    /// those of `y` (an expression of the same types, or a diverging call).
    pub(super) fn or_else_multi(&mut self, x: &'a Expr, y: &'a Expr) -> Vec<(V, TypeId)> {
        let (lhs, _, cond) = self.or_operand(x);
        let slots: Vec<(SlotId, TypeId)> = lhs.iter().map(|&(_, t)| (self.temp(t), t)).collect();
        let (yes, no, done) = (self.b.new_block(), self.b.new_block(), self.b.new_block());
        self.b.terminate(Term::Br { cond, then_: yes, else_: no });
        self.b.switch_to(yes);
        for ((k, _), &(s, t)) in lhs.into_iter().zip(&slots) {
            let v = self.restore(k);
            let d = self.slot_addr(s);
            self.store_mem(d, t, v);
        }
        self.b.terminate(Term::Jump(done));
        self.b.switch_to(no);
        let ys = self.strip(y);
        let diverging = match self.ck.call(ys.id) {
            Some(CallTarget::Proc(p)) => self.ck.procs[p].diverging,
            Some(CallTarget::Builtin(Builtin::Intr(crate::check::intrinsics::Intr::Trap))) => true,
            _ => false,
        };
        if diverging {
            let _ = self.val_any(y);
            if self.b.is_open() {
                self.b.terminate(Term::Unreachable);
            }
        } else {
            let vs = self.multi(y);
            if self.b.is_open() {
                // Each value is kept across the stores (a store may need a fresh block).
                let mut conv = Vec::with_capacity(vs.len());
                for ((v, vt), &(_, t)) in vs.into_iter().zip(&slots) {
                    conv.push((self.coerce(v, vt, t), t));
                }
                let kept = self.keep(&conv);
                for (k, &(s, t)) in kept.into_iter().zip(&slots) {
                    let v = self.restore(k);
                    let d = self.slot_addr(s);
                    self.store_mem(d, t, v);
                }
                self.b.terminate(Term::Jump(done));
            }
        }
        self.b.switch_to(done);
        slots
            .into_iter()
            .map(|(s, t)| {
                let d = self.slot_addr(s);
                (self.load_mem(d, t), t)
            })
            .collect()
    }

    pub(super) fn or_branch(&mut self, x: &'a Expr, is_continue: bool, label: Option<Name>) -> Vec<(V, TypeId)> {
        let (lhs, _, cond) = self.or_operand(x);
        let t = self
            .targets
            .iter()
            .rev()
            .find(|t| match label {
                Some(l) => t.label == Some(l.sym),
                None => t.unlabeled && (!is_continue || t.cont.is_some()),
            })
            .expect("checked branch target");
        let to = if is_continue { t.cont.expect("checked loop") } else { t.brk };
        let depth = t.defer_depth;
        let (leave, cont) = (self.b.new_block(), self.b.new_block());
        self.b.terminate(Term::Br { cond, then_: cont, else_: leave });
        self.b.switch_to(leave);
        self.run_defers(depth);
        self.ensure_open();
        self.b.terminate(Term::Jump(to));
        self.b.switch_to(cont);
        self.or_continue_values(lhs)
    }
}
