//! Expressions: typing of operands, untyped-constant unification, binary/unary operators
//! and shifts.

use super::*;

impl<'a> Checker<'a> {
    /// The operand an identifier (or a package member `pkg.name`) denotes.
    pub(super) fn sym_operand(&mut self, e: &Expr, s: SymId, name: &str) -> PResult<Operand> {
        self.resolve_sym(s)?;
        self.out.set_ident(e.id, s);
        match &self.out.syms[s].kind {
            SymKind::Const { ty, val } => Ok(Operand::value(*ty, Some(val.clone()))),
            SymKind::ConstExpr { ty, .. } => Ok(Operand::value(*ty, None)),
            SymKind::Var { ty, mutable, storage, .. } => {
                if let Storage::Global(g) = storage
                    && let Some(top) = self.dep_stack.last_mut()
                {
                    top.push(Dep::Global(*g));
                }
                Ok(Operand { ty: *ty, val: None, kind: OpKind::Value, addr: *mutable })
            }
            SymKind::TypeName(t) => Ok(Operand { ty: *t, val: None, kind: OpKind::TypeExpr(*t), addr: false }),
            SymKind::Proc(pid) => {
                // A procedure is a value of its procedure type (M4).
                let pid = *pid;
                self.reach_proc(pid);
                if self.out.procs[pid].poly {
                    // A template has no type until a call instantiates it.
                    return Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::ProcRef, addr: false });
                }
                Ok(Operand::value(self.out.procs[pid].ty, None))
            }
            SymKind::ProcGroup(_) => Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::ProcRef, addr: false }),
            SymKind::Builtin(b) => Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::Builtin(*b), addr: false }),
            SymKind::Nil => Ok(Operand::value(TypeId::UNTYPED_NIL, None)),
            SymKind::ForeignLib(_) => err(at(e.span), Category::TypeMismatch, format!("'{name}' is a foreign library, not a value")),
            SymKind::Package(_) | SymKind::Intrinsics | SymKind::BuiltinPkg => {
                err(at(e.span), Category::TypeMismatch, format!("'{name}' is a package, not a value"))
            }
            SymKind::Unsupported => err(at(e.span), Category::Unsupported, format!("'{name}' is not supported by Vili (M1 subset)")),
            SymKind::RecordTemplate(i) => Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::RecordTemplate(*i), addr: false }),
            SymKind::Pending(_) | SymKind::InProgress => err(at(e.span), Category::InvalidOp, format!("Cyclic reference to '{name}'")),
        }
    }

    /// If `x` names an imported package, the member `name` of it.
    pub(super) fn package_selector(&mut self, x: &Expr, name: &Name) -> PResult<Option<SymId>> {
        let ExprKind::Ident(sym) = x.kind else { return Ok(None) };
        let Some(s) = self.lookup(sym) else { return Ok(None) };
        match self.out.syms[s].kind {
            SymKind::Package(p) => {
                self.out.set_ident(x.id, s);
                Ok(Some(self.pkg_member(p, name, x.span)?))
            }
            SymKind::Intrinsics => {
                self.out.set_ident(x.id, s);
                Ok(Some(self.intrinsic_sym(name)?))
            }
            // `base:builtin` names the universe scope (upstream: its members are the
            // predeclared entities, M5).
            SymKind::BuiltinPkg => {
                self.out.set_ident(x.id, s);
                match self.scopes[0].get(&name.sym) {
                    Some(&m) => Ok(Some(m)),
                    None => err(at(name.span), Category::Undeclared, format!("'{}' is not declared by 'builtin'", self.nm(name))),
                }
            }
            _ => Ok(None),
        }
    }

    pub(super) fn record(&mut self, e: &Expr, op: &Operand) {
        self.out.set_ty(e.id, op.ty);
        self.out.set_const(e.id, op.val.clone());
    }

    /// Type a variable takes from an initializer when no type is written.
    pub(super) fn default_type_of(&self, e: &Expr, op: &Operand) -> PResult<TypeId> {
        match op.kind {
            OpKind::Value => {}
            OpKind::NoValue => return err(at(e.span), Category::TypeMismatch, "Expression does not produce a value"),
            OpKind::TypeExpr(_) | OpKind::RecordTemplate(_) => return err(at(e.span), Category::TypeMismatch, "A type is not an expression"),
            OpKind::ProcRef | OpKind::Builtin(_) => return err(at(e.span), Category::Unsupported, "procedure values are not supported by Vili (M1 subset)"),
            OpKind::Tuple(ref ts) => return err(at(e.span), Category::ArgCount, format!("Assignment count mismatch '1' = '{}'", ts.len())),
        }
        if op.ty == TypeId::UNTYPED_STRING {
            return Ok(TypeId::STRING);
        }
        if op.ty == TypeId::UNTYPED_NIL {
            return err(at(e.span), Category::TypeMismatch, "Use of untyped nil in variable declaration");
        }
        Ok(op.ty.default_type())
    }

    pub(super) fn expr(&mut self, e: &Expr, hint: Option<TypeId>) -> PResult<Operand> {
        let op = self.expr_inner(e, hint)?;
        self.record(e, &op);
        Ok(op)
    }

    pub(super) fn expr_inner(&mut self, e: &Expr, hint: Option<TypeId>) -> PResult<Operand> {
        match e.kind {
            ExprKind::Int(v) => Ok(Operand::value(TypeId::UNTYPED_INT, Some(ConstVal::Int(self.file.int(v).clone())))),
            ExprKind::Float(text) => {
                let text = self.file.lit_str(text);
                let Some(r) = Rat::from_decimal(text) else {
                    // Upstream rejects |decimal exponent| > 65536 in the tokenizer/parser.
                    return err(at(e.span), Category::Syntax, "Invalid float literal");
                };
                if !text.contains('.') && !text.contains('-') {
                    // Upstream: a literal such as `1e3` is an untyped integer.
                    return Ok(Operand::value(TypeId::UNTYPED_INT, Some(ConstVal::Int(r.trunc()))));
                }
                let v = if r.is_zero() { FVal::F64(0.0) } else { FVal::Exact(Box::new(r)) };
                Ok(Operand::value(TypeId::UNTYPED_FLOAT, Some(ConstVal::Float(v))))
            }
            ExprKind::HexFloat(bits) => Ok(Operand::value(TypeId::UNTYPED_FLOAT, Some(ConstVal::Float(FVal::F64(f64::from_bits(self.file.hex_bits(bits))))))),
            ExprKind::Rune(r) => Ok(Operand::value(TypeId::UNTYPED_RUNE, Some(ConstVal::Int(BigInt::from_i128(r as i128))))),
            ExprKind::Str(s) => Ok(Operand::value(TypeId::UNTYPED_STRING, Some(ConstVal::Str(Rc::from(self.file.lit(s)))))),
            ExprKind::Paren(inner) | ExprKind::InlineCall { x: inner, .. } => self.expr(self.ex(inner), hint),
            ExprKind::Ident(sym) => {
                let name = self.sym_str(sym);
                if name == "_" {
                    return err(at(e.span), Category::InvalidOp, "'_' cannot be used as a value");
                }
                let Some(s) = self.lookup(sym) else {
                    return err(at(e.span), Category::Undeclared, format!("Undeclared name: {name}"));
                };
                self.sym_operand(e, s, name)
            }
            ExprKind::Context => {
                let t = self.context_type(e.span)?;
                // A procedure without its own `context` (non-"odin") gets one on first use.
                self.need_context();
                Ok(Operand::place(t))
            }
            ExprKind::WhenTernary { cond, then_, else_ } => {
                // Only the chosen branch is checked (upstream `check_ternary_when_expr`).
                let c = self.ex(cond);
                let co = self.expr(c, Some(TypeId::BOOL))?;
                let Some(ConstVal::Bool(t)) = co.val.filter(|_| co.ty.is_boolean()) else {
                    return err(at(c.span), Category::InvalidOp, format!("Non-constant boolean 'when' condition: '{}'", self.text(c)));
                };
                let chosen = self.ex(if t { then_ } else { else_ });
                let o = self.expr(chosen, hint)?;
                // The node shares the branch's final type and value.
                Ok(o)
            }
            ExprKind::Directive { name, args } => {
                let args = self.ls(args).to_vec();
                self.directive_expr(e, &name, &args)
            }
            ExprKind::Unary { op, x } => self.unary(e, op, self.ex(x), hint),
            ExprKind::Binary { op, op_span, l, r } => {
                let (l, r) = (self.ex(l), self.ex(r));
                if op.is_logical() {
                    let lo = self.expr(l, Some(TypeId::BOOL))?;
                    let ro = self.expr(r, Some(TypeId::BOOL))?;
                    for (x, o) in [(l, &lo), (r, &ro)] {
                        self.expect_value(x, o)?;
                        if !o.ty.is_boolean() {
                            return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with boolean expressions", op.symbol()));
                        }
                    }
                    let (Some(ConstVal::Bool(a)), Some(ConstVal::Bool(b))) = (&lo.val, &ro.val) else {
                        self.convert(l, &lo, TypeId::BOOL, "operand")?;
                        self.convert(r, &ro, TypeId::BOOL, "operand")?;
                        return Ok(Operand::value(TypeId::BOOL, None));
                    };
                    let v = if op == BinaryOp::CmpAnd { *a && *b } else { *a || *b };
                    let ty = if lo.ty == TypeId::BOOL || ro.ty == TypeId::BOOL { TypeId::BOOL } else { TypeId::UNTYPED_BOOL };
                    return Ok(Operand::value(ty, Some(ConstVal::Bool(v))));
                }
                if matches!(op, BinaryOp::In | BinaryOp::NotIn) {
                    return self.in_expr(op, op_span, l, r);
                }
                let hint = hint.filter(|_| !op.is_comparison());
                let lo = self.expr(l, hint)?;
                self.binary_typed(op, op_span, l, lo, r, hint)
            }
            ExprKind::Ternary { cond, then_, else_ } => {
                let (cond, then_, else_) = (self.ex(cond), self.ex(then_), self.ex(else_));
                self.condition(cond, "ternary")?;
                let a = self.expr(then_, hint)?;
                let b = self.expr(else_, hint)?;
                self.expect_value(then_, &a)?;
                self.expect_value(else_, &b)?;
                let mut t = self.unify(then_, &a, else_, &b, at(then_.span))?;
                if t.is_untyped() {
                    let cond_const = self.out.const_of(cond.id).cloned();
                    if let (Some(ConstVal::Bool(c)), Some(av), Some(bv)) = (cond_const, a.val.clone(), b.val.clone()) {
                        let (av, bv) = (self.coerce_untyped(&av, a.ty, t), self.coerce_untyped(&bv, b.ty, t));
                        return Ok(Operand::value(t, Some(if c { av } else { bv })));
                    }
                    t = match hint {
                        Some(h) if !h.is_untyped() => h,
                        _ => t.default_type(),
                    };
                    if t == TypeId::UNTYPED_STRING {
                        t = TypeId::STRING;
                    }
                }
                self.convert(then_, &a, t, "ternary expression")?;
                self.convert(else_, &b, t, "ternary expression")?;
                Ok(Operand::value(t, None))
            }
            ExprKind::Cast { ty, x } => {
                let t = self.resolve_type(self.ex(ty))?;
                self.conversion(e, t, self.ex(x))
            }
            ExprKind::Call { callee, args } => self.call(e, self.ex(callee), self.ls(args), hint),
            _ => self.aggr_expr(e, hint),
        }
    }

    /// [`Self::expect_value`] for an operand converted to `target`: a type is a value of
    /// type `typeid` (upstream `check_is_assignable_to`, `Addressing_Type` to `typeid`).
    pub(super) fn expect_value_for(&self, e: &Expr, op: &Operand, target: TypeId) -> PResult<()> {
        match op.kind {
            OpKind::TypeExpr(_) if target.core() == Core::Typeid => Ok(()),
            _ => self.expect_value(e, op),
        }
    }

    pub(super) fn expect_value(&self, e: &Expr, op: &Operand) -> PResult<()> {
        match op.kind {
            OpKind::Value => Ok(()),
            OpKind::NoValue => err(at(e.span), Category::TypeMismatch, format!("'{}' used as a value but it does not return one", self.text(e))),
            OpKind::TypeExpr(_) | OpKind::RecordTemplate(_) => {
                err(at(e.span), Category::TypeMismatch, format!("'{}' is a type, not an expression", self.text(e)))
            }
            OpKind::ProcRef | OpKind::Builtin(_) => err(at(e.span), Category::Unsupported, "procedure values are not supported by Vili (M1 subset)"),
            OpKind::Tuple(ref ts) => err(at(e.span), Category::ArgCount, format!("Assignment count mismatch '1' = '{}'", ts.len())),
        }
    }

    /// `x in s` / `x not_in s` for a bit_set `s`.
    fn in_expr(&mut self, op: BinaryOp, op_span: Span, l: &Expr, r: &Expr) -> PResult<Operand> {
        let ro = self.expr(r, None)?;
        self.expect_value(r, &ro)?;
        if ro.ty.core() == Core::Map {
            return self.map_in(l, r, ro.ty);
        }
        let Some(crate::types::TypeKind::BitSet { elem, lo, hi, .. }) = self.base_kind(ro.ty) else {
            return err(at(op_span), Category::InvalidOp, format!("Expected a bit_set on the right of '{}', got '{}'", op.symbol(), self.tname(ro.ty)));
        };
        if self.out.tt.is_wide_bit_set(ro.ty) {
            return err(
                at(op_span),
                Category::Unsupported,
                "operations on bit_sets of more than 64 bits are not supported by Vili yet (only copies, transmutes and 'for in')",
            );
        }
        let lo_ = self.expr(l, Some(elem))?;
        self.expect_value_for(l, &lo_, elem)?;
        self.convert(l, &lo_, elem, "'in' expression")?;
        if let (Some(ConstVal::Int(x)), Some(ConstVal::Int(m))) = (self.out.const_of(l.id).cloned(), &ro.val) {
            let x = x.to_i128().unwrap_or(i128::MAX);
            let m = m.to_i128().unwrap_or(0) as u128;
            let inside = x >= lo as i128 && x <= hi as i128 && (m >> (x - lo as i128)) & 1 == 1;
            return Ok(Operand::value(TypeId::UNTYPED_BOOL, Some(ConstVal::Bool(inside == (op == BinaryOp::In)))));
        }
        Ok(Operand::value(TypeId::BOOL, None))
    }

    /// Common type of two operands for a binary operation (Odin's untyped rules).
    pub(super) fn unify(&mut self, l: &Expr, lo: &Operand, r: &Expr, ro: &Operand, op_pos: Span) -> PResult<TypeId> {
        let (lt, rt) = (lo.ty, ro.ty);
        if lt == TypeId::INVALID || rt == TypeId::INVALID {
            return Ok(TypeId::INVALID);
        }
        match (lt.is_untyped(), rt.is_untyped()) {
            (true, true) => {
                if lt == rt {
                    return Ok(lt);
                }
                if lt.untyped_rank() > 0 && rt.untyped_rank() > 0 {
                    return Ok(if lt.untyped_rank() >= rt.untyped_rank() { lt } else { rt });
                }
                err(op_pos, Category::TypeMismatch, format!("Mismatched types '{}' vs '{}'", self.tname(lt), self.tname(rt)))
            }
            (true, false) => {
                self.convert(l, lo, rt, "binary expression")?;
                Ok(rt)
            }
            (false, true) => {
                self.convert(r, ro, lt, "binary expression")?;
                Ok(lt)
            }
            _ if lt == TypeId::UNTYPED_NIL || rt == TypeId::UNTYPED_NIL => {
                err(op_pos, Category::TypeMismatch, format!("Mismatched types '{}' vs '{}'", self.tname(lt), self.tname(rt)))
            }
            (false, false) => {
                // Identical types (procedure types may differ in parameter names, M5).
                if self.out.tt.identical(lt, rt) {
                    return Ok(lt);
                }
                // A pointer against `rawptr` (upstream `check_comparison`: either operand
                // assignable to the other's type); both are addresses, so nothing converts.
                if lt.core() == Core::Rawptr && self.implicitly(rt, lt) {
                    return Ok(lt);
                }
                if rt.core() == Core::Rawptr && self.implicitly(lt, rt) {
                    return Ok(rt);
                }
                // Procedure (or pointer) values whose types are mutually assignable, such as
                // two declared procedure types differing only in parameter names (025).
                if lt.core() == rt.core() && matches!(lt.core(), Core::Proc | Core::Pointer | Core::MultiPointer) {
                    if self.implicitly(rt, lt) {
                        return Ok(lt);
                    }
                    if self.implicitly(lt, rt) {
                        return Ok(rt);
                    }
                }
                // A union against one of its variants (M5, upstream `check_comparison`: either
                // operand assignable to the other's type): the variant converts to the union
                // (core:os `read_err == .EOF`).
                if lt.core() == Core::Union && rt.core() != Core::Union && self.implicitly(rt, lt) {
                    self.convert(r, ro, lt, "binary expression")?;
                    return Ok(lt);
                }
                if rt.core() == Core::Union && lt.core() != Core::Union && self.implicitly(lt, rt) {
                    self.convert(l, lo, rt, "binary expression")?;
                    return Ok(rt);
                }
                if lt != rt {
                    return err(
                        op_pos,
                        Category::TypeMismatch,
                        format!("Mismatched types in binary expression '{} ? {}' : '{}' vs '{}'", self.text(l), self.text(r), self.tname(lt), self.tname(rt)),
                    );
                }
                Ok(lt)
            }
        }
    }

    /// Typing and folding of a non-logical binary operation with an already-checked lhs.
    /// A type compared with a `typeid` (or another type): its typeid constant.
    fn typeid_operand(&mut self, e: &Expr, op: Operand) -> Operand {
        match op.kind {
            OpKind::TypeExpr(t) => {
                self.need_type_info(t);
                let v = Some(ConstVal::Typeid(t));
                self.set_final(e, TypeId::TYPEID, v.clone());
                Operand::value(TypeId::TYPEID, v)
            }
            _ => op,
        }
    }

    pub(super) fn binary_typed(&mut self, op: BinaryOp, op_span: Span, l: &Expr, lo: Operand, r: &Expr, hint: Option<TypeId>) -> PResult<Operand> {
        let lo = if op.is_comparison() { self.typeid_operand(l, lo) } else { lo };
        self.expect_value(l, &lo)?;
        if matches!(op, BinaryOp::Shl | BinaryOp::Shr) {
            return self.shift(op, op_span, l, lo, r, hint);
        }
        // A comparison passes no hint (untyped constants unify later), except to operands
        // that need one: implicit selectors (`c == .A`) and untyped compound literals.
        let needs_hint = matches!(strip_paren(self.file, r).kind, ExprKind::ImplicitSel(_) | ExprKind::Compound { ty: None, .. });
        let ro = self.expr(r, if lo.ty.is_untyped() || (op.is_comparison() && !needs_hint) { None } else { Some(lo.ty) })?;
        let ro = if op.is_comparison() { self.typeid_operand(r, ro) } else { ro };
        self.expect_value(r, &ro)?;
        // Element-wise operators on arrays, `#simd` vectors and matrices are valid Odin that
        // Vili does not implement yet (M5): an explicit diagnostic, not "invalid".
        let elementwise = |t: TypeId| matches!(t.core(), Core::Array | Core::EnumArray | Core::Simd);
        if !op.is_comparison() && !op.is_logical() && (elementwise(lo.ty) || elementwise(ro.ty)) {
            let t = if elementwise(lo.ty) { lo.ty } else { ro.ty };
            return err(at(op_span), Category::Unsupported, format!("operator '{}' on '{}' values is not supported by Vili yet", op.symbol(), self.tname(t)));
        }
        let t = self.unify(l, &lo, r, &ro, at(op_span))?;
        if t == TypeId::INVALID {
            return Ok(Operand::invalid());
        }
        // M5: `f16`, complex and quaternion values convert, but Vili has no operators for
        // them yet. Endian-specific integers and 32/64-bit floats operate in their native
        // type (upstream converts both operands, operates, and converts back).
        let endian_ok = t.is_endian() && !is_wide(t.native()) && t.native().core() != Core::F16;
        if ((t.is_endian() && !endian_ok) || t.is_complex_like() || t.core() == Core::F16) && (lo.val.is_none() || ro.val.is_none()) {
            return err(at(op_span), Category::Unsupported, format!("operator '{}' on '{}' values is not supported by Vili yet", op.symbol(), self.tname(t)));
        }
        let lv = self.out.const_of(l.id).cloned().or(lo.val.clone());
        let rv = self.out.const_of(r.id).cloned().or(ro.val.clone());
        let lv = lv.map(|v| self.coerce_untyped(&v, lo.ty, t));
        let rv = rv.map(|v| self.coerce_untyped(&v, ro.ty, t));
        if self.out.tt.is_wide_bit_set(t) {
            return err(
                at(op_span),
                Category::Unsupported,
                "operations on bit_sets of more than 64 bits are not supported by Vili yet (only copies, transmutes and 'for in')",
            );
        }
        if op.is_comparison() {
            let ordered = !matches!(op, BinaryOp::Eq | BinaryOp::NotEq);
            let nil_cmp = (lo.ty == TypeId::UNTYPED_NIL || ro.ty == TypeId::UNTYPED_NIL) && !ordered;
            let ok = match t.core() {
                _ if nil_cmp => TypeTable::nillable(t.core()),
                Core::String | Core::UntypedString | Core::Enum => true,
                Core::BitSet => true,
                Core::Pointer | Core::MultiPointer | Core::Rawptr | Core::Typeid => true,
                // Procedure values: `==` and `!=` (M5).
                Core::Proc if !ordered => true,
                Core::Struct | Core::Array | Core::Union if !ordered => self.out.tt.comparable(t),
                _ if ordered => t.native().is_numeric(),
                _ => t.native().is_numeric() || t.is_boolean(),
            };
            if !ok {
                let lt = lo.ty.default_type();
                return err(
                    at(l.span),
                    if matches!(t, TypeId::CSTRING | TypeId::UNTYPED_STRING) { Category::Unsupported } else { Category::InvalidOp },
                    format!(
                        "Cannot compare expression. Operator '{}' not defined between the types '{}' and '{}'.",
                        op.symbol(),
                        self.tname(lt),
                        self.tname(lt)
                    ),
                );
            }
            if t.is_untyped() && (lv.is_none() || rv.is_none()) {
                let dt = t.default_type();
                self.convert(l, &lo, dt, "comparison")?;
                self.convert(r, &ro, dt, "comparison")?;
                return Ok(Operand::value(TypeId::BOOL, None));
            }
            let res_ty = if lo.ty.is_untyped() && ro.ty.is_untyped() { TypeId::UNTYPED_BOOL } else { TypeId::BOOL };
            if t.core() == Core::BitSet {
                if let (Some(ConstVal::Int(a)), Some(ConstVal::Int(b))) = (&lv, &rv) {
                    let (a, b) = (a.to_i128().unwrap_or(0), b.to_i128().unwrap_or(0));
                    let v = match op {
                        BinaryOp::Eq => a == b,
                        BinaryOp::NotEq => a != b,
                        BinaryOp::LtEq => a & !b == 0,
                        BinaryOp::GtEq => b & !a == 0,
                        BinaryOp::Lt => a & !b == 0 && a != b,
                        _ => b & !a == 0 && a != b,
                    };
                    return Ok(Operand::value(TypeId::BOOL, Some(ConstVal::Bool(v))));
                }
                return Ok(Operand::value(TypeId::BOOL, None));
            }
            if let (Some(ConstVal::Typeid(a)), Some(ConstVal::Typeid(b))) = (&lv, &rv) {
                // Types compare by identity; their order is that of their typeid values.
                let (a, b) = (self.out.tt.typeid_of(*a), self.out.tt.typeid_of(*b));
                let v = match op {
                    BinaryOp::Eq => a == b,
                    BinaryOp::NotEq => a != b,
                    BinaryOp::Lt => a < b,
                    BinaryOp::LtEq => a <= b,
                    BinaryOp::Gt => a > b,
                    _ => a >= b,
                };
                return Ok(Operand::value(res_ty, Some(ConstVal::Bool(v))));
            }
            if let (Some(a), Some(b)) = (&lv, &rv) {
                return Ok(Operand::value(res_ty, Some(ConstVal::Bool(fold_compare(op, a, b)))));
            }
            return Ok(Operand::value(TypeId::BOOL, None));
        }
        // Arithmetic / bitwise.
        if t.core() == Core::BitSet {
            // Upstream `check_binary_op`: `+` is union and `-` difference, like `|` and `&~`.
            match op {
                BinaryOp::Or | BinaryOp::Add | BinaryOp::And | BinaryOp::Xor | BinaryOp::Sub | BinaryOp::AndNot => {}
                BinaryOp::Mul | BinaryOp::Quo => {
                    return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is not allowed with bit sets", op.symbol()));
                }
                BinaryOp::Mod | BinaryOp::ModMod => {
                    return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with integers", op.symbol()));
                }
                _ => return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is not allowed with bit_set values", op.symbol())),
            }
            if let (Some(ConstVal::Int(a)), Some(ConstVal::Int(b))) = (&lv, &rv) {
                let (a, b) = (a.to_i128().unwrap_or(0), b.to_i128().unwrap_or(0));
                let v = match op {
                    BinaryOp::Or | BinaryOp::Add => a | b,
                    BinaryOp::And => a & b,
                    BinaryOp::Xor => a ^ b,
                    _ => a & !b,
                };
                return Ok(Operand::value(t, Some(ConstVal::Int(BigInt::from_i128(v)))));
            }
            return Ok(Operand::value(t, None));
        }
        if t == TypeId::UNTYPED_STRING || t.core() == Core::String {
            if op != BinaryOp::Add {
                return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is not allowed with strings", op.symbol()));
            }
            if let (Some(ConstVal::Str(a)), Some(ConstVal::Str(b))) = (&lv, &rv) {
                let mut v = a.to_vec();
                v.extend_from_slice(b);
                return Ok(Operand::value(t, Some(ConstVal::Str(v.into()))));
            }
            return err(at(op_span), Category::InvalidOp, "String concatenation is only allowed with constant strings");
        }
        match op {
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Quo => {
                if !t.native().is_numeric() {
                    return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with numeric expressions", op.symbol()));
                }
            }
            BinaryOp::Mod | BinaryOp::ModMod => {
                if !t.native().is_integer() {
                    return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with integers", op.symbol()));
                }
            }
            BinaryOp::And | BinaryOp::Or | BinaryOp::Xor | BinaryOp::AndNot => {
                if !(t.native().is_integer() || t.is_boolean()) {
                    return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with integers or booleans", op.symbol()));
                }
            }
            _ => unreachable!("binary operator {op:?}"),
        }
        // Upstream (check_expr.cpp, check_binary_expr) rejects a constant zero divisor only
        // when the dividend is constant or of integer type: a runtime float divided by a
        // constant zero is allowed (IEEE infinity or NaN).
        if matches!(op, BinaryOp::Quo | BinaryOp::Mod | BinaryOp::ModMod) && (lv.is_some() || t.native().is_integer()) {
            let zero = match &rv {
                Some(ConstVal::Int(i)) => i.is_zero(),
                Some(ConstVal::Float(f)) => f.is_zero(),
                _ => false,
            };
            if zero {
                let msg = if op == BinaryOp::Quo {
                    "Division by zero not allowed".to_string()
                } else {
                    format!("Division by zero through '{}' not allowed", op.symbol())
                };
                return err(at(r.span), Category::DivByZeroConst, msg);
            }
        }
        if matches!(op, BinaryOp::Quo | BinaryOp::Mod | BinaryOp::ModMod) && is_wide(t) && (lv.is_none() || rv.is_none()) {
            // M5: the runtime's compiler-rt procedures (`__divti3`, `__umodti3`, ...).
            let (q, m) = if t.signed() { ("divti3", "modti3") } else { ("udivti3", "umodti3") };
            self.runtime_proc(if op == BinaryOp::Quo { q } else { m }, op_span)?;
        }
        if let (Some(a), Some(b)) = (lv, rv) {
            let v = fold_arith(op, &a, &b, t.native()).map_err(|m| Diag::new(at(l.span), Category::Unsupported, m))?;
            let v = self.check_typed_const(l, op, r, v, t.native())?;
            return Ok(Operand::value(t, Some(v)));
        }
        Ok(Operand::value(t, None))
    }

    pub(super) fn shift(&mut self, op: BinaryOp, op_span: Span, l: &Expr, lo: Operand, r: &Expr, hint: Option<TypeId>) -> PResult<Operand> {
        let ro = self.expr(r, None)?;
        self.expect_value(r, &ro)?;
        // The amount must be an unsigned integer or a non-negative integer constant.
        let amount_const: Option<BigInt> = match (&ro.ty, &ro.val) {
            (t, Some(ConstVal::Int(v))) if t.is_untyped() && !v.is_neg() => Some(v.clone()),
            (t, Some(ConstVal::Float(f))) if t.is_untyped() && f.as_integer().is_some_and(|i| !i.is_neg()) => f.as_integer(),
            (t, v) if t.int_ty().is_some_and(|it| !it.signed()) => match v {
                Some(ConstVal::Int(v)) => Some(v.clone()),
                _ => None,
            },
            _ => {
                return err(at(r.span), Category::ShiftSigned, format!("Shift amount '{}' must be an unsigned integer", self.text(r)));
            }
        };
        if ro.ty.is_untyped() {
            self.set_final(r, TypeId::int(IntTy::Uint), amount_const.clone().map(ConstVal::Int));
        }
        let lt = lo.ty;
        let float_whole = matches!(&lo.val, Some(ConstVal::Float(f)) if f.as_integer().is_some());
        if !(lt.is_integer() || (lt == TypeId::UNTYPED_FLOAT && float_whole)) {
            return err(at(op_span), Category::InvalidOp, format!("Shifted operand '{}' must be an integer", self.text(l)));
        }
        let lv = match &lo.val {
            Some(ConstVal::Float(f)) => f.as_integer().map(ConstVal::Int),
            v => v.clone(),
        };
        let lt = if lt == TypeId::UNTYPED_FLOAT { TypeId::UNTYPED_INT } else { lt };
        if let (Some(ConstVal::Int(a)), Some(n)) = (&lv, amount_const) {
            // Exact arithmetic; typed results are then checked for representability.
            const MAX_SHIFT: u64 = 1 << 16;
            let n = n.to_i128().map_or(u64::MAX, |n| n as u64);
            let v = if op == BinaryOp::Shl {
                if a.is_zero() {
                    BigInt::zero()
                } else if n > MAX_SHIFT {
                    return err(at(l.span), Category::Unsupported, "constant shifts this large are not supported by Vili (M1 subset)");
                } else {
                    a.shl(n)
                }
            } else {
                a.shr(n.min(MAX_SHIFT * 2))
            };
            let v = self.check_typed_const(l, op, r, ConstVal::Int(v), lt)?;
            return Ok(Operand::value(lt, Some(v)));
        }
        // Non-constant shift of an untyped operand: the operand takes the type the context
        // gives the whole expression; without one the decision is delayed (`retype`).
        if lt.is_untyped() {
            if let Some(h) = hint.filter(|h| !h.is_untyped()) {
                return self.shift_retyped(l, &lo, h).map(|_| Operand::value(h, None));
            }
            return Ok(Operand::value(TypeId::UNTYPED_INT, None));
        }
        Ok(Operand::value(lt, None))
    }

    /// Give the untyped left operand of a non-constant shift the type `t`.
    pub(super) fn shift_retyped(&mut self, l: &Expr, lo: &Operand, t: TypeId) -> PResult<()> {
        if t.int_ty().is_none() {
            return err(
                at(l.span),
                Category::TypeMismatch,
                format!("Shifted operand '{}' cannot convert to non-integer type '{}'", self.text(l), self.tname(t)),
            );
        }
        self.convert(l, lo, t, "shift")
    }

    /// Resolve an untyped non-constant expression (rooted in shifts of untyped constants)
    /// to the type `t` required by its context.
    pub(super) fn retype(&mut self, e: &Expr, t: TypeId) -> PResult<()> {
        let operand = |s: &Self, x: &Expr| Operand::value(s.out.ty(x.id), s.out.const_of(x.id).cloned());
        match e.kind {
            ExprKind::Paren(x) => self.retype(self.ex(x), t)?,
            ExprKind::Binary { op: BinaryOp::Shl | BinaryOp::Shr, l, .. } => {
                let l = self.ex(l);
                let lo = operand(self, l);
                self.shift_retyped(l, &lo, t)?;
            }
            ExprKind::Binary { l, r, op, .. } if !op.is_comparison() && !op.is_logical() => {
                for x in [l, r] {
                    let x = self.ex(x);
                    let o = operand(self, x);
                    if o.ty.is_untyped() {
                        self.convert(x, &o, t, "binary expression")?;
                    }
                }
            }
            ExprKind::Unary { x, .. } => {
                let x = self.ex(x);
                let o = operand(self, x);
                self.convert(x, &o, t, "unary expression")?;
            }
            ExprKind::Ternary { then_, else_, .. } => {
                for x in [then_, else_] {
                    let x = self.ex(x);
                    let o = operand(self, x);
                    self.convert(x, &o, t, "ternary expression")?;
                }
            }
            _ => return err(at(e.span), Category::Unsupported, "this untyped non-constant expression is not supported by Vili (M1 subset)"),
        }
        self.out.set_ty(e.id, t);
        Ok(())
    }

    pub(super) fn unary(&mut self, e: &Expr, op: UnaryOp, x: &Expr, hint: Option<TypeId>) -> PResult<Operand> {
        let o = self.expr(x, hint)?;
        self.expect_value(x, &o)?;
        let t = o.ty;
        if t == TypeId::INVALID {
            return Ok(Operand::invalid());
        }
        match op {
            UnaryOp::Pos | UnaryOp::Neg => {
                if t.is_endian() || t.is_complex_like() || t.core() == Core::F16 || matches!(t.core(), Core::Array | Core::EnumArray | Core::Simd) {
                    return err(at(e.span), Category::Unsupported, format!("unary operators on '{}' values are not supported by Vili yet", self.tname(t)));
                }
                if !t.is_numeric() {
                    return err(
                        at(e.span),
                        Category::InvalidOp,
                        format!("Operator '{}' is only allowed with numeric expressions", if op == UnaryOp::Neg { "-" } else { "+" }),
                    );
                }
                let v = match (&o.val, op) {
                    (Some(v), UnaryOp::Pos) => Some(v.clone()),
                    (Some(ConstVal::Int(i)), UnaryOp::Neg) => {
                        if t.is_unsigned_int() && !i.is_zero() {
                            return err(at(e.span), Category::ConstOverflow, format!("A unsigned constant cannot be negated '-{}'", self.text(x)));
                        }
                        let v = i.neg();
                        if let Some(it) = t.int_ty()
                            && !it.contains(&v)
                        {
                            return err(
                                at(e.span),
                                Category::ConstOverflow,
                                format!("Numeric value '{}' cannot be represented by '{}'", v.to_decimal(), it.name()),
                            );
                        }
                        Some(ConstVal::Int(v))
                    }
                    (Some(ConstVal::Float(f)), UnaryOp::Neg) => Some(ConstVal::Float(f.neg())),
                    _ => None,
                };
                Ok(Operand::value(t, v))
            }
            UnaryOp::Not => {
                if !t.is_boolean() {
                    return err(at(e.span), Category::InvalidOp, "Operator '!' is only allowed with boolean expressions");
                }
                Ok(Operand::value(
                    t,
                    o.val.map(|v| match v {
                        ConstVal::Bool(b) => ConstVal::Bool(!b),
                        other => other,
                    }),
                ))
            }
            UnaryOp::BitNot if matches!(t.core(), Core::Array | Core::EnumArray | Core::Simd) => {
                err(at(e.span), Category::Unsupported, format!("unary operators on '{}' values are not supported by Vili yet", self.tname(t)))
            }
            UnaryOp::BitNot if self.out.tt.is_wide_bit_set(t) => err(
                at(e.span),
                Category::Unsupported,
                "operations on bit_sets of more than 64 bits are not supported by Vili yet (only copies, transmutes and 'for in')",
            ),
            UnaryOp::BitNot => {
                if t.is_untyped() && o.val.is_some() && t.is_integer() {
                    return err(at(e.span), Category::InvalidOp, format!("Bitwise not cannot be applied to untyped constants '~{}'", self.text(x)));
                }
                if t.is_untyped() && o.val.is_none() {
                    return Ok(Operand::value(t, None));
                }
                let Some(it) = t.int_ty() else {
                    if t.is_boolean() {
                        return Ok(Operand::value(
                            t,
                            o.val.map(|v| match v {
                                ConstVal::Bool(b) => ConstVal::Bool(!b),
                                other => other,
                            }),
                        ));
                    }
                    return err(at(e.span), Category::InvalidOp, "Operator '~' is only allowed with integers");
                };
                let v = o.val.map(|v| match v {
                    // The complement within the type: `-x - 1` signed, `max - x` unsigned.
                    ConstVal::Int(i) if it.signed() => ConstVal::Int(i.neg().sub(&BigInt::from_i128(1))),
                    ConstVal::Int(i) => ConstVal::Int(it.max().sub(&i)),
                    other => other,
                });
                Ok(Operand::value(t, v))
            }
        }
    }
}

fn strip_paren<'f>(f: &'f File, e: &'f Expr) -> &'f Expr {
    match e.kind {
        ExprKind::Paren(x) | ExprKind::InlineCall { x, .. } => strip_paren(f, f.expr(x)),
        _ => e,
    }
}
