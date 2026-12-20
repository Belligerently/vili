//! `or_return`, `or_else`, `or_break` and `or_continue` (M4), following upstream
//! `check_or_return_expr`/`check_or_else_expr`/`check_or_branch_expr`: the operand is an
//! n-valued expression (a call, or the optional-ok type assertion `u.(T)`) whose last value
//! is a boolean or a type that can be compared against `nil`; the other values are the
//! result.

use super::*;

impl<'a> Checker<'a> {
    /// Can values of `t` be compared against `nil` (upstream `type_has_nil`)?
    pub(super) fn type_has_nil(&self, t: TypeId) -> bool {
        match t.core() {
            Core::Rawptr | Core::Any | Core::Cstring | Core::Cstring16 | Core::Typeid => true,
            Core::Enum | Core::BitSet | Core::Slice | Core::Proc | Core::Pointer | Core::MultiPointer | Core::DynArray | Core::Map => true,
            Core::Union => !matches!(self.base_kind(t), Some(crate::types::TypeKind::Union(u)) if u.no_nil),
            _ => false,
        }
    }

    /// The (values, last) types of the operand of an `or_*` expression.
    fn or_split(&mut self, x: &'a Expr, name: &str, hint: Option<TypeId>) -> PResult<(Vec<TypeId>, TypeId)> {
        let inner = strip_parens(self.file, x);
        let op = self.expr(x, hint)?;
        let (lhs, rhs) = if matches!(inner.kind, ExprKind::TypeAssert { .. } | ExprKind::MaybeUnwrap(_))
            || self.is_map_index(inner)
            || self.is_two_value_addr_of(inner)
        {
            self.out.ok_asserts.insert(self.out.key(inner.id.0));
            (vec![op.ty], TypeId::BOOL)
        } else {
            if let Some(ts) = self.optional_results(inner) {
                return self.or_check_right(x, name, (vec![ts[0]], ts[1]));
            }
            match op.kind {
                OpKind::Tuple(ts) => (ts[..ts.len() - 1].to_vec(), ts[ts.len() - 1]),
                // A single value is the last value (upstream `check_promote_optional_ok`).
                OpKind::Value => (Vec::new(), op.ty),
                _ => {
                    return err(
                        at(x.span),
                        Category::TypeMismatch,
                        format!(
                            "'{name}' expects an \"optional ok\" like value, or an n-valued expression where the last value is either a boolean or can be compared against 'nil'"
                        ),
                    );
                }
            }
        };
        self.or_check_right(x, name, (lhs, rhs))
    }

    fn or_check_right(&self, x: &Expr, name: &str, (lhs, rhs): (Vec<TypeId>, TypeId)) -> PResult<(Vec<TypeId>, TypeId)> {
        if !rhs.is_boolean() && !self.type_has_nil(rhs) {
            return err(
                at(x.span),
                Category::TypeMismatch,
                format!(
                    "'{name}' expects an \"optional ok\" like value, or an n-valued expression where the last value is either a boolean or can be compared against 'nil', got {}",
                    self.tname(rhs)
                ),
            );
        }
        Ok((lhs, rhs))
    }

    fn or_result(lhs: Vec<TypeId>) -> Operand {
        match lhs.len() {
            0 => Operand { ty: TypeId::INVALID, val: None, kind: OpKind::NoValue, addr: false },
            1 => Operand::value(lhs[0], None),
            _ => Operand { ty: TypeId::INVALID, val: None, kind: OpKind::Tuple(lhs.into()), addr: false },
        }
    }

    pub(super) fn or_return(&mut self, e: &Expr, x: ExprId, hint: Option<TypeId>) -> PResult<Operand> {
        let (lhs, rhs) = self.or_split(self.ex(x), "or_return", hint)?;
        let Some(pid) = self.cur_proc else {
            return err(at(e.span), Category::InvalidOp, "'or_return' can only be used within a procedure");
        };
        let p = &self.out.procs[pid];
        let Some(&end) = p.results.last() else {
            return err(at(e.span), Category::InvalidOp, "'or_return' requires the current procedure to have at least one return value");
        };
        let nres = p.results.len();
        let named = p.result_names.iter().any(|n| !self.nm(n).is_empty());
        if nres > 1 && !named {
            return err(
                at(e.span),
                Category::InvalidOp,
                "'or_return' within a procedure with more than 1 return value requires that the return values are named, allowing for early return",
            );
        }
        let base = |s: &Self, t: TypeId| s.out.tt.base(t).unwrap_or(t);
        // Upstream: `check_is_assignable_to` (M5: an `Allocator_Error` returned as an
        // `os.Error` union).
        let ok = rhs == end
            || (rhs.is_boolean() && end.is_boolean())
            || base(self, rhs) == base(self, end) && !matches!(rhs.core(), Core::Union)
            || self.implicitly(rhs, end);
        if !ok {
            return err(
                at(e.span),
                Category::TypeMismatch,
                format!("Cannot assign end value of type '{}' to '{}' in 'or_return'", self.tname(rhs), self.tname(end)),
            );
        }
        Ok(Self::or_result(lhs))
    }

    pub(super) fn or_else(&mut self, e: &Expr, x: ExprId, y: ExprId, hint: Option<TypeId>) -> PResult<Operand> {
        let mark = self.deferred_calls.len();
        let r = self.or_else_inner(e, x, y, hint)?;
        self.no_deferred_call(mark, self.ex(y), "on the right-hand side of 'or_else'")?;
        Ok(r)
    }

    fn or_else_inner(&mut self, e: &Expr, x: ExprId, y: ExprId, hint: Option<TypeId>) -> PResult<Operand> {
        let xe = self.ex(x);
        if matches!(xe.kind, ExprKind::Directive { name, .. } if self.nm(&name) == "load") {
            return self.load_or_else(e, xe, y, hint);
        }
        let (lhs, _) = self.or_split(self.ex(x), "or_else", hint)?;
        if lhs.len() > 1 {
            // Several values (upstream `check_or_else_expr` with a tuple `left_type`, M7):
            // the default is an expression of exactly those values, or diverges.
            let ye = self.ex(y);
            let yo = self.expr(ye, None)?;
            if !(matches!(yo.kind, OpKind::NoValue) && self.is_diverging(ye)) {
                let OpKind::Tuple(ys) = &yo.kind else {
                    return err(at(ye.span), Category::TypeMismatch, format!("Found a single value where a {}-valued expression was expected", lhs.len()));
                };
                if ys.len() != lhs.len() || ys.iter().zip(&lhs).any(|(&a, &b)| !self.out.tt.identical(a, b)) {
                    let show = |c: &Self, ts: &[TypeId]| ts.iter().map(|&t| c.tname(t)).collect::<Vec<_>>().join(", ");
                    return err(at(ye.span), Category::TypeMismatch, format!("Mismatched types, expected ({}), got ({})", show(self, &lhs), show(self, ys)));
                }
            }
            return Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::Tuple(lhs.into()), addr: false });
        }
        if lhs.len() != 1 {
            return err(at(e.span), Category::TypeMismatch, "'or_else' expects an expression with exactly two values");
        }
        let t = lhs[0];
        let ye = self.ex(y);
        let yo = self.expr(ye, Some(t))?;
        // A diverging call (`panic(...)`, a `-> !` procedure) gives no value and is allowed
        // (upstream: `Addressing_NoValue` and `is_diverging_expr`; M7, this was inverted).
        if !(matches!(yo.kind, OpKind::NoValue) && self.is_diverging(ye)) {
            self.expect_value_for(ye, &yo, t)?;
            self.convert(ye, &yo, t, "or_else")?;
        }
        Ok(Operand::value(t, None))
    }

    /// Does `e` never return (a call of a diverging procedure)?
    pub(super) fn is_diverging(&mut self, e: &Expr) -> bool {
        let e = strip_parens(self.file, e);
        let d = match self.out.call(e.id) {
            Some(CallTarget::Proc(p)) => self.out.procs[p].diverging,
            Some(CallTarget::Builtin(Builtin::Intr(super::intrinsics::Intr::Trap))) => true,
            _ => false,
        };
        // Lowering reads the checker's answer instead of deriving it again (M7.5, MR-13).
        if d {
            self.out.diverging_exprs.insert(self.out.key(e.id.0));
        }
        d
    }

    pub(super) fn or_branch(&mut self, e: &Expr, x: ExprId, is_continue: bool, label: Option<Name>) -> PResult<Operand> {
        let name = if is_continue { "or_continue" } else { "or_break" };
        let (lhs, _) = self.or_split(self.ex(x), name, None)?;
        let found = self.breakables.iter().rev().any(|b| match label {
            Some(l) => b.label == Some(l.sym) && (!is_continue || b.kind == BreakKind::Loop),
            None if is_continue => b.kind == BreakKind::Loop,
            None => b.kind != BreakKind::Block,
        });
        if !found {
            return err(at(e.span), Category::InvalidOp, format!("'{name}' is not within a loop or labelled statement"));
        }
        if !is_continue {
            self.or_breaks.push(e.span.lo);
        }
        Ok(Self::or_result(lhs))
    }
}
