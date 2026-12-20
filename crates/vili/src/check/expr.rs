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
            SymKind::Unsupported => err(at(e.span), Category::Unsupported, format!("'{name}' is not supported by Vili yet")),
            SymKind::RecordTemplate(i) => Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::RecordTemplate(*i), addr: false }),
            SymKind::Pending(_) | SymKind::InProgress | SymKind::LocalPending { .. } => {
                err(at(e.span), Category::InvalidOp, format!("Cyclic reference to '{name}'"))
            }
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
            OpKind::ProcRef | OpKind::Builtin(_) => return err(at(e.span), Category::Unsupported, "procedure values are not supported by Vili yet"),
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
            ExprKind::Asm => err(at(e.span), Category::Unsupported, "inline assembly ('asm') is not supported by Vili yet"),
            ExprKind::MustTail(_) => err(at(e.span), Category::Unsupported, "'#must_tail' calls are not supported by Vili yet"),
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
                self.directive_expr(e, &name, &args, hint)
            }
            ExprKind::Unary { op, x } => self.unary(e, op, self.ex(x), hint),
            ExprKind::Binary { op, op_span, l, r } => {
                let (l, r) = (self.ex(l), self.ex(r));
                if op.is_logical() {
                    let lo = self.expr(l, Some(TypeId::BOOL))?;
                    let ro = self.expr(r, Some(TypeId::BOOL))?;
                    for (x, o) in [(l, &lo), (r, &ro)] {
                        self.expect_value(x, o)?;
                        if matches!(o.ty.core(), Core::Array | Core::EnumArray) {
                            return err(at(op_span), Category::InvalidOp, format!("Array programming is not allowed with the operator '{}'", op.symbol()));
                        }
                        if !o.ty.is_boolean() {
                            return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with boolean expressions", op.symbol()));
                        }
                    }
                    let (Some(ConstVal::Bool(a)), Some(ConstVal::Bool(b))) = (&lo.val, &ro.val) else {
                        // Any boolean types may be mixed; the result has the left operand's
                        // type, else the right's (upstream `check_binary_expr`: `ok && b`
                        // with `b: b32` is a `bool`, `b && ok` a `b32`; M5.5).
                        let rt = if !lo.ty.is_untyped() {
                            lo.ty
                        } else if !ro.ty.is_untyped() {
                            ro.ty
                        } else {
                            TypeId::BOOL
                        };
                        for (x, o) in [(l, &lo), (r, &ro)] {
                            if o.ty.is_untyped() {
                                self.convert(x, o, rt, "operand")?;
                            }
                        }
                        return Ok(Operand::value(rt, None));
                    };
                    let v = if op == BinaryOp::CmpAnd { *a && *b } else { *a || *b };
                    let ty = if lo.ty == TypeId::BOOL || ro.ty == TypeId::BOOL { TypeId::BOOL } else { TypeId::UNTYPED_BOOL };
                    return Ok(Operand::value(ty, Some(ConstVal::Bool(v))));
                }
                if matches!(op, BinaryOp::In | BinaryOp::NotIn) {
                    return self.in_expr(op, op_span, l, r);
                }
                // Upstream `check_binary_expr` (`right_first`, M5.5: `.Invalid <= kind` in
                // `core:odin/tokenizer`): an implicit selector or untyped compound literal on
                // the left is checked after the right operand, with its type as the hint.
                let right_first = !matches!(op, BinaryOp::Shl | BinaryOp::Shr)
                    && if hint.is_none() || op.is_comparison() {
                        self.deferrable_untyped(l) && !self.deferrable_untyped(r)
                    } else {
                        matches!(strip_parens(self.file, l).kind, ExprKind::ImplicitSel(_))
                    };
                let hint = hint.filter(|_| !op.is_comparison());
                if right_first {
                    let ro = self.expr(r, hint)?;
                    let lh = if ro.ty.is_untyped() || ro.ty == TypeId::INVALID { hint } else { Some(ro.ty) };
                    let lo = self.expr(l, lh)?;
                    return self.binary_operands(op, op_span, l, lo, r, Some(ro), hint);
                }
                let lo = self.expr(l, hint)?;
                self.binary_typed(op, op_span, l, lo, r, hint)
            }
            ExprKind::Ternary { cond, then_, else_ } => {
                let (cond, then_, else_) = (self.ex(cond), self.ex(then_), self.ex(else_));
                self.condition(cond, "ternary")?;
                let a = self.expr(then_, hint)?;
                // Without a hint, a typed first branch is the hint of the second (upstream
                // `check_ternary_if_expr`; M5.5, found by `--check-all` in core:mem:
                // `Allocator_Mode.Alloc if c else .Alloc_Non_Zeroed`).
                let else_hint = match hint {
                    None if !a.ty.is_untyped() && a.ty != TypeId::INVALID => Some(a.ty),
                    h => h,
                };
                let b = self.expr(else_, else_hint)?;
                self.expect_value(then_, &a)?;
                self.expect_value(else_, &b)?;
                // Two typed branches that both convert to a (non-`any`) hint take its type
                // (upstream `check_ternary_if_expr`; M5.5: `json.Integer(v) if c else
                // json.Float(v)` returned as a `json.Value` in `core:encoding/cbor`).
                if let Some(h) = hint
                    && !h.is_untyped()
                    && h.core() != Core::Any
                    && (!a.ty.is_untyped() || !b.ty.is_untyped())
                    && a.ty != b.ty
                    && self.fits_hint(then_, &a, h)
                    && self.fits_hint(else_, &b, h)
                {
                    self.convert(then_, &a, h, "ternary expression")?;
                    self.convert(else_, &b, h, "ternary expression")?;
                    return Ok(Operand::value(h, None));
                }
                let mut t = self.unify(then_, &a, else_, &b, at(then_.span), "?")?;
                if t.is_untyped() {
                    let cond_const = self.out.const_of(cond.id).cloned();
                    if let (Some(ConstVal::Bool(c)), Some(av), Some(bv)) = (cond_const, a.val.clone(), b.val.clone()) {
                        let (av, bv) = (self.coerce_untyped(&av, a.ty, t), self.coerce_untyped(&bv, b.ty, t));
                        return Ok(Operand::value(t, Some(if c { av } else { bv })));
                    }
                    t = match hint {
                        Some(h) if !h.is_untyped() && h.core() != Core::Any => h,
                        // Without a hint (or with `any`) the value stays untyped (upstream; M5.5: a
                        // polymorphic `$T` bound by another argument decides its type,
                        // `expect_value(t, u32_value, 1 if c else 0)`). The context's
                        // conversion types the branches (`retype`).
                        _ if !matches!(t, TypeId::UNTYPED_NIL | TypeId::UNTYPED_STRING) => return Ok(Operand::value(t, None)),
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
            // M7 (odin-http): `auto_cast x` is an explicit cast to the type the context
            // expects, or `x` itself without one (upstream `check_expr_base`'s AutoCast case).
            ExprKind::AutoCast(x) => match hint {
                Some(t) if !t.is_untyped() => self.conversion(e, t, self.ex(x)),
                _ => self.expr(self.ex(x), hint),
            },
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
            OpKind::ProcRef | OpKind::Builtin(_) => err(at(e.span), Category::Unsupported, "procedure values are not supported by Vili yet"),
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
        // Through a pointer to a map (upstream `type_deref` of the right operand; M5.5:
        // `core:text/i18n`).
        if let Some(crate::types::TypeKind::Pointer(inner)) = self.base_kind(ro.ty)
            && inner.core() == Core::Map
        {
            return self.map_in(l, r, inner);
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
    pub(super) fn unify(&mut self, l: &Expr, lo: &Operand, r: &Expr, ro: &Operand, op_pos: Span, op: &str) -> PResult<TypeId> {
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
                // Upstream converts the left operand to the right one's kind and reports
                // that, at the left operand (M7, found by `difftest m7fuzz --invalid`).
                err(
                    at(l.span),
                    Category::TypeMismatch,
                    format!("Cannot convert untyped value '{}' to '{}' from '{}'", self.text(l), self.tname(rt), self.tname(lt)),
                )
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
                // `^T` against `[^]T` too (M5.5: core:encoding/xml's tests compare
                // `raw_data(s) == &a[3]`): both are addresses.
                let ptrs = |c: Core| matches!(c, Core::Pointer | Core::MultiPointer);
                if (lt.core() == rt.core() && matches!(lt.core(), Core::Proc | Core::Pointer | Core::MultiPointer)) || (ptrs(lt.core()) && ptrs(rt.core())) {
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
                        format!(
                            "Mismatched types in binary expression '{} {op} {}' : '{}' vs '{}'",
                            self.text(l),
                            self.text(r),
                            self.tname(lt),
                            self.tname(rt)
                        ),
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

    /// Whether operand `o` converts implicitly to `h`: a typed value by assignment, an
    /// untyped constant when representable in `h` or (for a union) in one of its variants.
    pub(super) fn fits_hint(&self, e: &Expr, o: &Operand, h: TypeId) -> bool {
        if !o.ty.is_untyped() {
            return self.implicitly(o.ty, h);
        }
        let Some(v) = &o.val else { return o.ty == TypeId::UNTYPED_NIL && self.out.tt.has_nil(h) };
        let rep = |t: TypeId| self.represent(e, v, o.ty, t, false).is_ok();
        if h.core() == Core::Union {
            let d = if o.ty == TypeId::UNTYPED_STRING { TypeId::STRING } else { o.ty.default_type() };
            self.union_variants(h).into_iter().any(|t| t == d && rep(t))
        } else {
            rep(h)
        }
    }

    /// Upstream `arg_is_deferrable_untyped_expr`: an implicit selector, a compound literal
    /// without a type (or its address), or a ternary of such.
    fn deferrable_untyped(&self, e: &Expr) -> bool {
        match strip_parens(self.file, e).kind {
            ExprKind::ImplicitSel(_) => true,
            ExprKind::Compound { ty: None, .. } => true,
            ExprKind::AddrOf(x) => matches!(strip_parens(self.file, self.ex(x)).kind, ExprKind::Compound { ty: None, .. }),
            ExprKind::Ternary { then_, else_, .. } => self.deferrable_untyped(self.ex(then_)) && self.deferrable_untyped(self.ex(else_)),
            _ => false,
        }
    }

    pub(super) fn binary_typed(&mut self, op: BinaryOp, op_span: Span, l: &Expr, lo: Operand, r: &Expr, hint: Option<TypeId>) -> PResult<Operand> {
        self.binary_operands(op, op_span, l, lo, r, None, hint)
    }

    /// A binary operation once its left operand (and, when `pre_r` is given, its right
    /// operand) is checked.
    #[allow(clippy::too_many_arguments)]
    fn binary_operands(
        &mut self,
        op: BinaryOp,
        op_span: Span,
        l: &Expr,
        lo: Operand,
        r: &Expr,
        pre_r: Option<Operand>,
        hint: Option<TypeId>,
    ) -> PResult<Operand> {
        let lo = if op.is_comparison() { self.typeid_operand(l, lo) } else { lo };
        self.expect_value(l, &lo)?;
        if matches!(op, BinaryOp::Shl | BinaryOp::Shr) {
            return self.shift(op, op_span, l, lo, r, hint);
        }
        // The right operand takes a typed left operand's type as its hint, comparisons
        // included (upstream `check_binary_expr` with `use_lhs_as_type_hint`: M5.5,
        // `uint(offset) >= len(b.buf)` makes `len` a `uint`, `core:bytes`).
        // An untyped left operand passes on the outer hint instead (M7: `r: i16 = 3 +
        // auto_cast n`; comparisons have none).
        let ro = match pre_r {
            Some(ro) => ro,
            None => self.expr(r, if lo.ty.is_untyped() { hint.filter(|_| !op.is_comparison()) } else { Some(lo.ty) })?,
        };
        let ro = if op.is_comparison() { self.typeid_operand(r, ro) } else { ro };
        self.expect_value(r, &ro)?;
        // Element-wise operators on arrays, enumerated arrays and `#simd` vectors (M7,
        // `arrayops`; M5 refused them).
        let elementwise = |t: TypeId| matches!(t.core(), Core::Array | Core::EnumArray | Core::Simd);
        if !op.is_comparison() && (elementwise(lo.ty) || elementwise(ro.ty)) {
            return self.array_binary(op, op_span, l, &lo, r, &ro);
        }
        let t = self.unify(l, &lo, r, &ro, at(op_span), op.symbol())?;
        if t == TypeId::INVALID {
            return Ok(Operand::invalid());
        }
        // Endian-specific integers and floats operate in their native type (upstream
        // converts both operands, operates, and converts back; M5). M7: `f16` operates in
        // `f32`, rounding each result back (exact: `f32` has more than 2*11+2 bits), and
        // complex and quaternion values as upstream `lb_emit_arith` (per component, `/` and
        // quaternion `*` through the runtime); 128-bit endian integers are still refused.
        let endian_ok = t.is_endian() && !is_wide(t.native());
        if t.is_endian() && !endian_ok && (lo.val.is_none() || ro.val.is_none()) {
            return err(at(op_span), Category::Unsupported, format!("operator '{}' on '{}' values is not supported by Vili yet", op.symbol(), self.tname(t)));
        }
        if (t.is_complex_like() || t.native().core() == Core::F16) && (lo.val.is_none() || ro.val.is_none()) {
            self.numeric_runtime(op, t, op_span)?;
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
                _ if nil_cmp => self.out.tt.has_nil(t),
                Core::String | Core::UntypedString | Core::Enum => true,
                // By contents, through the runtime (upstream `lb_emit_comp`; M5.5:
                // `core:os`).
                // `string16` and `cstring16` the same way (M5.5: `core:encoding/json`).
                c @ (Core::Cstring | Core::String16 | Core::Cstring16) if self.prog.runtime.is_some() => {
                    let names: [&'static str; 6] = match c {
                        Core::Cstring => ["cstring_eq", "cstring_ne", "cstring_lt", "cstring_gt", "cstring_le", "cstring_ge"],
                        Core::String16 => ["string16_eq", "string16_ne", "string16_lt", "string16_gt", "string16_le", "string16_ge"],
                        _ => ["cstring16_eq", "cstring16_ne", "cstring16_lt", "cstring16_gt", "cstring16_le", "cstring16_ge"],
                    };
                    let name = match op {
                        BinaryOp::Eq => names[0],
                        BinaryOp::NotEq => names[1],
                        BinaryOp::Lt => names[2],
                        BinaryOp::Gt => names[3],
                        BinaryOp::LtEq => names[4],
                        _ => names[5],
                    };
                    self.runtime_proc(name, op_span)?;
                    // Keyed by the left operand (one per comparison).
                    self.out.cstring_cmps.insert(self.out.key(l.id.0), name);
                    true
                }
                Core::BitSet => true,
                Core::Pointer | Core::MultiPointer | Core::Rawptr | Core::Typeid => true,
                // Procedure values: `==` and `!=` (M5).
                Core::Proc if !ordered => true,
                Core::Struct | Core::Array | Core::Union | Core::BitField if !ordered => self.out.tt.comparable(t),
                // Complex and quaternion values are not ordered (upstream `is_type_ordered`).
                _ if ordered => t.native().is_numeric() || t.native().core() == Core::F16,
                _ => numeric_like(t.native()) || t.is_boolean(),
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
                    // bit_sets above 64 bits are refused before folding.
                    let (a, b) = (a.to_i128().expect("a bit_set of at most 64 bits"), b.to_i128().expect("a bit_set of at most 64 bits"));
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
                // bit_sets above 64 bits are refused before folding.
                let (a, b) = (a.to_i128().expect("a bit_set of at most 64 bits"), b.to_i128().expect("a bit_set of at most 64 bits"));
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
        // Constant `f16`, complex and quaternion arithmetic is not folded by Vili (M5.5,
        // found by `--check-all` in core:math; it was reported as an invalid operation). M7:
        // run-time operands are lowered (`numeric_runtime`).
        if (t.core() == Core::F16 || t.native().core() == Core::F16 || t.is_complex_like()) && lv.is_some() && rv.is_some() {
            return err(at(op_span), Category::Unsupported, format!("operator '{}' on '{}' values is not supported by Vili yet", op.symbol(), self.tname(t)));
        }
        // M7 (odin-http `max(Status) + Status(1)`): upstream `is_type_numeric` takes an
        // enum's base integer, so `+ - * /` apply to enums, as do `& | ~ &~` (checked on the
        // core type); `%` and `%%` do not (`is_type_integer` of the enum itself).
        let num = if t.core() == Core::Enum { self.enum_base(t) } else { t.native() };
        match op {
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Quo => {
                if !numeric_like(num) {
                    return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with numeric expressions", op.symbol()));
                }
            }
            BinaryOp::Mod | BinaryOp::ModMod => {
                if !t.native().is_integer() {
                    return err(at(op_span), Category::InvalidOp, format!("Operator '{}' is only allowed with integers", op.symbol()));
                }
            }
            BinaryOp::And | BinaryOp::Or | BinaryOp::Xor | BinaryOp::AndNot => {
                if !(num.is_integer() || t.is_boolean()) {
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
            let v = fold_arith(op, &a, &b, num).map_err(|m| Diag::new(at(l.span), Category::Unsupported, m))?;
            let v = match v {
                ConstVal::Int(i) => ConstVal::Int(big_enough(i, l.span)?),
                v => v,
            };
            let v = self.check_typed_const(l, op, r, v, num)?;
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
            // An endian-specific amount counts as its native type (M5.5: `x << u64be(n)`).
            (t, v) if t.native().int_ty().is_some_and(|it| !it.signed()) && !(t.is_endian() && is_wide(t.native())) => match v {
                Some(ConstVal::Int(v)) => Some(v.clone()),
                _ => None,
            },
            // A non-constant untyped amount (M7, core:compress/lzma `x >> (0 if c else 1)`)
            // takes the shifted operand's type, as upstream: fine when that is unsigned or
            // untyped.
            (t, None)
                if matches!(t.core(), Core::UntypedInt | Core::UntypedRune)
                    && (lo.ty.is_untyped() || lo.ty.native().int_ty().is_some_and(|it| !it.signed()) && !lo.ty.is_endian()) =>
            {
                None
            }
            _ => {
                return err(at(r.span), Category::ShiftSigned, format!("Shift amount '{}' must be an unsigned integer", self.text(r)));
            }
        };
        if ro.ty.is_untyped() {
            if ro.val.is_none() {
                self.retype(r, if lo.ty.is_untyped() { TypeId::int(IntTy::Uint) } else { lo.ty })?;
            } else {
                self.set_final(r, TypeId::int(IntTy::Uint), amount_const.clone().map(ConstVal::Int));
            }
        }
        let lt = lo.ty;
        let float_whole = matches!(&lo.val, Some(ConstVal::Float(f)) if f.as_integer().is_some());
        if matches!(lt.core(), Core::EndianInt(i, _) if i.is_wide()) {
            return err(at(op_span), Category::Unsupported, "shifts of 128-bit endian-specific integers are not supported by Vili yet");
        }
        // Endian-specific integers shift in their native order (M5.5, upstream #7781).
        if !(lt.is_integer() || matches!(lt.core(), Core::EndianInt(..)) || (lt == TypeId::UNTYPED_FLOAT && float_whole)) {
            return err(at(op_span), Category::InvalidOp, format!("Shifted operand '{}' must be an integer", self.text(l)));
        }
        // Upstream `MAX_BIG_INT_SHIFT`, for every constant amount (M5.5: Vili allowed up to
        // 65,536 for constant operands, accepting programs upstream rejects).
        if let Some(n) = &amount_const
            && n.bits() > 10
            && n.to_i128().is_none_or(|n| n > 1024)
        {
            return err(at(r.span), Category::InvalidOp, format!("Shift amount '{}' must be <= 1024", self.text(r)));
        }
        let lv = match &lo.val {
            Some(ConstVal::Float(f)) => f.as_integer().map(ConstVal::Int),
            v => v.clone(),
        };
        let lt = if lt == TypeId::UNTYPED_FLOAT { TypeId::UNTYPED_INT } else { lt };
        if let (Some(ConstVal::Int(a)), Some(n)) = (&lv, amount_const) {
            // Exact arithmetic; typed results are then checked for representability. The
            // amount is at most 1024 (checked above).
            let n = n.to_i128().map_or(1024, |n| n as u64);
            let v = if op == BinaryOp::Shl { a.shl(n) } else { a.shr(n) };
            let v = big_enough(v, l.span)?;
            let v = self.check_typed_const(l, op, r, ConstVal::Int(v), lt)?;
            return Ok(Operand::value(lt, Some(v)));
        }
        // Non-constant shift of an untyped operand: the operand takes the type the context
        // gives the whole expression; without one the decision is delayed (`retype`).
        if lt.is_untyped() {
            // An `any` context takes the default type, as upstream (M7: `fmt.println(1 << n)`
            // was refused).
            if let Some(h) = hint.filter(|h| !h.is_untyped() && h.core() != Core::Any) {
                return self.shift_retyped(l, &lo, h).map(|_| Operand::value(h, None));
            }
            return Ok(Operand::value(TypeId::UNTYPED_INT, None));
        }
        Ok(Operand::value(lt, None))
    }

    /// Give the untyped left operand of a non-constant shift the type `t`.
    pub(super) fn shift_retyped(&mut self, l: &Expr, lo: &Operand, t: TypeId) -> PResult<()> {
        // Endian-specific integers are integers upstream (M7, core:image/bmp).
        if t.int_ty().is_none() && !matches!(t.core(), Core::EndianInt(..)) {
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
            _ => return err(at(e.span), Category::Unsupported, "this untyped non-constant expression is not supported by Vili yet"),
        }
        self.out.set_ty(e.id, t);
        Ok(())
    }

    /// `**x` (M7, upstream `BuiltinProc_expand_values`): the fields of a struct or the
    /// elements of a fixed array as several values; one value when there is one.
    pub(super) fn expand_values(&mut self, e: &Expr, o: &Operand) -> PResult<Operand> {
        let ts: Vec<TypeId> = match self.base_kind(o.ty) {
            Some(crate::types::TypeKind::Struct(st)) if st.soa.is_none() => st.fields.iter().map(|f| f.ty).collect(),
            Some(crate::types::TypeKind::Array { len, elem }) => {
                if len > 1 << 12 {
                    return err(at(e.span), Category::Unsupported, "'**' of an array of more than 4096 elements is not supported by Vili");
                }
                vec![elem; len as usize]
            }
            // Reported at the operator, as upstream reports at the call.
            _ => {
                return err(at(e.span), Category::TypeMismatch, format!("Expected a struct or array type to 'expand_values', got '{}'", self.tname(o.ty)));
            }
        };
        if let [t] = ts[..] {
            return Ok(Operand::value(t, None));
        }
        Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::Tuple(ts.into()), addr: false })
    }

    pub(super) fn unary(&mut self, e: &Expr, op: UnaryOp, x: &Expr, hint: Option<TypeId>) -> PResult<Operand> {
        let o = self.expr(x, hint)?;
        self.expect_value(x, &o)?;
        let t = o.ty;
        if t == TypeId::INVALID {
            return Ok(Operand::invalid());
        }
        match op {
            // Upstream `check_unary_expr`: C's `*p` is not an Odin operator.
            UnaryOp::CDeref => {
                return err(
                    at(Span::new(e.span.lo as usize, e.span.lo as usize + 1)),
                    Category::InvalidOp,
                    "Operator '*' is not a valid unary operator in Odin",
                );
            }
            UnaryOp::ExpandValues => return self.expand_values(e, &o),
            _ => {}
        }
        match op {
            UnaryOp::CDeref | UnaryOp::ExpandValues => unreachable!("rejected above"),
            UnaryOp::Pos | UnaryOp::Neg => {
                // M7: `f16`, complex and quaternion negation flips the sign bits (upstream
                // `LLVMBuildFNeg` per component).
                if matches!(t.core(), Core::Array | Core::EnumArray | Core::Simd) {
                    return self.array_unary(e, op, t);
                }
                if t.is_endian() {
                    return err(at(e.span), Category::Unsupported, format!("unary operators on '{}' values are not supported by Vili yet", self.tname(t)));
                }
                // An enum through its base integer (upstream `is_type_numeric`, M7).
                if !(numeric_like(t.native()) || t.core() == Core::Enum) {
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
            UnaryOp::Not if matches!(t.core(), Core::Array | Core::EnumArray | Core::Simd) => self.array_unary(e, op, t),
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
            UnaryOp::BitNot if matches!(t.core(), Core::Array | Core::EnumArray | Core::Simd) => self.array_unary(e, op, t),
            UnaryOp::BitNot if self.out.tt.is_wide_bit_set(t) => err(
                at(e.span),
                Category::Unsupported,
                "operations on bit_sets of more than 64 bits are not supported by Vili yet (only copies, transmutes and 'for in')",
            ),
            // The complement within the set's range (M7: core:rexcode `~Feature_Set{}`; Vili
            // refused `~` on every bit_set, though the lowering had it).
            UnaryOp::BitNot if t.core() == Core::BitSet => {
                let Some(crate::types::TypeKind::BitSet { lo, hi, .. }) = self.base_kind(t) else { unreachable!("a bit_set") };
                let bits = (hi - lo + 1) as u32;
                let full: i128 = if bits >= 64 { u64::MAX as i128 } else { (1i128 << bits) - 1 };
                let v = match o.val {
                    Some(ConstVal::Int(a)) => Some(ConstVal::Int(BigInt::from_i128(full & !a.to_i128().expect("a bit_set of at most 64 bits")))),
                    _ => None,
                };
                Ok(Operand::value(t, v))
            }
            UnaryOp::BitNot => {
                if t.is_untyped() && o.val.is_some() && t.is_integer() {
                    return err(at(e.span), Category::InvalidOp, format!("Bitwise not cannot be applied to untyped constants '~{}'", self.text(x)));
                }
                if t.is_untyped() && o.val.is_none() {
                    return Ok(Operand::value(t, None));
                }
                // Endian-specific integers too (M7, core:image/bng `x & ~Flag`): the bitwise
                // complement does not depend on the byte order.
                if matches!(t.core(), Core::EndianInt(i, _) if i.is_wide()) && o.val.is_none() {
                    return err(at(e.span), Category::Unsupported, format!("operator '~' on '{}' values is not supported by Vili yet", self.tname(t)));
                }
                let Some(it) = t.int_ty().or(match t.core() {
                    Core::EndianInt(i, _) => Some(i),
                    _ => None,
                }) else {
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

/// Largest integer constant Vili folds, in bits (M5.5, audit A-13). Upstream has no limit
/// and grows without bound (`X :: X0*X0*X0*X0` repeated needs gigabytes); Vili refuses,
/// as unsupported, any constant integer result wider than this, far beyond any type
/// (128 bits) and any shift (1,024 bits).
pub(super) const MAX_CONST_INT_BITS: u64 = 1 << 16;

pub(super) fn big_enough(v: BigInt, at_span: Span) -> PResult<BigInt> {
    if v.bits() > MAX_CONST_INT_BITS {
        return err(
            at(at_span),
            Category::Unsupported,
            format!("constant integer values wider than {MAX_CONST_INT_BITS} bits are not supported by Vili (this one has {} bits)", v.bits()),
        );
    }
    Ok(v)
}

impl<'a> Checker<'a> {
    /// The runtime procedures a run-time `f16`, complex or quaternion operation calls (M7,
    /// upstream `lb_emit_arith`): the `f16` conversions, `quo_complexN`, and
    /// `mul_quaternionN` / `quo_quaternionN`.
    pub(super) fn numeric_runtime(&mut self, op: BinaryOp, t: TypeId, span: Span) -> PResult<()> {
        let n = t.native();
        let elem16 = matches!(n.core(), Core::F16 | Core::Complex(32) | Core::Quaternion(64));
        if elem16 && !op.is_comparison() || n.core() == Core::F16 {
            for h in ["f16_to_f32", "f32_to_f16"] {
                self.runtime_proc(h, span)?;
            }
        }
        let name = match (n.core(), op) {
            (Core::Complex(32), BinaryOp::Quo) => "quo_complex32",
            (Core::Complex(64), BinaryOp::Quo) => "quo_complex64",
            (Core::Complex(_), BinaryOp::Quo) => "quo_complex128",
            (Core::Quaternion(64), BinaryOp::Mul) => "mul_quaternion64",
            (Core::Quaternion(128), BinaryOp::Mul) => "mul_quaternion128",
            (Core::Quaternion(_), BinaryOp::Mul) => "mul_quaternion256",
            (Core::Quaternion(64), BinaryOp::Quo) => "quo_quaternion64",
            (Core::Quaternion(128), BinaryOp::Quo) => "quo_quaternion128",
            (Core::Quaternion(_), BinaryOp::Quo) => "quo_quaternion256",
            _ => return Ok(()),
        };
        self.runtime_proc(name, span)?;
        Ok(())
    }
}

/// A number: an integer, float, `f16`, complex or quaternion (upstream `is_type_numeric`;
/// Vili's `TypeId::is_numeric` leaves out the M5 types).
fn numeric_like(t: TypeId) -> bool {
    t.is_numeric() || t.core() == Core::F16 || t.is_complex_like()
}
