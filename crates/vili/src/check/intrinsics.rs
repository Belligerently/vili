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
    TypeIsEnum,
    TypeBitSetUnderlyingType,
    TypeIsInternallyPointerLike,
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
    ("type_is_enum", Intr::TypeIsEnum),
    ("type_bit_set_underlying_type", Intr::TypeBitSetUnderlyingType),
    ("type_is_internally_pointer_like", Intr::TypeIsInternallyPointerLike),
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
        let Some(i) = lookup(n) else {
            return err(at(name.span), Category::Unsupported, format!("intrinsics.{n} is not supported by Vili yet"));
        };
        if let Some(&s) = self.intrinsic_syms.get(&name.sym) {
            return Ok(s);
        }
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
            | Intr::Sqrt
            | Intr::HasTargetFeature => 1,
            Intr::MemCopy | Intr::MemCopyNonOverlapping => 3,
            Intr::UnalignedStore | Intr::VolatileStore | Intr::OverflowAdd | Intr::OverflowSub | Intr::OverflowMul | Intr::Expect | Intr::MemZero => 2,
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
            Intr::MemCopy | Intr::MemCopyNonOverlapping | Intr::MemZero => {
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
            Intr::CountOnes | Intr::CountZeros | Intr::CountTrailingZeros | Intr::CountLeadingZeros | Intr::ByteSwap | Intr::Sqrt
                if {
                    let a = arg(self, 0);
                    let o = self.expr(a, None)?;
                    is_wide(o.ty)
                } =>
            {
                no_wide(arg(self, 0).span, &format!("'{name}'"))
            }
            Intr::CountOnes | Intr::CountZeros | Intr::CountTrailingZeros | Intr::CountLeadingZeros | Intr::ByteSwap | Intr::Sqrt => {
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                self.expect_value(a, &o)?;
                let t = if o.ty.is_untyped() { self.default_type_of(a, &o)? } else { o.ty };
                self.convert(a, &o, t, "intrinsic argument")?;
                let ok = match i {
                    Intr::Sqrt => t.is_float(),
                    Intr::ByteSwap => t.is_integer() || t.is_float(),
                    _ => t.is_integer(),
                };
                if !ok {
                    return err(at(a.span), Category::TypeMismatch, format!("'{name}' does not accept '{}'", self.tname(t)));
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
            Intr::HasTargetFeature => {
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                let Some(ConstVal::Str(s)) = &o.val else {
                    return err(at(a.span), Category::TypeMismatch, format!("'{name}' expects a constant string"));
                };
                let on = target_features_enabled(&String::from_utf8_lossy(s));
                Ok(Operand::value(TypeId::UNTYPED_BOOL, Some(ConstVal::Bool(on))))
            }
            _ => {
                // Type predicates.
                let a = arg(self, 0);
                let (t, _) = self.type_or_value_pub(a)?;
                let c = t.core();
                let kind = self.base_kind(t);
                let v = match i {
                    Intr::TypeIsInteger => t.is_integer(),
                    Intr::TypeIsUnsigned => t.is_unsigned_int(),
                    Intr::TypeIsFloat => t.is_float(),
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
