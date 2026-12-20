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
        // An untyped string constant to a `u8`, `u16` or `rune` array of as many elements
        // (upstream `convert_to_typed`; M7, core:odin/doc-format `magic != Magic_String`).
        if op.ty == TypeId::UNTYPED_STRING
            && let Some(ConstVal::Str(s)) = &op.val
            && let Some(TypeKind::Array { len, elem }) = self.base_kind(target)
            && crate::types::string_array_elems(s, elem.core()).is_some_and(|(n, _)| n == len)
        {
            self.set_final(e, target, op.val.clone());
            return Ok(());
        }
        if let Some(elem) = self.broadcast_elem(op.ty, target) {
            // Array programming: a value of the element type fills every element (upstream
            // `check_distance_between_types` / `convert_to_typed`). The expression keeps the
            // element type; the lowering broadcasts it.
            return self.convert(e, op, elem, context);
        }
        if op.ty == TypeId::UNTYPED_NIL {
            if !self.out.tt.has_nil(target) {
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
                // An untyped constant goes to the variant it is closest to (upstream
                // `convert_to_typed` with `check_distance_between_types`; M5: before, only
                // the variant its default type names, so `union{^T, i64}` refused `5`).
                let mut best: Vec<(u32, TypeId)> = Vec::new();
                for v in self.union_variants(target) {
                    let Some(d) = self.untyped_const_distance(e, &val, op.ty, v) else { continue };
                    match best.first() {
                        Some(&(bd, _)) if d > bd => {}
                        Some(&(bd, _)) if d == bd => best.push((d, v)),
                        _ => best = vec![(d, v)],
                    }
                }
                if best.len() == 1 {
                    let vt = best[0].1;
                    let converted = self.represent(e, &val, op.ty, vt, false)?;
                    self.set_final(e, vt, Some(converted));
                    return Ok(());
                }
                // No basic variant: an array variant whose elements represent it, filled with
                // it (M5.5 hardening, upstream test `const_array_broadcast`).
                if best.is_empty() {
                    let arrays: Vec<(TypeId, TypeId)> = self
                        .union_variants(target)
                        .into_iter()
                        .filter_map(|v| match self.base_kind(v) {
                            Some(TypeKind::Array { elem, .. }) => self.untyped_const_distance(e, &val, op.ty, elem).map(|_| (v, elem)),
                            _ => None,
                        })
                        .collect();
                    if let [(_, elem)] = arrays.as_slice() {
                        let converted = self.represent(e, &val, op.ty, *elem, false)?;
                        self.set_final(e, *elem, Some(converted));
                        return Ok(());
                    }
                    best = arrays.into_iter().map(|(v, _)| (0, v)).collect();
                }
                if best.len() > 1 {
                    let names: Vec<String> = best.iter().map(|&(_, v)| format!("'{}'", self.tname(v))).collect();
                    return err(
                        at(e.span),
                        Category::TypeMismatch,
                        format!("Ambiguous type conversion to '{}', which variant did you mean: {}", self.tname(target), names.join(", ")),
                    );
                }
            }
            // A numeric constant to a complex or quaternion type (M5.5 hardening, upstream
            // test `equal_proc_dependencies`): the constant is the real part, given the
            // component type; the lowering converts it, as for a cast.
            if target.is_complex_like() && matches!(val, ConstVal::Int(_) | ConstVal::Float(_)) {
                let comp = match target.native().core() {
                    Core::Complex(32) | Core::Quaternion(64) => TypeId::F16,
                    Core::Complex(64) | Core::Quaternion(128) => TypeId::F32,
                    _ => TypeId::F64,
                };
                let converted = self.represent(e, &val, op.ty, comp, false)?;
                self.set_final(e, comp, Some(converted));
                return Ok(());
            }
            let converted = self.represent(e, &val, op.ty, target, false)?;
            self.set_final(e, target, Some(converted));
            return Ok(());
        }
        if op.ty != target && self.implicitly(op.ty, target) {
            // The lowering converts (union construction, pointer to rawptr).
            return Ok(());
        }
        // A comparison is an untyped boolean upstream: it converts to any boolean type
        // (M5.5, found by `--check-all` in core:sys/posix: `-> b32 { return a.s6_addr == 0 }`).
        // Vili types it `bool`; the lowering widens it.
        if op.ty == TypeId::BOOL && target.is_boolean() && self.untyped_bool_expr(e) {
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

    /// Is `e` a comparison, or `!`, `&&` or `||` of comparisons (an untyped boolean upstream)?
    pub(super) fn untyped_bool_expr(&self, e: &Expr) -> bool {
        match strip_parens(self.file, e).kind {
            ExprKind::Binary { op, .. } if op.is_comparison() || matches!(op, BinaryOp::In | BinaryOp::NotIn) => true,
            ExprKind::Binary { op: BinaryOp::CmpAnd | BinaryOp::CmpOr, l, r, .. } => self.untyped_bool_expr(self.ex(l)) && self.untyped_bool_expr(self.ex(r)),
            ExprKind::Unary { op: UnaryOp::Not, x } => self.untyped_bool_expr(self.ex(x)),
            _ => false,
        }
    }

    /// Upstream `check_distance_between_types` for an untyped constant and a basic type:
    /// 1 for the constant's default type, 2 for another type of its family, 3 for a type of
    /// another family that represents it; `None` when it does not fit (non-basic types).
    fn untyped_const_distance(&self, e: &Expr, val: &ConstVal, from: TypeId, to: TypeId) -> Option<u32> {
        let base = self.out.tt.base(to)?;
        let family = |t: TypeId| match t.core() {
            Core::Int(_) | Core::EndianInt(..) | Core::UntypedInt | Core::UntypedRune => 1,
            Core::F16 | Core::F32 | Core::F64 | Core::EndianFloat(..) | Core::UntypedFloat => 2,
            c if t.is_boolean() || c == Core::UntypedBool => 3,
            Core::String | Core::Cstring | Core::String16 | Core::Cstring16 | Core::UntypedString => 4,
            Core::Complex(_) => 5,
            Core::Quaternion(_) => 6,
            Core::Rawptr | Core::Typeid => 7,
            _ => 0,
        };
        let fb = family(base);
        if fb == 0 || self.represent(e, val, from, to, false).is_err() {
            return None;
        }
        let dt = if from == TypeId::UNTYPED_STRING { TypeId::STRING } else { from.default_type() };
        Some(if fb != family(from) {
            3
        } else if self.out.tt.identical(base, dt) {
            1
        } else {
            2
        })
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
        // Upstream `check_is_assignable_to_with_score`: only a value assignable to the
        // element is broadcast (M7: `x: [3]u8 = #load(..)` named the element type), or one
        // that broadcasts into the element in turn (`[4][8]Item = Item{..}`, upstream test
        // `const_array_broadcast`; the M7 check above first missed this nesting).
        if !from.is_untyped()
            && !self.implicitly(from, elem)
            && self.broadcast_elem(from, elem).is_none()
            && !matches!(self.base_kind(from), None | Some(TypeKind::Named { .. } | TypeKind::Predeclared))
        {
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
        // An endian-specific type holds the values of its native type (M5).
        if to.is_endian() && !matches!(v, ConstVal::Str(_) | ConstVal::Typeid(_)) {
            return self.represent(e, v, from, to.native(), cast);
        }
        // A `rawptr` constant is an address (upstream: `rawptr` is a constant type;
        // `NULL :: rawptr(uintptr(0))` in core:c; M5.5).
        if to.core() == Core::Rawptr && matches!(v, ConstVal::Int(_)) {
            return self.represent(e, v, from, TypeId::int(IntTy::Uintptr), cast);
        }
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
        // f16 (M5), as upstream: an exact rational rounds once to binary16; anything else is
        // only rounded to f32 precision here (`check_update_float_precision`, an upstream TODO)
        // and narrowed to binary16 when emitted; an exact source that overflows binary16 is an
        // error. NaN payloads are kept (`floatbits`).
        let to_float = |t: TypeId| -> PResult<ConstVal> {
            use crate::floatbits::{f16_to_f64, f64_to_f16, round_to_f32};
            let narrow = matches!(t.core(), Core::F32 | Core::F16);
            let (r, exact) = match v {
                ConstVal::Float(FVal::Exact(q)) => (
                    match t.core() {
                        Core::F16 => q.to_f16(),
                        Core::F32 => q.to_f32() as f64,
                        _ => q.to_f64(),
                    },
                    true,
                ),
                ConstVal::Int(i) => (if narrow { round_to_f32(i.to_f64()) } else { i.to_f64() }, true),
                ConstVal::Float(FVal::F64(f)) => (if narrow { round_to_f32(*f) } else { *f }, false),
                _ => unreachable!("only numeric constants reach float conversion"),
            };
            if exact && (r.is_infinite() || r.is_nan() || (t.core() == Core::F16 && f16_to_f64(f64_to_f16(r)).is_infinite())) {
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
            (ConstVal::Int(_) | ConstVal::Float(_), Core::F16 | Core::F32 | Core::F64) => to_float(to),
            (ConstVal::Bool(b), Core::Bool | Core::B8 | Core::B16 | Core::B32 | Core::B64) => Ok(ConstVal::Bool(*b)),
            // `string16`/`cstring16` constants (M5) keep their UTF-8 text; the lowering
            // encodes them as UTF-16, as upstream's `string_to_string16`.
            (ConstVal::Str(s), Core::Cstring | Core::String | Core::String16 | Core::Cstring16) => Ok(ConstVal::Str(s.clone())),
            (ConstVal::Int(i), Core::Enum) if cast => {
                let bt = self.enum_base(to);
                match bt.int_ty() {
                    Some(it) if it.contains(i) => Ok(ConstVal::Int(i.clone())),
                    _ => fail_cat(Category::ConstOverflow, cannot("convert")),
                }
            }
            // An integral float constant cast to an enum (M5: `Flag(f64(2))`; upstream's
            // `core_type` of an enum is its integer base type).
            (ConstVal::Float(f), Core::Enum) if cast => {
                let bt = self.enum_base(to);
                match (f.as_integer(), bt.int_ty()) {
                    (Some(i), Some(it)) if it.contains(&i) => Ok(ConstVal::Int(i)),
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
        // An implicit selector or untyped compound literal takes the target type (upstream
        // `check_cast` checks the operand with it as the hint; M5.5: `Major(.Bytes)` in
        // `core:encoding/cbor`).
        let hint = match strip_parens(self.file, x).kind {
            ExprKind::ImplicitSel(_) | ExprKind::Compound { ty: None, .. } => Some(to),
            _ => None,
        };
        let o = self.expr(x, hint)?;
        self.expect_value(x, &o)?;
        let from = o.ty;
        if from == TypeId::INVALID {
            return Ok(Operand::invalid());
        }
        // An integer-backed `bit_field` casts as its backing integer (M7, upstream
        // `core_type`): to and from any integer or float type, a constant representable.
        let bf_int = |s: &Self, t: TypeId| match s.base_kind(t) {
            Some(TypeKind::BitField(b)) => Some(s.out.tt.base(b.backing).unwrap_or(b.backing)).filter(|c| c.is_integer()),
            _ => None,
        };
        let (fi, ti) = (bf_int(self, from), bf_int(self, to));
        if !self.out.tt.identical(from, to) && (fi.is_some() || ti.is_some()) {
            let (f2, t2) = (fi.unwrap_or(from), ti.unwrap_or(to));
            let numeric = |t: TypeId| t.is_integer() || t.is_any_float() || matches!(t.core(), Core::UntypedInt | Core::UntypedFloat | Core::UntypedRune);
            if numeric(f2) && numeric(t2) {
                if let Some(v) = &o.val {
                    let v = self.represent(x, v, from, t2, true)?;
                    if from.is_untyped() {
                        self.set_final(x, t2, Some(v));
                    }
                }
                return Ok(Operand::value(to, None));
            }
        }
        // A basic constant cast to an array or `#simd` type of a basic element (upstream
        // `check_cast_internal`, M5: `#simd[4]u8(u8(0xff))`, `simd.u8x16(0xff)`): the value,
        // representable as the element, in every element; still a constant.
        if let Some(v) = &o.val
            && let Some(TypeKind::Array { elem, .. } | TypeKind::Simd { elem, .. }) = self.base_kind(to)
            && from.is_predeclared()
            && elem.is_predeclared()
            && elem != to
        {
            let v = self.represent(x, v, from, elem, true)?;
            if from.is_untyped() {
                self.set_final(x, elem, Some(v.clone()));
            }
            // Upstream keeps a `#simd` result constant, but not an array one ("is not a
            // compile-time known constant" as a constant's value).
            let simd = matches!(self.base_kind(to), Some(TypeKind::Simd { .. }));
            return Ok(Operand::value(to, simd.then_some(v)));
        }
        // A non-constant scalar to an array or `#simd` type whose element it casts to, and a
        // `#simd` vector to another of the same length, lane by lane (upstream
        // `check_is_castable_to`; M7, core:compress/deflate `simd.u8x16(c)` and core:hash
        // `cast(#simd[16]u32)bytes`). Plain integer, float and boolean elements only.
        let plain = |t: TypeId| matches!(t.core(), Core::Int(i) if !i.is_wide()) || matches!(t.core(), Core::F32 | Core::F64) || t.is_boolean();
        if o.val.is_none()
            && let Some(TypeKind::Array { elem, .. } | TypeKind::Simd { elem, .. }) = self.base_kind(to)
            && plain(from)
            && plain(elem)
            && !(from.is_boolean() && !elem.is_boolean() && !elem.is_integer())
            && !(elem.is_boolean() && !from.is_boolean())
        {
            if from.is_untyped() {
                self.retype(x, from.default_type())?;
            }
            return Ok(Operand::value(to, None));
        }
        if let (Some(TypeKind::Simd { len: a, elem: fe }), Some(TypeKind::Simd { len: b, elem: te })) = (self.base_kind(from), self.base_kind(to))
            && a == b
            && from != to
            && plain(fe)
            && plain(te)
            && fe.is_boolean() == te.is_boolean()
        {
            return Ok(Operand::value(to, None));
        }
        // An untyped constant to a union: as an assignment, to the variant it is
        // representable in (M5.5: `U(1)`; upstream `check_is_castable_to`). M7.5: the one
        // variant it fits, not only its default type (`Maybe(u64)(2)`, tests/core/archive),
        // and the assignment's ambiguity error otherwise.
        if from.is_untyped() && from != TypeId::UNTYPED_NIL && to.core() == Core::Union {
            self.convert(x, &o, to, "cast")?;
            return Ok(Operand::value(to, None));
        }
        // Any value to `any`, as an assignment boxes it (M5.5: `switch x in any(v)`;
        // upstream `check_is_castable_to`).
        if to.core() == Core::Any && from.core() != Core::Any && from != TypeId::UNTYPED_NIL {
            self.convert(x, &o, to, "cast")?;
            return Ok(Operand::value(to, None));
        }
        let ok = match (from.core(), to.core()) {
            _ if from == to => true,
            // A constant `cstring` has no address to cast to a pointer (M7, an accepted-invalid
            // program: upstream checks the constant is representable as the pointer type).
            (Core::Cstring | Core::Cstring16, Core::Pointer | Core::Rawptr | Core::MultiPointer) if matches!(o.val, Some(ConstVal::Str(_))) => false,
            // A `bit_field` and the core type of its backing type, either way (M7, upstream
            // `check_is_castable_to`): the same bits.
            (Core::BitField, _) | (_, Core::BitField) => {
                let (bf, other) = if from.core() == Core::BitField { (from, to) } else { (to, from) };
                match self.base_kind(bf) {
                    Some(TypeKind::BitField(b)) => {
                        let core = self.out.tt.base(b.backing).unwrap_or(b.backing);
                        self.out.tt.identical(core, other)
                    }
                    _ => false,
                }
            }
            (Core::UntypedString, Core::Cstring | Core::String | Core::String16 | Core::Cstring16) => true,
            // Any boolean type to any other (M5: `b8(true)`).
            _ if from.is_boolean() && to.is_boolean() => true,
            // Booleans to integers, endian-specific ones included (M5.5, upstream test
            // `bool_to_be_conversion`).
            (_, Core::Int(_) | Core::EndianInt(..)) if from.is_boolean() => true,
            (_, Core::Int(_) | Core::F32 | Core::F64) if from.is_numeric() => true,
            // M5: `f16`, endian, complex and quaternion targets of untyped constants.
            (Core::UntypedInt | Core::UntypedFloat | Core::UntypedRune, _) if to.is_number() || to.is_complex_like() => true,
            (Core::Enum, Core::Int(_) | Core::F32 | Core::F64) | (Core::Int(_) | Core::UntypedInt | Core::UntypedRune, Core::Enum) => true,
            // Endian-specific integers too (M7, core:image `PNG_Chunk_Type(u32be(..))`).
            (Core::Enum, Core::EndianInt(..)) | (Core::EndianInt(..), Core::Enum) => true,
            // Upstream's `core_type` of an enum is its integer base type (M5): enums cast
            // to and from other enums, floats and booleans like integers.
            (Core::Enum, Core::Enum) | (Core::F32 | Core::F64, Core::Enum) => true,
            (Core::Enum, _) if to.is_boolean() => true,
            (_, Core::Enum) if from.is_boolean() => true,
            (Core::UntypedNil, _) => self.out.tt.has_nil(to),
            // `[]u8` -> `string` (upstream `check_is_castable_to`; not the reverse).
            (Core::Slice, Core::String) => matches!(self.base_kind(from), Some(crate::types::TypeKind::Slice(el)) if el.core() == Core::Int(IntTy::U8)),
            // `[]u16` -> `string16` (M5).
            (Core::Slice, Core::String16) => matches!(self.base_kind(from), Some(crate::types::TypeKind::Slice(el)) if el.core() == Core::Int(IntTy::U16)),
            // `cstring` -> `string`: a runtime call (`cstring_to_string`) unless constant.
            (Core::Cstring, Core::String) => {
                if o.val.is_none() {
                    self.runtime_proc("cstring_to_string", x.span)?;
                }
                true
            }
            // `cstring16` -> `string16` (M5): `runtime.cstring16_to_string16`.
            (Core::Cstring16, Core::String16) if o.val.is_none() => {
                self.runtime_proc("cstring16_to_string16", x.span)?;
                true
            }
            _ if !from.is_untyped() => self.out.tt.convertible(from, to) || self.implicitly(from, to),
            _ => false,
        };
        if !ok {
            // Arrays of the same length cast element by element upstream (#7477); Vili does
            // not implement that yet (M5.5).
            if let (Some(TypeKind::Array { len: a, .. }), Some(TypeKind::Array { len: b, .. })) = (self.base_kind(from), self.base_kind(to))
                && a == b
            {
                return err(at(x.span), Category::Unsupported, "element-wise casts between array types are not supported by Vili yet");
            }
            return err(at(x.span), Category::TypeMismatch, format!("Cannot cast '{}' as '{}' from '{}'", self.text(x), self.tname(to), self.tname(from)));
        }
        let (nf, nt) = (from.native(), to.native());
        if o.val.is_none() && (is_wide(nf) || is_wide(nt)) {
            // M5: 128-bit integers <-> floats call the runtime's compiler-rt procedures
            // (`__floattidf`, `__fixdfti`, ...), as the official compiler's code does. A
            // float source converts exactly to `f64` first. M7: an `f32`/`f16` target is
            // converted from the `f64` result, rounding twice, exactly as upstream
            // (`lb_emit_conv`); Vili refused this before, to avoid the double rounding.
            if is_wide(nf) && nt.is_any_float() {
                self.runtime_proc(if nf.signed() { "floattidf" } else { "floattidf_unsigned" }, x.span)?;
            } else if is_wide(nt) && nf.is_any_float() {
                self.runtime_proc(if nt.signed() { "fixdfti" } else { "fixunsdfti" }, x.span)?;
                if nf.core() == Core::F16 {
                    self.runtime_proc("f16_to_f32", x.span)?;
                }
            } else if (is_wide(nf) && !nt.is_integer()) || (is_wide(nt) && !(nf.is_integer() || nf.is_boolean())) {
                return no_wide(x.span, "this conversion");
            }
        }
        // `f16` conversions call the runtime's helpers (`lower/numconv.rs`).
        let f16ish = |t: TypeId| matches!(t.native().core(), Core::F16 | Core::Complex(32) | Core::Quaternion(64));
        if o.val.is_none() && from != to && (f16ish(from) || f16ish(to)) {
            for h in ["f16_to_f32", "f32_to_f16", "f64_to_f16"] {
                self.runtime_proc(h, x.span)?;
            }
        }
        if from == TypeId::UNTYPED_NIL {
            // `rawptr(nil)`: `nil` takes the (nillable) target type.
            self.convert(x, &o, to, "conversion")?;
            return Ok(Operand::value(to, None));
        }
        if from.is_untyped() && o.val.is_none() {
            // `u8(1 << n)`: the shifted constant takes the target type (or `int` for floats).
            let t = if to.int_ty().is_some() { to } else { from.default_type() };
            self.retype(x, t)?;
            return Ok(Operand::value(to, None));
        }
        // Basic targets keep a constant, which must be representable (upstream
        // `check_cast_internal`): only a boolean constant is a boolean (M5: `b32(i64(1))` is
        // refused, as upstream).
        let const_target = (to.core() == Core::Rawptr && matches!(o.val, Some(ConstVal::Int(_))))
            || matches!(
                to.core(),
                Core::Int(_)
                    | Core::EndianInt(..)
                    | Core::EndianFloat(..)
                    | Core::F16
                    | Core::F32
                    | Core::F64
                    | Core::Bool
                    | Core::B8
                    | Core::B16
                    | Core::B32
                    | Core::B64
                    | Core::Enum
                    | Core::String
                    | Core::Cstring
                    // M7 (upstream `tests/core/strings`): `string16("abc")` is a UTF-16
                    // constant. Without this it became a `string` value, and its UTF-8 bytes
                    // were read as UTF-16 units.
                    | Core::String16
                    | Core::Cstring16
            );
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
        // A variant by type identity, or (upstream `check_distance_between_types`) a
        // procedure variant whose base type is the value's (M5: a `proc "contextless"()`
        // is a `Thread_Local_Cleaner_Contextless :: #type proc "contextless" ()`).
        to.core() == Core::Union && self.union_variants(to).iter().any(|&v| self.out.tt.variant_matches(v, from))
    }

    /// The array variant of union `u` a value of type `from` (not itself a variant) is
    /// broadcast into (M5.5 hardening).
    pub(super) fn union_broadcast_variant(&self, u: TypeId, from: TypeId) -> Option<TypeId> {
        let vs = self.union_variants(u);
        if vs.iter().any(|&v| self.out.tt.variant_matches(v, from)) {
            return None;
        }
        vs.into_iter().find(|&v| matches!(self.base_kind(v), Some(TypeKind::Array { elem, .. }) if self.out.tt.identical(elem, from)))
    }

    /// Upstream `type_info_variant_shim_type` (M7.5): `runtime.Type_Info.variant` holds
    /// `^Type_Info_X`, and the deprecated by-value `case Type_Info_X:` and `.(Type_Info_X)`
    /// on it stand for the variant `^Type_Info_X` (upstream warns; Vili accepts silently).
    /// The variant, when `t` is such a value type on that union.
    pub(super) fn variant_shim(&mut self, u: TypeId, t: TypeId) -> Option<TypeId> {
        let variants = self.union_variants(u);
        if variants.contains(&t) {
            return None;
        }
        let p = self.out.tt.pointer(t);
        if !variants.contains(&p) {
            return None;
        }
        // `base:runtime`, also when it is only imported (without `--runtime`).
        let rt = self.prog.runtime.or_else(|| self.prog.pkg_dirs.iter().position(|d| d.ends_with("base/runtime")))?;
        let n = self.file.names.lookup("Type_Info")?;
        let sym = self.pkg_scopes.get(rt)?.get(&n).copied()?;
        self.resolve_sym(sym).ok()?;
        let SymKind::TypeName(ti) = self.out.syms[sym].kind else { return None };
        let Some(crate::types::TypeKind::Struct(st)) = self.base_kind(ti) else { return None };
        let name = self.out.tt.names.lookup("variant")?;
        let field = st.fields.iter().find(|f| f.name == name)?;
        (self.out.tt.base(field.ty) == self.out.tt.base(u)).then_some(p)
    }

    pub(super) fn union_variants(&self, t: TypeId) -> Vec<TypeId> {
        match self.base_kind(t) {
            Some(crate::types::TypeKind::Union(u)) => u.variants.to_vec(),
            _ => Vec::new(),
        }
    }

    /// Whether `t` is an enum or bit_set with a big-endian base (M7): native in registers, swapped in
    /// memory.
    pub(super) fn swapped_in_memory(&self, t: TypeId) -> bool {
        self.out.tt.swapped_in_memory(t)
    }

    pub(super) fn enum_base(&self, t: TypeId) -> TypeId {
        self.out.tt.enum_base(t).unwrap_or(TypeId::int(IntTy::Int))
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
