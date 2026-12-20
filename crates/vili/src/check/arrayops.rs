//! Array programming (M7): the arithmetic, bitwise and unary operators on fixed arrays,
//! enumerated arrays and `#simd` vectors, element by element, following upstream
//! `check_binary_array_expr`, `check_binary_op` and `check_unary_op` (check_expr.cpp).
//!
//! Two operands of one array type operate element by element; an operand assignable to the
//! array type (a value of its element type, or an untyped constant) is broadcast. The
//! operator is checked against the innermost element type (`core_array_type`). Comparisons
//! are handled with the scalar comparisons; matrices are not covered here.
//!
//! Vili lowers each element as a scalar operation, unrolled: element types are those its
//! scalar arithmetic handles (integers up to 64 bits, floats including `f16`, booleans,
//! enums and bit_sets), and at most [`MAX_ELEMENT_OPS`] scalar operations per expression.
//! Other cases are refused explicitly.

use super::*;
use crate::types::TypeKind;

/// The most scalar operations one array expression is unrolled into.
pub const MAX_ELEMENT_OPS: u64 = 4096;

impl<'a> Checker<'a> {
    /// A fixed array, enumerated array or `#simd` vector: (element count, element type).
    pub(super) fn vector_like(&self, t: TypeId) -> Option<(u64, TypeId)> {
        match self.base_kind(t)? {
            TypeKind::Array { len, elem } | TypeKind::Simd { len, elem } => Some((len, elem)),
            TypeKind::EnumArray { len, elem, .. } => Some((len, elem)),
            _ => None,
        }
    }

    /// The innermost element type and the number of scalars in a value of type `t`.
    fn core_elem(&self, t: TypeId) -> (TypeId, u64) {
        let (mut t, mut n) = (t, 1u64);
        while let Some((len, elem)) = self.vector_like(t) {
            n = n.saturating_mul(len);
            t = elem;
        }
        (t, n)
    }

    /// `l op r` where either operand is an array (or `#simd` vector), the operator not a
    /// comparison.
    pub(super) fn array_binary(&mut self, op: BinaryOp, op_span: Span, l: &Expr, lo: &Operand, r: &Expr, ro: &Operand) -> PResult<Operand> {
        if op.is_logical() {
            return err(at(op_span), Category::InvalidOp, format!("Array programming is not allowed with the operator '{}'", op.symbol()));
        }
        let simd = |c: &Self, t: TypeId| matches!(c.base_kind(t), Some(TypeKind::Simd { .. }));
        // Upstream broadcasts to fixed arrays and `#simd` vectors only (`is_type_array`): an
        // enumerated array operates only with its own type.
        let arr = |c: &Self, t: TypeId| matches!(c.base_kind(t), Some(TypeKind::Array { .. }));
        // Upstream tries `x op y` with x the array and y assignable to x's type, then the
        // other way round; otherwise both must have one type (the scalar rules apply).
        let (t, other, oo) = if self.vector_like(lo.ty).is_some() && self.out.tt.identical(lo.ty, ro.ty) {
            (lo.ty, None, None)
        } else if (arr(self, lo.ty) && !arr(self, ro.ty)) || (simd(self, lo.ty) && !simd(self, ro.ty)) {
            (lo.ty, Some(r), Some(ro))
        } else if (arr(self, ro.ty) && !arr(self, lo.ty)) || (simd(self, ro.ty) && !simd(self, lo.ty)) {
            (ro.ty, Some(l), Some(lo))
        } else {
            // Two different array types: upstream's mismatch.
            self.unify(l, lo, r, ro, at(op_span), op.symbol())?;
            return err(
                at(op_span),
                Category::TypeMismatch,
                format!("Mismatched types in binary expression: '{}' vs '{}'", self.tname(lo.ty), self.tname(ro.ty)),
            );
        };
        if let (Some(x), Some(xo)) = (other, oo) {
            // An untyped constant converts to the array type (upstream `convert_to_typed`,
            // an error if it cannot); a typed value must be assignable to it, a value of
            // an element type at some depth (upstream `check_is_assignable_to`, silent:
            // otherwise the operands' types mismatch).
            if xo.ty.is_untyped() {
                self.convert(x, xo, t, "binary expression")?;
            } else if !self.broadcastable(xo.ty, t) {
                return err(
                    at(op_span),
                    Category::TypeMismatch,
                    format!("Mismatched types in binary expression '{}' : '{}' vs '{}'", self.text_of_binary(l, op, r), self.tname(lo.ty), self.tname(ro.ty)),
                );
            } else {
                self.convert(x, xo, t, "binary expression")?;
            }
        }
        let (core, n) = self.core_elem(t);
        self.element_op_allowed(op, op_span, t, core)?;
        if is_wide(core) || core.is_endian() || core.is_complex_like() || self.out.tt.is_wide_bit_set(core) {
            return err(
                at(op_span),
                Category::Unsupported,
                format!("operator '{}' on arrays of '{}' is not supported by Vili yet", op.symbol(), self.tname(core)),
            );
        }
        if n > MAX_ELEMENT_OPS {
            return err(
                at(op_span),
                Category::Unsupported,
                format!("operator '{}' on '{}' ({n} elements) is not supported by Vili yet (at most {MAX_ELEMENT_OPS})", op.symbol(), self.tname(t)),
            );
        }
        Ok(Operand::value(t, None))
    }

    /// A typed value of type `from` assignable to the array type `t`: of an element type at
    /// some depth (identical, or implicitly convertible).
    fn broadcastable(&self, from: TypeId, t: TypeId) -> bool {
        let mut t = t;
        while let Some((_, elem)) = self.vector_like(t) {
            if self.out.tt.identical(from, elem) || self.implicitly(from, elem) {
                return true;
            }
            t = elem;
        }
        false
    }

    fn text_of_binary(&self, l: &Expr, op: BinaryOp, r: &Expr) -> String {
        format!("{} {} {}", self.text(l), op.symbol(), self.text(r))
    }

    /// Upstream `check_binary_op` on the innermost element type `core` of `t`.
    fn element_op_allowed(&self, op: BinaryOp, op_span: Span, t: TypeId, core: TypeId) -> PResult<()> {
        let bit_set = matches!(self.base_kind(core), Some(TypeKind::BitSet { .. }));
        let num = if core.core() == Core::Enum { self.enum_base(core) } else { core.native() };
        let numeric = num.is_numeric() || num.core() == Core::F16 || num.is_complex_like();
        let simd = matches!(self.base_kind(t), Some(TypeKind::Simd { .. }));
        let fail = |msg: String| err(at(op_span), Category::InvalidOp, msg);
        match op {
            BinaryOp::Sub | BinaryOp::Add if bit_set => Ok(()),
            BinaryOp::Add if core.core() == Core::String || core == TypeId::UNTYPED_STRING => {
                fail("String concatenation is only allowed with constant strings".into())
            }
            BinaryOp::Quo if simd && num.is_integer() => fail(format!("Operator '{}' is not allowed with #simd types with integer elements", op.symbol())),
            BinaryOp::Mul | BinaryOp::Quo if bit_set => fail(format!("Operator '{}' is not allowed with bit sets", op.symbol())),
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Quo if !numeric => {
                fail(format!("Operator '{}' is only allowed with numeric expressions", op.symbol()))
            }
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Quo => Ok(()),
            BinaryOp::And | BinaryOp::Or | BinaryOp::Xor if !(num.is_integer() || core.is_boolean() || bit_set) => {
                fail(format!("Operator '{}' is only allowed with integers, booleans, or bit sets", op.symbol()))
            }
            BinaryOp::And | BinaryOp::Or | BinaryOp::Xor => Ok(()),
            BinaryOp::AndNot if !(num.is_integer() || bit_set) => fail(format!("Operator '{}' is only allowed with integers and bit sets", op.symbol())),
            BinaryOp::AndNot => Ok(()),
            BinaryOp::Mod | BinaryOp::ModMod if !(core.core() != Core::Enum && core.native().is_integer()) => {
                fail(format!("Operator '{}' is only allowed with integers", op.symbol()))
            }
            BinaryOp::Mod | BinaryOp::ModMod if simd => fail(format!("Operator '{}' is not allowed with #simd types with integer elements", op.symbol())),
            BinaryOp::Mod | BinaryOp::ModMod => Ok(()),
            _ => fail(format!("Operator '{}' is not allowed with arrays", op.symbol())),
        }
    }

    /// `-x`, `+x` and `~x` on an array or `#simd` vector `t` (upstream `check_unary_op` on
    /// `core_array_type`); `!` is not allowed on arrays.
    pub(super) fn array_unary(&mut self, e: &Expr, op: UnaryOp, t: TypeId) -> PResult<Operand> {
        let (core, n) = self.core_elem(t);
        let num = if core.core() == Core::Enum { self.enum_base(core) } else { core.native() };
        let bit_set = matches!(self.base_kind(core), Some(TypeKind::BitSet { .. }));
        match op {
            UnaryOp::Pos | UnaryOp::Neg => {
                if !(num.is_numeric() || num.core() == Core::F16 || num.is_complex_like()) {
                    let sym = if op == UnaryOp::Neg { "-" } else { "+" };
                    return err(at(e.span), Category::InvalidOp, format!("Operator '{sym}' is not allowed with '{}'", self.text(e).trim_start_matches(sym)));
                }
            }
            UnaryOp::BitNot => {
                if !(num.is_integer() || core.is_boolean() || bit_set) {
                    return err(at(e.span), Category::InvalidOp, "Operator '~' is only allowed with integers, booleans, or bit sets");
                }
            }
            UnaryOp::Not => return err(at(e.span), Category::InvalidOp, "Operator '!' is only allowed on boolean expressions"),
            _ => unreachable!("handled by the caller"),
        }
        if is_wide(core) || core.is_endian() || core.is_complex_like() || self.out.tt.is_wide_bit_set(core) {
            return err(at(e.span), Category::Unsupported, format!("unary operators on arrays of '{}' are not supported by Vili yet", self.tname(core)));
        }
        if n > MAX_ELEMENT_OPS {
            return err(
                at(e.span),
                Category::Unsupported,
                format!("unary operators on '{}' ({n} elements) are not supported by Vili yet (at most {MAX_ELEMENT_OPS})", self.tname(t)),
            );
        }
        Ok(Operand::value(t, None))
    }
}
