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
    /// The field tag (M4), as written between backquotes.
    pub tag: Option<Box<str>>,
}

impl Field {
    pub fn plain(name: Sym, ty: TypeId) -> Field {
        Field { name, ty, using: false, tag: None }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct StructType {
    pub fields: Box<[Field]>,
    pub packed: bool,
    pub raw_union: bool,
    /// `#align(N)`: 0 when absent.
    pub align: u64,
    /// `#min_field_align(N)` / `#max_field_align(N)`: 0 when absent.
    pub min_field_align: u64,
    pub max_field_align: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct UnionType {
    pub variants: Box<[TypeId]>,
    pub no_nil: bool,
    pub shared_nil: bool,
    /// `#align(N)`: 0 when absent.
    pub align: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnumType {
    pub base: TypeId,
    pub fields: Box<[(Sym, i128)]>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ProcSig {
    pub params: Box<[TypeId]>,
    pub results: Box<[TypeId]>,
    pub cc: CallConv,
    pub variadic: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TypeKind {
    /// A predeclared type; its id's core class says which.
    Predeclared,
    /// A declared type with its own identity. `base` is `None` while it is being resolved.
    Named {
        name: Box<str>,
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
    Simd {
        len: u64,
        elem: TypeId,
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
            TypeKind::Simd { .. } => Core::Simd,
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
    pub(super) offsets: FxHashMap<TypeId, Box<[u64]>>,
    pub(super) in_progress: Vec<TypeId>,
    /// Canonical entity names of named types (`pkg::Name`; `canon.rs`).
    pub canon: FxHashMap<TypeId, Box<str>>,
    /// Parameter names of procedure types, those of the first signature of each shape.
    pub proc_names: FxHashMap<TypeId, super::canon::ProcNames>,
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
            proc_names: FxHashMap::default(),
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
        id
    }

    /// The id of a structural type, creating it on first use.
    pub fn intern(&mut self, kind: TypeKind) -> TypeId {
        if let Some(&t) = self.map.get(&kind) {
            return t;
        }
        let id = self.push(kind.clone(), kind.core());
        self.map.insert(kind, id);
        id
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

    /// The underlying type: named types are followed to their base. `None` while a named
    /// type's base is unresolved.
    pub fn base(&self, t: TypeId) -> Option<TypeId> {
        match self.kind(t) {
            TypeKind::Named { base, .. } => *base,
            _ => Some(t),
        }
    }

    // ---- relations ----------------------------------------------------------------------

    /// Type identity. Interning makes this id equality (aliases share the aliased id).
    pub fn identical(&self, a: TypeId, b: TypeId) -> bool {
        a == b
    }
    /// Structural equivalence: same underlying type (e.g. a distinct type and its base, or
    /// two named types over the same literal shape). This is what explicit conversion
    /// between non-numeric types requires.
    pub fn same_base(&self, a: TypeId, b: TypeId) -> bool {
        a == b || (self.base(a).is_some() && self.base(a) == self.base(b))
    }
    /// Assignability of a *typed* value of type `from` to `to` (implicit conversion).
    /// Untyped constants are handled by the checker's representability rules.
    pub fn assignable(&self, from: TypeId, to: TypeId) -> bool {
        if from == to {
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
            (Core::Proc, Core::Proc) => self.base(from).is_some() && self.base(from) == self.base(to),
            // nil to anything nillable.
            (Core::UntypedNil, c) => Self::nillable(c),
            // Through `using` fields (upstream `check_is_assignable_to_using_subtype`):
            // a struct to the type of one of its `using` fields, a pointer likewise.
            (Core::Struct, _) => self.using_path(from, to).is_some(),
            (Core::Pointer, Core::Pointer) => match (self.base(from).map(|b| self.kind(b)), self.base(to).map(|b| self.kind(b))) {
                (Some(TypeKind::Pointer(a)), Some(TypeKind::Pointer(b))) => self.using_path(*a, *b).is_some(),
                _ => false,
            },
            _ => false,
        }
    }

    /// Upstream `is_type_comparable`, for the types Vili supports.
    pub fn comparable(&self, t: TypeId) -> bool {
        let b = self.base(t).unwrap_or(t);
        match self.kind(b) {
            TypeKind::Predeclared => !matches!(b, TypeId::ANY | TypeId::UNTYPED_NIL),
            TypeKind::Pointer(_) | TypeKind::MultiPointer(_) | TypeKind::Proc(_) | TypeKind::BitSet { .. } | TypeKind::Simd { .. } | TypeKind::Enum(_) => true,
            TypeKind::Array { elem, .. } => self.comparable(*elem),
            TypeKind::Struct(st) if st.raw_union => self.simple_compare(t),
            TypeKind::Struct(st) => st.fields.iter().all(|f| self.comparable(f.ty)),
            TypeKind::Union(u) => u.variants.iter().all(|&v| self.comparable(v)),
            TypeKind::Slice(_) | TypeKind::DynArray(_) | TypeKind::Map { .. } | TypeKind::Named { .. } => false,
        }
    }

    /// Upstream `is_type_simple_compare`: comparable bytewise.
    pub fn simple_compare(&self, t: TypeId) -> bool {
        let b = self.base(t).unwrap_or(t);
        match self.kind(b) {
            TypeKind::Predeclared => matches!(b.core(), Core::Int(_) | Core::Bool | Core::B8 | Core::B16 | Core::B32 | Core::B64 | Core::Rawptr | Core::Typeid),
            TypeKind::Pointer(_) | TypeKind::MultiPointer(_) | TypeKind::Proc(_) | TypeKind::BitSet { .. } | TypeKind::Enum(_) => true,
            TypeKind::Array { elem, .. } | TypeKind::Simd { elem, .. } => self.simple_compare(*elem),
            TypeKind::Struct(st) => st.fields.iter().all(|f| self.simple_compare(f.ty)),
            TypeKind::Union(u) => u.variants.iter().all(|&v| self.simple_compare(v)) && u.variants.len() == 1,
            TypeKind::Slice(_) | TypeKind::DynArray(_) | TypeKind::Map { .. } | TypeKind::Named { .. } => false,
        }
    }

    /// The `using` field indices leading from struct `src` to a (nested) `using` field of
    /// type `dst`, searched in field order, depth first (upstream
    /// `check_is_assignable_to_using_subtype`).
    pub fn using_path(&self, src: TypeId, dst: TypeId) -> Option<Vec<usize>> {
        let Some(TypeKind::Struct(s)) = self.base(src).map(|b| self.kind(b)) else { return None };
        for (i, f) in s.fields.iter().enumerate() {
            if !f.using {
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
    pub fn nillable(c: Core) -> bool {
        // Upstream `type_has_nil` (M4: enums, bit_sets, dynamic arrays, maps, `any`,
        // `typeid` and `cstring16` too).
        matches!(
            c,
            Core::Pointer
                | Core::MultiPointer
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
            (Core::Bool, Core::Int(_)) | (Core::Int(_), Core::Bool) => true,
            (Core::Bool, Core::Bool) => true,
            _ if pointer(f) && pointer(t) => true,
            (Core::Int(IntTy::Uintptr), _) if pointer(t) => true,
            (_, Core::Int(IntTy::Uintptr)) if pointer(f) => true,
            (Core::Cstring, Core::Rawptr) | (Core::Rawptr, Core::Cstring) => true,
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
                self.write_name(e.base, s);
                s.push_str(" {");
                for (i, (n, v)) in e.fields.iter().enumerate() {
                    if i > 0 {
                        s.push_str(", ");
                    }
                    let _ = write!(s, "{} = {v}", self.names.get(*n));
                }
                s.push('}');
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
