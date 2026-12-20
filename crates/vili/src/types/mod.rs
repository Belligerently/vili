//! Semantic types and constant values.
//!
//! Types are interned (M3A): a [`TypeId`] names one type of one compilation, and identical
//! types have equal ids, so type identity is `==`, with one exception: procedure types
//! that differ only in parameter names are distinct ids but identical
//! ([`TypeTable::identical`], M5). Predeclared basic types have fixed ids;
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

pub mod canon;
pub mod layout;
pub mod table;

pub use layout::{Layout, LayoutError};
pub use table::{BitFieldMember, BitFieldType, EnumType, Field, ProcSig, SoaInfo, SoaKind, StructType, SubStep, SubtypePath, TypeKind, TypeTable, UnionType};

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
    /// 128-bit integers (M4): memory values, operated on in 64-bit halves by the lowering.
    I128,
    U128,
}

impl IntTy {
    pub fn bits(self) -> u32 {
        match self {
            IntTy::I8 | IntTy::U8 => 8,
            IntTy::I16 | IntTy::U16 => 16,
            IntTy::I32 | IntTy::U32 | IntTy::Rune => 32,
            IntTy::I64 | IntTy::U64 | IntTy::Int | IntTy::Uint | IntTy::Uintptr => 64,
            IntTy::I128 | IntTy::U128 => 128,
        }
    }
    pub fn signed(self) -> bool {
        matches!(self, IntTy::I8 | IntTy::I16 | IntTy::I32 | IntTy::I64 | IntTy::Int | IntTy::Rune | IntTy::I128)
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
            IntTy::I128 => "i128",
            IntTy::U128 => "u128",
        }
    }
    pub fn min(self) -> BigInt {
        if self.signed() { BigInt::from_i128(1).shl(self.bits() as u64 - 1).neg() } else { BigInt::zero() }
    }
    pub fn max(self) -> BigInt {
        let bits = if self.signed() { self.bits() - 1 } else { self.bits() };
        BigInt::from_i128(1).shl(bits as u64).sub(&BigInt::from_i128(1))
    }
    pub fn contains(self, v: &BigInt) -> bool {
        // Values that fit an i128 (all but huge constants) are checked without building the
        // bounds as big integers.
        if let Some(x) = v.to_i128() {
            let b = self.bits();
            return if self.signed() { b == 128 || (-(1i128 << (b - 1))..1i128 << (b - 1)).contains(&x) } else { x >= 0 && (b == 128 || x < 1i128 << b) };
        }
        *v >= self.min() && *v <= self.max()
    }
    /// Is this a 128-bit integer type (a memory value in the lowering)?
    pub fn is_wide(self) -> bool {
        self.bits() == 128
    }
}

/// The core class of a type: what its underlying (base) type is. Integer types carry their
/// width and signedness; every other class is a single tag.
/// Byte order of an endian-specific type (`i32le`, `f64be`, ...; M5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Endian {
    Little,
    Big,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Core {
    Int(IntTy),
    /// `i16le` ... `u128be` (M5): an integer stored in the given byte order. Deliberately not
    /// `Int`, so no integer operation applies to it without handling the byte order.
    EndianInt(IntTy, Endian),
    /// `f16le` ... `f64be` (M5): a float of the given width (16, 32 or 64) and byte order.
    EndianFloat(u8, Endian),
    /// `complex32`, `complex64`, `complex128` (M5): the total width in bits.
    Complex(u8),
    /// `quaternion64`, `quaternion128`, `quaternion256` (M5): the total width in bits.
    Quaternion(u16),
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
    /// M4 predeclared types.
    Typeid,
    Any,
    Cstring16,
    String16,
    /// `f16`: storage only (16 bits); Vili has no f16 arithmetic.
    F16,
    /// `b8`, `b16`, `b32`, `b64`: booleans of the given width (`bool` is its own type).
    B8,
    B16,
    B32,
    B64,
    Pointer,
    MultiPointer,
    Array,
    Slice,
    Struct,
    Union,
    Enum,
    Proc,
    BitSet,
    /// M4: `map[K]V`, `[dynamic]T`, `#simd[N]T`.
    Map,
    DynArray,
    Simd,
    /// `[Enum]T` (M5).
    EnumArray,
    /// `[dynamic; N]T` (M7).
    FixedDynArray,
    /// `bit_field Backing {..}` (M7).
    BitField,
    /// `#soa^#soa[N]T` and the like (M7.5): an element of an `#soa` array.
    SoaPointer,
}

const INT_TYS: [IntTy; 14] = [
    IntTy::I8,
    IntTy::I16,
    IntTy::I32,
    IntTy::I64,
    IntTy::U8,
    IntTy::U16,
    IntTy::U32,
    IntTy::U64,
    IntTy::Int,
    IntTy::Uint,
    IntTy::Uintptr,
    IntTy::Rune,
    IntTy::I128,
    IntTy::U128,
];
const TAG_BOOL: u8 = 14;
const TAGS: [Core; 38] = [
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
    Core::Typeid,
    Core::Any,
    Core::Cstring16,
    Core::String16,
    Core::F16,
    Core::B8,
    Core::B16,
    Core::B32,
    Core::B64,
    Core::Pointer,
    Core::MultiPointer,
    Core::Array,
    Core::Slice,
    Core::Struct,
    Core::Union,
    Core::Enum,
    Core::Proc,
    Core::BitSet,
    Core::Map,
    Core::DynArray,
    Core::Simd,
    Core::EnumArray,
    Core::FixedDynArray,
    Core::BitField,
    Core::SoaPointer,
];
/// The M5 predeclared types, after `B64` in tag order.
const EXTRA: [Core; 28] = [
    Core::EndianInt(IntTy::I16, Endian::Little),
    Core::EndianInt(IntTy::I32, Endian::Little),
    Core::EndianInt(IntTy::I64, Endian::Little),
    Core::EndianInt(IntTy::I128, Endian::Little),
    Core::EndianInt(IntTy::U16, Endian::Little),
    Core::EndianInt(IntTy::U32, Endian::Little),
    Core::EndianInt(IntTy::U64, Endian::Little),
    Core::EndianInt(IntTy::U128, Endian::Little),
    Core::EndianInt(IntTy::I16, Endian::Big),
    Core::EndianInt(IntTy::I32, Endian::Big),
    Core::EndianInt(IntTy::I64, Endian::Big),
    Core::EndianInt(IntTy::I128, Endian::Big),
    Core::EndianInt(IntTy::U16, Endian::Big),
    Core::EndianInt(IntTy::U32, Endian::Big),
    Core::EndianInt(IntTy::U64, Endian::Big),
    Core::EndianInt(IntTy::U128, Endian::Big),
    Core::EndianFloat(16, Endian::Little),
    Core::EndianFloat(32, Endian::Little),
    Core::EndianFloat(64, Endian::Little),
    Core::EndianFloat(16, Endian::Big),
    Core::EndianFloat(32, Endian::Big),
    Core::EndianFloat(64, Endian::Big),
    Core::Complex(32),
    Core::Complex(64),
    Core::Complex(128),
    Core::Quaternion(64),
    Core::Quaternion(128),
    Core::Quaternion(256),
];
/// Tags: the integer types, `Bool` ..= `B64` (`TAGS[..NUM_BASIC_TAGS]`), the M5 types
/// (`EXTRA`), then the compound core classes (`TAGS[NUM_BASIC_TAGS..]`).
const NUM_BASIC_TAGS: usize = 22;
const TAG_EXTRA: u8 = TAG_BOOL + NUM_BASIC_TAGS as u8;
const TAG_COMPOUND: u8 = TAG_EXTRA + EXTRA.len() as u8;
/// Number of predeclared types: the integer types, `Bool` ..= `B64` and the M5 types, in tag
/// order.
pub const NUM_PREDECLARED: usize = TAG_COMPOUND as usize;

impl Core {
    pub(crate) fn tag(self) -> u8 {
        match self {
            Core::Int(i) => i as u8,
            Core::EndianInt(..) | Core::EndianFloat(..) | Core::Complex(_) | Core::Quaternion(_) => {
                TAG_EXTRA + EXTRA.iter().position(|&x| x == self).expect("a predeclared M5 type") as u8
            }
            c => {
                let p = TAGS.iter().position(|&x| x == c).unwrap();
                if p < NUM_BASIC_TAGS { TAG_BOOL + p as u8 } else { TAG_COMPOUND + (p - NUM_BASIC_TAGS) as u8 }
            }
        }
    }
    fn from_tag(t: u8) -> Core {
        if t < TAG_BOOL {
            Core::Int(INT_TYS[t as usize])
        } else if t < TAG_EXTRA {
            TAGS[(t - TAG_BOOL) as usize]
        } else if t < TAG_COMPOUND {
            EXTRA[(t - TAG_EXTRA) as usize]
        } else {
            TAGS[NUM_BASIC_TAGS + (t - TAG_COMPOUND) as usize]
        }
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
    pub const fn predeclared(tag: u8) -> TypeId {
        TypeId(((tag as u32) << 24) | tag as u32)
    }
    pub const BOOL: TypeId = TypeId::predeclared(14);
    pub const F32: TypeId = TypeId::predeclared(15);
    pub const F64: TypeId = TypeId::predeclared(16);
    pub const CSTRING: TypeId = TypeId::predeclared(17);
    pub const RAWPTR: TypeId = TypeId::predeclared(18);
    pub const STRING: TypeId = TypeId::predeclared(19);
    pub const UNTYPED_INT: TypeId = TypeId::predeclared(20);
    pub const UNTYPED_FLOAT: TypeId = TypeId::predeclared(21);
    pub const UNTYPED_RUNE: TypeId = TypeId::predeclared(22);
    pub const UNTYPED_BOOL: TypeId = TypeId::predeclared(23);
    pub const UNTYPED_STRING: TypeId = TypeId::predeclared(24);
    pub const UNTYPED_NIL: TypeId = TypeId::predeclared(25);
    pub const INVALID: TypeId = TypeId::predeclared(26);
    pub const TYPEID: TypeId = TypeId::predeclared(27);
    pub const ANY: TypeId = TypeId::predeclared(28);
    pub const CSTRING16: TypeId = TypeId::predeclared(29);
    pub const STRING16: TypeId = TypeId::predeclared(30);
    pub const F16: TypeId = TypeId::predeclared(31);
    pub const B8: TypeId = TypeId::predeclared(32);
    pub const B16: TypeId = TypeId::predeclared(33);
    pub const B32: TypeId = TypeId::predeclared(34);
    pub const B64: TypeId = TypeId::predeclared(35);

    pub const fn int(i: IntTy) -> TypeId {
        TypeId::predeclared(i as u8)
    }
    /// A predeclared M5 type (`Core::EndianInt`, `EndianFloat`, `Complex`, `Quaternion`).
    pub fn extra(c: Core) -> TypeId {
        TypeId::predeclared(c.tag())
    }
    /// The predeclared M5 types with their names.
    pub fn extra_types() -> impl Iterator<Item = (&'static str, TypeId)> {
        EXTRA.iter().map(|&c| (Self::extra(c).predeclared_name().unwrap(), Self::extra(c)))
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
            Core::Typeid => "typeid",
            Core::Any => "any",
            Core::Cstring16 => "cstring16",
            Core::String16 => "string16",
            Core::F16 => "f16",
            Core::EndianInt(i, e) => endian_int_name(i, e),
            Core::EndianFloat(b, e) => match (b, e) {
                (16, Endian::Little) => "f16le",
                (32, Endian::Little) => "f32le",
                (64, Endian::Little) => "f64le",
                (16, Endian::Big) => "f16be",
                (32, Endian::Big) => "f32be",
                _ => "f64be",
            },
            Core::Complex(32) => "complex32",
            Core::Complex(64) => "complex64",
            Core::Complex(_) => "complex128",
            Core::Quaternion(64) => "quaternion64",
            Core::Quaternion(128) => "quaternion128",
            Core::Quaternion(_) => "quaternion256",
            Core::B8 => "b8",
            Core::B16 => "b16",
            Core::B32 => "b32",
            Core::B64 => "b64",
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
    /// An endian-specific integer or float (`i32be`, `f64le`, ...; M5).
    /// Stored big-endian (`u32be`, ...): the internal byte order differs from the target's.
    pub fn is_big_endian(self) -> bool {
        matches!(self.core(), Core::EndianInt(_, Endian::Big) | Core::EndianFloat(_, Endian::Big))
    }
    pub fn is_endian(self) -> bool {
        matches!(self.core(), Core::EndianInt(..) | Core::EndianFloat(..))
    }
    /// A number as upstream's `is_type_numeric` has it: `is_numeric`, `f16`, complex and
    /// quaternion types (M7.5, MR-14: one predicate for the copies in the checker).
    pub fn is_numeric_like(self) -> bool {
        self.is_numeric() || self.core() == Core::F16 || self.is_complex_like()
    }
    /// A complex or quaternion type (M5).
    pub fn is_complex_like(self) -> bool {
        matches!(self.core(), Core::Complex(_) | Core::Quaternion(_))
    }
    /// The `base:runtime` procedure upstream calls for `abs` of a complex or quaternion
    /// value (`abs_complex128`, ...) and the float type it returns. One table for the
    /// checker, which requires the procedure, and lowering, which calls it (M7.5, MR-07).
    pub fn abs_runtime_proc(self) -> Option<(&'static str, TypeId)> {
        Some(match self.core() {
            Core::Complex(32) => ("abs_complex32", TypeId::F16),
            Core::Complex(64) => ("abs_complex64", TypeId::F32),
            Core::Complex(_) => ("abs_complex128", TypeId::F64),
            Core::Quaternion(64) => ("abs_quaternion64", TypeId::F16),
            Core::Quaternion(128) => ("abs_quaternion128", TypeId::F32),
            Core::Quaternion(_) => ("abs_quaternion256", TypeId::F64),
            _ => return None,
        })
    }
    /// The `base:runtime` procedure upstream calls for complex `/` and quaternion `*` and
    /// `/` (`lb_emit_arith`), if `op` on this type needs one (M7.5, MR-07).
    pub fn arith_runtime_proc(self, op: crate::ast::BinaryOp) -> Option<&'static str> {
        use crate::ast::BinaryOp::{Mul, Quo};
        Some(match (self.native().core(), op) {
            (Core::Complex(32), Quo) => "quo_complex32",
            (Core::Complex(64), Quo) => "quo_complex64",
            (Core::Complex(_), Quo) => "quo_complex128",
            (Core::Quaternion(64), Mul) => "mul_quaternion64",
            (Core::Quaternion(128), Mul) => "mul_quaternion128",
            (Core::Quaternion(_), Mul) => "mul_quaternion256",
            (Core::Quaternion(64), Quo) => "quo_quaternion64",
            (Core::Quaternion(128), Quo) => "quo_quaternion128",
            (Core::Quaternion(_), Quo) => "quo_quaternion256",
            _ => return None,
        })
    }
    /// The platform-order type of an endian-specific type (`i32be` -> `i32`); otherwise the
    /// type itself (named types keep their name).
    pub fn native(self) -> TypeId {
        match self.core() {
            Core::EndianInt(i, _) => TypeId::int(i),
            Core::EndianFloat(16, _) => TypeId::F16,
            Core::EndianFloat(32, _) => TypeId::F32,
            Core::EndianFloat(_, _) => TypeId::F64,
            _ => self,
        }
    }
    /// Integers and floats of every representation, `f16` and endian types included (the
    /// operand classes of upstream's numeric conversions).
    pub fn is_number(self) -> bool {
        self.is_numeric() || matches!(self.core(), Core::F16 | Core::EndianInt(..) | Core::EndianFloat(..))
    }
    /// A float of any width or byte order (upstream `is_type_float`).
    pub fn is_any_float(self) -> bool {
        self.is_float() || matches!(self.core(), Core::F16 | Core::EndianFloat(..))
    }
    pub fn is_boolean(self) -> bool {
        matches!(self.core(), Core::Bool | Core::UntypedBool | Core::B8 | Core::B16 | Core::B32 | Core::B64)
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
                64 => oir::Ty::I64,
                _ => panic!("128-bit integers are memory values"),
            },
            Core::Bool | Core::UntypedBool | Core::B8 => oir::Ty::I8,
            Core::B16 | Core::F16 => oir::Ty::I16,
            // Endian types hold their stored bytes: a big-endian value is the byte-swapped
            // integer (floats: of their bits).
            Core::EndianInt(i, _) => TypeId::int(i).oir(),
            Core::EndianFloat(16, _) => oir::Ty::I16,
            Core::EndianFloat(32, Endian::Little) => oir::Ty::F32,
            Core::EndianFloat(64, Endian::Little) => oir::Ty::F64,
            Core::EndianFloat(32, _) => oir::Ty::I32,
            Core::EndianFloat(_, _) => oir::Ty::I64,
            Core::B32 => oir::Ty::I32,
            Core::B64 | Core::Typeid => oir::Ty::I64,
            Core::Cstring16 => oir::Ty::Ptr,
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

fn endian_int_name(i: IntTy, e: Endian) -> &'static str {
    let le = e == Endian::Little;
    match i {
        IntTy::I16 => {
            if le {
                "i16le"
            } else {
                "i16be"
            }
        }
        IntTy::I32 => {
            if le {
                "i32le"
            } else {
                "i32be"
            }
        }
        IntTy::I64 => {
            if le {
                "i64le"
            } else {
                "i64be"
            }
        }
        IntTy::I128 => {
            if le {
                "i128le"
            } else {
                "i128be"
            }
        }
        IntTy::U16 => {
            if le {
                "u16le"
            } else {
                "u16be"
            }
        }
        IntTy::U32 => {
            if le {
                "u32le"
            } else {
                "u32be"
            }
        }
        IntTy::U64 => {
            if le {
                "u64le"
            } else {
                "u64be"
            }
        }
        _ => {
            if le {
                "u128le"
            } else {
                "u128be"
            }
        }
    }
}

// ---- M7: constant strings as arrays (used by the checker and the lowering)

/// The UTF-16 code units of a constant's (UTF-8) text, as upstream's `string_to_string16`.
pub fn utf16_units(s: &[u8]) -> Vec<u16> {
    String::from_utf8_lossy(s).encode_utf16().collect()
}

/// The elements of a constant string as an array of `u8`, `u16` (UTF-16 units) or `rune`
/// (upstream `is_type_u8_array`/`is_type_u16_array`/`is_type_rune_array`; M7): their count
/// and little-endian bytes.
pub fn string_array_elems(s: &[u8], elem: Core) -> Option<(u64, Vec<u8>)> {
    match elem {
        Core::Int(IntTy::U8) => Some((s.len() as u64, s.to_vec())),
        Core::Int(IntTy::U16) => {
            let u = utf16_units(s);
            Some((u.len() as u64, u.iter().flat_map(|x| x.to_le_bytes()).collect()))
        }
        Core::Int(IntTy::Rune) => {
            let r: Vec<char> = String::from_utf8_lossy(s).chars().collect();
            Some((r.len() as u64, r.iter().flat_map(|&c| (c as u32).to_le_bytes()).collect()))
        }
        _ => None,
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
            (TypeId::TYPEID, Core::Typeid),
            (TypeId::ANY, Core::Any),
            (TypeId::CSTRING16, Core::Cstring16),
            (TypeId::STRING16, Core::String16),
            (TypeId::F16, Core::F16),
            (TypeId::B8, Core::B8),
            (TypeId::B16, Core::B16),
            (TypeId::B32, Core::B32),
            (TypeId::B64, Core::B64),
        ];
        for (t, c) in named {
            assert_eq!(t.core(), c);
            assert_eq!(c.tag() as usize, t.index());
            assert!(t.is_predeclared());
        }
        assert_eq!(named.len() + INT_TYS.len() + EXTRA.len(), NUM_PREDECLARED);
        for c in TAGS.iter().chain(&EXTRA) {
            assert_eq!(Core::from_tag(c.tag()), *c);
        }
        for (name, t) in TypeId::extra_types() {
            assert!(t.is_predeclared(), "{name}");
            assert_eq!(t.core().tag() as usize, t.index());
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
    /// A type used as a `typeid` value (M4).
    Typeid(TypeId),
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
            FVal::F64(f) => crate::floatbits::f64_to_f32(*f),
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
            ConstVal::Typeid(t) => format!("typeid {}", t.index()),
        }
    }
}
