//! `base:intrinsics` procedures Vili supports (M4). Upstream declares them in the
//! compiler (`checker_builtin_procs.hpp`, checked in `check_builtin.cpp`); there is no
//! source package to parse. Every other intrinsic is refused as unsupported by name.

use super::*;
use crate::types::TypeKind;

/// An intrinsic procedure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intr {
    /// Calls the program's entry point (the user's `main`).
    EntryPoint,
    MemCopy,
    MemCopyNonOverlapping,
    MemZero,
    MemZeroVolatile,
    PtrOffset,
    PtrSub,
    UnalignedLoad,
    UnalignedStore,
    VolatileLoad,
    VolatileStore,
    OverflowAdd,
    OverflowSub,
    OverflowMul,
    CountOnes,
    CountZeros,
    CountTrailingZeros,
    CountLeadingZeros,
    ByteSwap,
    ReverseBits,
    Trap,
    DebugTrap,
    Expect,
    Sqrt,
    // Compile-time queries (constant results).
    HasTargetFeature,
    TypeIsInteger,
    TypeIsUnsigned,
    TypeIsFloat,
    TypeIsBoolean,
    TypeIsString,
    TypeIsPointer,
    TypeIsArray,
    TypeIsSlice,
    TypeIsProc,
    TypeIsStruct,
    TypeIsUnion,
    /// `constant_log2(N)` (M5).
    ConstantLog2,
    /// `type_is_superset_of(Super, Sub)` (M5).
    TypeIsSupersetOf,
    TypeIsEnum,
    TypeBitSetUnderlyingType,
    TypeIsInternallyPointerLike,
    TypeIsOrdered,
    /// M5: upstream `is_type_comparable` / `is_type_simple_compare`.
    TypeIsComparable,
    TypeIsSimpleCompare,
    /// M5: further upstream type predicates.
    TypeIsEndianPlatform,
    TypeIsEndianLittle,
    TypeIsEndianBig,
    TypeIsAny,
    TypeIsBitSet,
    AtomicTypeIsLockFree,
    TypeIsCstring,
    TypeIsCstring16,
    TypeIsString16,
    TypeIsDynamicArray,
    TypeIsEnumeratedArray,
    TypeIsMap,
    TypeIsMultiPointer,
    TypeIsTypeid,
    TypeIsSimdVector,
    TypeIsNamed,
    TypeIsComplex,
    TypeIsQuaternion,
    TypeIsMatrix,
    TypeIsRune,
    TypeIntegerToUnsigned,
    TypeIntegerToSigned,
    // Map support (constant data and generated procedures; `check/maps.rs`).
    TypeMapInfo,
    TypeMapCellInfo,
    TypeHasherProc,
    TypeEqualProc,
    /// A `simd_*` lane-wise operation.
    Simd(SimdOp),
}

/// `simd_*` intrinsics (upstream `lb_build_builtin_simd_proc`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimdOp {
    Add,
    Sub,
    Mul,
    Div,
    Shl,
    Shr,
    ShlMasked,
    ShrMasked,
    BitAnd,
    BitOr,
    BitXor,
    BitAndNot,
    Neg,
    Abs,
    Min,
    Max,
    LanesEq,
    LanesNe,
    LanesLt,
    LanesLe,
    LanesGt,
    LanesGe,
    Extract,
    Replace,
    ReduceMin,
    ReduceMax,
    ReduceAnd,
    ReduceOr,
    ReduceXor,
    ExtractLsbs,
    ExtractMsbs,
    Select,
    Indices,
}

const TABLE: &[(&str, Intr)] = &[
    ("__entry_point", Intr::EntryPoint),
    ("mem_copy", Intr::MemCopy),
    ("mem_copy_non_overlapping", Intr::MemCopyNonOverlapping),
    ("mem_zero", Intr::MemZero),
    ("mem_zero_volatile", Intr::MemZeroVolatile),
    ("ptr_offset", Intr::PtrOffset),
    ("ptr_sub", Intr::PtrSub),
    ("unaligned_load", Intr::UnalignedLoad),
    ("unaligned_store", Intr::UnalignedStore),
    ("volatile_load", Intr::VolatileLoad),
    ("volatile_store", Intr::VolatileStore),
    ("overflow_add", Intr::OverflowAdd),
    ("overflow_sub", Intr::OverflowSub),
    ("overflow_mul", Intr::OverflowMul),
    ("count_ones", Intr::CountOnes),
    ("count_zeros", Intr::CountZeros),
    ("count_trailing_zeros", Intr::CountTrailingZeros),
    ("count_leading_zeros", Intr::CountLeadingZeros),
    ("byte_swap", Intr::ByteSwap),
    ("reverse_bits", Intr::ReverseBits),
    ("trap", Intr::Trap),
    ("expect", Intr::Expect),
    ("sqrt", Intr::Sqrt),
    ("has_target_feature", Intr::HasTargetFeature),
    ("type_is_integer", Intr::TypeIsInteger),
    ("type_is_unsigned", Intr::TypeIsUnsigned),
    ("type_is_float", Intr::TypeIsFloat),
    ("type_is_boolean", Intr::TypeIsBoolean),
    ("type_is_string", Intr::TypeIsString),
    ("type_is_pointer", Intr::TypeIsPointer),
    ("type_is_array", Intr::TypeIsArray),
    ("type_is_slice", Intr::TypeIsSlice),
    ("type_is_proc", Intr::TypeIsProc),
    ("type_is_struct", Intr::TypeIsStruct),
    ("type_is_union", Intr::TypeIsUnion),
    ("constant_log2", Intr::ConstantLog2),
    ("type_is_superset_of", Intr::TypeIsSupersetOf),
    ("type_is_enum", Intr::TypeIsEnum),
    ("type_bit_set_underlying_type", Intr::TypeBitSetUnderlyingType),
    ("type_is_internally_pointer_like", Intr::TypeIsInternallyPointerLike),
    ("type_is_ordered", Intr::TypeIsOrdered),
    ("type_is_comparable", Intr::TypeIsComparable),
    ("type_is_simple_compare", Intr::TypeIsSimpleCompare),
    ("type_is_endian_platform", Intr::TypeIsEndianPlatform),
    ("type_is_endian_little", Intr::TypeIsEndianLittle),
    ("type_is_endian_big", Intr::TypeIsEndianBig),
    ("type_is_any", Intr::TypeIsAny),
    ("type_is_bit_set", Intr::TypeIsBitSet),
    ("atomic_type_is_lock_free", Intr::AtomicTypeIsLockFree),
    ("type_is_cstring", Intr::TypeIsCstring),
    ("type_is_cstring16", Intr::TypeIsCstring16),
    ("type_is_string16", Intr::TypeIsString16),
    ("type_is_dynamic_array", Intr::TypeIsDynamicArray),
    ("type_is_enumerated_array", Intr::TypeIsEnumeratedArray),
    ("type_is_map", Intr::TypeIsMap),
    ("type_is_multi_pointer", Intr::TypeIsMultiPointer),
    ("type_is_typeid", Intr::TypeIsTypeid),
    ("type_is_simd_vector", Intr::TypeIsSimdVector),
    ("type_is_named", Intr::TypeIsNamed),
    ("type_is_complex", Intr::TypeIsComplex),
    ("type_is_quaternion", Intr::TypeIsQuaternion),
    ("type_is_matrix", Intr::TypeIsMatrix),
    ("type_is_rune", Intr::TypeIsRune),
    ("type_integer_to_unsigned", Intr::TypeIntegerToUnsigned),
    ("type_integer_to_signed", Intr::TypeIntegerToSigned),
    ("type_map_info", Intr::TypeMapInfo),
    ("type_map_cell_info", Intr::TypeMapCellInfo),
    ("type_hasher_proc", Intr::TypeHasherProc),
    ("type_equal_proc", Intr::TypeEqualProc),
    ("simd_add", Intr::Simd(SimdOp::Add)),
    ("simd_sub", Intr::Simd(SimdOp::Sub)),
    ("simd_mul", Intr::Simd(SimdOp::Mul)),
    ("simd_div", Intr::Simd(SimdOp::Div)),
    ("simd_shl", Intr::Simd(SimdOp::Shl)),
    ("simd_shr", Intr::Simd(SimdOp::Shr)),
    ("simd_shl_masked", Intr::Simd(SimdOp::ShlMasked)),
    ("simd_shr_masked", Intr::Simd(SimdOp::ShrMasked)),
    ("simd_bit_and", Intr::Simd(SimdOp::BitAnd)),
    ("simd_bit_or", Intr::Simd(SimdOp::BitOr)),
    ("simd_bit_xor", Intr::Simd(SimdOp::BitXor)),
    ("simd_bit_and_not", Intr::Simd(SimdOp::BitAndNot)),
    ("simd_neg", Intr::Simd(SimdOp::Neg)),
    ("simd_abs", Intr::Simd(SimdOp::Abs)),
    ("simd_min", Intr::Simd(SimdOp::Min)),
    ("simd_max", Intr::Simd(SimdOp::Max)),
    ("simd_lanes_eq", Intr::Simd(SimdOp::LanesEq)),
    ("simd_lanes_ne", Intr::Simd(SimdOp::LanesNe)),
    ("simd_lanes_lt", Intr::Simd(SimdOp::LanesLt)),
    ("simd_lanes_le", Intr::Simd(SimdOp::LanesLe)),
    ("simd_lanes_gt", Intr::Simd(SimdOp::LanesGt)),
    ("simd_lanes_ge", Intr::Simd(SimdOp::LanesGe)),
    ("simd_extract", Intr::Simd(SimdOp::Extract)),
    ("simd_replace", Intr::Simd(SimdOp::Replace)),
    ("simd_reduce_min", Intr::Simd(SimdOp::ReduceMin)),
    ("simd_reduce_max", Intr::Simd(SimdOp::ReduceMax)),
    ("simd_reduce_and", Intr::Simd(SimdOp::ReduceAnd)),
    ("simd_reduce_or", Intr::Simd(SimdOp::ReduceOr)),
    ("simd_reduce_xor", Intr::Simd(SimdOp::ReduceXor)),
    ("simd_extract_lsbs", Intr::Simd(SimdOp::ExtractLsbs)),
    ("simd_extract_msbs", Intr::Simd(SimdOp::ExtractMsbs)),
    ("simd_select", Intr::Simd(SimdOp::Select)),
    ("simd_indices", Intr::Simd(SimdOp::Indices)),
];

/// Target features the official compiler enables by default for darwin/arm64
/// (`-microarch` default; measured with `intrinsics.has_target_feature` on dev-2026-12).
const TARGET_FEATURES: &[&str] = &["neon", "fp-armv8"];

pub(super) fn lookup(name: &str) -> Option<Intr> {
    TABLE.iter().find(|(n, _)| *n == name).map(|&(_, i)| i)
}

pub(super) fn is_known(name: &str) -> bool {
    lookup(name).is_some()
}

/// Upstream `check_target_feature_is_enabled`: every comma-separated feature (optionally
/// `+`/`-` prefixed) must have the wanted state.
fn target_features_enabled(list: &str) -> bool {
    list.split(',').all(|f| {
        let (want, name) = match f.as_bytes().first() {
            Some(b'+') => (true, &f[1..]),
            Some(b'-') => (false, &f[1..]),
            _ => (true, f),
        };
        !name.is_empty() && TARGET_FEATURES.contains(&name) == want
    })
}

impl<'a> Checker<'a> {
    /// The symbol of `intrinsics.name` (created on first use).
    pub(super) fn intrinsic_sym(&mut self, name: &Name) -> PResult<SymId> {
        let n = self.nm(name);
        if let Some(&s) = self.intrinsic_syms.get(&name.sym) {
            return Ok(s);
        }
        // The enum types the compiler declares in `base:intrinsics` (upstream
        // `add_global_enum_type`, backed by `int`; M5.5: `core:sync`'s
        // `Atomic_Memory_Order :: intrinsics.Atomic_Memory_Order`).
        let values: Option<&[(&str, i128)]> = match n {
            "Atomic_Memory_Order" => Some(&[("Relaxed", 0), ("Consume", 1), ("Acquire", 2), ("Release", 3), ("Acq_Rel", 4), ("Seq_Cst", 5)]),
            "Futex_Operation" => Some(&[("Wait", 0), ("Wake", 1)]),
            _ => None,
        };
        if let Some(values) = values {
            let n = n.to_string();
            let t = self.global_enum(&n, values, TypeId::int(IntTy::Int));
            let s = self.add_sym(Some(name.sym), name.span, SymKind::TypeName(t));
            self.intrinsic_syms.insert(name.sym, s);
            return Ok(s);
        }
        let Some(i) = lookup(n) else {
            return err(at(name.span), Category::Unsupported, format!("intrinsics.{n} is not supported by Vili yet"));
        };
        let s = self.add_sym(Some(name.sym), name.span, SymKind::Builtin(Builtin::Intr(i)));
        self.intrinsic_syms.insert(name.sym, s);
        Ok(s)
    }

    pub(super) fn intrinsic_call(&mut self, _e: &Expr, i: Intr, callee: &Expr, args: &'a [ExprId]) -> PResult<Operand> {
        let name = self.text(callee);
        if let Intr::Simd(op) = i {
            return self.simd_call(op, callee, &name, args);
        }
        let want = match i {
            Intr::EntryPoint | Intr::Trap | Intr::DebugTrap => 0,
            Intr::UnalignedLoad
            | Intr::VolatileLoad
            | Intr::CountOnes
            | Intr::CountZeros
            | Intr::CountTrailingZeros
            | Intr::CountLeadingZeros
            | Intr::ByteSwap
            | Intr::ReverseBits
            | Intr::Sqrt
            | Intr::HasTargetFeature => 1,
            Intr::MemCopy | Intr::MemCopyNonOverlapping => 3,
            Intr::UnalignedStore
            | Intr::VolatileStore
            | Intr::OverflowAdd
            | Intr::OverflowSub
            | Intr::OverflowMul
            | Intr::Expect
            | Intr::MemZero
            | Intr::MemZeroVolatile
            | Intr::PtrOffset
            | Intr::PtrSub
            | Intr::TypeIsSupersetOf => 2,
            _ => 1,
        };
        if args.len() != want {
            return err(at(callee.span), Category::ArgCount, format!("'{name}' expects {want} arguments, got {}", args.len()));
        }
        let arg = |s: &Self, k: usize| s.ex(args[k]);
        let none = Operand { ty: TypeId::INVALID, val: None, kind: OpKind::NoValue, addr: false };
        let int = TypeId::int(IntTy::Int);
        match i {
            Intr::EntryPoint => {
                self.out.uses_entry_point = true;
                Ok(none)
            }
            Intr::Trap | Intr::DebugTrap => Ok(none),
            // Upstream `ptr_offset(ptr, n)`: the pointer `n` elements on; `ptr_sub(a, b)`:
            // the distance in elements (M5.5: `core:mem`).
            Intr::PtrOffset | Intr::PtrSub => {
                let mut tys = Vec::new();
                for k in 0..2 {
                    let a = arg(self, k);
                    let o = self.expr(a, None)?;
                    self.expect_value(a, &o)?;
                    if k == 1 && i == Intr::PtrOffset {
                        if !o.ty.is_integer() {
                            return err(
                                at(a.span),
                                Category::TypeMismatch,
                                format!("Expected an integer value for the offset parameter for '{name}', got {}", self.tname(o.ty)),
                            );
                        }
                        if o.ty.is_untyped() {
                            self.convert(a, &o, int, "intrinsic argument")?;
                        }
                        continue;
                    }
                    if !matches!(self.base_kind(o.ty), Some(TypeKind::Pointer(_) | TypeKind::MultiPointer(_))) {
                        let what = if o.ty.core() == Core::Rawptr { "a dereferenceable pointer value" } else { "a pointer value" };
                        return err(at(a.span), Category::TypeMismatch, format!("Expected {what} for '{name}', got {}", self.tname(o.ty)));
                    }
                    tys.push(o.ty);
                }
                if i == Intr::PtrOffset {
                    return Ok(Operand::value(tys[0], None));
                }
                let elem = |s: &Self, t: TypeId| match s.base_kind(t) {
                    Some(TypeKind::Pointer(x) | TypeKind::MultiPointer(x)) => x,
                    _ => TypeId::INVALID,
                };
                if elem(self, tys[0]) != elem(self, tys[1]) {
                    return err(
                        at(callee.span),
                        Category::TypeMismatch,
                        format!("'{name}' requires pointers of the same element type, got {} and {}", self.tname(tys[0]), self.tname(tys[1])),
                    );
                }
                Ok(Operand::value(int, None))
            }
            Intr::MemCopy | Intr::MemCopyNonOverlapping | Intr::MemZero | Intr::MemZeroVolatile => {
                let n = args.len();
                for k in 0..n {
                    let a = arg(self, k);
                    let t = if k + 1 == n { int } else { TypeId::RAWPTR };
                    let o = self.expr(a, Some(t))?;
                    self.expect_value(a, &o)?;
                    if k + 1 == n && o.ty.is_integer() && !o.ty.is_untyped() {
                        continue; // any integer length
                    }
                    self.convert(a, &o, t, "intrinsic argument")?;
                }
                Ok(none)
            }
            Intr::UnalignedLoad | Intr::VolatileLoad | Intr::UnalignedStore | Intr::VolatileStore => {
                let p = arg(self, 0);
                let o = self.expr(p, None)?;
                self.expect_value(p, &o)?;
                let elem = match self.base_kind(o.ty) {
                    Some(TypeKind::Pointer(t) | TypeKind::MultiPointer(t)) => t,
                    _ => return err(at(p.span), Category::TypeMismatch, format!("'{name}' expects a pointer, got '{}'", self.tname(o.ty))),
                };
                if args.len() == 2 {
                    let v = arg(self, 1);
                    let vo = self.expr(v, Some(elem))?;
                    self.expect_value_for(v, &vo, elem)?;
                    self.convert(v, &vo, elem, "intrinsic argument")?;
                    if i == Intr::VolatileStore {
                        return Ok(none);
                    }
                }
                Ok(Operand::value(elem, None))
            }
            Intr::OverflowAdd | Intr::OverflowSub | Intr::OverflowMul | Intr::Expect => {
                let t = self.same_typed_args(args, &name)?;
                if !t.is_integer() && i != Intr::Expect {
                    return err(at(arg(self, 0).span), Category::TypeMismatch, format!("'{name}' expects integers, got '{}'", self.tname(t)));
                }
                if i == Intr::Expect {
                    return Ok(Operand::value(t, None));
                }
                Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::Tuple(vec![t, TypeId::BOOL].into()), addr: false })
            }
            Intr::Sqrt
                if {
                    let a = arg(self, 0);
                    let o = self.expr(a, None)?;
                    is_wide(o.ty)
                } =>
            {
                no_wide(arg(self, 0).span, &format!("'{name}'"))
            }
            Intr::CountOnes | Intr::CountZeros | Intr::CountTrailingZeros | Intr::CountLeadingZeros | Intr::ByteSwap | Intr::ReverseBits | Intr::Sqrt => {
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                self.expect_value(a, &o)?;
                let t = if o.ty.is_untyped() { self.default_type_of(a, &o)? } else { o.ty };
                self.convert(a, &o, t, "intrinsic argument")?;
                // The `count_*` family and `reverse_bits` take any integer-like type: integer,
                // boolean, enum or bit_set (upstream `is_type_integer_like`, M5).
                let integer_like = t.is_integer() || t.is_boolean() || matches!(t.core(), Core::Enum | Core::BitSet);
                let ok = match i {
                    Intr::Sqrt => t.is_float(),
                    Intr::ByteSwap => t.is_integer() || t.is_float(),
                    _ => integer_like,
                };
                // `f16`, endian and SIMD operands are valid upstream (M5.5, found by
                // `--check-all` in core:math): not implemented by Vili.
                if !ok && (t.core() == Core::F16 || t.is_endian() || t.is_complex_like() || t.core() == Core::Simd) {
                    return err(at(a.span), Category::Unsupported, format!("'{name}' of '{}' values is not supported by Vili yet", self.tname(t)));
                }
                if !ok {
                    return err(at(a.span), Category::TypeMismatch, format!("'{name}' does not accept '{}'", self.tname(t)));
                }
                if self.out.tt.is_wide_bit_set(t) {
                    return no_wide(a.span, &format!("'{name}' of a 128-bit bit_set"));
                }
                let val = match (&o.val, i) {
                    (Some(ConstVal::Int(v)), Intr::CountOnes | Intr::CountZeros | Intr::CountTrailingZeros | Intr::CountLeadingZeros) => {
                        let bits = self.size_of(t, a.span)? * 8;
                        let raw = v.to_i128().unwrap_or(0) as u128 & if bits >= 128 { u128::MAX } else { (1u128 << bits) - 1 };
                        let n = match i {
                            Intr::CountOnes => raw.count_ones(),
                            Intr::CountZeros => bits as u32 - raw.count_ones(),
                            Intr::CountTrailingZeros => {
                                if raw == 0 {
                                    bits as u32
                                } else {
                                    raw.trailing_zeros()
                                }
                            }
                            _ => raw.leading_zeros() - (128 - bits as u32),
                        };
                        Some(ConstVal::Int(BigInt::from_i128(n as i128)))
                    }
                    _ => None,
                };
                if val.is_some() {
                    // A constant result needs no code; the operand is folded.
                    return Ok(Operand::value(t, val));
                }
                Ok(Operand::value(t, None))
            }
            Intr::TypeMapInfo | Intr::TypeMapCellInfo | Intr::TypeHasherProc | Intr::TypeEqualProc => {
                // Upstream `check_builtin_procedure` (`BuiltinProc_type_map_info`, ...).
                let a = arg(self, 0);
                let t = self.resolve_type(a)?;
                let span = a.span;
                let rt = match i {
                    Intr::TypeMapInfo => {
                        let Some((k, _)) = self.map_parts(t) else {
                            return err(at(span), Category::TypeMismatch, format!("Expected a map type for '{name}', got {}", self.tname(t)));
                        };
                        self.need_key(k, span)?;
                        let mi = self.runtime_type("Map_Info", span)?;
                        self.out.tt.pointer(mi)
                    }
                    Intr::TypeMapCellInfo => {
                        let ci = self.runtime_type("Map_Cell_Info", span)?;
                        self.out.tt.pointer(ci)
                    }
                    _ => {
                        self.need_key(t, span)?;
                        self.map_info_field(if i == Intr::TypeHasherProc { 2 } else { 3 }, span)?
                    }
                };
                self.out.set_ty(a.id, t);
                Ok(Operand::value(rt, None))
            }
            Intr::TypeIntegerToUnsigned | Intr::TypeIntegerToSigned => {
                // Upstream: the basic type next to the given one (`i32` <-> `u32`,
                // `int` <-> `uint`, `i16le` <-> `u16le`); `rune` and `uintptr` have none.
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                let OpKind::TypeExpr(t) = o.kind else {
                    return err(at(a.span), Category::TypeMismatch, format!("Expected a type for '{name}'"));
                };
                let to_unsigned = i == Intr::TypeIntegerToUnsigned;
                let flip = |x: IntTy| -> Option<IntTy> {
                    use IntTy::*;
                    Some(match (x, to_unsigned) {
                        (I8, true) => U8,
                        (I16, true) => U16,
                        (I32, true) => U32,
                        (I64, true) => U64,
                        (I128, true) => U128,
                        (Int, true) => Uint,
                        (U8, false) => I8,
                        (U16, false) => I16,
                        (U32, false) => I32,
                        (U64, false) => I64,
                        (U128, false) => I128,
                        (Uint, false) => Int,
                        _ => return None,
                    })
                };
                let base_is_basic = self.base_kind(t).is_none();
                let r = match t.core() {
                    Core::Int(x) if base_is_basic => flip(x).map(TypeId::int),
                    Core::EndianInt(x, e) if base_is_basic => flip(x).map(|y| TypeId::predeclared(Core::EndianInt(y, e).tag())),
                    _ => None,
                };
                let Some(r) = r else {
                    if base_is_basic
                        && matches!(t.core(), Core::Int(IntTy::Rune | IntTy::Uintptr))
                        && t.core() == Core::Int(if to_unsigned { IntTy::Rune } else { IntTy::Uintptr })
                    {
                        let which = if to_unsigned { "an unsigned" } else { "a signed" };
                        return err(at(a.span), Category::TypeMismatch, format!("Type {} does not have {which} integer mapping for '{name}'", self.tname(t)));
                    }
                    let want = if to_unsigned { "a signed" } else { "an unsigned" };
                    return err(at(a.span), Category::TypeMismatch, format!("Expected {want} integer type for '{name}', got {}", self.tname(t)));
                };
                Ok(Operand { ty: r, val: None, kind: OpKind::TypeExpr(r), addr: false })
            }
            Intr::TypeBitSetUnderlyingType => {
                // Upstream `bit_set_to_int`: the written underlying type, else the unsigned
                // integer of the bit_set's size.
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                let OpKind::TypeExpr(t) = o.kind else {
                    return err(at(a.span), Category::TypeMismatch, format!("Expected a type for '{name}'"));
                };
                let Some(TypeKind::BitSet { underlying, .. }) = self.base_kind(t) else {
                    return err(at(a.span), Category::TypeMismatch, format!("Expected a bit_set type for '{name}'"));
                };
                let u = match underlying {
                    Some(u) => u,
                    None => match self.layout_of(t, a.span)?.size {
                        0 | 1 => TypeId::int(IntTy::U8),
                        2 => TypeId::int(IntTy::U16),
                        4 => TypeId::int(IntTy::U32),
                        8 => TypeId::int(IntTy::U64),
                        _ => TypeId::int(IntTy::U128),
                    },
                };
                Ok(Operand { ty: u, val: None, kind: OpKind::TypeExpr(u), addr: false })
            }
            Intr::ConstantLog2 => {
                // Upstream `big_int_log2`: the bit length of the magnitude, minus one.
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                let v = self.out.const_of(a.id).cloned().or(o.val.clone());
                match v {
                    Some(ConstVal::Int(n)) if o.ty.is_integer() => {
                        let log2 = n.bits() as i128 - 1;
                        Ok(Operand::value(TypeId::UNTYPED_INT, Some(ConstVal::Int(BigInt::from_i128(log2)))))
                    }
                    _ => err(at(a.span), Category::TypeMismatch, format!("Expected a constant integer for '{name}'")),
                }
            }
            Intr::TypeIsSupersetOf => {
                let v = self.type_is_superset_of(arg(self, 0), arg(self, 1))?;
                Ok(Operand::value(TypeId::UNTYPED_BOOL, Some(ConstVal::Bool(v))))
            }
            Intr::HasTargetFeature => {
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                let Some(ConstVal::Str(s)) = &o.val else {
                    return err(at(a.span), Category::TypeMismatch, format!("'{name}' expects a constant string"));
                };
                let on = target_features_enabled(&String::from_utf8_lossy(s));
                Ok(Operand::value(TypeId::UNTYPED_BOOL, Some(ConstVal::Bool(on))))
            }
            // Upstream `is_type_lock_free` on arm64 (M5.5, `core:mem/virtual`): a valid atomic
            // type (pointer-like, bit_set, boolean or ordered numeric) of a power-of-two size
            // up to 16 bytes that is aligned to its size; any other type is lock-free when it
            // is no larger than the maximum alignment.
            Intr::AtomicTypeIsLockFree => {
                let a = arg(self, 0);
                let (t, _) = self.type_or_value_pub(a)?;
                if t.is_untyped() {
                    return err(at(a.span), Category::InvalidOp, format!("'{name}' of untyped type is not allowed"));
                }
                let l = self.layout_of(t, a.span)?;
                let c = t.core();
                let valid = matches!(
                    c,
                    Core::Pointer
                        | Core::MultiPointer
                        | Core::Cstring
                        | Core::Rawptr
                        | Core::Proc
                        | Core::BitSet
                        | Core::Enum
                        | Core::EndianInt(..)
                        | Core::EndianFloat(..)
                ) || t.is_integer()
                    || t.is_boolean()
                    || (t.is_any_float() && !matches!(c, Core::Complex(_) | Core::Quaternion(_)));
                let v =
                    if valid { l.size <= 16 && l.size & l.size.wrapping_sub(1) == 0 && l.align >= l.size } else { l.size <= crate::types::layout::MAX_ALIGN };
                Ok(Operand::value(TypeId::UNTYPED_BOOL, Some(ConstVal::Bool(v))))
            }
            _ => {
                // Type predicates.
                let a = arg(self, 0);
                let (t, _) = self.type_or_value_pub(a)?;
                let c = t.core();
                let kind = self.base_kind(t);
                let v = match i {
                    // Upstream `is_type_integer`/`is_type_float` include the endian-specific
                    // types and `f16` (M5).
                    Intr::TypeIsInteger => t.is_integer() || matches!(c, Core::EndianInt(..)),
                    Intr::TypeIsUnsigned => t.is_unsigned_int() || matches!(c, Core::EndianInt(i, _) if !i.signed()),
                    Intr::TypeIsFloat => t.is_any_float(),
                    Intr::TypeIsBoolean => t.is_boolean(),
                    Intr::TypeIsString => matches!(c, Core::String | Core::Cstring | Core::String16 | Core::Cstring16),
                    Intr::TypeIsPointer => matches!(c, Core::Pointer | Core::Rawptr),
                    Intr::TypeIsArray => c == Core::Array,
                    Intr::TypeIsSlice => c == Core::Slice,
                    Intr::TypeIsProc => c == Core::Proc,
                    Intr::TypeIsStruct => c == Core::Struct,
                    Intr::TypeIsUnion => c == Core::Union,
                    Intr::TypeIsEnum => c == Core::Enum,
                    // Upstream `is_type_internally_pointer_like`: pointers, multi-pointers,
                    // cstrings, rawptr and procedures.
                    // Upstream `is_type_ordered` (M5): of the core type (an enum's is its
                    // integer base), integers, runes, floats, strings, `rawptr`, pointers and
                    // multi-pointers.
                    Intr::TypeIsComparable => self.out.tt.comparable(t),
                    // Upstream `is_type_endian_*`: of the core type (an enum's base integer,
                    // a bit_set's integer, `uintptr` for pointers); basic types without an
                    // explicit byte order are platform (little-endian here).
                    Intr::TypeIsEndianPlatform => self.endian_class(t) == Some(None),
                    Intr::TypeIsEndianLittle => matches!(self.endian_class(t), Some(None | Some(crate::types::Endian::Little))),
                    Intr::TypeIsEndianBig => self.endian_class(t) == Some(Some(crate::types::Endian::Big)),
                    Intr::TypeIsAny => c == Core::Any,
                    Intr::TypeIsBitSet => c == Core::BitSet,
                    Intr::TypeIsCstring => c == Core::Cstring,
                    Intr::TypeIsCstring16 => c == Core::Cstring16,
                    Intr::TypeIsString16 => c == Core::String16,
                    Intr::TypeIsDynamicArray => c == Core::DynArray,
                    Intr::TypeIsEnumeratedArray => c == Core::EnumArray,
                    Intr::TypeIsMap => c == Core::Map,
                    Intr::TypeIsMultiPointer => c == Core::MultiPointer,
                    Intr::TypeIsTypeid => c == Core::Typeid,
                    Intr::TypeIsSimdVector => c == Core::Simd,
                    // Upstream `is_type_named`: a basic or declared type (not a literal).
                    Intr::TypeIsNamed => matches!(self.out.tt.kind(t), TypeKind::Predeclared | TypeKind::Named { .. }),
                    Intr::TypeIsComplex => matches!(c, Core::Complex(_)),
                    Intr::TypeIsQuaternion => matches!(c, Core::Quaternion(_)),
                    // Vili has no matrix types.
                    Intr::TypeIsMatrix => false,
                    // Upstream `is_type_rune`: the base type is `rune`.
                    Intr::TypeIsRune => !matches!(kind, Some(TypeKind::Enum(_))) && c == Core::Int(IntTy::Rune),
                    Intr::TypeIsSimpleCompare => self.out.tt.simple_compare(t),
                    Intr::TypeIsOrdered => {
                        t.is_integer()
                            || t.is_any_float()
                            || matches!(c, Core::EndianInt(..) | Core::Enum | Core::Pointer | Core::MultiPointer | Core::Rawptr)
                            || matches!(c, Core::String | Core::Cstring | Core::String16 | Core::Cstring16 | Core::UntypedString | Core::UntypedRune)
                            || matches!(c, Core::UntypedInt | Core::UntypedFloat)
                    }
                    Intr::TypeIsInternallyPointerLike => {
                        matches!(c, Core::Pointer | Core::MultiPointer | Core::Cstring | Core::Rawptr | Core::Proc) || matches!(kind, Some(TypeKind::Proc(_)))
                    }
                    _ => unreachable!(),
                };
                Ok(Operand::value(TypeId::UNTYPED_BOOL, Some(ConstVal::Bool(v))))
            }
        }
    }

    /// The lane count and element type of a `#simd` type.
    pub(super) fn simd_parts(&self, t: TypeId) -> Option<(u64, TypeId)> {
        match self.base_kind(t) {
            Some(TypeKind::Simd { len, elem }) => Some((len, elem)),
            _ => None,
        }
    }

    fn simd_call(&mut self, op: SimdOp, callee: &Expr, name: &str, args: &'a [ExprId]) -> PResult<Operand> {
        use SimdOp::*;
        let want = match op {
            Neg | Abs | ReduceMin | ReduceMax | ReduceAnd | ReduceOr | ReduceXor | ExtractLsbs | ExtractMsbs | Indices => 1,
            Replace | Select => 3,
            _ => 2,
        };
        if args.len() != want {
            return err(at(callee.span), Category::ArgCount, format!("'{name}' expects {want} arguments, got {}", args.len()));
        }
        let a0 = self.ex(args[0]);
        if op == Indices {
            let (t, o) = self.type_or_value_pub(a0)?;
            if !matches!(o.kind, OpKind::TypeExpr(_)) || self.simd_parts(t).is_none_or(|(_, e)| !(e.is_integer() || e.is_float())) {
                return err(at(a0.span), Category::TypeMismatch, format!("'{name}' expects a numeric #simd type"));
            }
            return Ok(Operand::value(t, None));
        }
        // The first operand fixes the vector type; same-typed operands follow it.
        let o0 = self.expr(a0, None)?;
        self.expect_value(a0, &o0)?;
        let t = o0.ty;
        let Some((n, elem)) = self.simd_parts(t) else {
            return err(at(a0.span), Category::TypeMismatch, format!("'{name}' expected a simd vector type, got '{}'", self.tname(t)));
        };
        let same = |s: &mut Self, k: usize, t: TypeId| -> PResult<()> {
            let a = s.ex(args[k]);
            let o = s.expr(a, Some(t))?;
            s.expect_value(a, &o)?;
            s.convert(a, &o, t, "intrinsic argument").map_err(|_| Diag::new(at(a.span), Category::TypeMismatch, format!("Mismatched types to '{name}'")))
        };
        let lane_int = |s: &mut Self| -> PResult<TypeId> {
            let sz = s.size_of(elem, a0.span)?;
            Ok(TypeId::int(match sz {
                1 => IntTy::U8,
                2 => IntTy::U16,
                4 => IntTy::U32,
                8 => IntTy::U64,
                _ => return err(at(a0.span), Category::Unsupported, format!("'{name}' does not support 128-bit integer backed simd vector types")),
            }))
        };
        let numeric = elem.is_integer() || elem.is_float();
        let bad = |s: &Self, what: &str| {
            err::<Operand>(at(a0.span), Category::TypeMismatch, format!("'{name}' expected a #simd type with {what} elements, got '{}'", s.tname(t)))
        };
        match op {
            Add | Sub | Mul | Div | Min | Max => {
                if !numeric || (op == Div && !elem.is_float()) {
                    return bad(self, if op == Div { "floating point" } else { "numeric" });
                }
                same(self, 1, t)?;
                Ok(Operand::value(t, None))
            }
            BitAnd | BitOr | BitXor | BitAndNot => {
                if !(elem.is_integer() || elem.is_boolean()) {
                    return bad(self, "integer or boolean");
                }
                same(self, 1, t)?;
                Ok(Operand::value(t, None))
            }
            Shl | Shr | ShlMasked | ShrMasked => {
                if !elem.is_integer() {
                    return bad(self, "integer");
                }
                let b = self.ex(args[1]);
                let ob = self.expr(b, Some(t))?;
                self.expect_value(b, &ob)?;
                let bt = if ob.ty.is_untyped() { t } else { ob.ty };
                match self.simd_parts(bt) {
                    Some((bn, be)) if bn == n && be.is_unsigned_int() => {}
                    _ => {
                        return err(
                            at(b.span),
                            Category::TypeMismatch,
                            format!("'{name}' expects a #simd[{n}] vector of unsigned integers as the shift amounts"),
                        );
                    }
                }
                self.convert(b, &ob, bt, "intrinsic argument")?;
                Ok(Operand::value(t, None))
            }
            Neg | Abs => {
                if !numeric {
                    return bad(self, "numeric");
                }
                Ok(Operand::value(t, None))
            }
            LanesEq | LanesNe | LanesLt | LanesLe | LanesGt | LanesGe => {
                let ok = numeric || (matches!(op, LanesEq | LanesNe) && elem.is_boolean());
                if !ok {
                    return bad(self, "integer or floating point");
                }
                same(self, 1, t)?;
                let li = lane_int(self)?;
                Ok(Operand::value(self.out.tt.intern(TypeKind::Simd { len: n, elem: li }), None))
            }
            Extract | Replace => {
                let ix = self.ex(args[1]);
                let oi = self.expr(ix, Some(TypeId::int(IntTy::Uint)))?;
                match &oi.val {
                    Some(ConstVal::Int(v)) if v.to_i128().is_some_and(|v| (0..n as i128).contains(&v)) => {}
                    Some(_) => return err(at(ix.span), Category::InvalidOp, format!("'{name}' index is out of bounds (0..<{n})")),
                    None => return err(at(ix.span), Category::Unsupported, format!("'{name}' with a non-constant index is not supported by Vili yet")),
                }
                self.convert(ix, &oi, TypeId::int(IntTy::Uint), "intrinsic argument")?;
                if op == Extract {
                    return Ok(Operand::value(elem, None));
                }
                same(self, 2, elem)?;
                Ok(Operand::value(t, None))
            }
            ReduceMin | ReduceMax | ReduceAnd | ReduceOr | ReduceXor => {
                let ok = if matches!(op, ReduceMin | ReduceMax) { numeric } else { elem.is_integer() };
                if !ok {
                    return bad(self, if matches!(op, ReduceMin | ReduceMax) { "numeric" } else { "integer" });
                }
                Ok(Operand::value(elem, None))
            }
            ExtractLsbs | ExtractMsbs => {
                if !(elem.is_integer() || elem.is_boolean()) {
                    return bad(self, "integer or boolean");
                }
                if n > 128 {
                    return err(at(a0.span), Category::TypeMismatch, format!("'{name}' would produce a bit_set of {n} bits, exceeding the maximum of 128"));
                }
                let bs = self.out.tt.intern(TypeKind::BitSet { elem: TypeId::int(IntTy::Int), lo: 0, hi: n as i64 - 1, underlying: None });
                Ok(Operand::value(bs, None))
            }
            Select => {
                if !(elem.is_integer() || elem.is_boolean()) {
                    return err(at(a0.span), Category::TypeMismatch, format!("'{name}' expects a #simd condition of integers or booleans"));
                }
                let x = self.ex(args[1]);
                let ox = self.expr(x, None)?;
                self.expect_value(x, &ox)?;
                match self.simd_parts(ox.ty) {
                    Some((xn, _)) if xn == n => {}
                    _ => return err(at(x.span), Category::TypeMismatch, format!("'{name}' expects #simd[{n}] values")),
                }
                same(self, 2, ox.ty)?;
                Ok(Operand::value(ox.ty, None))
            }
            Indices => unreachable!(),
        }
    }

    /// Two arguments of one type (`$T`): an untyped argument takes the other's type.
    fn same_typed_args(&mut self, args: &'a [ExprId], name: &str) -> PResult<TypeId> {
        let (a, b) = (self.ex(args[0]), self.ex(args[1]));
        let oa = self.expr(a, None)?;
        self.expect_value(a, &oa)?;
        let t = if oa.ty.is_untyped() {
            let ob = self.expr(b, None)?;
            self.expect_value(b, &ob)?;
            if ob.ty.is_untyped() { self.default_type_of(a, &oa)? } else { ob.ty }
        } else {
            oa.ty
        };
        self.convert(a, &oa, t, "intrinsic argument")?;
        let ob = self.expr(b, Some(t))?;
        self.expect_value_for(b, &ob, t)?;
        self.convert(b, &ob, t, "intrinsic argument")
            .map_err(|_| Diag::new(at(b.span), Category::TypeMismatch, format!("'{name}' expects arguments of the same type")))?;
        Ok(t)
    }
}

impl<'a> Checker<'a> {
    /// Upstream `type_is_superset_of`: identical types, or enums whose every member of `sub`
    /// is a member of `sup` with the same value (and the same backing type), or unions of
    /// the same kind whose variants of `sub` are a prefix of those of `sup`.
    fn type_is_superset_of(&mut self, a: &'a Expr, b: &'a Expr) -> PResult<bool> {
        let sup = self.resolve_type(a)?;
        let sub = self.resolve_type(b)?;
        if self.out.tt.identical(sup, sub) {
            return Ok(true);
        }
        let (bsup, bsub) = (self.out.tt.base(sup).unwrap_or(sup), self.out.tt.base(sub).unwrap_or(sub));
        if self.out.tt.identical(bsup, bsub) {
            return Ok(true);
        }
        match (self.out.tt.kind(bsup).clone(), self.out.tt.kind(bsub).clone()) {
            (TypeKind::Enum(x), TypeKind::Enum(y)) => {
                if y.fields.len() > x.fields.len() || !self.out.tt.identical(x.base, y.base) {
                    return Ok(false);
                }
                Ok(y.fields.iter().all(|m| x.fields.contains(m)))
            }
            (TypeKind::Union(x), TypeKind::Union(y)) => {
                if y.variants.len() > x.variants.len() || x.no_nil != y.no_nil || x.shared_nil != y.shared_nil {
                    return Ok(false);
                }
                Ok(y.variants.iter().zip(x.variants.iter()).all(|(&v, &w)| self.out.tt.identical(v, w)))
            }
            (k1, k2) if std::mem::discriminant(&k1) == std::mem::discriminant(&k2) => err(
                at(a.span),
                Category::TypeMismatch,
                format!("'type_is_superset_of' expects types of the same kind and either an enum or union, got {} vs {}", self.tname(sup), self.tname(sub)),
            ),
            _ => err(
                at(a.span),
                Category::TypeMismatch,
                format!("'type_is_superset_of' expects types of the same kind, got {} vs {}", self.tname(sup), self.tname(sub)),
            ),
        }
    }
}

impl<'a> Checker<'a> {
    /// The byte order class of `t` for the `type_is_endian_*` predicates: None when they
    /// are all false (not a basic type, bit_set or pointer), `Some(None)` for the
    /// platform's order, `Some(Some(e))` for an explicit one.
    fn endian_class(&self, t: TypeId) -> Option<Option<crate::types::Endian>> {
        let t = match self.base_kind(t) {
            Some(TypeKind::Enum(e)) => e.base,
            _ => t,
        };
        match t.core() {
            Core::EndianInt(_, e) | Core::EndianFloat(_, e) => Some(Some(e)),
            Core::BitSet => match self.base_kind(t) {
                Some(TypeKind::BitSet { underlying: Some(u), .. }) => self.endian_class(u),
                _ => Some(None),
            },
            Core::Pointer | Core::MultiPointer => Some(None),
            _ if self.base_kind(t).is_none() => Some(None),
            _ => None,
        }
    }
}
