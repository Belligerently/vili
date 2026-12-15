//! Semantic types and constant values.
//!
//! Types are interned (M3A): a [`TypeId`] names one type of one compilation, and identical
//! types have equal ids, so type identity is `==`. Predeclared basic types have fixed ids;
//! every other type lives in the [`TypeTable`] (`table.rs`), which hash-conses structural
//! types (pointers, arrays, slices, struct/union/enum/bit_set literals, procedure
//! signatures) and gives each declared named type its own nominal id. Size, alignment and
//! field offsets follow the upstream rules for darwin_arm64 (`layout.rs`).
//!
//! A `TypeId` also carries the *core* class of its underlying type in its top byte, so the
//! common classification queries (`is_integer`, `is_float`, ...) need no table access and
//! give the same answer for a distinct type as for its base type. Ids are per-compilation
//! indices in creation order: deterministic for the same input, but not persistent keys
//! (a cache would key types by their structural content; see docs/M3A-PROGRESS.md).

pub mod layout;
pub mod table;

pub use layout::{Layout, LayoutError};
pub use table::{EnumType, Field, ProcSig, StructType, TypeKind, TypeTable, UnionType};

use crate::bignum::{BigInt, Rat};
use std::rc::Rc;

/// Integer types. The discriminants are the predeclared type ids (see [`TypeId::int`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum IntTy {
    I8 = 0,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    Int,
    Uint,
    Uintptr,
    /// `rune` is its own 32-bit signed integer type in Odin (not an alias of `i32`).
    Rune,
}

impl IntTy {
    pub fn bits(self) -> u32 {
        match self {
            IntTy::I8 | IntTy::U8 => 8,
            IntTy::I16 | IntTy::U16 => 16,
            IntTy::I32 | IntTy::U32 | IntTy::Rune => 32,
            IntTy::I64 | IntTy::U64 | IntTy::Int | IntTy::Uint | IntTy::Uintptr => 64,
        }
    }
    pub fn signed(self) -> bool {
        matches!(self, IntTy::I8 | IntTy::I16 | IntTy::I32 | IntTy::I64 | IntTy::Int | IntTy::Rune)
    }
    pub fn name(self) -> &'static str {
        match self {
            IntTy::I8 => "i8",
            IntTy::I16 => "i16",
            IntTy::I32 => "i32",
            IntTy::I64 => "i64",
            IntTy::U8 => "u8",
            IntTy::U16 => "u16",
            IntTy::U32 => "u32",
            IntTy::U64 => "u64",
            IntTy::Int => "int",
            IntTy::Uint => "uint",
            IntTy::Uintptr => "uintptr",
            IntTy::Rune => "rune",
        }
    }
    pub fn min(self) -> i128 {
        if self.signed() { -(1i128 << (self.bits() - 1)) } else { 0 }
    }
    pub fn max(self) -> i128 {
        if self.signed() { (1i128 << (self.bits() - 1)) - 1 } else { (1i128 << self.bits()) - 1 }
    }
    pub fn contains(self, v: &BigInt) -> bool {
        *v >= BigInt::from_i128(self.min()) && *v <= BigInt::from_i128(self.max())
    }
}

/// The core class of a type: what its underlying (base) type is. Integer types carry their
/// width and signedness; every other class is a single tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Core {
    Int(IntTy),
    Bool,
    F32,
    F64,
    Cstring,
    Rawptr,
    String,
    UntypedInt,
    UntypedFloat,
    UntypedRune,
    UntypedBool,
    UntypedString,
    UntypedNil,
    /// Placeholder after an error; never reaches lowering.
    Invalid,
    Pointer,
    MultiPointer,
    Array,
    Slice,
    Struct,
    Union,
    Enum,
    Proc,
    BitSet,
}

const INT_TYS: [IntTy; 12] =
    [IntTy::I8, IntTy::I16, IntTy::I32, IntTy::I64, IntTy::U8, IntTy::U16, IntTy::U32, IntTy::U64, IntTy::Int, IntTy::Uint, IntTy::Uintptr, IntTy::Rune];
const TAG_BOOL: u8 = 12;
const TAGS: [Core; 22] = [
    Core::Bool,
    Core::F32,
    Core::F64,
    Core::Cstring,
    Core::Rawptr,
    Core::String,
    Core::UntypedInt,
    Core::UntypedFloat,
    Core::UntypedRune,
    Core::UntypedBool,
    Core::UntypedString,
    Core::UntypedNil,
    Core::Invalid,
    Core::Pointer,
    Core::MultiPointer,
    Core::Array,
    Core::Slice,
    Core::Struct,
    Core::Union,
    Core::Enum,
    Core::Proc,
    Core::BitSet,
];
/// Number of predeclared types: the integer types and `Bool` ..= `Invalid` in tag order.
pub const NUM_PREDECLARED: usize = 25;

impl Core {
    pub(crate) fn tag(self) -> u8 {
        match self {
            Core::Int(i) => i as u8,
            c => TAG_BOOL + TAGS.iter().position(|&x| x == c).unwrap() as u8,
        }
    }
    fn from_tag(t: u8) -> Core {
        if t < TAG_BOOL { Core::Int(INT_TYS[t as usize]) } else { TAGS[(t - TAG_BOOL) as usize] }
    }
}

/// An interned type (see the module documentation). Layout: core tag in bits 24..32, index
/// into the type table in bits 0..24.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeId(u32);

impl std::fmt::Debug for TypeId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TypeId({}:{:?})", self.index(), self.core())
    }
}

impl TypeId {
    const fn predeclared(tag: u8) -> TypeId {
        TypeId(((tag as u32) << 24) | tag as u32)
    }
    pub const BOOL: TypeId = TypeId::predeclared(12);
    pub const F32: TypeId = TypeId::predeclared(13);
    pub const F64: TypeId = TypeId::predeclared(14);
    pub const CSTRING: TypeId = TypeId::predeclared(15);
    pub const RAWPTR: TypeId = TypeId::predeclared(16);
    pub const STRING: TypeId = TypeId::predeclared(17);
    pub const UNTYPED_INT: TypeId = TypeId::predeclared(18);
    pub const UNTYPED_FLOAT: TypeId = TypeId::predeclared(19);
    pub const UNTYPED_RUNE: TypeId = TypeId::predeclared(20);
    pub const UNTYPED_BOOL: TypeId = TypeId::predeclared(21);
    pub const UNTYPED_STRING: TypeId = TypeId::predeclared(22);
    pub const UNTYPED_NIL: TypeId = TypeId::predeclared(23);
    pub const INVALID: TypeId = TypeId::predeclared(24);

    pub const fn int(i: IntTy) -> TypeId {
        TypeId::predeclared(i as u8)
    }
    pub(crate) fn new(index: usize, core: Core) -> TypeId {
        assert!(index < 1 << 24, "type table full");
        TypeId(((core.tag() as u32) << 24) | index as u32)
    }
    pub fn index(self) -> usize {
        (self.0 & 0xff_ffff) as usize
    }
    pub fn core(self) -> Core {
        Core::from_tag((self.0 >> 24) as u8)
    }
    pub fn is_predeclared(self) -> bool {
        self.index() < NUM_PREDECLARED
    }
    /// The integer type underlying this type, if it is an integer type.
    pub fn int_ty(self) -> Option<IntTy> {
        match self.core() {
            Core::Int(i) => Some(i),
            _ => None,
        }
    }
    /// The name of a predeclared type.
    pub fn predeclared_name(self) -> Option<&'static str> {
        if !self.is_predeclared() {
            return None;
        }
        Some(match self.core() {
            Core::Int(i) => i.name(),
            Core::Bool => "bool",
            Core::F32 => "f32",
            Core::F64 => "f64",
            Core::Cstring => "cstring",
            Core::Rawptr => "rawptr",
            Core::String => "string",
            Core::UntypedInt => "untyped integer",
            Core::UntypedFloat => "untyped float",
            Core::UntypedRune => "untyped rune",
            Core::UntypedBool => "untyped bool",
            Core::UntypedString => "untyped string",
            Core::UntypedNil => "untyped nil",
            Core::Invalid => "invalid type",
            _ => unreachable!("compound types are never predeclared"),
        })
    }
    pub fn is_untyped(self) -> bool {
        matches!(self.core(), Core::UntypedInt | Core::UntypedFloat | Core::UntypedRune | Core::UntypedBool | Core::UntypedString | Core::UntypedNil)
    }
    pub fn is_integer(self) -> bool {
        matches!(self.core(), Core::Int(_) | Core::UntypedInt | Core::UntypedRune)
    }
    pub fn is_float(self) -> bool {
        matches!(self.core(), Core::F32 | Core::F64 | Core::UntypedFloat)
    }
    pub fn is_numeric(self) -> bool {
        self.is_integer() || self.is_float()
    }
    pub fn is_boolean(self) -> bool {
        matches!(self.core(), Core::Bool | Core::UntypedBool)
    }
    pub fn is_unsigned_int(self) -> bool {
        matches!(self.core(), Core::Int(i) if !i.signed())
    }
    /// The type an untyped constant takes when nothing else determines it.
    pub fn default_type(self) -> TypeId {
        match self.core() {
            Core::UntypedInt => TypeId::int(IntTy::Int),
            Core::UntypedFloat => TypeId::F64,
            Core::UntypedRune => TypeId::int(IntTy::Rune),
            Core::UntypedBool => TypeId::BOOL,
            _ => self,
        }
    }
    /// Rank used when combining two untyped constants (int < rune < float).
    pub fn untyped_rank(self) -> u8 {
        match self.core() {
            Core::UntypedInt => 1,
            Core::UntypedRune => 2,
            Core::UntypedFloat => 3,
            _ => 0,
        }
    }
    /// The OIR value type of a scalar type.
    pub fn oir(self) -> oir::Ty {
        match self.core() {
            Core::Int(i) => match i.bits() {
                8 => oir::Ty::I8,
                16 => oir::Ty::I16,
                32 => oir::Ty::I32,
                _ => oir::Ty::I64,
            },
            Core::Bool | Core::UntypedBool => oir::Ty::I8,
            Core::F32 => oir::Ty::F32,
            Core::F64 | Core::UntypedFloat => oir::Ty::F64,
            Core::Cstring | Core::UntypedString | Core::Rawptr | Core::Pointer | Core::MultiPointer | Core::Proc | Core::UntypedNil => oir::Ty::Ptr,
            Core::UntypedInt => oir::Ty::I64,
            Core::UntypedRune => oir::Ty::I32,
            c => panic!("{c:?} is not a scalar type"),
        }
    }
    pub fn signed(self) -> bool {
        match self.core() {
            Core::Int(i) => i.signed(),
            Core::UntypedInt | Core::UntypedRune => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predeclared_ids() {
        for (i, &it) in INT_TYS.iter().enumerate() {
            assert_eq!(it as usize, i);
            assert_eq!(TypeId::int(it).core(), Core::Int(it));
            assert_eq!(TypeId::int(it).index(), i);
        }
        let named = [
            (TypeId::BOOL, Core::Bool),
            (TypeId::F32, Core::F32),
            (TypeId::F64, Core::F64),
            (TypeId::CSTRING, Core::Cstring),
            (TypeId::RAWPTR, Core::Rawptr),
            (TypeId::STRING, Core::String),
            (TypeId::UNTYPED_INT, Core::UntypedInt),
            (TypeId::UNTYPED_FLOAT, Core::UntypedFloat),
            (TypeId::UNTYPED_RUNE, Core::UntypedRune),
            (TypeId::UNTYPED_BOOL, Core::UntypedBool),
            (TypeId::UNTYPED_STRING, Core::UntypedString),
            (TypeId::UNTYPED_NIL, Core::UntypedNil),
            (TypeId::INVALID, Core::Invalid),
        ];
        for (t, c) in named {
            assert_eq!(t.core(), c);
            assert_eq!(c.tag() as usize, t.index());
            assert!(t.is_predeclared());
        }
        assert_eq!(named.len() + INT_TYS.len(), NUM_PREDECLARED);
        for c in TAGS {
            assert_eq!(Core::from_tag(c.tag()), c);
        }
        let p = TypeId::new(1000, Core::Pointer);
        assert_eq!((p.index(), p.core()), (1000, Core::Pointer));
        assert!(!p.is_predeclared());
    }
}

/// A constant value. Integers are exact; untyped floats are exact rationals and are
/// rounded once, when given a concrete type (upstream `ExactValue` semantics).
#[derive(Clone, Debug, PartialEq)]
pub enum ConstVal {
    Int(BigInt),
    Float(FVal),
    Bool(bool),
    Str(Rc<[u8]>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum FVal {
    /// Boxed (M3A): exact rationals are rare, and this keeps `ConstVal` small.
    Exact(Box<Rat>),
    /// A rounded value: typed constants, and zero literals (so `-0.0` keeps its sign).
    F64(f64),
}

impl FVal {
    pub fn to_f64(&self) -> f64 {
        match self {
            FVal::Exact(r) => r.to_f64(),
            FVal::F64(f) => *f,
        }
    }
    /// Narrow to f32 with one rounding (an exact value is rounded directly, never via f64).
    pub fn to_f32(&self) -> f32 {
        match self {
            FVal::Exact(r) => r.to_f32(),
            FVal::F64(f) => *f as f32,
        }
    }
    pub fn is_zero(&self) -> bool {
        match self {
            FVal::Exact(r) => r.is_zero(),
            FVal::F64(f) => *f == 0.0,
        }
    }
    pub fn neg(&self) -> FVal {
        match self {
            FVal::Exact(r) => FVal::Exact(Box::new(r.neg())),
            FVal::F64(f) => FVal::F64(-f),
        }
    }
    pub fn from_int(i: &BigInt) -> FVal {
        FVal::Exact(Box::new(Rat::from_int(i.clone())))
    }
    /// The integer value, if this is a finite whole number.
    pub fn as_integer(&self) -> Option<BigInt> {
        match self {
            FVal::Exact(r) if r.is_integer() => Some(r.trunc()),
            FVal::Exact(_) => None,
            FVal::F64(f) if f.is_finite() && f.fract() == 0.0 => Some(f64_to_bigint(*f)),
            FVal::F64(_) => None,
        }
    }
    /// Numeric comparison (an exact value and a rounded one compare by value).
    pub fn compare(&self, o: &FVal) -> Option<std::cmp::Ordering> {
        match (self, o) {
            (FVal::Exact(a), FVal::Exact(b)) => Some(a.cmp(b)),
            _ => self.to_f64().partial_cmp(&o.to_f64()),
        }
    }
}

/// Exact conversion of a finite whole-number f64.
fn f64_to_bigint(f: f64) -> BigInt {
    let bits = f.to_bits();
    let exp = ((bits >> 52) & 0x7ff) as i64;
    let frac = bits & ((1 << 52) - 1);
    if exp == 0 {
        return BigInt::zero(); // only ±0 (subnormals are not whole numbers)
    }
    let m = BigInt::from_u128((frac | (1 << 52)) as u128);
    let e = exp - 1075;
    let v = if e >= 0 { m.shl(e as u64) } else { m.shr((-e) as u64) };
    if f < 0.0 { v.neg() } else { v }
}

impl ConstVal {
    pub fn describe(&self) -> String {
        match self {
            // Very large values are abbreviated, as upstream does ("~ 1e65536").
            ConstVal::Int(i) if i.bits() > 1024 => format!("~ 1e{}", (i.bits() as f64 * std::f64::consts::LOG10_2) as u64),
            ConstVal::Int(i) => i.to_decimal(),
            ConstVal::Float(FVal::Exact(r)) if r.magnitude_bits() > 1024 => format!("~ 1e{}", (r.magnitude_bits() as f64 * std::f64::consts::LOG10_2) as i64),
            ConstVal::Float(FVal::Exact(r)) => r.to_decimal(),
            ConstVal::Float(FVal::F64(f)) => format!("{f}"),
            ConstVal::Bool(b) => b.to_string(),
            ConstVal::Str(s) => format!("{:?}", String::from_utf8_lossy(s)),
        }
    }
}
