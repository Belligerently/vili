//! Implicit conversion (assignment of an operand to a target type), explicit conversions
//! and casts, and representability of constants (including the float rounding rules).

use super::*;
use crate::types::TypeKind;

impl<'a> Checker<'a> {
    /// Convert an operand to `target` (assignment semantics), recording the final type.
    pub(super) fn convert(&mut self, e: &Expr, op: &Operand, target: TypeId, context: &str) -> PResult<()> {
        if op.ty == TypeId::INVALID || target == TypeId::INVALID {
            return Ok(());
        }
        if let OpKind::TypeExpr(t) = op.kind
            && target.core() == Core::Typeid
        {
            // A type used as a `typeid` value.
            self.need_type_info(t);
            self.set_final(e, target, Some(ConstVal::Typeid(t)));
            return Ok(());
        }
        match op.kind {
            OpKind::Value => {}
            _ => {
                self.default_type_of(e, op)?;
            }
        }
        if target.core() == Core::Any && op.ty.core() != Core::Any {
            return self.convert_to_any(e, op);
        }
        if let Some(elem) = self.broadcast_elem(op.ty, target) {
            // Array programming: a value of the element type fills every element (upstream
            // `check_distance_between_types` / `convert_to_typed`). The expression keeps the
            // element type; the lowering broadcasts it.
            return self.convert(e, op, elem, context);
        }
        if op.ty == TypeId::UNTYPED_NIL {
            if !TypeTable::nillable(target.core()) {
                return err(at(e.span), Category::TypeMismatch, format!("Cannot convert 'nil' to '{}'", self.tname(target)));
            }
            self.set_final(e, target, None);
            return Ok(());
        }
        if op.ty.is_untyped() && op.val.is_none() {
            // An untyped non-constant shift such as `1 << n` takes its type from context.
            return self.retype(e, target);
        }
        if op.ty.is_untyped() {
            let val = op.val.clone().expect("untyped operands are constant");
            if target.core() == Core::Union {
                // An untyped constant goes to the variant its default type names.
                let dt = if op.ty == TypeId::UNTYPED_STRING { TypeId::STRING } else { op.ty.default_type() };
                if self.union_variants(target).contains(&dt) {
                    let converted = self.represent(e, &val, op.ty, dt, false)?;
                    self.set_final(e, dt, Some(converted));
                    return Ok(());
                }
            }
            let converted = self.represent(e, &val, op.ty, target, false)?;
            self.set_final(e, target, Some(converted));
            return Ok(());
        }
        if op.ty != target && self.implicitly(op.ty, target) {
            // The lowering converts (union construction, pointer to rawptr).
            return Ok(());
        }
        if op.ty != target {
            let what = self.text(e);
            return err(
                at(e.span),
                Category::TypeMismatch,
                format!("Cannot assign value '{what}' of type '{}' to '{}' in a {context}", self.tname(op.ty), self.tname(target)),
            );
        }
        self.set_final(e, target, op.val.clone());
        Ok(())
    }

    /// The element type a value of type `from` is broadcast to when assigned to `target`
    /// (`[N]T` or `#simd[N]T`), or `None` when it is assigned as a whole.
    pub(super) fn broadcast_elem(&self, from: TypeId, target: TypeId) -> Option<TypeId> {
        let elem = match self.base_kind(target)? {
            TypeKind::Array { elem, .. } | TypeKind::Simd { elem, .. } => elem,
            _ => return None,
        };
        if from == TypeId::INVALID || from == target || (!from.is_untyped() && self.implicitly(from, target)) {
            return None;
        }
        Some(elem)
    }

    pub(super) fn set_final(&mut self, e: &Expr, t: TypeId, v: Option<ConstVal>) {
        let mut cur = e;
        loop {
            self.out.set_ty(cur.id, t);
            if v.is_some() {
                self.out.set_const(cur.id, v.clone());
            }
            match cur.kind {
                ExprKind::Paren(inner) => cur = self.ex(inner),
                _ => break,
            }
        }
    }

    /// Representability of a constant in a target type (untyped conversion or explicit cast).
    pub(super) fn represent(&self, e: &Expr, v: &ConstVal, from: TypeId, to: TypeId, cast: bool) -> PResult<ConstVal> {
        let fail_cat = |cat: Category, msg: String| -> PResult<ConstVal> { err(at(e.span), cat, msg) };
        // The value's text is only needed for a diagnostic (formatting a constant allocates).
        let cannot = |kind: &str| {
            let desc = v.describe();
            if cast {
                format!("Cannot cast '{desc}' as '{}' from '{}'", self.tname(to), self.tname(from))
            } else {
                format!("Cannot {kind} numeric value '{desc}' to '{}' from '{}'", self.tname(to), self.tname(from))
            }
        };
        // Giving a constant a float type, exactly as upstream `check_representable_as_constant`
        // (dev-2026-12) does:
        // * an exact rational is rounded once, directly to the target format;
        // * an integer is rounded to f64 and then, for f32, rounded again (upstream's
        //   `check_update_float_precision`), which can differ from one rounding at halfway points;
        // * an already-rounded f64 value is narrowed with one rounding.
        // Overflow to infinity is an error only for exact (integer or rational) sources.
        let to_float = |t: TypeId| -> PResult<ConstVal> {
            let (r, exact) = match v {
                ConstVal::Float(FVal::Exact(q)) => (if t.core() == Core::F32 { q.to_f32() as f64 } else { q.to_f64() }, true),
                ConstVal::Int(i) => (if t.core() == Core::F32 { i.to_f64() as f32 as f64 } else { i.to_f64() }, true),
                ConstVal::Float(FVal::F64(f)) => (if t.core() == Core::F32 { *f as f32 as f64 } else { *f }, false),
                _ => unreachable!("only numeric constants reach float conversion"),
            };
            if exact && r.is_infinite() {
                return fail_cat(Category::ConstOverflow, cannot("convert"));
            }
            Ok(ConstVal::Float(FVal::F64(r)))
        };
        match (v, to.core()) {
            (ConstVal::Int(i), Core::Int(t)) => {
                if !t.contains(i) {
                    return fail_cat(Category::ConstOverflow, cannot("convert"));
                }
                Ok(ConstVal::Int(i.clone()))
            }
            (ConstVal::Float(f), Core::Int(t)) => match f.as_integer() {
                Some(i) if t.contains(&i) => Ok(ConstVal::Int(i)),
                _ => fail_cat(Category::ConstOverflow, cannot("convert")),
            },
            (ConstVal::Bool(b), Core::Int(_)) if cast => Ok(ConstVal::Int(BigInt::from_i128(*b as i128))),
            (ConstVal::Int(_) | ConstVal::Float(_), Core::F32 | Core::F64) => to_float(to),
            (ConstVal::Bool(b), Core::Bool) => Ok(ConstVal::Bool(*b)),
            (ConstVal::Str(s), Core::Cstring | Core::String) => Ok(ConstVal::Str(s.clone())),
            (ConstVal::Int(i), Core::Enum) if cast => {
                let bt = self.enum_base(to);
                match bt.int_ty() {
                    Some(it) if it.contains(i) => Ok(ConstVal::Int(i.clone())),
                    _ => fail_cat(Category::ConstOverflow, cannot("convert")),
                }
            }
            _ => {
                let desc = v.describe();
                fail_cat(
                    Category::TypeMismatch,
                    if cast {
                        format!("Cannot cast '{desc}' as '{}' from '{}'", self.tname(to), self.tname(from))
                    } else {
                        format!("Cannot convert '{desc}' to '{}' from '{}'", self.tname(to), self.tname(from))
                    },
                )
            }
        }
    }

    pub(super) fn coerce_untyped(&self, v: &ConstVal, from: TypeId, to: TypeId) -> ConstVal {
        match (v, from, to) {
            (ConstVal::Int(i), _, TypeId::UNTYPED_FLOAT) => ConstVal::Float(FVal::from_int(i)),
            _ => v.clone(),
        }
    }

    pub(super) fn conversion(&mut self, e: &Expr, to: TypeId, x: &Expr) -> PResult<Operand> {
        let o = self.expr(x, None)?;
        self.expect_value(x, &o)?;
        let from = o.ty;
        if from == TypeId::INVALID {
            return Ok(Operand::invalid());
        }
        let ok = match (from.core(), to.core()) {
            _ if from == to => true,
            (Core::UntypedString, Core::Cstring | Core::String) => true,
            (Core::UntypedBool | Core::Bool, Core::Bool) => true,
            (Core::UntypedBool | Core::Bool, Core::Int(_)) => true,
            (_, Core::Int(_) | Core::F32 | Core::F64) if from.is_numeric() => true,
            (Core::Enum, Core::Int(_) | Core::F32 | Core::F64) | (Core::Int(_) | Core::UntypedInt | Core::UntypedRune, Core::Enum) => true,
            (Core::UntypedNil, c) => TypeTable::nillable(c),
            // `[]u8` -> `string` (upstream `check_is_castable_to`; not the reverse).
            (Core::Slice, Core::String) => matches!(self.base_kind(from), Some(crate::types::TypeKind::Slice(el)) if el.core() == Core::Int(IntTy::U8)),
            // `cstring` -> `string`: a runtime call (`cstring_to_string`) unless constant.
            (Core::Cstring, Core::String) => {
                if o.val.is_none() {
                    self.runtime_proc("cstring_to_string", x.span)?;
                }
                true
            }
            _ if !from.is_untyped() => self.out.tt.convertible(from, to) || self.implicitly(from, to),
            _ => false,
        };
        if !ok {
            return err(at(x.span), Category::TypeMismatch, format!("Cannot cast '{}' as '{}' from '{}'", self.text(x), self.tname(to), self.tname(from)));
        }
        if o.val.is_none() && ((is_wide(from) && !to.is_integer()) || (is_wide(to) && !(from.is_integer() || from.is_boolean()))) {
            return no_wide(x.span, "this conversion");
        }
        if from.is_untyped() && o.val.is_none() {
            // `u8(1 << n)`: the shifted constant takes the target type (or `int` for floats).
            let t = if to.int_ty().is_some() { to } else { from.default_type() };
            self.retype(x, t)?;
            return Ok(Operand::value(to, None));
        }
        let const_target = matches!(to.core(), Core::Int(_) | Core::F32 | Core::F64 | Core::Bool | Core::Enum | Core::String | Core::Cstring);
        if o.val.is_some() && !const_target {
            if from.is_untyped() {
                let dt = self.default_type_of(x, &o)?;
                self.convert(x, &o, dt, "conversion")?;
            }
            return Ok(Operand::value(to, None));
        }
        if let Some(v) = &o.val {
            let v = self.represent(x, v, from, to, true)?;
            if from.is_untyped() {
                self.set_final(x, to, Some(v.clone()));
            }
            let _ = e;
            return Ok(Operand::value(to, Some(v)));
        }
        Ok(Operand::value(to, None))
    }

    /// Implicit conversion of a typed value (assignment): pointers to `rawptr`, a variant to
    /// its union.
    pub(super) fn implicitly(&self, from: TypeId, to: TypeId) -> bool {
        if from == to || self.out.tt.assignable(from, to) {
            return true;
        }
        to.core() == Core::Union && self.union_variants(to).contains(&from)
    }

    pub(super) fn union_variants(&self, t: TypeId) -> Vec<TypeId> {
        match self.base_kind(t) {
            Some(crate::types::TypeKind::Union(u)) => u.variants.to_vec(),
            _ => Vec::new(),
        }
    }

    pub(super) fn enum_base(&self, t: TypeId) -> TypeId {
        match self.base_kind(t) {
            Some(crate::types::TypeKind::Enum(e)) => e.base,
            _ => TypeId::int(IntTy::Int),
        }
    }

    /// Typed constant results must be representable (Odin does not wrap constants).
    pub(super) fn check_typed_const(&self, l: &Expr, op: BinaryOp, r: &Expr, v: ConstVal, t: TypeId) -> PResult<ConstVal> {
        match (&v, t.core()) {
            (ConstVal::Int(i), Core::Int(it)) if !it.contains(i) => err(
                at(l.span),
                Category::ConstOverflow,
                format!("Numeric value '{}' from '{} {} {}' cannot be represented by '{}'", i.to_decimal(), self.text(l), op.symbol(), self.text(r), it.name()),
            ),
            (ConstVal::Float(f), Core::F32) => Ok(ConstVal::Float(FVal::F64(f.to_f32() as f64))),
            (ConstVal::Float(f), Core::F64) => Ok(ConstVal::Float(FVal::F64(f.to_f64()))),
            _ => Ok(v),
        }
    }
}
