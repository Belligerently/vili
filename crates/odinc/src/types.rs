//! Semantic types and constant values for the M1 subset.

use crate::bignum::{BigInt, Rat};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IntTy {
    I8,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Int(IntTy),
    Bool,
    F32,
    F64,
    Cstring,
    UntypedInt,
    UntypedFloat,
    UntypedRune,
    UntypedBool,
    UntypedString,
    /// Placeholder after an error; never reaches lowering.
    Invalid,
}

impl Type {
    pub fn name(self) -> String {
        match self {
            Type::Int(i) => i.name().into(),
            Type::Bool => "bool".into(),
            Type::F32 => "f32".into(),
            Type::F64 => "f64".into(),
            Type::Cstring => "cstring".into(),
            Type::UntypedInt => "untyped integer".into(),
            Type::UntypedFloat => "untyped float".into(),
            Type::UntypedRune => "untyped rune".into(),
            Type::UntypedBool => "untyped bool".into(),
            Type::UntypedString => "untyped string".into(),
            Type::Invalid => "invalid type".into(),
        }
    }
    pub fn is_untyped(self) -> bool {
        matches!(self, Type::UntypedInt | Type::UntypedFloat | Type::UntypedRune | Type::UntypedBool | Type::UntypedString)
    }
    pub fn is_integer(self) -> bool {
        matches!(self, Type::Int(_) | Type::UntypedInt | Type::UntypedRune)
    }
    pub fn is_float(self) -> bool {
        matches!(self, Type::F32 | Type::F64 | Type::UntypedFloat)
    }
    pub fn is_numeric(self) -> bool {
        self.is_integer() || self.is_float()
    }
    pub fn is_boolean(self) -> bool {
        matches!(self, Type::Bool | Type::UntypedBool)
    }
    pub fn is_unsigned_int(self) -> bool {
        matches!(self, Type::Int(i) if !i.signed())
    }
    /// The type an untyped constant takes when nothing else determines it.
    pub fn default_type(self) -> Type {
        match self {
            Type::UntypedInt => Type::Int(IntTy::Int),
            Type::UntypedFloat => Type::F64,
            Type::UntypedRune => Type::Int(IntTy::Rune),
            Type::UntypedBool => Type::Bool,
            t => t,
        }
    }
    /// Rank used when combining two untyped constants (int < rune < float).
    pub fn untyped_rank(self) -> u8 {
        match self {
            Type::UntypedInt => 1,
            Type::UntypedRune => 2,
            Type::UntypedFloat => 3,
            _ => 0,
        }
    }
    pub fn oir(self) -> oir::Ty {
        match self {
            Type::Int(i) => match i.bits() {
                8 => oir::Ty::I8,
                16 => oir::Ty::I16,
                32 => oir::Ty::I32,
                _ => oir::Ty::I64,
            },
            Type::Bool | Type::UntypedBool => oir::Ty::I8,
            Type::F32 => oir::Ty::F32,
            Type::F64 | Type::UntypedFloat => oir::Ty::F64,
            Type::Cstring | Type::UntypedString => oir::Ty::Ptr,
            Type::UntypedInt => oir::Ty::I64,
            Type::UntypedRune => oir::Ty::I32,
            Type::Invalid => panic!("invalid type reached lowering"),
        }
    }
    pub fn signed(self) -> bool {
        match self {
            Type::Int(i) => i.signed(),
            Type::UntypedInt | Type::UntypedRune => true,
            _ => false,
        }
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
    Exact(Rat),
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
            FVal::Exact(r) => FVal::Exact(r.neg()),
            FVal::F64(f) => FVal::F64(-f),
        }
    }
    pub fn from_int(i: &BigInt) -> FVal {
        FVal::Exact(Rat::from_int(i.clone()))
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
