//! Vili's own limits in the checker, in one place (M7.5, MR-31). Upstream has none of
//! these: each bounds work that would otherwise grow without limit, or a recursion over a
//! type graph that a cycle could make endless. A program that reaches one is refused as
//! `[unsupported]` (never miscompiled), or the search stops where upstream's would long
//! have found its answer.

/// The most scalar operations one array or `#simd` expression is unrolled into
/// (element-wise operators, `check/arrayops.rs`). Larger arrays would need a loop in the
/// generated code, which Vili does not emit for them.
pub const MAX_ELEMENT_OPS: u64 = 4096;

/// The most values `expand_values(x)` / `**x` of an array gives: each becomes a separate
/// value of a call's argument list.
pub const MAX_EXPAND_VALUES: u64 = 4096;

/// Largest integer constant Vili folds, in bits (M5.5, audit A-13). Upstream has no limit
/// and grows without bound (`X :: X0*X0*X0*X0` repeated needs gigabytes); Vili refuses any
/// constant integer result wider than this, far beyond any type (128 bits) and any shift
/// (1,024 bits).
pub const MAX_CONST_INT_BITS: u64 = 1 << 16;

/// The most values of one enum case range (`case .A ..= .Z:`) in a `switch`: each value is
/// checked for duplicates separately.
pub const MAX_ENUM_CASE_RANGE: i128 = 1 << 16;

/// How deep `using` fields and union variants are searched for a promoted member
/// (`check/aggr.rs`). Real programs nest a few levels; the limit only stops a cycle.
pub const MAX_USING_DEPTH: u32 = 16;

/// How many enum-base and array-element steps `type_is_numeric` follows.
pub const MAX_TYPE_CHAIN_STEPS: u32 = 64;

/// How many `distinct` steps lead from a type to the polymorphic record instance it
/// names (`String :: distinct Array(byte)`).
pub const MAX_DISTINCT_STEPS: u32 = 16;
