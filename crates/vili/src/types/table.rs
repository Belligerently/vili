//! The type table: interning, named types, type relations and type names.
//!
//! Structural types are hash-consed, so two occurrences of `[4]^int` (or of the same
//! `struct {x: int}` literal shape) get the same id. This matches upstream identity
//! (`are_types_identical_internal`): pointers, arrays, slices, procedures and bit_sets
//! compare structurally, and so do anonymous struct, union and enum literals (fields,
//! names, flags and alignment in order). Declared types (`T :: struct {...}`,
//! `T :: distinct int`, and procedure types `Op :: proc(int) -> int`) are nominal: each
//! declaration gets a fresh id, whatever its base. Any other non-distinct declaration
//! (`T :: int`, `T :: ^int`, `T :: bit_set[E]`) is an alias and resolves to the aliased id
//! itself.
//!
//! Recursive types are built through named types: the declaration's id is created first
//! (its core class is known from the declaration's syntax), types referring to it can be
//! interned at once (`^Node`), and the base is filled in when the declaration is resolved.
//! Whether a recursive type has a size is a layout question (`layout.rs`).

use super::layout::Layout;
use super::{Core, IntTy, NUM_PREDECLARED, TypeId};
use crate::intern::{FxHashMap, Interner, Sym};
use std::rc::Rc;

/// Calling convention of a procedure type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CallConv {
    Odin,
    Contextless,
    C,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Field {
    pub name: Sym,
    pub ty: TypeId,
    /// `using name: T` (M4): the field's own fields are selectable through the struct.
    pub using: bool,
    /// `#subtype name: T` (M5.5): converts like a `using` field; its fields are not promoted.
    pub subtype: bool,
    /// The field tag (M4), as written between backquotes.
    pub tag: Option<Box<str>>,
}

impl Field {
    pub fn plain(name: Sym, ty: TypeId) -> Field {
        Field { name, ty, using: false, subtype: false, tag: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct StructType {
    pub fields: Rc<[Field]>,
    pub packed: bool,
    pub raw_union: bool,
    /// `#all_or_none` (M5): a literal sets every field or none.
    pub all_or_none: bool,
    /// `#align(N)`: 0 when absent.
    pub align: u64,
    /// `#min_field_align(N)` / `#max_field_align(N)`: 0 when absent.
    pub min_field_align: u64,
    pub max_field_align: u64,
    /// An `#soa` array (M7): the struct of its columns, as upstream (`Struct.soa_kind`,
    /// `soa_elem`, `soa_count`). Its fields are the columns (`[^]F` for a slice or a dynamic
    /// array, `[N]F` for `#soa[N]T`; one per field of a struct element, or `x y z w` of an
    /// array element), then `__$len: int` (not `#soa[N]T`), then `__$cap: int` and
    /// `allocator` (a dynamic array).
    pub soa: Option<SoaInfo>,
}

/// `bit_field Backing { name: T | bits, .. }` (M7, upstream `Type_BitField`): the fields
/// are packed from bit 0 of the backing value, in declaration order. Bit `k` of the value
/// is bit `k % 8` of its byte `k / 8` in memory (upstream `lb_copy_bits`), whatever the
/// backing type's byte order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BitFieldType {
    /// An integer or a fixed array of integers.
    pub backing: TypeId,
    pub fields: Rc<[BitFieldMember]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BitFieldMember {
    pub name: Sym,
    /// An integer, enum or boolean of at most 8 bytes.
    pub ty: TypeId,
    /// The first bit and the number of bits (1..=64, at most the type's size).
    pub offset: u32,
    pub bits: u8,
    pub tag: Option<Box<str>>,
}

/// A step of a conversion through `using` fields ([`TypeTable::subtype_path`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubStep {
    /// The field of this index of the struct at the current address.
    Field(usize),
    /// Follow the pointer at the current address (the source value itself, first).
    Deref,
}

/// [`TypeTable::subtype_path`]: the steps, and whether the result is the address reached
/// (`dst` a pointer to the field) rather than the field's value.
#[derive(Clone, Debug)]
pub struct SubtypePath {
    pub steps: Vec<SubStep>,
    pub addr: bool,
}

/// The kind, element and length of an `#soa` array (M7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SoaInfo {
    pub kind: SoaKind,
    pub elem: TypeId,
    /// `N` of `#soa[N]T`; 0 otherwise.
    pub count: u64,
}

/// Upstream `StructSoaKind` (the numbering of `Type_Info_Struct_Soa_Kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoaKind {
    Fixed = 1,
    Slice = 2,
    Dynamic = 3,
    /// `#soa[dynamic; N]T` (M7.5): the columns inline as in `#soa[N]T`, then a length.
    FixedDynamic = 4,
}

impl SoaInfo {
    /// The number of columns of a struct with `fields` fields.
    pub fn columns(&self, fields: usize) -> usize {
        fields
            - match self.kind {
                SoaKind::Fixed => 0,
                SoaKind::Slice | SoaKind::FixedDynamic => 1,
                SoaKind::Dynamic => 3,
            }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct UnionType {
    pub variants: Rc<[TypeId]>,
    pub no_nil: bool,
    pub shared_nil: bool,
    /// `#align(N)`: 0 when absent.
    pub align: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnumType {
    /// The integer type values are held in: the native type of an endian-specific base.
    pub base: TypeId,
    pub fields: Rc<[(Sym, i128)]>,
    /// The base as written (M7): an endian-specific integer type, or `base`. Names, type
    /// info and the in-memory byte order follow it; values in registers are native.
    pub declared: TypeId,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProcSig {
    pub params: Rc<[TypeId]>,
    pub results: Rc<[TypeId]>,
    pub cc: CallConv,
    /// `#c_vararg`.
    pub variadic: bool,
    /// An Odin `..T` parameter (upstream `Proc.variadic`); its index is in `names`.
    pub odin_variadic: bool,
    /// Parameter and result names. They are part of the interning key, so signatures that
    /// differ only in names are different types with different typeids, as upstream
    /// (`type_to_canonical_string` writes the names). Type identity ignores them: see
    /// `TypeTable::erased`.
    pub names: Option<Rc<super::canon::ProcNames>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeKind {
    /// A predeclared type; its id's core class says which.
    Predeclared,
    /// A declared type with its own identity. `base` is `None` while it is being resolved.
    Named {
        name: Rc<str>,
        base: Option<TypeId>,
        distinct: bool,
    },
    Pointer(TypeId),
    MultiPointer(TypeId),
    Array {
        len: u64,
        elem: TypeId,
    },
    Slice(TypeId),
    Struct(StructType),
    /// M7.
    BitField(BitFieldType),
    Union(UnionType),
    Enum(EnumType),
    /// `bit_set[lo..=hi; underlying]`; `underlying` is `None` when not given.
    BitSet {
        elem: TypeId,
        lo: i64,
        hi: i64,
        underlying: Option<TypeId>,
    },
    Proc(ProcSig),
    /// M4.
    Map {
        key: TypeId,
        value: TypeId,
    },
    DynArray(TypeId),
    /// `[dynamic; cap]elem` (M7): a fixed-capacity dynamic array, stored inline as
    /// `{data: [cap]elem, len: int}` (upstream `Type_FixedCapacityDynamicArray`).
    FixedDynArray {
        cap: u64,
        elem: TypeId,
    },
    Simd {
        len: u64,
        elem: TypeId,
    },
    /// `#soa^S` for an `#soa` array type `S` (M7.5, upstream `Type_SoaPointer`): the address
    /// of an `#soa` array value and an index, `{data: ^S, index: int}`.
    SoaPointer(TypeId),
    /// `[Enum]T` and `#sparse [Enum]T` (M5): `len` elements, element `k` for the enum value
    /// `min + k` (upstream `Type_EnumeratedArray`).
    EnumArray {
        elem: TypeId,
        index: TypeId,
        min: i128,
        len: u64,
        sparse: bool,
    },
}

impl TypeKind {
    fn core(&self) -> Core {
        match self {
            TypeKind::Predeclared | TypeKind::Named { .. } => unreachable!("core of predeclared and named types is given explicitly"),
            TypeKind::Pointer(_) => Core::Pointer,
            TypeKind::MultiPointer(_) => Core::MultiPointer,
            TypeKind::Array { .. } => Core::Array,
            TypeKind::Slice(_) => Core::Slice,
            TypeKind::Struct(_) => Core::Struct,
            TypeKind::Union(_) => Core::Union,
            TypeKind::Enum(_) => Core::Enum,
            TypeKind::BitSet { .. } => Core::BitSet,
            TypeKind::Proc(_) => Core::Proc,
            TypeKind::Map { .. } => Core::Map,
            TypeKind::DynArray(_) => Core::DynArray,
            TypeKind::FixedDynArray { .. } => Core::FixedDynArray,
            TypeKind::Simd { .. } => Core::Simd,
            TypeKind::EnumArray { .. } => Core::EnumArray,
            TypeKind::BitField(_) => Core::BitField,
            TypeKind::SoaPointer(_) => Core::SoaPointer,
        }
    }
}

pub struct TypeTable {
    kinds: Vec<TypeKind>,
    map: FxHashMap<TypeKind, TypeId>,
    /// Field and enumerator names (table-wide, independent of any one file's interner).
    pub names: Interner,
    /// Memoized layouts and struct field offsets (`layout.rs`).
    pub(super) layouts: Vec<Option<Layout>>,
    pub(super) offsets: FxHashMap<TypeId, std::rc::Rc<[u64]>>,
    pub(super) in_progress: Vec<TypeId>,
    /// Canonical entity names of named types (`pkg::Name`; `canon.rs`).
    pub canon: FxHashMap<TypeId, Box<str>>,
    /// For each type, the same type with every procedure parameter and result name removed,
    /// recursively (itself when it has none). Upstream type identity
    /// (`are_types_identical`, `check_tuple_names = false`) ignores those names, so identity
    /// is equality of erased ids.
    erased: Vec<TypeId>,
}

impl Default for TypeTable {
    fn default() -> Self {
        TypeTable::new()
    }
}

impl std::fmt::Debug for TypeTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TypeTable({} types)", self.kinds.len())
    }
}

impl TypeTable {
    pub fn new() -> TypeTable {
        TypeTable {
            kinds: vec![TypeKind::Predeclared; NUM_PREDECLARED],
            map: FxHashMap::default(),
            names: Interner::default(),
            layouts: vec![None; NUM_PREDECLARED],
            offsets: FxHashMap::default(),
            in_progress: Vec::new(),
            canon: FxHashMap::default(),
            erased: (0..NUM_PREDECLARED as u8).map(TypeId::predeclared).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.kinds.len()
    }
    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }
    pub fn kind(&self, t: TypeId) -> &TypeKind {
        &self.kinds[t.index()]
    }

    fn push(&mut self, kind: TypeKind, core: Core) -> TypeId {
        let id = TypeId::new(self.kinds.len(), core);
        self.kinds.push(kind);
        self.layouts.push(None);
        self.erased.push(id);
        id
    }

    /// The id of a structural type, creating it on first use.
    pub fn intern(&mut self, kind: TypeKind) -> TypeId {
        if let Some(&t) = self.map.get(&kind) {
            return t;
        }
        let erased_kind = self.erase_kind(&kind);
        let id = self.push(kind.clone(), kind.core());
        self.map.insert(kind.clone(), id);
        if erased_kind != kind {
            // Its components are already erased, so the erased type is its own erasure.
            let e = self.intern(erased_kind);
            self.erased[id.index()] = e;
        }
        id
    }

    /// `t` without procedure parameter and result names (see the `erased` field).
    pub fn erased(&self, t: TypeId) -> TypeId {
        self.erased[t.index()]
    }

    /// `kind` with its component types erased and, for a procedure, its names dropped.
    /// Named types are nominal, so they are their own erasure.
    fn erase_kind(&self, kind: &TypeKind) -> TypeKind {
        let e = |t: &TypeId| self.erased[t.index()];
        match kind {
            TypeKind::Predeclared | TypeKind::Named { .. } => kind.clone(),
            TypeKind::Pointer(t) => TypeKind::Pointer(e(t)),
            TypeKind::MultiPointer(t) => TypeKind::MultiPointer(e(t)),
            TypeKind::SoaPointer(t) => TypeKind::SoaPointer(e(t)),
            TypeKind::Array { len, elem } => TypeKind::Array { len: *len, elem: e(elem) },
            TypeKind::Slice(t) => TypeKind::Slice(e(t)),
            TypeKind::DynArray(t) => TypeKind::DynArray(e(t)),
            TypeKind::FixedDynArray { cap, elem } => TypeKind::FixedDynArray { cap: *cap, elem: e(elem) },
            TypeKind::Simd { len, elem } => TypeKind::Simd { len: *len, elem: e(elem) },
            TypeKind::EnumArray { elem, index, min, len, sparse } => {
                TypeKind::EnumArray { elem: e(elem), index: e(index), min: *min, len: *len, sparse: *sparse }
            }
            TypeKind::Map { key, value } => TypeKind::Map { key: e(key), value: e(value) },
            TypeKind::Struct(st) => TypeKind::Struct(StructType {
                fields: st.fields.iter().map(|f| Field { ty: e(&f.ty), ..f.clone() }).collect(),
                soa: st.soa.map(|s| SoaInfo { elem: e(&s.elem), ..s }),
                ..st.clone()
            }),
            TypeKind::Union(u) => TypeKind::Union(UnionType { variants: u.variants.iter().map(e).collect(), ..u.clone() }),
            TypeKind::Enum(en) => TypeKind::Enum(EnumType { base: e(&en.base), declared: e(&en.declared), ..en.clone() }),
            TypeKind::BitField(bf) => TypeKind::BitField(BitFieldType {
                backing: e(&bf.backing),
                fields: bf.fields.iter().map(|f| BitFieldMember { ty: e(&f.ty), ..f.clone() }).collect(),
            }),
            TypeKind::BitSet { elem, lo, hi, underlying } => TypeKind::BitSet { elem: e(elem), lo: *lo, hi: *hi, underlying: underlying.as_ref().map(e) },
            TypeKind::Proc(p) => TypeKind::Proc(ProcSig {
                params: p.params.iter().map(e).collect(),
                results: p.results.iter().map(e).collect(),
                cc: p.cc,
                variadic: p.variadic,
                odin_variadic: p.odin_variadic,
                names: None,
            }),
        }
    }

    /// The parameter and result names of procedure type `t` (or of a named procedure type's
    /// base), for its canonical string and its `Type_Info`.
    pub fn proc_names(&self, t: TypeId) -> Option<&super::canon::ProcNames> {
        match self.kind(self.base(t)?) {
            TypeKind::Proc(p) => p.names.as_deref(),
            _ => None,
        }
    }
    pub fn soa_pointer(&mut self, soa: TypeId) -> TypeId {
        self.intern(TypeKind::SoaPointer(soa))
    }
    pub fn pointer(&mut self, elem: TypeId) -> TypeId {
        self.intern(TypeKind::Pointer(elem))
    }
    pub fn multi_pointer(&mut self, elem: TypeId) -> TypeId {
        self.intern(TypeKind::MultiPointer(elem))
    }
    pub fn array(&mut self, len: u64, elem: TypeId) -> TypeId {
        self.intern(TypeKind::Array { len, elem })
    }
    pub fn slice(&mut self, elem: TypeId) -> TypeId {
        self.intern(TypeKind::Slice(elem))
    }
    pub fn fixed_dyn_array(&mut self, cap: u64, elem: TypeId) -> TypeId {
        self.intern(TypeKind::FixedDynArray { cap, elem })
    }

    /// Declare a nominal type whose base is resolved later (`set_base`). `core` is the core
    /// class of the eventual base: for `struct`/`union`/`enum`/`bit_set`/`proc` and pointer
    /// type literals it follows from the syntax; otherwise resolve the base first and pass
    /// its core.
    pub fn declare_named(&mut self, name: &str, core: Core, distinct: bool) -> TypeId {
        self.push(TypeKind::Named { name: name.into(), base: None, distinct }, core)
    }
    pub fn set_base(&mut self, named: TypeId, base: TypeId) {
        let base = self.base(base).unwrap_or(base);
        assert_eq!(named.core(), base.core(), "named type's declared core class differs from its base");
        match &mut self.kinds[named.index()] {
            TypeKind::Named { base: b, .. } => *b = Some(base),
            k => panic!("set_base on {k:?}"),
        }
    }

    /// The integer type an enum is backed by; `None` for a type that is not an enum (M7.5,
    /// MR-22: the checker, lowering and bit_field lowering each derived it).
    pub fn enum_base(&self, t: TypeId) -> Option<TypeId> {
        match self.kind(self.base(t)?) {
            TypeKind::Enum(e) => Some(e.base),
            _ => None,
        }
    }

    /// The length and element type of an array, enumerated array or `#simd` vector: the
    /// shape element-wise operations work on (M7.5, MR-14: the checker and lowering each
    /// had this match).
    pub fn vector_shape(&self, t: TypeId) -> Option<(u64, TypeId)> {
        match *self.kind(self.base(t)?) {
            TypeKind::Array { len, elem } | TypeKind::Simd { len, elem } | TypeKind::EnumArray { len, elem, .. } => Some((len, elem)),
            _ => None,
        }
    }

    /// The underlying type: named types are followed to their base. `None` while a named
    /// type's base is unresolved.
    pub fn base(&self, t: TypeId) -> Option<TypeId> {
        match self.kind(t) {
            TypeKind::Named { base, .. } => *base,
            _ => Some(t),
        }
    }

    // ---- relations ----------------------------------------------------------------------

    /// Type identity. Interning makes this id equality (aliases share the aliased id), up to
    /// procedure parameter and result names, which identity ignores.
    pub fn identical(&self, a: TypeId, b: TypeId) -> bool {
        a == b || self.erased(a) == self.erased(b)
    }
    /// Whether a value of type `t` is the union variant `v`: identical types, or a
    /// procedure variant whose base type is `t` (upstream `check_distance_between_types`).
    pub fn variant_matches(&self, v: TypeId, t: TypeId) -> bool {
        self.identical(v, t) || (v.core() == Core::Proc && self.base(v).is_some_and(|b| self.identical(b, t)))
    }
    /// Structural equivalence: same underlying type (e.g. a distinct type and its base, or
    /// two named types over the same literal shape). This is what explicit conversion
    /// between non-numeric types requires.
    pub fn same_base(&self, a: TypeId, b: TypeId) -> bool {
        self.identical(a, b) || (self.base(a).is_some() && self.base(a).map(|t| self.erased(t)) == self.base(b).map(|t| self.erased(t)))
    }
    /// Assignability of a *typed* value of type `from` to `to` (implicit conversion).
    /// Untyped constants are handled by the checker's representability rules.
    pub fn assignable(&self, from: TypeId, to: TypeId) -> bool {
        if self.identical(from, to) {
            return true;
        }
        match (from.core(), to.core()) {
            // Any pointer converts implicitly to rawptr (upstream `check_is_assignable_to`).
            (Core::Pointer | Core::MultiPointer, Core::Rawptr) => to == TypeId::RAWPTR || self.base(to) == Some(TypeId::RAWPTR),
            // `^T` <-> `[^]T` with identical element types (upstream
            // `check_distance_between_types`).
            (Core::Pointer, Core::MultiPointer) | (Core::MultiPointer, Core::Pointer) => {
                let elem = |t: TypeId| match self.base(t).map(|b| self.kind(b)) {
                    Some(TypeKind::Pointer(e) | TypeKind::MultiPointer(e)) => Some(*e),
                    _ => None,
                };
                elem(from).is_some() && elem(from) == elem(to)
            }
            // Procedure types with identical signatures, named or not (upstream
            // `check_distance_between_types`: `is_type_proc(dst)` and identical base types).
            (Core::Proc, Core::Proc) => {
                (self.base(from).is_some() && self.base(from).map(|t| self.erased(t)) == self.base(to).map(|t| self.erased(t)))
                    || self.proc_params_assignable(from, to)
            }
            // nil to anything nillable.
            (Core::UntypedNil, _) => self.has_nil(to),
            // Through `using` fields (upstream `check_is_assignable_to_using_subtype`; M5.5:
            // `^Chan(T)` to `^Raw_Chan` through `#subtype impl: ^Raw_Chan`; M7.5: through
            // `using` pointer fields, see `subtype_path`).
            (Core::Struct | Core::Pointer, _) => self.subtype_path(from, to).is_some(),
            _ => false,
        }
    }

    /// Whether a scalar of type `t` is native in registers but byte-swapped in memory (M7):
    /// an enum with a big-endian base, or a bit_set with a big-endian underlying type.
    pub fn swapped_in_memory(&self, t: TypeId) -> bool {
        let big = |u: TypeId| matches!(u.core(), Core::EndianInt(_, crate::types::Endian::Big));
        match t.core() {
            Core::Enum | Core::BitSet => match self.kind(self.base(t).unwrap_or(t)) {
                TypeKind::Enum(e) => big(e.declared),
                TypeKind::BitSet { underlying: Some(u), .. } => big(*u),
                _ => false,
            },
            _ => false,
        }
    }

    /// A `bit_set` of more than 64 bits (M5), or one backed by an array of integers
    /// (M7.5): a memory value, operated on a word at a time (`lower/bitsets.rs`).
    pub fn is_wide_bit_set(&self, t: TypeId) -> bool {
        if t.core() != Core::BitSet {
            return false;
        }
        match self.kind(self.base(t).unwrap_or(t)) {
            TypeKind::BitSet { lo, hi, underlying, .. } => match underlying {
                Some(u) => u.native().int_ty().is_some_and(|i| i.is_wide()) || matches!(self.kind(self.base(*u).unwrap_or(*u)), TypeKind::Array { .. }),
                None => hi - lo >= 64,
            },
            _ => false,
        }
    }

    /// Upstream `exact_bit_set_all_set_mask` (M7.5): the bits a member can set, which `~x`
    /// keeps (`mask &~ x`). For a set of an enum spanning the whole range, each value's bit;
    /// for a range, every bit of it; otherwise all bits. At most `bits` bits.
    pub fn bit_set_mask(&self, t: TypeId, bits: u64) -> crate::bignum::BigInt {
        use crate::bignum::BigInt;
        let all = BigInt::from_i128(1).shl(bits).sub(&BigInt::from_i128(1));
        let TypeKind::BitSet { elem, lo, hi, underlying } = self.kind(self.base(t).unwrap_or(t)) else { return all };
        let (lo, hi) = (*lo as i128, *hi as i128);
        let e = self.base(*elem).unwrap_or(*elem);
        let mask = match self.kind(e) {
            TypeKind::Enum(en) => {
                let min = en.fields.iter().map(|f| f.1).min().unwrap_or(0);
                let max = en.fields.iter().map(|f| f.1).max().unwrap_or(0);
                if (min == lo || underlying.is_some()) && max == hi {
                    let base = if underlying.is_some() { lo.min(0) } else { lo };
                    en.fields.iter().fold(BigInt::zero(), |m, f| m.bitwise(&BigInt::from_i128(1).shl((f.1 - base) as u64), |a, b| a | b))
                } else {
                    return all;
                }
            }
            _ => BigInt::from_i128(1).shl((hi - lo + 1) as u64).sub(&BigInt::from_i128(1)),
        };
        mask.bitwise(&all, |a, b| a & b)
    }

    /// Upstream `is_type_comparable`, for the types Vili supports.
    pub fn comparable(&self, t: TypeId) -> bool {
        let b = self.base(t).unwrap_or(t);
        match self.kind(b) {
            TypeKind::Predeclared => !matches!(b, TypeId::ANY | TypeId::UNTYPED_NIL),
            TypeKind::Pointer(_)
            | TypeKind::MultiPointer(_)
            | TypeKind::SoaPointer(_)
            | TypeKind::Proc(_)
            | TypeKind::BitSet { .. }
            | TypeKind::Simd { .. }
            | TypeKind::Enum(_) => true,
            TypeKind::Array { elem, .. } | TypeKind::EnumArray { elem, .. } => self.comparable(*elem),
            // Upstream: as its backing type.
            TypeKind::BitField(bf) => self.comparable(bf.backing),
            TypeKind::Struct(st) if st.raw_union => self.simple_compare(t),
            // Of the `#soa` arrays only `#soa[N]T` holds just its elements (upstream).
            TypeKind::Struct(StructType { soa: Some(s), .. }) if s.kind != SoaKind::Fixed => false,
            TypeKind::Struct(st) => st.fields.iter().all(|f| self.comparable(f.ty)),
            TypeKind::Union(u) => u.variants.iter().all(|&v| self.comparable(v)),
            // Upstream: a fixed-capacity dynamic array is not comparable (like `#soa[N]T`).
            TypeKind::Slice(_) | TypeKind::DynArray(_) | TypeKind::FixedDynArray { .. } | TypeKind::Map { .. } | TypeKind::Named { .. } => false,
        }
    }

    /// Upstream `is_type_simple_compare`: comparable bytewise.
    pub fn simple_compare(&self, t: TypeId) -> bool {
        let b = self.base(t).unwrap_or(t);
        match self.kind(b) {
            // Upstream `BasicFlag_SimpleCompare`: booleans, integers (endian-specific ones too,
            // M5), runes and `rawptr`; and `typeid`.
            TypeKind::Predeclared => {
                matches!(b.core(), Core::Int(_) | Core::EndianInt(..) | Core::Bool | Core::B8 | Core::B16 | Core::B32 | Core::B64 | Core::Rawptr | Core::Typeid)
            }
            TypeKind::Pointer(_)
            | TypeKind::MultiPointer(_)
            | TypeKind::SoaPointer(_)
            | TypeKind::Proc(_)
            | TypeKind::BitSet { .. }
            | TypeKind::Enum(_)
            | TypeKind::BitField(_) => true,
            TypeKind::Array { elem, .. } | TypeKind::Simd { elem, .. } | TypeKind::EnumArray { elem, .. } => self.simple_compare(*elem),
            // An `#soa` array's columns can have padding between them (upstream).
            TypeKind::Struct(StructType { soa: Some(_), .. }) => false,
            TypeKind::Struct(st) => st.fields.iter().all(|f| self.simple_compare(f.ty)),
            TypeKind::Union(u) => u.variants.iter().all(|&v| self.simple_compare(v)) && u.variants.len() == 1,
            TypeKind::Slice(_) | TypeKind::DynArray(_) | TypeKind::FixedDynArray { .. } | TypeKind::Map { .. } | TypeKind::Named { .. } => false,
        }
    }

    /// The `using` field indices leading from struct `src` to a (nested) `using` field of
    /// type `dst`, searched in field order, depth first (upstream
    /// `check_is_assignable_to_using_subtype`).
    /// Upstream `check_proc_params_assignable` (M5, karl2d): same calling convention,
    /// variadic forms and identical results, and each parameter identical or a pointer to a
    /// struct whose `using` field at offset 0 is (or leads to) the other's pointee.
    fn proc_params_assignable(&self, from: TypeId, to: TypeId) -> bool {
        let (Some(TypeKind::Proc(s)), Some(TypeKind::Proc(d))) = (self.base(from).map(|b| self.kind(b)), self.base(to).map(|b| self.kind(b))) else {
            return false;
        };
        if s.cc != d.cc || s.variadic != d.variadic || s.odin_variadic != d.odin_variadic || s.params.len() != d.params.len() {
            return false;
        }
        if s.results.len() != d.results.len() || s.results.iter().zip(d.results.iter()).any(|(a, b)| !self.identical(*a, *b)) {
            return false;
        }
        s.params.iter().zip(d.params.iter()).all(|(&ps, &pd)| {
            self.identical(ps, pd)
                || match (self.base(ps).map(|b| self.kind(b)), self.base(pd).map(|b| self.kind(b))) {
                    (Some(TypeKind::Pointer(es)), Some(TypeKind::Pointer(ed))) => es.core() == Core::Struct && self.offset_zero_subtype(*es, *ed),
                    _ => false,
                }
        })
    }

    /// Upstream `check_is_assignable_to_using_offset_zero_subtype`, for `using` fields that
    /// are the first field (or any field of a `#raw_union`): a `using` field after other
    /// fields is taken as not at offset 0, even when those fields are empty.
    fn offset_zero_subtype(&self, src: TypeId, dst: TypeId) -> bool {
        let Some(TypeKind::Struct(st)) = self.base(src).map(|b| self.kind(b)) else { return false };
        for (i, f) in st.fields.iter().enumerate() {
            if !f.using && !f.subtype {
                continue;
            }
            if i != 0 && !st.raw_union {
                return false;
            }
            if self.identical(f.ty, dst) || self.offset_zero_subtype(f.ty, dst) {
                return true;
            }
        }
        false
    }

    /// A `using` path through value fields only: field indices from `src` to a field of type
    /// `dst`.
    pub fn using_path(&self, src: TypeId, dst: TypeId) -> Option<Vec<usize>> {
        let Some(TypeKind::Struct(s)) = self.base(src).map(|b| self.kind(b)) else { return None };
        for (i, f) in s.fields.iter().enumerate() {
            if !f.using && !f.subtype {
                continue;
            }
            if f.ty == dst {
                return Some(vec![i]);
            }
            if let Some(mut rest) = self.using_path(f.ty, dst) {
                rest.insert(0, i);
                return Some(rest);
            }
        }
        None
    }

    /// The conversion of a `src` value to `dst` through `using`/`#subtype` fields, as
    /// upstream `check_is_assignable_to_using_subtype` (M7.5, upstream test 2039): each
    /// level's fields in order, a field of type `dst` first; once a pointer has been followed
    /// (`src` itself or a `using` field of pointer type), a field of type `T` also converts
    /// to `dst` = `^T`, as its address.
    pub fn subtype_path(&self, src: TypeId, dst: TypeId) -> Option<SubtypePath> {
        self.subtype_rec(src, dst, false)
    }

    fn subtype_rec(&self, src: TypeId, dst: TypeId, mut src_is_ptr: bool) -> Option<SubtypePath> {
        let mut steps = Vec::new();
        let mut s = src;
        if let Some(TypeKind::Pointer(p)) = self.base(src).map(|b| self.kind(b)) {
            s = *p;
            src_is_ptr = true;
            steps.push(SubStep::Deref);
        }
        let Some(TypeKind::Struct(st)) = self.base(s).map(|b| self.kind(b)) else { return None };
        let dst_elem = match self.base(dst).map(|b| self.kind(b)) {
            Some(TypeKind::Pointer(d)) => Some(*d),
            _ => None,
        };
        for (i, f) in st.fields.iter().enumerate() {
            if !f.using && !f.subtype {
                continue;
            }
            if self.identical(f.ty, dst) {
                steps.push(SubStep::Field(i));
                return Some(SubtypePath { steps, addr: false });
            }
            if src_is_ptr && dst_elem.is_some_and(|d| self.identical(f.ty, d)) {
                steps.push(SubStep::Field(i));
                return Some(SubtypePath { steps, addr: true });
            }
            if let Some(rest) = self.subtype_rec(f.ty, dst, src_is_ptr) {
                steps.push(SubStep::Field(i));
                steps.extend(rest.steps);
                return Some(SubtypePath { steps, addr: rest.addr });
            }
        }
        None
    }

    /// How many `using` levels an implicit conversion of a `from` value to `to` goes through
    /// (upstream `check_is_assignable_to_using_subtype`'s level; 0 when it does not). M7:
    /// procedure groups prefer the nearer level, as upstream's distance `4 + level` does.
    pub fn subtype_level(&self, from: TypeId, to: TypeId) -> u32 {
        let ptr = |t: TypeId| match self.base(t).map(|b| self.kind(b)) {
            Some(TypeKind::Pointer(a)) => Some(*a),
            _ => None,
        };
        let _ = ptr;
        self.subtype_path(from, to).map_or(0, |p| p.steps.iter().filter(|s| matches!(s, SubStep::Field(_))).count() as u32)
    }

    /// The byte offset of the `using` field `using_path(src, dst)` leads to.
    pub fn using_offset(&mut self, src: TypeId, dst: TypeId) -> Option<u64> {
        let path = self.using_path(src, dst)?;
        let mut t = src;
        let mut off = 0;
        for i in path {
            off += self.field_offsets(t).ok()?[i];
            let Some(TypeKind::Struct(s)) = self.base(t).map(|b| self.kind(b)) else { return None };
            t = s.fields[i].ty;
        }
        Some(off)
    }
    /// Whether `nil` converts to `t` (upstream `type_has_nil`): a nillable core class, or
    /// an `#soa` slice or dynamic array (M7).
    pub fn has_nil(&self, t: TypeId) -> bool {
        Self::nillable(t.core())
            || matches!(self.kind(self.base(t).unwrap_or(t)), TypeKind::Struct(StructType { soa: Some(s), .. }) if matches!(s.kind, SoaKind::Slice | SoaKind::Dynamic))
    }

    pub fn nillable(c: Core) -> bool {
        // Upstream `type_has_nil` (M4: enums, bit_sets, dynamic arrays, maps, `any`,
        // `typeid` and `cstring16` too).
        matches!(
            c,
            Core::Pointer
                | Core::MultiPointer
                | Core::SoaPointer
                | Core::Rawptr
                | Core::Cstring
                | Core::Cstring16
                | Core::Slice
                | Core::Proc
                | Core::Union
                | Core::Enum
                | Core::BitSet
                | Core::DynArray
                | Core::Map
                | Core::Any
                | Core::Typeid
        )
    }
    /// `^u8` or `[^]u8` (upstream `is_type_u8_ptr` / `is_type_u8_multi_ptr`).
    fn u8_pointer(&self, t: TypeId) -> bool {
        matches!(self.base(t).map(|b| self.kind(b)), Some(TypeKind::Pointer(e) | TypeKind::MultiPointer(e)) if e.core() == Core::Int(IntTy::U8))
    }
    fn u16_pointer(&self, t: TypeId) -> bool {
        matches!(self.base(t).map(|b| self.kind(b)), Some(TypeKind::Pointer(e) | TypeKind::MultiPointer(e)) if e.core() == Core::Int(IntTy::U16))
    }
    /// Explicit conversion `T(x)` / `cast(T)x` of a typed value (upstream `check_is_castable_to`,
    /// for the types Vili supports).
    pub fn convertible(&self, from: TypeId, to: TypeId) -> bool {
        if self.assignable(from, to) || self.same_base(from, to) {
            return true;
        }
        let (f, t) = (from.core(), to.core());
        let numeric = |c: Core| matches!(c, Core::Int(_) | Core::F32 | Core::F64);
        let pointer = |c: Core| matches!(c, Core::Pointer | Core::MultiPointer | Core::Rawptr);
        match (f, t) {
            _ if numeric(f) && numeric(t) => true,
            // M5: `f16`, endian types, complex and quaternion types (upstream
            // `check_is_castable_to`).
            _ if from.is_number() && to.is_number() => true,
            (Core::Complex(_), Core::Complex(_) | Core::Quaternion(_)) | (Core::Quaternion(_), Core::Quaternion(_)) => true,
            (_, Core::Complex(_) | Core::Quaternion(_)) if from.is_any_float() => true,
            // Every boolean type (`b8`..`b64` too, M5) converts to and from integers and
            // other booleans.
            _ if (from.is_boolean() || matches!(f, Core::Int(_)))
                && (to.is_boolean() || matches!(t, Core::Int(_)))
                && (from.is_boolean() || to.is_boolean()) =>
            {
                true
            }
            _ if pointer(f) && pointer(t) => true,
            (Core::Int(IntTy::Uintptr), _) if pointer(t) => true,
            (_, Core::Int(IntTy::Uintptr)) if pointer(f) => true,
            (Core::Cstring, Core::Rawptr) | (Core::Rawptr, Core::Cstring) => true,
            // M5: procedures <-> `rawptr` and between procedure types (upstream
            // `check_cast_internal`; polymorphic procedures have no value to cast).
            (Core::Proc, Core::Rawptr) | (Core::Rawptr, Core::Proc) | (Core::Proc, Core::Proc) => true,
            // M5: `cstring16` <-> `rawptr`, `^u16`, `[^]u16`.
            (Core::Cstring16, Core::Rawptr) | (Core::Rawptr, Core::Cstring16) => true,
            (Core::Cstring16, Core::Pointer | Core::MultiPointer) => self.u16_pointer(to),
            (Core::Pointer | Core::MultiPointer, Core::Cstring16) => self.u16_pointer(from),
            // `cstring` <-> `^u8` / `[^]u8` (upstream `check_is_castable_to`).
            (Core::Cstring, Core::Pointer | Core::MultiPointer) => self.u8_pointer(to),
            (Core::Pointer | Core::MultiPointer, Core::Cstring) => self.u8_pointer(from),
            _ => false,
        }
    }
    /// Representation equivalence: both types are laid out identically, so a value of one
    /// can be reinterpreted as the other (`transmute`) and they lower to the same machine
    /// representation. Upstream's `transmute` requires only equal size; equal alignment is
    /// additionally required here for values held in memory.
    pub fn same_representation(&mut self, a: TypeId, b: TypeId) -> bool {
        match (self.layout(a), self.layout(b)) {
            (Ok(x), Ok(y)) => x == y,
            _ => false,
        }
    }

    // ---- names --------------------------------------------------------------------------

    /// Odin-style spelling of a type for diagnostics (`^int`, `[4]u8`, `struct {x: int}`).
    pub fn name(&self, t: TypeId) -> String {
        if let Some(n) = t.predeclared_name() {
            return n.to_string();
        }
        let mut s = String::new();
        self.write_name(t, &mut s);
        s
    }

    fn write_name(&self, t: TypeId, s: &mut String) {
        use std::fmt::Write;
        if let Some(n) = t.predeclared_name() {
            s.push_str(n);
            return;
        }
        let list = |s: &mut String, tys: &[TypeId], tt: &TypeTable| {
            for (i, &x) in tys.iter().enumerate() {
                if i > 0 {
                    s.push_str(", ");
                }
                tt.write_name(x, s);
            }
        };
        match self.kind(t) {
            TypeKind::Predeclared => unreachable!(),
            TypeKind::Named { name, .. } => s.push_str(name),
            TypeKind::Pointer(e) => {
                s.push('^');
                self.write_name(*e, s);
            }
            TypeKind::MultiPointer(e) => {
                s.push_str("[^]");
                self.write_name(*e, s);
            }
            // Upstream `write_type_to_string`.
            TypeKind::SoaPointer(e) => {
                s.push_str("#soa ^");
                self.write_name(*e, s);
            }
            TypeKind::Array { len, elem } => {
                let _ = write!(s, "[{len}]");
                self.write_name(*elem, s);
            }
            TypeKind::Slice(e) => {
                s.push_str("[]");
                self.write_name(*e, s);
            }
            TypeKind::DynArray(e) => {
                s.push_str("[dynamic]");
                self.write_name(*e, s);
            }
            TypeKind::FixedDynArray { cap, elem } => {
                let _ = write!(s, "[dynamic; {cap}]");
                self.write_name(*elem, s);
            }
            TypeKind::Map { key, value } => {
                s.push_str("map[");
                self.write_name(*key, s);
                s.push(']');
                self.write_name(*value, s);
            }
            TypeKind::Simd { len, elem } => {
                let _ = write!(s, "#simd[{len}]");
                self.write_name(*elem, s);
            }
            TypeKind::EnumArray { elem, index, sparse, .. } => {
                if *sparse {
                    s.push_str("#sparse");
                }
                s.push('[');
                self.write_name(*index, s);
                s.push(']');
                self.write_name(*elem, s);
            }
            TypeKind::Struct(StructType { soa: Some(soa), .. }) => {
                match soa.kind {
                    SoaKind::Fixed => {
                        let _ = write!(s, "#soa[{}]", soa.count);
                    }
                    SoaKind::Slice => s.push_str("#soa[]"),
                    SoaKind::Dynamic => s.push_str("#soa[dynamic]"),
                    SoaKind::FixedDynamic => s.push_str(&format!("#soa[dynamic; {}]", soa.count)),
                }
                self.write_name(soa.elem, s);
            }
            TypeKind::Struct(st) => {
                s.push_str("struct");
                if st.packed {
                    s.push_str(" #packed");
                }
                if st.raw_union {
                    s.push_str(" #raw_union");
                }
                if st.align != 0 {
                    let _ = write!(s, " #align({})", st.align);
                }
                if st.all_or_none {
                    s.push_str(" #all_or_none");
                }
                s.push_str(" {");
                for (i, f) in st.fields.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    let _ = write!(s, "{}: ", self.names.get(f.name));
                    self.write_name(f.ty, s);
                }
                s.push('}');
            }
            TypeKind::Union(u) => {
                s.push_str("union");
                if u.no_nil {
                    s.push_str(" #no_nil");
                }
                if u.shared_nil {
                    s.push_str(" #shared_nil");
                }
                if u.align != 0 {
                    let _ = write!(s, " #align({})", u.align);
                }
                s.push_str(" {");
                list(s, &u.variants, self);
                s.push('}');
            }
            TypeKind::Enum(e) => {
                s.push_str("enum ");
                self.write_name(e.declared, s);
                s.push_str(" {");
                for (i, (n, v)) in e.fields.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    let _ = write!(s, "{} = {v}", self.names.get(*n));
                }
                s.push('}');
            }
            TypeKind::BitField(bf) => {
                s.push_str("bit_field ");
                self.write_name(bf.backing, s);
                s.push_str(" {");
                for (i, f) in bf.fields.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    let _ = write!(s, "{}: ", self.names.get(f.name));
                    self.write_name(f.ty, s);
                    let _ = write!(s, " | {}", f.bits);
                }
                s.push_str(" }");
            }
            TypeKind::BitSet { elem, lo, hi, underlying } => {
                s.push_str("bit_set[");
                if elem.core() == Core::Enum {
                    self.write_name(*elem, s);
                } else {
                    let _ = write!(s, "{lo}..={hi}");
                }
                if let Some(u) = underlying {
                    s.push_str("; ");
                    self.write_name(*u, s);
                }
                s.push(']');
            }
            TypeKind::Proc(p) => {
                s.push_str("proc");
                match p.cc {
                    CallConv::Odin => {}
                    CallConv::Contextless => s.push_str(" \"contextless\""),
                    CallConv::C => s.push_str(" \"c\""),
                }
                s.push('(');
                list(s, &p.params, self);
                if p.variadic {
                    s.push_str(", ..");
                }
                s.push(')');
                match p.results.len() {
                    0 => {}
                    1 => {
                        s.push_str(" -> ");
                        self.write_name(p.results[0], s);
                    }
                    _ => {
                        s.push_str(" -> (");
                        list(s, &p.results, self);
                        s.push(')');
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(tt: &mut TypeTable, fields: &[(&str, TypeId)]) -> StructType {
        StructType { fields: fields.iter().map(|&(n, ty)| Field::plain(tt.names.intern(n), ty)).collect(), ..Default::default() }
    }

    #[test]
    fn structural_types_are_interned() {
        let mut tt = TypeTable::new();
        let i = TypeId::int(IntTy::Int);
        let p1 = tt.pointer(i);
        let p2 = tt.pointer(i);
        assert_eq!(p1, p2);
        assert_eq!(p1.core(), Core::Pointer);
        let a = tt.array(4, p1);
        assert_eq!(a, tt.array(4, p2));
        assert_ne!(a, tt.array(5, p1));
        assert_ne!(tt.slice(i), tt.multi_pointer(i));
        let s1 = st(&mut tt, &[("x", i), ("y", i)]);
        let s2 = st(&mut tt, &[("x", i), ("y", i)]);
        let s3 = st(&mut tt, &[("y", i), ("x", i)]);
        let (a1, a2, a3) = (tt.intern(TypeKind::Struct(s1)), tt.intern(TypeKind::Struct(s2)), tt.intern(TypeKind::Struct(s3)));
        assert_eq!(a1, a2);
        assert_ne!(a1, a3, "field names and order are part of struct identity");
        assert_eq!(tt.name(a), "[4]^int");
        assert_eq!(tt.name(a1), "struct {x: int, y: int}");
    }

    #[test]
    fn named_types_are_nominal_and_may_recurse() {
        let mut tt = TypeTable::new();
        let i = TypeId::int(IntTy::Int);
        // Node :: struct { value: int, next: ^Node }
        let node = tt.declare_named("Node", Core::Struct, false);
        let pn = tt.pointer(node);
        let body = st(&mut tt, &[("value", i), ("next", pn)]);
        let lit = tt.intern(TypeKind::Struct(body));
        assert_eq!(tt.base(node), None);
        tt.set_base(node, lit);
        assert_eq!(tt.base(node), Some(lit));
        assert_eq!(tt.name(node), "Node");
        assert_eq!(tt.name(pn), "^Node");
        // Another declaration with the same body is a different type with the same base.
        let other = tt.declare_named("Other", Core::Struct, false);
        tt.set_base(other, lit);
        assert!(!tt.identical(node, other));
        assert!(tt.same_base(node, other));
        assert!(tt.convertible(node, other));
        // My_Int :: distinct int
        let my = tt.declare_named("My_Int", Core::Int(IntTy::Int), true);
        tt.set_base(my, i);
        assert!(my.is_integer() && my.int_ty() == Some(IntTy::Int));
        assert!(!tt.assignable(i, my) && tt.convertible(i, my));
        assert!(tt.convertible(my, TypeId::F64));
        assert!(tt.same_representation(my, i));
    }

    #[test]
    fn assignability_and_conversion() {
        let mut tt = TypeTable::new();
        let i = TypeId::int(IntTy::I32);
        let p = tt.pointer(i);
        let mp = tt.multi_pointer(i);
        assert!(tt.assignable(p, TypeId::RAWPTR));
        assert!(!tt.assignable(TypeId::RAWPTR, p));
        assert!(tt.convertible(TypeId::RAWPTR, p));
        assert!(tt.convertible(p, mp));
        assert!(tt.assignable(TypeId::UNTYPED_NIL, p));
        assert!(!tt.assignable(TypeId::UNTYPED_NIL, i));
        assert!(tt.convertible(p, TypeId::int(IntTy::Uintptr)));
        assert!(!tt.convertible(p, TypeId::int(IntTy::U64)));
        assert!(!tt.convertible(TypeId::F32, p));
        let s = tt.slice(i);
        assert!(!tt.convertible(s, p));
    }
}
