//! `base:intrinsics` procedures Vili supports (M4). Upstream declares them in the
//! compiler (`checker_builtin_procs.hpp`, checked in `check_builtin.cpp`); there is no
//! source package to parse. Every other intrinsic is refused as unsupported by name.

use super::*;
use crate::types::TypeKind;

/// The `c_va_*` intrinsics (M7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CVaOp {
    Start,
    End,
    Copy,
    Arg,
}

/// An intrinsic procedure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intr {
    /// Calls the program's entry point (the user's `main`).
    EntryPoint,
    // Atomics (M7); `true` for the `_explicit` forms, which take orderings.
    AtomicThreadFence,
    AtomicSignalFence,
    CpuRelax,
    /// `c_va_end`, `c_va_copy`, `c_va_arg` on a `^c_va_list` (M7; `c_va_start` is refused:
    /// Vili has no `#c_vararg` procedure bodies).
    CVa(CVaOp),
    /// `read_cycle_counter() -> i64` (M7): the arm64 virtual counter; with `true`,
    /// `read_cycle_counter_frequency() -> i64`.
    ReadCycleCounter(bool),
    /// `alloca(size, align)` (M7): stack memory live until the procedure returns.
    Alloca,
    /// `prefetch_{read,write}_{data,instruction}(address, locality)` (M7): a hint; the
    /// address is evaluated and no instruction is emitted.
    Prefetch,
    AtomicStore(bool),
    AtomicLoad(bool),
    AtomicRmw(oir::RmwOp, bool),
    AtomicCas {
        weak: bool,
        explicit: bool,
    },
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
    /// `likely(b)`, `unlikely(b)` (M7): the boolean itself; no branch hint is emitted.
    Likely,
    Sqrt,
    FusedMulAdd,
    // Compile-time queries (constant results).
    HasTargetFeature,
    TypeIsInteger,
    TypeIsUnsigned,
    TypeIsFloat,
    TypeIsNumeric,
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
    /// M7.
    TypeHasField,
    TypeFieldType,
    TypeMerge,
    TypeIsEnum,
    TypeEnumIsContiguous,
    TypeCoreType,
    TypeElemType,
    /// `type_base_type(T)` (M7): `T` without its names (upstream `base_type`).
    TypeBaseType,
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
    TypeIsBitField,
    TypeFieldBitOffset,
    TypeFieldBitSize,
    AtomicTypeIsLockFree,
    TypeIsCstring,
    TypeIsCstring16,
    TypeIsString16,
    TypeIsDynamicArray,
    TypeIsEnumeratedArray,
    /// M7.
    TypeIsFixedCapacityDynamicArray,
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
    /// `type_soa_field_sizes(T)` (M7): a pointer to a read-only `[N]int` of the element size
    /// of each column of the `#soa` type `T`.
    TypeSoaFieldSizes,
    /// M7.5.
    TypeFixedCapacityDynamicArrayLenOffset,
    /// M7.5.
    SoaCopyFromSlice,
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
    /// `simd_shuffle(a, b, indices..)` (M7): lanes of `a` then `b` picked by constants.
    Shuffle,
    // M7.5: the rest of upstream's `simd_*` intrinsics.
    SatAdd,
    SatSub,
    PairwiseAdd,
    PairwiseSub,
    ReduceAddBisect,
    ReduceMulBisect,
    ReduceAddOrdered,
    ReduceMulOrdered,
    ReduceAddPairs,
    ReduceMulPairs,
    ReduceAny,
    ReduceAll,
    Gather,
    Scatter,
    MaskedLoad,
    MaskedStore,
    MaskedExpandLoad,
    MaskedCompressStore,
    OddEven,
    RuntimeSwizzle,
    SumsOfN,
    Ceil,
    Floor,
    Trunc,
    Nearest,
    ApproxRecip,
    ApproxRecipSqrt,
    LanesReverse,
    LanesRotateLeft,
    LanesRotateRight,
    LanesShiftLeft,
    LanesShiftRight,
    Clamp,
    ToBits,
    ToBitsSigned,
    Interleave,
    Deinterleave,
}

/// An AArch64 LLVM intrinsic named by a foreign procedure (`core:hash`) that Vili expands
/// inline into ordinary operations (M7.5); its operands come from the procedure's
/// parameters. Other `llvm.aarch64.*` names are refused when a program reaches them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetOp {
    /// `llvm.aarch64.crc32{b,h,w,x}`, `crc32c{b,h,w,x}`: CRC-32 (or CRC-32C) of the low
    /// `bits` of the data, without the initial and final inversion.
    Crc32 { bits: u32, castagnoli: bool },
    /// `llvm.aarch64.neon.pmull64`: the carry-less product of two 64-bit values.
    Pmull64,
    /// `llvm.aarch64.neon.{u,s}dot`: each 32-bit lane plus the dot product of its four
    /// 8-bit lanes.
    Dot { signed: bool },
    /// `llvm.aarch64.neon.{u,s}addlp`: sums of adjacent lane pairs, widened.
    AddLongPairwise { signed: bool },
    /// `llvm.aarch64.crypto.*`: the SHA-1, SHA-256, SHA-512 and AES instructions
    /// (`core:simd/arm`, used by `core:crypto`'s hardware paths; M7.5).
    Crypto(CryptoOp),
}

/// The ARMv8 cryptographic extension instructions, in operand order `d, n, m` (Arm ARM
/// pseudocode; the intrinsic's first argument is `d`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CryptoOp {
    /// `sha1c`, `sha1p`, `sha1m`: four rounds with the choose, parity or majority function.
    Sha1Hash(u8),
    Sha1H,
    Sha1Su0,
    Sha1Su1,
    Sha256H,
    Sha256H2,
    Sha256Su0,
    Sha256Su1,
    Sha512H,
    Sha512H2,
    Sha512Su0,
    Sha512Su1,
    Aese,
    Aesd,
    Aesmc,
    Aesimc,
}

impl CryptoOp {
    /// The operand and result kinds: `4` a 4×u32 vector, `2` a 2×u64 vector, `16` a
    /// 16×u8 vector, `1` a scalar u32. The result comes first.
    pub fn signature(self) -> &'static [u8] {
        use CryptoOp::*;
        match self {
            Sha1Hash(_) => &[4, 4, 1, 4],
            Sha1H => &[1, 1],
            Sha1Su0 => &[4, 4, 4, 4],
            Sha1Su1 | Sha256Su0 => &[4, 4, 4],
            Sha256H | Sha256H2 | Sha256Su1 => &[4, 4, 4, 4],
            Sha512H | Sha512H2 | Sha512Su1 => &[2, 2, 2, 2],
            Sha512Su0 => &[2, 2, 2],
            Aese | Aesd => &[16, 16, 16],
            Aesmc | Aesimc => &[16, 16],
        }
    }
}

/// The [`TargetOp`] of an LLVM intrinsic name.
pub fn llvm_target_op(link: &str) -> Option<TargetOp> {
    let rest = link.strip_prefix("llvm.aarch64.")?;
    if let Some(r) = rest.strip_prefix("crc32") {
        let (castagnoli, r) = match r.strip_prefix('c') {
            Some(r) => (true, r),
            None => (false, r),
        };
        let bits = match r {
            "b" => 8,
            "h" => 16,
            "w" => 32,
            "x" => 64,
            _ => return None,
        };
        return Some(TargetOp::Crc32 { bits, castagnoli });
    }
    if let Some(c) = rest.strip_prefix("crypto.") {
        use CryptoOp::*;
        return Some(TargetOp::Crypto(match c {
            "sha1c" => Sha1Hash(0),
            "sha1p" => Sha1Hash(1),
            "sha1m" => Sha1Hash(2),
            "sha1h" => Sha1H,
            "sha1su0" => Sha1Su0,
            "sha1su1" => Sha1Su1,
            "sha256h" => Sha256H,
            "sha256h2" => Sha256H2,
            "sha256su0" => Sha256Su0,
            "sha256su1" => Sha256Su1,
            "sha512h" => Sha512H,
            "sha512h2" => Sha512H2,
            "sha512su0" => Sha512Su0,
            "sha512su1" => Sha512Su1,
            "aese" => Aese,
            "aesd" => Aesd,
            "aesmc" => Aesmc,
            "aesimc" => Aesimc,
            _ => return None,
        }));
    }
    let neon = rest.strip_prefix("neon.")?;
    let (base, _types) = neon.split_once('.').unwrap_or((neon, ""));
    match base {
        "pmull64" => Some(TargetOp::Pmull64),
        "udot" | "sdot" => Some(TargetOp::Dot { signed: base == "sdot" }),
        "uaddlp" | "saddlp" => Some(TargetOp::AddLongPairwise { signed: base == "saddlp" }),
        _ => None,
    }
}

impl<'a> Checker<'a> {
    /// Does a foreign procedure's signature give `op` the operands it reads?
    pub(super) fn target_op_signature(&mut self, op: TargetOp, params: &[TypeId], results: &[TypeId]) -> bool {
        let int = |t: TypeId, s: &mut Self| -> Option<u64> { if t.is_integer() { s.out.tt.size_of(t).ok() } else { None } };
        let simd = |t: TypeId, s: &mut Self| -> Option<(u64, u64, bool)> {
            match s.base_kind(t) {
                Some(TypeKind::Simd { len, elem }) if elem.is_integer() => Some((len, s.out.tt.size_of(elem).ok()?, elem.signed())),
                _ => None,
            }
        };
        if results.len() != 1 {
            return false;
        }
        match op {
            TargetOp::Crc32 { bits, .. } => {
                params.len() == 2
                    && int(params[0], self) == Some(4)
                    && int(params[1], self) == Some(if bits == 64 { 8 } else { 4 })
                    && int(results[0], self) == Some(4)
            }
            TargetOp::Pmull64 => {
                params.len() == 2 && int(params[0], self) == Some(8) && int(params[1], self) == Some(8) && self.out.tt.size_of(results[0]).ok() == Some(16)
            }
            TargetOp::Dot { .. } => {
                params.len() == 3
                    && matches!((simd(params[0], self), simd(params[1], self), simd(params[2], self), simd(results[0], self)),
                        (Some((n, 4, _)), Some((m, 1, _)), Some((k, 1, _)), Some((r, 4, _))) if m == 4 * n && k == m && r == n)
            }
            TargetOp::Crypto(c) => {
                let sig = c.signature();
                let fits = |t: TypeId, k: u8, s: &mut Self| match k {
                    1 => int(t, s) == Some(4),
                    n => matches!(simd(t, s), Some((len, es, _)) if len == n as u64 && len * es == 16),
                };
                params.len() + 1 == sig.len() && fits(results[0], sig[0], self) && params.iter().zip(&sig[1..]).all(|(&t, &k)| fits(t, k, self))
            }
            TargetOp::AddLongPairwise { .. } => {
                params.len() == 1
                    && matches!((simd(params[0], self), simd(results[0], self)),
                        (Some((n, s, _)), Some((r, rs, _))) if r * 2 == n && rs == 2 * s && s <= 4)
            }
        }
    }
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
    ("likely", Intr::Likely),
    ("unlikely", Intr::Likely),
    ("sqrt", Intr::Sqrt),
    ("fused_mul_add", Intr::FusedMulAdd),
    ("has_target_feature", Intr::HasTargetFeature),
    ("type_is_integer", Intr::TypeIsInteger),
    ("type_is_unsigned", Intr::TypeIsUnsigned),
    ("type_is_float", Intr::TypeIsFloat),
    ("type_is_numeric", Intr::TypeIsNumeric),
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
    ("type_has_field", Intr::TypeHasField),
    ("type_field_type", Intr::TypeFieldType),
    ("type_merge", Intr::TypeMerge),
    ("type_base_type", Intr::TypeBaseType),
    ("type_is_enum", Intr::TypeIsEnum),
    ("type_enum_is_contiguous", Intr::TypeEnumIsContiguous),
    ("type_core_type", Intr::TypeCoreType),
    ("type_elem_type", Intr::TypeElemType),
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
    ("type_is_bit_field", Intr::TypeIsBitField),
    ("type_field_bit_offset", Intr::TypeFieldBitOffset),
    ("type_field_bit_size", Intr::TypeFieldBitSize),
    ("atomic_type_is_lock_free", Intr::AtomicTypeIsLockFree),
    ("atomic_thread_fence", Intr::AtomicThreadFence),
    ("cpu_relax", Intr::CpuRelax),
    ("read_cycle_counter", Intr::ReadCycleCounter(false)),
    ("c_va_start", Intr::CVa(CVaOp::Start)),
    ("c_va_end", Intr::CVa(CVaOp::End)),
    ("c_va_copy", Intr::CVa(CVaOp::Copy)),
    ("c_va_arg", Intr::CVa(CVaOp::Arg)),
    ("read_cycle_counter_frequency", Intr::ReadCycleCounter(true)),
    ("alloca", Intr::Alloca),
    ("prefetch_read_instruction", Intr::Prefetch),
    ("prefetch_read_data", Intr::Prefetch),
    ("prefetch_write_instruction", Intr::Prefetch),
    ("prefetch_write_data", Intr::Prefetch),
    ("atomic_signal_fence", Intr::AtomicSignalFence),
    ("atomic_store", Intr::AtomicStore(false)),
    ("atomic_store_explicit", Intr::AtomicStore(true)),
    ("atomic_load", Intr::AtomicLoad(false)),
    ("atomic_load_explicit", Intr::AtomicLoad(true)),
    ("atomic_add", Intr::AtomicRmw(oir::RmwOp::Add, false)),
    ("atomic_add_explicit", Intr::AtomicRmw(oir::RmwOp::Add, true)),
    ("atomic_sub", Intr::AtomicRmw(oir::RmwOp::Sub, false)),
    ("atomic_sub_explicit", Intr::AtomicRmw(oir::RmwOp::Sub, true)),
    ("atomic_and", Intr::AtomicRmw(oir::RmwOp::And, false)),
    ("atomic_and_explicit", Intr::AtomicRmw(oir::RmwOp::And, true)),
    ("atomic_nand", Intr::AtomicRmw(oir::RmwOp::Nand, false)),
    ("atomic_nand_explicit", Intr::AtomicRmw(oir::RmwOp::Nand, true)),
    ("atomic_or", Intr::AtomicRmw(oir::RmwOp::Or, false)),
    ("atomic_or_explicit", Intr::AtomicRmw(oir::RmwOp::Or, true)),
    ("atomic_xor", Intr::AtomicRmw(oir::RmwOp::Xor, false)),
    ("atomic_xor_explicit", Intr::AtomicRmw(oir::RmwOp::Xor, true)),
    ("atomic_exchange", Intr::AtomicRmw(oir::RmwOp::Xchg, false)),
    ("atomic_exchange_explicit", Intr::AtomicRmw(oir::RmwOp::Xchg, true)),
    ("atomic_compare_exchange_strong", Intr::AtomicCas { weak: false, explicit: false }),
    ("atomic_compare_exchange_strong_explicit", Intr::AtomicCas { weak: false, explicit: true }),
    ("atomic_compare_exchange_weak", Intr::AtomicCas { weak: true, explicit: false }),
    ("atomic_compare_exchange_weak_explicit", Intr::AtomicCas { weak: true, explicit: true }),
    ("type_is_cstring", Intr::TypeIsCstring),
    ("type_is_cstring16", Intr::TypeIsCstring16),
    ("type_is_string16", Intr::TypeIsString16),
    ("type_is_dynamic_array", Intr::TypeIsDynamicArray),
    ("type_is_enumerated_array", Intr::TypeIsEnumeratedArray),
    ("type_is_fixed_capacity_dynamic_array", Intr::TypeIsFixedCapacityDynamicArray),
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
    ("type_soa_field_sizes", Intr::TypeSoaFieldSizes),
    ("type_fixed_capacity_dynamic_array_len_offset", Intr::TypeFixedCapacityDynamicArrayLenOffset),
    ("soa_copy_from_slice", Intr::SoaCopyFromSlice),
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
    ("simd_shuffle", Intr::Simd(SimdOp::Shuffle)),
    ("simd_saturating_add", Intr::Simd(SimdOp::SatAdd)),
    ("simd_saturating_sub", Intr::Simd(SimdOp::SatSub)),
    ("simd_pairwise_add", Intr::Simd(SimdOp::PairwiseAdd)),
    ("simd_pairwise_sub", Intr::Simd(SimdOp::PairwiseSub)),
    ("simd_reduce_add_bisect", Intr::Simd(SimdOp::ReduceAddBisect)),
    ("simd_reduce_mul_bisect", Intr::Simd(SimdOp::ReduceMulBisect)),
    ("simd_reduce_add_ordered", Intr::Simd(SimdOp::ReduceAddOrdered)),
    ("simd_reduce_mul_ordered", Intr::Simd(SimdOp::ReduceMulOrdered)),
    ("simd_reduce_add_pairs", Intr::Simd(SimdOp::ReduceAddPairs)),
    ("simd_reduce_mul_pairs", Intr::Simd(SimdOp::ReduceMulPairs)),
    ("simd_reduce_any", Intr::Simd(SimdOp::ReduceAny)),
    ("simd_reduce_all", Intr::Simd(SimdOp::ReduceAll)),
    ("simd_gather", Intr::Simd(SimdOp::Gather)),
    ("simd_scatter", Intr::Simd(SimdOp::Scatter)),
    ("simd_masked_load", Intr::Simd(SimdOp::MaskedLoad)),
    ("simd_masked_store", Intr::Simd(SimdOp::MaskedStore)),
    ("simd_masked_expand_load", Intr::Simd(SimdOp::MaskedExpandLoad)),
    ("simd_masked_compress_store", Intr::Simd(SimdOp::MaskedCompressStore)),
    ("simd_odd_even", Intr::Simd(SimdOp::OddEven)),
    ("simd_runtime_swizzle", Intr::Simd(SimdOp::RuntimeSwizzle)),
    ("simd_sums_of_n", Intr::Simd(SimdOp::SumsOfN)),
    ("simd_ceil", Intr::Simd(SimdOp::Ceil)),
    ("simd_floor", Intr::Simd(SimdOp::Floor)),
    ("simd_trunc", Intr::Simd(SimdOp::Trunc)),
    ("simd_nearest", Intr::Simd(SimdOp::Nearest)),
    ("simd_approx_recip", Intr::Simd(SimdOp::ApproxRecip)),
    ("simd_approx_recip_sqrt", Intr::Simd(SimdOp::ApproxRecipSqrt)),
    ("simd_lanes_reverse", Intr::Simd(SimdOp::LanesReverse)),
    ("simd_lanes_rotate_left", Intr::Simd(SimdOp::LanesRotateLeft)),
    ("simd_lanes_rotate_right", Intr::Simd(SimdOp::LanesRotateRight)),
    ("simd_lanes_shift_left", Intr::Simd(SimdOp::LanesShiftLeft)),
    ("simd_lanes_shift_right", Intr::Simd(SimdOp::LanesShiftRight)),
    ("simd_clamp", Intr::Simd(SimdOp::Clamp)),
    ("simd_to_bits", Intr::Simd(SimdOp::ToBits)),
    ("simd_to_bits_signed", Intr::Simd(SimdOp::ToBitsSigned)),
    ("simd_interleave", Intr::Simd(SimdOp::Interleave)),
    ("simd_deinterleave", Intr::Simd(SimdOp::Deinterleave)),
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
        let enum_name = match n {
            "Atomic_Memory_Order" => Some("Atomic_Memory_Order"),
            "Futex_Operation" => Some("Futex_Operation"),
            _ => None,
        };
        if let Some(enum_name) = enum_name {
            let t = self.intrinsic_enum(enum_name);
            let s = self.add_sym(Some(name.sym), name.span, SymKind::TypeName(t));
            self.intrinsic_syms.insert(name.sym, s);
            return Ok(s);
        }
        if n == "c_va_list" {
            let named = self.c_va_list();
            let s = self.add_sym(Some(name.sym), name.span, SymKind::TypeName(named));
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
            Intr::EntryPoint | Intr::Trap | Intr::DebugTrap | Intr::CpuRelax | Intr::ReadCycleCounter(_) => 0,
            Intr::AtomicThreadFence | Intr::AtomicSignalFence | Intr::AtomicLoad(false) => 1,
            Intr::AtomicLoad(true) | Intr::AtomicStore(false) | Intr::AtomicRmw(_, false) => 2,
            Intr::AtomicStore(true) | Intr::AtomicRmw(_, true) | Intr::AtomicCas { explicit: false, .. } => 3,
            Intr::AtomicCas { explicit: true, .. } => 5,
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
            Intr::MemCopy | Intr::MemCopyNonOverlapping | Intr::FusedMulAdd => 3,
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
            | Intr::TypeIsSupersetOf
            | Intr::TypeHasField
            | Intr::TypeFieldType
            | Intr::TypeFieldBitOffset
            | Intr::TypeFieldBitSize
            | Intr::Alloca
            | Intr::Prefetch
            | Intr::CVa(CVaOp::Start | CVaOp::Copy | CVaOp::Arg)
            | Intr::TypeMerge => 2,
            Intr::SoaCopyFromSlice => 3,
            _ => 1,
        };
        if args.len() != want {
            // Upstream reports this at the closing parenthesis (M7).
            let few = if args.len() < want { "Too few" } else { "Too many" };
            let close = close_paren(_e.span);
            return err(close, Category::ArgCount, format!("{few} arguments for '{name}', expected {want}, got {}", args.len()));
        }
        let arg = |s: &Self, k: usize| s.ex(args[k]);
        let none = Operand { ty: TypeId::INVALID, val: None, kind: OpKind::NoValue, addr: false };
        let int = TypeId::int(IntTy::Int);
        match i {
            Intr::AtomicThreadFence | Intr::AtomicSignalFence | Intr::AtomicStore(_) | Intr::AtomicLoad(_) | Intr::AtomicRmw(..) | Intr::AtomicCas { .. } => {
                self.atomic_call(_e, i, &name, args)
            }
            Intr::EntryPoint => {
                self.out.uses_entry_point = true;
                Ok(none)
            }
            Intr::Trap | Intr::DebugTrap | Intr::CpuRelax => Ok(none),
            Intr::CVa(op) => self.c_va_call(op, &name, args),
            Intr::ReadCycleCounter(_) => Ok(Operand::value(TypeId::int(IntTy::I64), None)),
            Intr::Prefetch => {
                // Upstream `check_builtin_procedure` (`BuiltinProc_prefetch_*`).
                let a0 = arg(self, 0);
                let o = self.expr(a0, Some(TypeId::RAWPTR))?;
                self.expect_value(a0, &o)?;
                self.convert(a0, &o, TypeId::RAWPTR, &name)?;
                let a1 = arg(self, 1);
                let y = self.expr(a1, None)?;
                let msg = || format!("Second argument to '{name}' representing the locality must be an integer in the range 0..=3");
                match &y.val {
                    Some(ConstVal::Int(v)) if y.ty.is_integer() || y.ty == TypeId::UNTYPED_INT => {
                        if !(0..=3).contains(&v.to_i128().unwrap_or(-1)) {
                            return err(at(a1.span), Category::InvalidOp, msg());
                        }
                        if y.ty.is_untyped() {
                            self.convert(a1, &y, int, &name)?;
                        }
                    }
                    _ => return err(at(a1.span), Category::InvalidOp, msg()),
                }
                Ok(none)
            }
            Intr::Alloca => {
                // Upstream `check_builtin_procedure` (`BuiltinProc_alloca`).
                let mut ops = Vec::with_capacity(2);
                for k in 0..2 {
                    let a = arg(self, k);
                    let o = self.expr(a, None)?;
                    self.expect_value(a, &o)?;
                    if o.ty.is_untyped() {
                        self.convert(a, &o, int, "intrinsic argument")?;
                        ops.push(Operand { ty: int, ..o });
                    } else {
                        ops.push(o);
                    }
                }
                if !ops[0].ty.is_integer() || !ops[1].ty.is_integer() {
                    return err(at(_e.span), Category::TypeMismatch, format!("Both parameters to '{name}' must integers"));
                }
                let as_i = |o: &Operand| match &o.val {
                    Some(ConstVal::Int(v)) => v.to_i128().map(|x| x.clamp(i64::MIN as i128, i64::MAX as i128) as i64),
                    _ => None,
                };
                if ops[0].val.is_some()
                    && let Some(s) = as_i(&ops[0])
                    && s < 0
                {
                    return err(at(arg(self, 0).span), Category::InvalidOp, format!("Size parameter to '{name}' must be non-negative, got {s}"));
                }
                let a1 = arg(self, 1);
                match as_i(&ops[1]) {
                    Some(a) if a < 0 => {
                        return err(at(a1.span), Category::InvalidOp, format!("Alignment parameter to '{name}' must be non-negative, got {a}"));
                    }
                    Some(a) if a > 1 << 29 => {
                        return err(at(a1.span), Category::InvalidOp, format!("Alignment parameter to '{name}' must not exceed '1<<29', got {a}"));
                    }
                    Some(a) if a != 0 && !(a as u64).is_power_of_two() => {
                        return err(at(a1.span), Category::InvalidOp, format!("Alignment parameter to '{name}' must be a power of 2 or 0, got {a}"));
                    }
                    Some(_) => {}
                    None => return err(at(a1.span), Category::InvalidOp, format!("Alignment parameter to '{name}' must be constant")),
                }
                let mp = self.out.tt.intern(TypeKind::MultiPointer(TypeId::int(IntTy::U8)));
                Ok(Operand::value(mp, None))
            }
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
            // `soa_copy_from_slice(ptr, offset, args)` (M7.5, upstream
            // `BuiltinProc_soa_copy_from_slice`): `ptr[offset + j] = args[j]` for each `j`.
            Intr::SoaCopyFromSlice => {
                let a0 = arg(self, 0);
                let o0 = self.expr(a0, None)?;
                self.expect_value(a0, &o0)?;
                let elem = match self.base_kind(o0.ty) {
                    Some(TypeKind::Pointer(p)) => self.soa_of(p).filter(|(s, _)| s.kind == crate::types::SoaKind::Dynamic).map(|(s, _)| s.elem),
                    _ => None,
                };
                let Some(elem) = elem else {
                    return err(at(a0.span), Category::TypeMismatch, format!("Expected a pointer to a #soa dynamic array, got {}", self.tname(o0.ty)));
                };
                let a1 = arg(self, 1);
                let o1 = self.expr(a1, Some(int))?;
                self.expect_value(a1, &o1)?;
                if !o1.ty.is_integer() {
                    return err(at(a1.span), Category::TypeMismatch, format!("Expected an integer as the offset for '{name}', got {}", self.tname(o1.ty)));
                }
                if o1.ty.is_untyped() {
                    self.convert(a1, &o1, int, "intrinsic argument")?;
                }
                let sl = self.out.tt.slice(elem);
                let a2 = arg(self, 2);
                let o2 = self.expr(a2, Some(sl))?;
                self.expect_value(a2, &o2)?;
                self.convert(a2, &o2, sl, "intrinsic argument")?;
                Ok(none)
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
            Intr::Likely => {
                // Upstream `check_builtin_procedure` (`BuiltinProc_likely`): a constant stays
                // a constant.
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                self.expect_value(a, &o)?;
                if !o.ty.is_boolean() {
                    return err(at(a.span), Category::TypeMismatch, format!("Expected a boolean expression to '{name}', got {}", self.tname(o.ty)));
                }
                Ok(Operand::value(o.ty, o.val.clone()))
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
            // `sqrt` of a `#simd` vector of `f32` or `f64` (M7.5, core:simd): lane by lane.
            Intr::Sqrt
                if {
                    let a = arg(self, 0);
                    let o = self.expr(a, None)?;
                    o.ty.core() == Core::Simd
                } =>
            {
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                let (_, elem) = self.simd_parts(o.ty).expect("a #simd type");
                if !elem.is_float() {
                    return err(at(a.span), Category::Unsupported, format!("'{name}' of '{}' values is not supported by Vili yet", self.tname(o.ty)));
                }
                Ok(Operand::value(o.ty, None))
            }
            // `fused_mul_add(a, b, c)` (M7.5, core:simd): `a * b + c` rounded once, on floats
            // or `#simd` vectors of floats; the three operands have one type (upstream
            // `check_builtin_procedure`).
            Intr::FusedMulAdd => {
                let a: Vec<&Expr> = (0..3).map(|k| arg(self, k)).collect();
                let mut os = Vec::with_capacity(3);
                for &x in &a {
                    let o = self.expr(x, None)?;
                    self.expect_value(x, &o)?;
                    os.push(o);
                }
                // Upstream's conversions, pairwise and in this order: `b` to `a`'s type, `a` to
                // `b`'s, `c` to `a`'s, `a` to `c`'s. An operand still untyped after them is a
                // mismatch below (`fused_mul_add(1.5, 2, f64(x))` leaves `2` untyped).
                for (to, from) in [(1usize, 0usize), (0, 1), (2, 0), (0, 2)] {
                    if os[to].ty.is_untyped() && !os[from].ty.is_untyped() {
                        let ft = os[from].ty;
                        self.convert(a[to], &os[to], ft, "intrinsic argument")?;
                        os[to] = Operand::value(ft, None);
                    }
                }
                let t = os[0].ty;
                if t.is_untyped() {
                    return err(
                        at(a[0].span),
                        Category::TypeMismatch,
                        format!("Expected a typed floating point value or #simd vector for '{name}', got {}", self.tname(t)),
                    );
                }
                let elem = self.simd_parts(t).map_or(t, |(_, e)| e);
                if !elem.is_any_float() {
                    return err(
                        at(a[0].span),
                        Category::TypeMismatch,
                        format!("Expected a floating point or #simd vector value for '{name}', got {}", self.tname(t)),
                    );
                }
                if !os.iter().all(|o| self.out.tt.identical(o.ty, t)) {
                    let names: Vec<String> = os.iter().map(|o| self.tname(o.ty)).collect();
                    return err(at(a[0].span), Category::TypeMismatch, format!("Mismatched types for '{name}', got {}", names.join(" vs ")));
                }
                // Upstream refuses floats of the other byte order; `f32le`/`f64le` are this
                // target's own and computed as `f32`/`f64` (M7.5 audit).
                if elem.is_big_endian() {
                    return err(
                        at(a[0].span),
                        Category::TypeMismatch,
                        format!("Expected a float type of the same platform endianness for '{name}', got {}", self.tname(t)),
                    );
                }
                if !(elem.is_float() || matches!(elem.core(), Core::EndianFloat(32 | 64, _))) {
                    return err(at(a[0].span), Category::Unsupported, format!("'{name}' of '{}' values is not supported by Vili yet", self.tname(t)));
                }
                Ok(Operand::value(t, None))
            }
            Intr::CountOnes | Intr::CountZeros | Intr::CountTrailingZeros | Intr::CountLeadingZeros | Intr::ByteSwap | Intr::ReverseBits | Intr::Sqrt => {
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                self.expect_value(a, &o)?;
                let t = if o.ty.is_untyped() { self.default_type_of(a, &o)? } else { o.ty };
                self.convert(a, &o, t, "intrinsic argument")?;
                // The `count_*` family and `reverse_bits` take any integer-like type: integer,
                // boolean, enum or bit_set (upstream `is_type_integer_like`, M5).
                // Endian-specific integers too (M7, core:compress/bzip2): computed natively.
                let integer_like = t.is_integer() || t.is_boolean() || matches!(t.core(), Core::Enum | Core::BitSet | Core::EndianInt(..));
                let ok = match i {
                    Intr::Sqrt => t.is_float(),
                    Intr::ByteSwap => t.is_integer() || t.is_float() || matches!(t.core(), Core::EndianInt(..)),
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
                        // A typed constant fits its type, so in 128 bits.
                        let raw = v.to_bits128().expect("a constant of at most 128 bits") & if bits >= 128 { u128::MAX } else { (1u128 << bits) - 1 };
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
            // Upstream `BuiltinProc_type_fixed_capacity_dynamic_array_len_offset`: the byte
            // offset of the length of `[dynamic; N]T` or `#soa[dynamic; N]T`.
            Intr::TypeFixedCapacityDynamicArrayLenOffset => {
                let a = arg(self, 0);
                let t = self.resolve_type(a)?;
                let off = match self.base_kind(t) {
                    Some(TypeKind::FixedDynArray { cap, elem }) => {
                        let esz = self.out.tt.size_of(elem).unwrap_or(0);
                        Some((cap * esz).next_multiple_of(8))
                    }
                    Some(TypeKind::Struct(crate::types::StructType { soa: Some(s), fields, .. })) if s.kind == crate::types::SoaKind::FixedDynamic => {
                        self.out.tt.field_offsets(t).ok().map(|o| o[s.columns(fields.len())])
                    }
                    _ => None,
                };
                let Some(off) = off else {
                    return err(at(a.span), Category::TypeMismatch, format!("Expected a fixed capacity dynamic array type for '{name}'"));
                };
                Ok(Operand::value(TypeId::int(IntTy::Uintptr), Some(ConstVal::Int(BigInt::from_i128(i128::from(off))))))
            }
            Intr::TypeSoaFieldSizes => {
                let a = arg(self, 0);
                let t = self.resolve_type(a)?;
                let Some((soa, fields)) = self.soa_of(t) else {
                    return err(at(a.span), Category::TypeMismatch, format!("Expected an #soa type for '{name}', got {}", self.tname(t)));
                };
                let arr = self.out.tt.intern(TypeKind::Array { len: soa.columns(fields.len()) as u64, elem: TypeId::int(IntTy::Int) });
                self.out.set_ty(a.id, t);
                Ok(Operand::value(self.out.tt.pointer(arr), None))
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
            Intr::TypeBaseType => {
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                let OpKind::TypeExpr(mut t) = o.kind else {
                    return err(at(a.span), Category::TypeMismatch, format!("Expected a type for '{name}'"));
                };
                while let Some(b) = self.out.tt.base(t)
                    && b != t
                {
                    t = b;
                }
                Ok(Operand { ty: t, val: None, kind: OpKind::TypeExpr(t), addr: false })
            }
            Intr::TypeCoreType => {
                // Upstream `core_type` (M7.5): through names, an enum's base type as written
                // and a bit_field's backing type, to a type that is none of them.
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                let OpKind::TypeExpr(mut t) = o.kind else {
                    return err(at(a.span), Category::TypeMismatch, format!("Expected a type for '{name}'"));
                };
                for _ in 0..super::limits::MAX_TYPE_CHAIN_STEPS {
                    let next = match self.base_kind(t) {
                        Some(TypeKind::Enum(e)) => e.declared,
                        Some(TypeKind::BitField(bf)) => bf.backing,
                        _ => self.out.tt.base(t).unwrap_or(t),
                    };
                    if next == t {
                        break;
                    }
                    t = next;
                }
                Ok(Operand { ty: t, val: None, kind: OpKind::TypeExpr(t), addr: false })
            }
            Intr::TypeElemType => {
                // Upstream (M7.5, core:math/linalg): the element type of an array-like or
                // pointer type, the component type of a complex or quaternion type, and any
                // other type unchanged.
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                let OpKind::TypeExpr(t) = o.kind else {
                    return err(at(a.span), Category::TypeMismatch, format!("Expected a type for '{name}'"));
                };
                let r = match t.core() {
                    Core::Complex(32) | Core::Quaternion(64) => TypeId::F16,
                    Core::Complex(64) | Core::Quaternion(128) => TypeId::F32,
                    Core::Complex(128) | Core::Quaternion(256) => TypeId::F64,
                    _ => match self.base_kind(t) {
                        Some(
                            TypeKind::Pointer(e)
                            | TypeKind::Slice(e)
                            | TypeKind::DynArray(e)
                            | TypeKind::Array { elem: e, .. }
                            | TypeKind::EnumArray { elem: e, .. }
                            | TypeKind::FixedDynArray { elem: e, .. }
                            | TypeKind::Simd { elem: e, .. },
                        ) => e,
                        _ => t,
                    },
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
            // Upstream `lookup_field` (M7, `core:container/handle_map`): a struct's field,
            // directly or through `using` fields, or `any`'s `data`/`id`.
            Intr::TypeHasField | Intr::TypeFieldType => {
                let a = arg(self, 0);
                let t = self.resolve_type(a)?;
                let f = arg(self, 1);
                let fo = self.expr(f, None)?;
                let Some(ConstVal::Str(fname)) = fo.val.clone().filter(|_| matches!(fo.ty.core(), Core::String | Core::UntypedString)) else {
                    return err(at(f.span), Category::TypeMismatch, "Expected a constant string for field argument");
                };
                if fo.ty.is_untyped() {
                    self.set_final(f, TypeId::STRING, fo.val.clone());
                }
                let fname = String::from_utf8_lossy(&fname).into_owned();
                let found = self.lookup_field_type(t, &fname, a.span)?;
                if i == Intr::TypeHasField {
                    return Ok(Operand::value(TypeId::UNTYPED_BOOL, Some(ConstVal::Bool(found.is_some()))));
                }
                let Some(ft) = found else {
                    return err(at(f.span), Category::TypeMismatch, format!("'{fname}' is not a field of type {}", self.tname(t)));
                };
                Ok(Operand { ty: ft, val: None, kind: OpKind::TypeExpr(ft), addr: false })
            }
            // Upstream (M7): a `bit_field` field's offset or width in bits, an untyped
            // integer constant.
            Intr::TypeFieldBitOffset | Intr::TypeFieldBitSize => {
                let a = arg(self, 0);
                let t = self.resolve_type(a)?;
                let Some(TypeKind::BitField(bf)) = self.base_kind(t) else {
                    return err(at(_e.span), Category::TypeMismatch, format!("Expected a bit field type for '{name}'"));
                };
                let f = arg(self, 1);
                let fo = self.expr(f, None)?;
                let Some(ConstVal::Str(fname)) = fo.val.clone().filter(|_| matches!(fo.ty.core(), Core::String | Core::UntypedString)) else {
                    return err(at(f.span), Category::TypeMismatch, "Expected a constant string for field argument");
                };
                if fo.ty.is_untyped() {
                    self.set_final(f, TypeId::STRING, fo.val.clone());
                }
                let fname = String::from_utf8_lossy(&fname).into_owned();
                let sym = self.out.tt.names.lookup(&fname);
                let Some(m) = bf.fields.iter().find(|m| Some(m.name) == sym) else {
                    return err(at(f.span), Category::TypeMismatch, format!("'{fname}' is not a field of type {}", self.tname(t)));
                };
                let v = if i == Intr::TypeFieldBitOffset { i128::from(m.offset) } else { i128::from(m.bits) };
                Ok(Operand::value(TypeId::UNTYPED_INT, Some(ConstVal::Int(BigInt::from_i128(v)))))
            }
            // Upstream (M7, `core:nbio`'s `Error`): a union of the first union's variants
            // followed by those of the second not identical to one of them; the kinds must
            // match; the larger `#align`.
            Intr::TypeMerge => {
                let mut us = Vec::new();
                for k in 0..2 {
                    let a = arg(self, k);
                    let o = self.expr(a, None)?;
                    let OpKind::TypeExpr(t) = o.kind else {
                        return err(at(a.span), Category::TypeMismatch, format!("Expected a type for '{name}'"));
                    };
                    let Some(TypeKind::Union(u)) = self.base_kind(t) else {
                        // Upstream reports the second at the first argument too.
                        return err(at(arg(self, 0).span), Category::TypeMismatch, format!("Expected a union type for '{name}', got {}", self.tname(t)));
                    };
                    us.push(u);
                }
                let (ux, uy) = (&us[0], &us[1]);
                if (ux.no_nil, ux.shared_nil) != (uy.no_nil, uy.shared_nil) {
                    return err(at(arg(self, 0).span), Category::TypeMismatch, "Union kinds must match");
                }
                let mut variants: Vec<TypeId> = ux.variants.to_vec();
                for &v in uy.variants.iter() {
                    if !ux.variants.iter().any(|&o| self.out.tt.identical(o, v)) {
                        variants.push(v);
                    }
                }
                let u = crate::types::UnionType { variants: variants.into(), no_nil: ux.no_nil, shared_nil: ux.shared_nil, align: ux.align.max(uy.align) };
                let t = self.out.tt.intern(TypeKind::Union(u));
                Ok(Operand { ty: t, val: None, kind: OpKind::TypeExpr(t), addr: false })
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
            Intr::TypeEnumIsContiguous => {
                // Upstream (M7.5): an enum whose values, sorted, each equal the one before or
                // exceed it by one (duplicates allowed).
                let a = arg(self, 0);
                let o = self.expr(a, None)?;
                let OpKind::TypeExpr(t) = o.kind else {
                    return err(at(a.span), Category::TypeMismatch, format!("Expected a type for '{name}'"));
                };
                let Some(TypeKind::Enum(e)) = self.base_kind(t) else {
                    return err(at(a.span), Category::TypeMismatch, format!("Expected an enum type for '{name}', got {}", self.tname(t)));
                };
                let mut vals: Vec<i128> = e.fields.iter().map(|&(_, v)| v).collect();
                vals.sort_unstable();
                let v = vals.windows(2).all(|w| w[1] - w[0] <= 1);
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
                    // Upstream `is_type_numeric` (M7, core:math/linalg): a numeric basic type,
                    // an enum by its base, an array by its element.
                    Intr::TypeIsNumeric => {
                        let mut u = t;
                        let mut steps = 0;
                        loop {
                            steps += 1;
                            match self.base_kind(u) {
                                Some(TypeKind::Enum(e)) if steps < super::limits::MAX_TYPE_CHAIN_STEPS => u = e.base,
                                Some(TypeKind::Array { elem, .. }) if steps < super::limits::MAX_TYPE_CHAIN_STEPS => u = elem,
                                _ => break,
                            }
                        }
                        u.is_number() || u.is_complex_like() || matches!(u.core(), Core::EndianInt(..) | Core::EndianFloat(..))
                    }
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
                    Intr::TypeIsBitField => c == Core::BitField,
                    Intr::TypeIsCstring => c == Core::Cstring,
                    Intr::TypeIsCstring16 => c == Core::Cstring16,
                    Intr::TypeIsString16 => c == Core::String16,
                    Intr::TypeIsDynamicArray => c == Core::DynArray,
                    Intr::TypeIsEnumeratedArray => c == Core::EnumArray,
                    Intr::TypeIsFixedCapacityDynamicArray => c == Core::FixedDynArray,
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
        if op == Shuffle {
            return self.simd_shuffle(callee, name, args);
        }
        if op as u32 >= SatAdd as u32 {
            return self.simd_more(op, callee, name, args);
        }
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
        // `f16` lanes are numeric and floating point to upstream (M7.5: they were refused as
        // a type mismatch); Vili's lane lowering has no `f16` arithmetic, so an intrinsic that
        // computes on them is refused as unsupported once its operands are valid.
        let f16_lanes = elem.core() == Core::F16;
        let float = elem.is_float() || f16_lanes;
        let numeric = elem.is_integer() || float;
        let bad = |s: &Self, what: &str| {
            err::<Operand>(at(a0.span), Category::TypeMismatch, format!("'{name}' expected a #simd type with {what} elements, got '{}'", s.tname(t)))
        };
        if f16_lanes
            && matches!(op, Add | Sub | Mul | Div | Neg | Abs | Min | Max | LanesEq | LanesNe | LanesLt | LanesLe | LanesGt | LanesGe | ReduceMin | ReduceMax)
        {
            return err(at(a0.span), Category::Unsupported, format!("'{name}' of f16 lanes is not supported by Vili yet"));
        }
        match op {
            Add | Sub | Mul | Div | Min | Max => {
                if !numeric || (op == Div && !float) {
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
                // Upstream: an untyped constant amount becomes the vector of unsigned lanes of
                // `x`'s width (M7.5: `simd_shr(v, 16)` on signed lanes, core:image/jpeg); a
                // typed scalar is refused (upstream's conversion leaves typed operands as
                // they are).
                let b = self.ex(args[1]);
                let ob = self.expr(b, None)?;
                self.expect_value(b, &ob)?;
                let bt = if self.simd_parts(ob.ty).is_some() {
                    ob.ty
                } else if ob.ty.is_untyped() {
                    let u = lane_int(self)?;
                    self.out.tt.intern(TypeKind::Simd { len: n, elem: u })
                } else {
                    return err(
                        at(b.span),
                        Category::TypeMismatch,
                        format!("'{name}' expected a simd vector type or unsigned integer, got {}", self.tname(ob.ty)),
                    );
                };
                self.convert(b, &ob, bt, "intrinsic argument")?;
                let (bn, be) = self.simd_parts(bt).expect("a #simd type");
                if bn != n {
                    return err(at(a0.span), Category::TypeMismatch, format!("'{name}' mismatched simd vector lengths, got '{n}' vs '{bn}'"));
                }
                if !be.is_unsigned_int() {
                    return err(
                        at(b.span),
                        Category::TypeMismatch,
                        format!("'{name}' expected a #simd type with an unsigned integer element as the shifting operand, got '{}'", self.tname(bt)),
                    );
                }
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
                // Any integer, as an array index (upstream `check_index_value`; M7.5: was
                // `uint` only).
                let oi = self.expr(ix, Some(TypeId::int(IntTy::Int)))?;
                self.expect_value(ix, &oi)?;
                if !(oi.ty.is_integer() || oi.ty == TypeId::UNTYPED_INT || (oi.ty.is_untyped() && matches!(oi.val, Some(ConstVal::Int(_))))) {
                    return err(at(ix.span), Category::TypeMismatch, format!("Index '{}' must be an integer", self.text(ix)));
                }
                // A non-constant index (M7, core:hash/xxhash) is allowed upstream; the lowering
                // masks it to the (power-of-two) length.
                match &oi.val {
                    Some(ConstVal::Int(v)) if v.to_i128().is_some_and(|v| (0..n as i128).contains(&v)) => {}
                    Some(_) => return err(at(ix.span), Category::InvalidOp, format!("'{name}' index is out of bounds (0..<{n})")),
                    None if !n.is_power_of_two() => {
                        return err(at(ix.span), Category::Unsupported, format!("'{name}' with a non-constant index is not supported by Vili yet"));
                    }
                    None => {}
                }
                if oi.ty.is_untyped() {
                    self.convert(ix, &oi, TypeId::int(IntTy::Int), "intrinsic argument")?;
                }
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
            _ => unreachable!(),
        }
    }

    /// A `#simd` operand (`hint` for untyped constants): its (count, element).
    fn simd_operand(&mut self, a: &Expr, hint: Option<TypeId>, name: &str) -> PResult<(Operand, u64, TypeId)> {
        let o = self.expr(a, hint)?;
        self.expect_value(a, &o)?;
        let Some((n, e)) = self.simd_parts(o.ty) else {
            return err(at(a.span), Category::TypeMismatch, format!("'{name}' expected a simd vector type"));
        };
        Ok((o, n, e))
    }

    /// An operand of the `#simd` type `t` (upstream `convert_to_typed` and
    /// `are_types_identical`; the error is at the first argument, as upstream reports it).
    fn simd_same_as(&mut self, a: &Expr, first: &Expr, t: TypeId, name: &str) -> PResult<()> {
        let o = self.expr(a, Some(t))?;
        self.expect_value(a, &o)?;
        if self.convert(a, &o, t, "intrinsic argument").is_err() {
            let (xs, ys) = (self.tname(t), self.tname(o.ty));
            return err(at(first.span), Category::TypeMismatch, format!("'{name}' expected 2 arguments of the same type, got '{xs}' vs '{ys}'"));
        }
        Ok(())
    }

    /// A constant integer argument (an untyped one becomes `int`).
    fn simd_const_int(&mut self, a: &Expr, msg: &str) -> PResult<(i128, Operand)> {
        let o = self.expr(a, None)?;
        let v = match (&o.val, o.ty.is_integer() || o.ty == TypeId::UNTYPED_INT) {
            (Some(ConstVal::Int(v)), true) => v.clone(),
            _ => return err(at(a.span), Category::InvalidOp, msg.to_string()),
        };
        let Some(v) = v.to_i128() else {
            return err(at(a.span), Category::InvalidOp, format!("{msg} (the value does not fit)"));
        };
        if o.ty.is_untyped() {
            self.set_final(a, TypeId::int(IntTy::Int), o.val.clone());
        }
        Ok((v, o))
    }

    /// M7.5: the `simd_*` intrinsics Vili had not implemented (upstream
    /// `check_builtin_simd_operation`, rule by rule).
    fn simd_more(&mut self, op: SimdOp, callee: &Expr, name: &str, args: &'a [ExprId]) -> PResult<Operand> {
        use SimdOp::*;
        let want = match op {
            Interleave => 0,
            Gather | Scatter | MaskedLoad | MaskedStore | MaskedExpandLoad | MaskedCompressStore | Clamp => 3,
            SatAdd | SatSub | PairwiseAdd | PairwiseSub | OddEven | RuntimeSwizzle | SumsOfN | LanesRotateLeft | LanesRotateRight | LanesShiftLeft
            | LanesShiftRight | Deinterleave => 2,
            _ => 1,
        };
        if want == 0 && args.is_empty() {
            return err(at(callee.span), Category::ArgCount, format!("'{name}' expects at least 1 argument, got 0"));
        }
        if want != 0 && args.len() != want {
            return err(at(callee.span), Category::ArgCount, format!("'{name}' expects {want} arguments, got {}", args.len()));
        }
        let a0 = self.ex(args[0]);
        if matches!(op, Gather | Scatter | MaskedLoad | MaskedStore | MaskedExpandLoad | MaskedCompressStore) {
            return self.simd_memory(op, name, args);
        }
        let (o0, n, elem) = self.simd_operand(a0, None, name)?;
        let t = o0.ty;
        // The lowering of these works on `f32`/`f64` lanes; `f16` lanes are not implemented
        // (but are floating point to the type checks, as upstream).
        let f16_lanes = matches!(elem.core(), Core::F16);
        let numeric = elem.is_integer() || elem.is_float() || f16_lanes;
        let bad = |s: &Self, what: &str| {
            err::<Operand>(at(a0.span), Category::TypeMismatch, format!("'{name}' expected a #simd type with {what} element, got '{}'", s.tname(t)))
        };
        // Lane arithmetic is implemented for integers of 8 to 64 bits in native byte order,
        // `f32` and `f64` (and booleans where upstream allows them); the data-movement
        // intrinsics take any lane type.
        let arith_op = matches!(
            op,
            SatAdd
                | SatSub
                | PairwiseAdd
                | PairwiseSub
                | Clamp
                | ReduceAddBisect
                | ReduceMulBisect
                | ReduceAddOrdered
                | ReduceMulOrdered
                | ReduceAddPairs
                | ReduceMulPairs
                | ReduceAny
                | ReduceAll
                | RuntimeSwizzle
                | SumsOfN
                | Ceil
                | Floor
                | Trunc
                | Nearest
                | ApproxRecip
                | ApproxRecipSqrt
        );
        if arith_op && (matches!(elem.core(), Core::EndianInt(..)) || (elem.is_integer() && self.size_of(elem, a0.span)? > 8)) {
            return err(at(a0.span), Category::Unsupported, format!("'{name}' of '{}' lanes is not supported by Vili yet", self.tname(elem)));
        }
        let r = match op {
            SatAdd | SatSub => {
                let a1 = self.ex(args[1]);
                self.simd_same_as(a1, a0, t, name)?;
                if !elem.is_integer() {
                    return bad(self, "an integer");
                }
                Ok(Operand::value(t, None))
            }
            PairwiseAdd | PairwiseSub | Clamp => {
                for &a in &args[1..] {
                    let a = self.ex(a);
                    self.simd_same_as(a, a0, t, name)?;
                }
                if !numeric {
                    return bad(self, "an integer or floating point");
                }
                if matches!(op, PairwiseAdd | PairwiseSub) && !n.is_multiple_of(2) {
                    return err(
                        at(a0.span),
                        Category::TypeMismatch,
                        format!("'{name}' expected a #simd type with an even lane count, got '{}'", self.tname(t)),
                    );
                }
                Ok(Operand::value(t, None))
            }
            ReduceAddBisect | ReduceMulBisect | ReduceAddOrdered | ReduceMulOrdered | ReduceAddPairs | ReduceMulPairs => {
                if !numeric {
                    return bad(self, "an integer or floating point");
                }
                if f16_lanes {
                    return err(at(a0.span), Category::Unsupported, format!("'{name}' of f16 lanes is not supported by Vili yet"));
                }
                Ok(Operand::value(elem, None))
            }
            ReduceAny | ReduceAll => {
                if !(elem.is_boolean() || elem.is_integer()) {
                    return bad(self, "a boolean or an integer");
                }
                Ok(Operand::value(TypeId::UNTYPED_BOOL, None))
            }
            OddEven => {
                let a1 = self.ex(args[1]);
                self.simd_same_as(a1, a0, t, name)?;
                Ok(Operand::value(t, None))
            }
            RuntimeSwizzle => {
                let a1 = self.ex(args[1]);
                let o1 = self.expr(a1, Some(t))?;
                self.expect_value(a1, &o1)?;
                let Some((_, ie)) = self.simd_parts(o1.ty) else {
                    return err(at(a1.span), Category::TypeMismatch, format!("'{name}' expected second argument (indices) to be a simd vector"));
                };
                if !elem.is_integer() {
                    return err(
                        at(a0.span),
                        Category::TypeMismatch,
                        format!("'{name}' expected first argument to be a simd vector of integers, got '{}'", self.tname(t)),
                    );
                }
                if !ie.is_integer() {
                    return err(
                        at(a1.span),
                        Category::TypeMismatch,
                        format!("'{name}' expected indices to be a simd vector of integers, got '{}'", self.tname(o1.ty)),
                    );
                }
                if !self.out.tt.identical(t, o1.ty) {
                    let (xs, ys) = (self.tname(t), self.tname(o1.ty));
                    return err(at(a1.span), Category::TypeMismatch, format!("'{name}' expected both arguments to have the same type, got '{xs}' vs '{ys}'"));
                }
                self.convert(a1, &o1, t, "intrinsic argument")?;
                Ok(Operand::value(t, None))
            }
            SumsOfN => {
                let a1 = self.ex(args[1]);
                let (k, _) = self.simd_const_int(a1, &format!("Indices to '{name}' must be constant integers"))?;
                if k < 0 {
                    return err(at(a1.span), Category::InvalidOp, format!("Negative '{name}' index"));
                }
                let k = k as u64;
                if !(k.is_power_of_two() && k >= 2) {
                    return err(at(a1.span), Category::InvalidOp, format!("'{name}' requires a power of two 'n' parameter >= 2, got {k}"));
                }
                if k > n {
                    return err(
                        at(a1.span),
                        Category::InvalidOp,
                        format!("'{name}' requires that the 'n' parameter is <= than the #simd length, got {k} vs {n}"),
                    );
                }
                if !n.is_multiple_of(k) {
                    return err(
                        at(a1.span),
                        Category::InvalidOp,
                        format!("'{name}' requires the #simd length to be a multiple of the 'n' parameter, got #simd length={n}, n={k}"),
                    );
                }
                if !numeric || f16_lanes {
                    return err(at(a0.span), Category::Unsupported, format!("'{name}' of '{}' lanes is not supported by Vili yet", self.tname(elem)));
                }
                let r = n / k;
                Ok(Operand::value(if r == 1 { elem } else { self.out.tt.intern(TypeKind::Simd { len: r, elem }) }, None))
            }
            Ceil | Floor | Trunc | Nearest | ApproxRecip | ApproxRecipSqrt => {
                if !(elem.is_float() || f16_lanes) {
                    return err(at(a0.span), Category::TypeMismatch, format!("'{name}' expected a simd vector floating point type, got '{}'", self.tname(t)));
                }
                if f16_lanes {
                    return err(at(a0.span), Category::Unsupported, format!("'{name}' of f16 lanes is not supported by Vili yet"));
                }
                Ok(Operand::value(t, None))
            }
            LanesReverse => Ok(Operand::value(t, None)),
            LanesRotateLeft | LanesRotateRight | LanesShiftLeft | LanesShiftRight => {
                let a1 = self.ex(args[1]);
                let o1 = self.expr(a1, None)?;
                let (k, o1) = match (&o1.val, o1.ty.is_integer() || o1.ty == TypeId::UNTYPED_INT) {
                    (Some(ConstVal::Int(v)), true) => match v.to_i128() {
                        Some(k) => (k, o1),
                        None => return err(at(a1.span), Category::InvalidOp, format!("'{name}' offset is too large")),
                    },
                    _ => return err(at(a1.span), Category::InvalidOp, format!("'{name}' expected a constant integer offset")),
                };
                self.convert(a1, &o1, TypeId::int(IntTy::Int), name)?;
                if matches!(op, LanesShiftLeft | LanesShiftRight) && k < 0 {
                    return err(at(a1.span), Category::InvalidOp, format!("'{name}' expected a non-negative offset, got {}", self.text(a1)));
                }
                Ok(Operand::value(t, None))
            }
            ToBits | ToBitsSigned => {
                let sz = self.size_of(elem, a0.span)?;
                let unsigned = op == ToBits;
                let lane = TypeId::int(match (sz, unsigned) {
                    (1, true) => IntTy::U8,
                    (2, true) => IntTy::U16,
                    (4, true) => IntTy::U32,
                    (8, true) => IntTy::U64,
                    (16, true) => IntTy::U128,
                    (1, false) => IntTy::I8,
                    (2, false) => IntTy::I16,
                    (4, false) => IntTy::I32,
                    (8, false) => IntTy::I64,
                    _ => IntTy::I128,
                });
                Ok(Operand::value(self.out.tt.intern(TypeKind::Simd { len: n, elem: lane }), None))
            }
            Interleave => {
                for &a in &args[1..] {
                    let a = self.ex(a);
                    let o = self.expr(a, Some(t))?;
                    self.expect_value(a, &o)?;
                    if self.simd_parts(o.ty).is_none() {
                        return err(at(a.span), Category::TypeMismatch, format!("'{name}' expected a simd vector type"));
                    }
                    if !self.out.tt.identical(t, o.ty) {
                        let (xs, ys) = (self.tname(t), self.tname(o.ty));
                        return err(at(a.span), Category::TypeMismatch, format!("'{name}' all argument types must match, expected {xs}, got {ys}"));
                    }
                    self.convert(a, &o, t, "intrinsic argument")?;
                }
                let count = n * args.len() as u64;
                if count > 64 {
                    return err(at(callee.span), Category::InvalidOp, format!("'{name}' exceeds the maximum #simd count 64, got {count}"));
                }
                if !count.is_power_of_two() {
                    return err(at(callee.span), Category::InvalidOp, format!("'{name}' must produce a power of two #simd count, got {count}"));
                }
                Ok(Operand::value(self.out.tt.intern(TypeKind::Simd { len: count, elem }), None))
            }
            Deinterleave => {
                let a1 = self.ex(args[1]);
                let msg = format!("'{name}' expected a constant integer divisible by the count of the #simd vector");
                let (d, _) = self.simd_const_int(a1, &msg)?;
                if d < 1 || d > n as i128 || !(n as i128 % d == 0) {
                    return err(
                        at(a1.span),
                        Category::InvalidOp,
                        format!(
                            "'{name}' expected a constant integer divisible by the count of the #simd vector , got {d}, which must have been divisible by {n}"
                        ),
                    );
                }
                let part = self.out.tt.intern(TypeKind::Simd { len: n / d as u64, elem });
                if d == 1 {
                    return Ok(Operand::value(part, None));
                }
                Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::Tuple(vec![part; d as usize].into()), addr: false })
            }
            _ => unreachable!(),
        };
        // After the operand checks, so a lane type upstream refuses keeps upstream's error.
        if r.is_ok() && arith_op && f16_lanes && !matches!(op, ReduceAny | ReduceAll | RuntimeSwizzle) {
            return err(at(a0.span), Category::Unsupported, format!("'{name}' of f16 lanes is not supported by Vili yet"));
        }
        r
    }

    /// `simd_gather/scatter/masked_load/masked_store/masked_expand_load/
    /// masked_compress_store(ptr, values, mask)` (M7.5).
    fn simd_memory(&mut self, op: SimdOp, name: &str, args: &'a [ExprId]) -> PResult<Operand> {
        use SimdOp::*;
        let (pa, va, ma) = (self.ex(args[0]), self.ex(args[1]), self.ex(args[2]));
        let po = self.expr(pa, None)?;
        self.expect_value(pa, &po)?;
        let (vo, vn, _) = self.simd_operand(va, None, name)?;
        let (mo, mn, me) = self.simd_operand(ma, None, name)?;
        let vector_of_ptrs = matches!(op, Gather | Scatter);
        if vector_of_ptrs {
            let Some((pn, pe)) = self.simd_parts(po.ty) else {
                return err(at(pa.span), Category::TypeMismatch, format!("'{name}' expected a simd vector type"));
            };
            if pe.core() != Core::Rawptr {
                return err(at(pa.span), Category::TypeMismatch, format!("Expected a simd vector of 'rawptr' for the addresses, got {}", self.tname(po.ty)));
            }
            if !(me.is_integer() || me.is_boolean()) {
                return err(
                    at(ma.span),
                    Category::TypeMismatch,
                    format!("Expected a simd vector of integers or booleans for the mask, got {}", self.tname(mo.ty)),
                );
            }
            if pn != vn || vn != mn {
                return err(at(ma.span), Category::TypeMismatch, format!("All simd vectors must be of the same length, got {pn} vs {vn} vs {mn}"));
            }
        } else {
            if !matches!(po.ty.core(), Core::Pointer | Core::Rawptr) {
                return err(at(pa.span), Category::TypeMismatch, format!("Expected a pointer type for the address, got {}", self.tname(po.ty)));
            }
            if !(me.is_integer() || me.is_boolean()) {
                return err(
                    at(ma.span),
                    Category::TypeMismatch,
                    format!("Expected a simd vector of integers or booleans for the mask, got {}", self.tname(mo.ty)),
                );
            }
            if vn != mn {
                return err(at(ma.span), Category::TypeMismatch, format!("All simd vectors must be of the same length, got {vn} vs {mn}"));
            }
        }
        // The mask's bit 0 decides; Vili reads it from the lane's first byte.
        if matches!(me.core(), Core::EndianInt(..)) {
            return err(at(ma.span), Category::Unsupported, format!("'{name}' with a mask of '{}' lanes is not supported by Vili yet", self.tname(me)));
        }
        if matches!(op, Gather | MaskedLoad | MaskedExpandLoad) {
            Ok(Operand::value(vo.ty, None))
        } else {
            Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::NoValue, addr: false })
        }
    }

    /// `simd_shuffle(a, b, indices..)` (M7, upstream `BuiltinProc_simd_shuffle`): `b` takes
    /// `a`'s type; a power of two of constant indices below `2 * len`, at most 64; the
    /// result is `#simd[count]elem`.
    fn simd_shuffle(&mut self, callee: &Expr, name: &str, args: &'a [ExprId]) -> PResult<Operand> {
        if args.len() < 2 {
            return err(at(callee.span), Category::ArgCount, format!("'{name}' expects at least 2 arguments, got {}", args.len()));
        }
        let a0 = self.ex(args[0]);
        let o0 = self.expr(a0, None)?;
        self.expect_value(a0, &o0)?;
        let a1 = self.ex(args[1]);
        let o1 = self.expr(a1, Some(o0.ty))?;
        self.expect_value(a1, &o1)?;
        self.convert(a1, &o1, o0.ty, "intrinsic argument")?;
        let Some((n, elem)) = self.simd_parts(o0.ty) else {
            return err(at(a0.span), Category::TypeMismatch, format!("'{name}' expected a simd vector type"));
        };
        let count = self.constant_indices(name, &args[2..], 2 * n)?;
        if !count.is_power_of_two() {
            return err(at(callee.span), Category::InvalidOp, format!("'{name}' must have a power of two index arguments, got {count}"));
        }
        if count > 64 {
            return err(
                at(callee.span),
                Category::InvalidOp,
                format!("'{name}' constructs a #simd vector beyond the maximum element count of 64, got {count}"),
            );
        }
        Ok(Operand::value(self.out.tt.intern(TypeKind::Simd { len: count, elem }), None))
    }

    /// `swizzle(x, indices..)` (M7, upstream `BuiltinProc_swizzle`): an array or `#simd`
    /// vector, at least two constant indices below its length (a power of two, at most 64,
    /// for `#simd`). The result type follows upstream `determine_swizzle_array_type`. Vili
    /// gives a value: assigning to a `swizzle(..)` call is not implemented.
    pub(super) fn swizzle_builtin(&mut self, callee: &Expr, args: &'a [ExprId], hint: Option<TypeId>) -> PResult<Operand> {
        let Some((&a0, idx)) = args.split_first() else {
            return err(at(callee.span), Category::ArgCount, "'swizzle' expects at least 1 argument, got 0");
        };
        let x = self.ex(a0);
        let o = self.expr(x, None)?;
        self.expect_value(x, &o)?;
        let (len, elem, simd) = match self.base_kind(o.ty) {
            Some(TypeKind::Array { len, elem }) => (len, elem, false),
            Some(TypeKind::Simd { len, elem }) => (len, elem, true),
            _ => {
                return err(
                    at(callee.span),
                    Category::TypeMismatch,
                    format!("'swizzle' is only allowed on an array or #simd vector, got '{}'", self.tname(o.ty)),
                );
            }
        };
        let count = self.constant_indices("swizzle", idx, len)?;
        if count < 2 {
            return err(at(callee.span), Category::ArgCount, format!("Not enough 'swizzle' indices, {count} < 2"));
        }
        if simd && !count.is_power_of_two() {
            return err(at(callee.span), Category::InvalidOp, format!("'swizzle' with a #simd vector must have a power of two arguments, got {count}"));
        }
        if simd && count > 64 {
            return err(
                at(callee.span),
                Category::InvalidOp,
                format!("'swizzle' constructs a #simd vector beyond the maximum element count of 64, got {count}"),
            );
        }
        let t = if simd {
            self.out.tt.intern(TypeKind::Simd { len: count, elem })
        } else if let Some(h) = hint
            && matches!(self.base_kind(h), Some(TypeKind::Array { len: hl, elem: he }) if hl == count && self.out.tt.identical(he, elem))
        {
            h
        } else if count == len {
            o.ty
        } else {
            self.out.tt.intern(TypeKind::Array { len: count, elem })
        };
        Ok(Operand::value(t, None))
    }

    /// Constant, non-negative integer indices below `max` (upstream `swizzle` and
    /// `simd_shuffle`); their count.
    pub(super) fn constant_indices(&mut self, name: &str, idx: &'a [ExprId], max: u64) -> PResult<u64> {
        for &a in idx {
            let ae = self.ex(a);
            let o = self.expr(ae, None)?;
            let v = match (&o.val, o.ty.is_integer() || matches!(o.ty.core(), Core::EndianInt(..))) {
                (Some(ConstVal::Int(v)), true) => v.clone(),
                _ => return err(at(ae.span), Category::InvalidOp, format!("Indices to '{name}' must be constant integers")),
            };
            if v.is_neg() {
                return err(at(ae.span), Category::InvalidOp, format!("Negative '{name}' index"));
            }
            if v.to_i128().is_none_or(|v| v >= max as i128) {
                return err(at(ae.span), Category::InvalidOp, format!("'{name}' index exceeds length"));
            }
            if o.ty.is_untyped() {
                self.set_final(ae, TypeId::int(IntTy::Int), o.val.clone());
            }
        }
        Ok(idx.len() as u64)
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
            Some(TypeKind::Enum(e)) => e.declared,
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

impl<'a> Checker<'a> {
    /// The type of field `name` of `t` as upstream `lookup_field` (not on a type) finds it, or
    /// `None` when `t` has no such field (M7: `intrinsics.type_has_field`/`type_field_type`).
    /// Structs (directly, then through `using` fields breadth first) and `any`; types with
    /// no fields at all answer `None`. The fields upstream gives arrays (`x`..`w`), `#simd`
    /// vectors, dynamic arrays and maps (`allocator`), complex and quaternion values are
    /// not modelled here, so those are refused rather than answered wrongly.
    pub(super) fn lookup_field_type(&mut self, t: TypeId, name: &str, span: Span) -> PResult<Option<TypeId>> {
        if t.core() == Core::Any {
            return Ok(match name {
                "data" => Some(TypeId::RAWPTR),
                "id" => Some(TypeId::TYPEID),
                _ => None,
            });
        }
        match self.base_kind(t) {
            Some(TypeKind::Struct(_)) => {
                if let Some((_, ft)) = self.struct_field(t, name) {
                    return Ok(Some(ft));
                }
                Ok(self.using_field(t, name, span)?.map(|(_, ft)| ft))
            }
            Some(TypeKind::Array { .. } | TypeKind::Simd { .. } | TypeKind::DynArray(_) | TypeKind::Map { .. }) => {
                err(at(span), Category::Unsupported, format!("field queries on '{}' are not supported by Vili yet", self.tname(t)))
            }
            _ if t.is_complex_like() => err(at(span), Category::Unsupported, format!("field queries on '{}' are not supported by Vili yet", self.tname(t))),
            _ => Ok(None),
        }
    }
}

// ------------------------------------------------------------ atomics (M7)

/// `intrinsics.Atomic_Memory_Order`: upstream `OdinAtomicMemoryOrder_strings` with each
/// value's ordering in OIR. The one table of the orders (M7.5, MR-09).
const ATOMIC_ORDERS: [(&str, oir::AtomicOrder); 6] = [
    ("Relaxed", oir::AtomicOrder::Relaxed),
    ("Consume", oir::AtomicOrder::Consume),
    ("Acquire", oir::AtomicOrder::Acquire),
    ("Release", oir::AtomicOrder::Release),
    ("Acq_Rel", oir::AtomicOrder::AcqRel),
    ("Seq_Cst", oir::AtomicOrder::SeqCst),
];

/// The name of an ordering as Odin spells it (`Seq_Cst`).
fn order_name(o: oir::AtomicOrder) -> &'static str {
    ATOMIC_ORDERS.iter().find(|(_, x)| *x == o).expect("every ordering is in the table").0
}

impl<'a> Checker<'a> {
    /// Where upstream reports an ordering argument: an implicit selector at its name.
    fn order_span(&self, a: &Expr) -> crate::source::Span {
        match strip_parens(self.file, a).kind {
            ExprKind::ImplicitSel(n) => n.span,
            _ => a.span,
        }
    }

    /// `intrinsics.c_va_list` (M7, upstream `init_core_type_info`'s va_list struct): on
    /// darwin arm64 a struct of one blank `rawptr` field, C's `char *` `va_list` (core:c/libc
    /// `va_list`). One per program.
    pub(super) fn c_va_list(&mut self) -> TypeId {
        if let Some(&t) = self.intrinsic_types.get("c_va_list") {
            return t;
        }
        let named = self.out.tt.declare_named("c_va_list", Core::Struct, false);
        let blank = self.out.tt.names.intern("_");
        let field = crate::types::Field { name: blank, ty: TypeId::RAWPTR, using: false, subtype: false, tag: None };
        let st = self.out.tt.intern(TypeKind::Struct(crate::types::StructType { fields: vec![field].into(), ..Default::default() }));
        self.out.tt.set_base(named, st);
        self.intrinsic_types.insert("c_va_list", named);
        named
    }

    /// `c_va_end`, `c_va_copy`, `c_va_arg` (M7, upstream `check_builtin_c_procedure`): their
    /// list operands are `^c_va_list`. `c_va_start` needs a `#c_vararg` parameter of the
    /// procedure being defined, which Vili does not implement: refused.
    fn c_va_call(&mut self, op: CVaOp, name: &str, args: &'a [ExprId]) -> PResult<Operand> {
        let lp = self.c_va_list();
        let lp = self.out.tt.intern(TypeKind::Pointer(lp));
        let a0 = self.ex(args[0]);
        if op == CVaOp::Start {
            return err(
                at(a0.span),
                Category::Unsupported,
                format!("'{name}' is not supported by Vili yet (procedures with a '#c_vararg' parameter are not implemented)"),
            );
        }
        let list = |s: &mut Self, a: &'a Expr| -> PResult<()> {
            let o = s.expr(a, None)?;
            s.expect_value(a, &o)?;
            if !s.out.tt.identical(o.ty, lp) {
                return err(at(a.span), Category::TypeMismatch, format!("'{name}' expected a value of type ^c_va_list, got type {}", s.tname(o.ty)));
            }
            Ok(())
        };
        list(self, a0)?;
        match op {
            CVaOp::End => Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::NoValue, addr: false }),
            CVaOp::Copy => {
                list(self, self.ex(args[1]))?;
                Ok(Operand { ty: TypeId::INVALID, val: None, kind: OpKind::NoValue, addr: false })
            }
            CVaOp::Arg => {
                let a1 = self.ex(args[1]);
                let t = self.resolve_type(a1)?;
                // Scalars of at most 8 bytes only: the official compiler crashes on an
                // aggregate type (M7 finding), so there is no reference behaviour to match.
                let scalar = matches!(
                    t.core(),
                    Core::Int(_)
                        | Core::EndianInt(..)
                        | Core::F32
                        | Core::F64
                        | Core::EndianFloat(..)
                        | Core::Bool
                        | Core::B8
                        | Core::B16
                        | Core::B32
                        | Core::B64
                        | Core::Pointer
                        | Core::MultiPointer
                        | Core::Cstring
                        | Core::Rawptr
                        | Core::Enum
                        | Core::Proc
                ) && self.size_of(t, a1.span)? <= 8;
                if !scalar {
                    return err(at(a1.span), Category::Unsupported, format!("'{name}' of '{}' values is not supported by Vili yet", self.tname(t)));
                }
                Ok(Operand::value(t, None))
            }
            CVaOp::Start => unreachable!(),
        }
    }

    /// The enum type `base:intrinsics` declares under `name` (one per program).
    pub(super) fn intrinsic_enum(&mut self, name: &'static str) -> TypeId {
        if let Some(&t) = self.intrinsic_types.get(name) {
            return t;
        }
        let orders: Vec<(&str, i128)> = ATOMIC_ORDERS.iter().enumerate().map(|(i, &(n, _))| (n, i as i128)).collect();
        let values: &[(&str, i128)] = match name {
            "Atomic_Memory_Order" => &orders,
            "Futex_Operation" => &[("Wait", 0), ("Wake", 1)],
            _ => unreachable!("intrinsic enum {name}"),
        };
        let t = self.global_enum(name, values, TypeId::int(IntTy::Int));
        self.intrinsic_types.insert(name, t);
        t
    }

    /// A constant `Atomic_Memory_Order` argument (upstream
    /// `check_atomic_memory_order_argument`): its ordering.
    fn atomic_order_arg(&mut self, a: &'a Expr, name: &str, what: Option<&str>) -> PResult<oir::AtomicOrder> {
        let amo = self.intrinsic_enum("Atomic_Memory_Order");
        let o = self.expr(a, Some(amo))?;
        let v = match &o.val {
            Some(ConstVal::Int(v)) if self.out.tt.identical(o.ty, amo) => v.to_i128(),
            _ => None,
        };
        let Some(v) = v else {
            let what = what.map(|w| format!("the {w} of ")).unwrap_or_default();
            return err(
                at(a.span),
                Category::TypeMismatch,
                format!("Expected a constant Atomic_Memory_Order value for {what}'{name}', got {}", self.tname(o.ty)),
            );
        };
        match usize::try_from(v).ok().and_then(|i| ATOMIC_ORDERS.get(i)) {
            Some(&(_, o)) => Ok(o),
            None => err(at(self.order_span(a)), Category::InvalidOp, format!("Illegal Atomic_Memory_Order value, got {v}")),
        }
    }

    /// Upstream `is_type_valid_atomic_type`.
    fn valid_atomic_type(&self, t: TypeId) -> bool {
        matches!(
            t.core(),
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
            || t.is_float()
            || t.is_boolean()
    }

    /// The element type of an atomic's pointer argument, checked as upstream
    /// `check_atomic_ptr_argument` does (valid, lock-free, not in a `#packed` struct, and
    /// known to be aligned to its size where the address is taken in place).
    fn atomic_ptr_arg(&mut self, p: &'a Expr, name: &str) -> PResult<TypeId> {
        let o = self.expr(p, None)?;
        self.expect_value(p, &o)?;
        let Some(TypeKind::Pointer(elem)) = self.base_kind(o.ty) else {
            return err(at(p.span), Category::TypeMismatch, format!("Expected a pointer for '{name}'"));
        };
        if !self.valid_atomic_type(elem) {
            return err(
                at(p.span),
                Category::TypeMismatch,
                format!("Only an integer, floating-point, boolean, or pointer can be used as an atomic for '{name}'"),
            );
        }
        let l = self.layout_of(elem, p.span)?;
        let (size, align) = (l.size, l.align);
        if !(size <= 16 && size.is_power_of_two() && align >= size) {
            return err(
                at(p.span),
                Category::TypeMismatch,
                format!("'{}' cannot be used as an atomic for '{name}' on this target, as it is not lock-free", self.tname(elem)),
            );
        }
        if size == 16 {
            return err(at(p.span), Category::Unsupported, format!("16-byte atomics ('{}' for '{name}') are not supported by Vili yet", self.tname(elem)));
        }
        // An enum with a big-endian base is byte-swapped in memory (M7); atomics would see
        // the swapped bits.
        if self.swapped_in_memory(elem) {
            return err(
                at(p.span),
                Category::Unsupported,
                format!("atomics on enums and bit_sets of big-endian types ('{}' for '{name}') are not supported by Vili yet", self.tname(elem)),
            );
        }
        if let Some(x) = self.atomic_address_of(p) {
            // What is within a `#packed` struct may be at any address.
            let mut y = x;
            loop {
                let base = match y.kind {
                    ExprKind::Selector { x: b, .. } => self.ex(b),
                    ExprKind::Index { x: b, .. } if matches!(self.out.ty(self.ex(b).id).core(), Core::Array | Core::EnumArray) => self.ex(b),
                    _ => break,
                };
                let bt = self.out.ty(base.id);
                let st = match self.base_kind(bt) {
                    Some(TypeKind::Pointer(inner)) => inner,
                    _ => bt,
                };
                if let Some(TypeKind::Struct(s)) = self.base_kind(st)
                    && s.packed
                {
                    return err(
                        at(p.span),
                        Category::TypeMismatch,
                        format!("'{}' may be misaligned for '{name}', as it is within a #packed struct", self.text(x)),
                    );
                }
                if bt.core() == Core::Pointer {
                    break;
                }
                y = strip_parens(self.file, base);
            }
            let a = self.atomic_address_alignment(x);
            if a < size {
                return err(
                    at(p.span),
                    Category::TypeMismatch,
                    format!("'{}' may be misaligned for '{name}' of '{}', as it is only known to be {a} byte aligned", self.text(x), self.tname(elem)),
                );
            }
        }
        Ok(elem)
    }

    /// The operand of `&x` behind any conversions of the pointer argument `p` (upstream
    /// `check_atomic_address_of`).
    fn atomic_address_of(&self, p: &'a Expr) -> Option<&'a Expr> {
        let mut e = strip_parens(self.file, p);
        loop {
            match e.kind {
                // `transmute` too (M7 audit: it skipped the alignment check).
                ExprKind::Cast { x, .. } | ExprKind::Transmute { x, .. } | ExprKind::AutoCast(x) => e = strip_parens(self.file, self.ex(x)),
                ExprKind::Call { args, .. } if matches!(self.out.call(e.id), Some(CallTarget::Convert(_))) && self.ls(args).len() == 1 => {
                    e = strip_parens(self.file, self.ex(self.ls(args)[0]))
                }
                _ => break,
            }
        }
        match e.kind {
            ExprKind::AddrOf(x) => Some(strip_parens(self.file, self.ex(x))),
            _ => None,
        }
    }

    /// What `x`'s address is known to be aligned to (upstream
    /// `check_atomic_address_alignment`; a variable's `@(align)` is not considered).
    /// The `unwrap_or` defaults below are not reached: `x` was checked as an operand, so the
    /// layouts of its type and of its base's type are known, and a constant index is in
    /// range. They affect only whether this diagnostic is given, never the code (M7
    /// maintainability review MR-15).
    fn atomic_address_alignment(&mut self, x: &'a Expr) -> u64 {
        let x = strip_parens(self.file, x);
        let ty_align = |s: &mut Self, t: TypeId| s.out.tt.layout(t).map(|l| l.align).unwrap_or(1);
        match x.kind {
            ExprKind::Selector { x: b, .. } => {
                let base = self.ex(b);
                if let Some(Selection::Field { index, deref }) = self.out.selections.get(&self.out.key(x.id.0)).copied() {
                    let bt = self.out.ty(base.id);
                    let st = if deref {
                        match self.base_kind(bt) {
                            Some(TypeKind::Pointer(inner)) => inner,
                            _ => bt,
                        }
                    } else {
                        bt
                    };
                    let mut align = ty_align(self, st);
                    if !deref {
                        align = self.atomic_address_alignment(base);
                    }
                    let off = self.out.tt.field_offsets(st).ok().and_then(|o| o.get(index as usize).copied()).unwrap_or(0);
                    if off != 0 {
                        align = align.min(off.isolate_lowest_one());
                    }
                    return align;
                }
            }
            ExprKind::Index { x: b, i } => {
                let base = self.ex(b);
                if let Some(TypeKind::Array { elem, .. }) = self.base_kind(self.out.ty(base.id)) {
                    let mut align = self.atomic_address_alignment(base);
                    let mut off = self.out.tt.layout(elem).map(|l| l.size).unwrap_or(0);
                    if let Some(ConstVal::Int(k)) = self.out.const_of(self.ex(i).id) {
                        off = off.wrapping_mul(k.to_i128().unwrap_or(0) as u64);
                    }
                    if off != 0 {
                        align = align.min(off.isolate_lowest_one());
                    }
                    return align;
                }
            }
            _ => {}
        }
        let t = self.out.ty(x.id);
        ty_align(self, t)
    }

    /// `intrinsics.atomic_*` (upstream `check_builtin_procedure`'s atomic cases).
    fn atomic_call(&mut self, e: &Expr, i: Intr, name: &str, args: &'a [ExprId]) -> PResult<Operand> {
        let arg = |s: &Self, k: usize| s.ex(args[k]);
        let none = Operand { ty: TypeId::INVALID, val: None, kind: OpKind::NoValue, addr: false };
        if let Intr::AtomicThreadFence | Intr::AtomicSignalFence = i {
            let a = arg(self, 0);
            let v = self.atomic_order_arg(a, name, None)?;
            if matches!(v, oir::AtomicOrder::Relaxed | oir::AtomicOrder::Consume) {
                return err(at(self.order_span(a)), Category::InvalidOp, format!("Illegal memory ordering for '{name}', got .{}", order_name(v)));
            }
            return Ok(none);
        }
        // Upstream also refuses atomic writes to `@(rodata)` variables; Vili does not track
        // `@(rodata)` yet.
        let elem = self.atomic_ptr_arg(arg(self, 0), name)?;
        let nvals = match i {
            Intr::AtomicLoad(_) => 0,
            Intr::AtomicCas { .. } => 2,
            _ => 1,
        };
        for k in 1..=nvals {
            let a = arg(self, k);
            let o = self.expr(a, Some(elem))?;
            self.expect_value_for(a, &o, elem)?;
            self.convert(a, &o, elem, name)?;
        }
        let illegal = |s: &Self, v: oir::AtomicOrder, a: &Expr| -> PResult<Operand> {
            err(at(s.order_span(a)), Category::InvalidOp, format!("Illegal memory order .{} for '{name}'", order_name(v)))
        };
        match i {
            Intr::AtomicLoad(explicit) => {
                if explicit {
                    let a = arg(self, 1);
                    let v = self.atomic_order_arg(a, name, None)?;
                    if matches!(v, oir::AtomicOrder::Release | oir::AtomicOrder::AcqRel) {
                        return illegal(self, v, a);
                    }
                }
                Ok(Operand::value(elem, None))
            }
            Intr::AtomicStore(explicit) => {
                if explicit {
                    let a = arg(self, 2);
                    let v = self.atomic_order_arg(a, name, None)?;
                    if matches!(v, oir::AtomicOrder::Consume | oir::AtomicOrder::Acquire | oir::AtomicOrder::AcqRel) {
                        return illegal(self, v, a);
                    }
                }
                Ok(none)
            }
            Intr::AtomicRmw(op, explicit) => {
                if explicit {
                    self.atomic_order_arg(arg(self, 2), name, None)?;
                }
                if op != oir::RmwOp::Xchg {
                    let p = arg(self, 0);
                    let integer_like = elem.is_integer() || elem.is_boolean() || matches!(elem.core(), Core::BitSet | Core::Enum | Core::EndianInt(..));
                    if !integer_like {
                        return err(at(p.span), Category::TypeMismatch, format!("Expected an integer type for '{name}', got {}", self.tname(elem)));
                    }
                    if self.endian_class(elem) == Some(Some(crate::types::Endian::Big)) {
                        return err(
                            at(p.span),
                            Category::TypeMismatch,
                            format!("Expected an integer type of the same platform endianness for '{name}', got {}", self.tname(elem)),
                        );
                    }
                }
                Ok(Operand::value(elem, None))
            }
            Intr::AtomicCas { explicit, .. } => {
                use oir::AtomicOrder::{AcqRel, Acquire, Consume, Relaxed, Release, SeqCst};
                let mut orders = (SeqCst, SeqCst);
                if explicit {
                    orders.0 = self.atomic_order_arg(arg(self, 3), name, Some("success ordering"))?;
                    orders.1 = self.atomic_order_arg(arg(self, 4), name, Some("failure ordering"))?;
                }
                if !self.out.tt.comparable(elem) {
                    return err(at(arg(self, 0).span), Category::TypeMismatch, format!("Expected a comparable type for '{name}', got {}", self.tname(elem)));
                }
                let (s, f) = orders;
                let ok = match s {
                    Relaxed | Release => f == Relaxed,
                    Consume => matches!(f, Relaxed | Consume),
                    Acquire | AcqRel => matches!(f, Relaxed | Consume | Acquire),
                    SeqCst => matches!(f, Relaxed | Consume | Acquire | SeqCst),
                };
                if !ok {
                    return err(
                        at(self.order_span(arg(self, 3))),
                        Category::InvalidOp,
                        format!("Illegal memory order pairing for '{name}', success = .{}, failure = .{}", order_name(s), order_name(f)),
                    );
                }
                // `#optional_ok`: one value where one is wanted, else the value and whether
                // the exchange happened.
                self.out.optional_calls.insert(self.out.key(e.id.0));
                Ok(Operand::value(elem, None))
            }
            _ => unreachable!(),
        }
    }
}
