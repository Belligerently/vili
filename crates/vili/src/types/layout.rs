//! Size, alignment and field offsets for darwin_arm64 (pointer and `int` size 8, maximum
//! alignment 16).
//!
//! The rules follow upstream Odin's `type_size_of_internal`, `type_align_of_internal`,
//! `type_set_offsets_of` and `union_tag_size` (src/types.cpp at dev-2026-12, zlib license;
//! the algorithm is reimplemented here, not copied). Results are memoized per type.
//! Types whose size depends on themselves (a struct containing itself by value, directly
//! or through arrays, unions or other structs) are rejected with `LayoutError::Cycle`;
//! recursion through pointers, slices and procedures is fine because those have fixed
//! sizes.
//!
//! Sizes are limited to `MAX_SIZE` (2^31 - 1 bytes): OIR stack slots, statics and offsets
//! are 32-bit, so a larger type is refused (`LayoutError::TooLarge`) rather than truncated.
//! Every size and offset of an accepted type then fits, and so does the sum of any two.
//! (Upstream computes sizes in i64 without overflow checks; see docs/M3B-PROGRESS.md.)

use super::table::{TypeKind, TypeTable};
use super::{Core, TypeId};

pub const PTR_SIZE: u64 = 8;
pub const INT_SIZE: u64 = 8;
pub const MAX_ALIGN: u64 = 16;
/// The largest `#align(N)` of a struct or union Vili supports (M7; upstream has no limit).
/// Stack slots above 16 are over-allocated by `N - 16` bytes, so this bounds the waste.
pub const MAX_RECORD_ALIGN: u64 = 4096;
/// The largest type size Vili supports (see the module documentation).
pub const MAX_SIZE: u64 = i32::MAX as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Layout {
    pub size: u64,
    pub align: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutError {
    /// The type's size depends on itself; the path lists the types involved, outermost first.
    Cycle(Vec<TypeId>),
    /// An untyped or invalid type, or a named type whose base is not resolved yet.
    NoLayout(TypeId),
    /// The type is larger than `MAX_SIZE`.
    TooLarge(TypeId),
}

pub fn align_up(x: u64, a: u64) -> u64 {
    if a <= 1 { x } else { x.div_ceil(a) * a }
}

impl TypeTable {
    pub fn size_of(&mut self, t: TypeId) -> Result<u64, LayoutError> {
        Ok(self.layout(t)?.size)
    }
    pub fn align_of(&mut self, t: TypeId) -> Result<u64, LayoutError> {
        Ok(self.layout(t)?.align)
    }

    pub fn layout(&mut self, t: TypeId) -> Result<Layout, LayoutError> {
        if let Some(l) = self.layouts[t.index()] {
            return Ok(l);
        }
        if let Some(i) = self.in_progress.iter().position(|&x| x == t) {
            return Err(LayoutError::Cycle(self.in_progress[i..].to_vec()));
        }
        self.in_progress.push(t);
        let r = self.compute(t);
        self.in_progress.pop();
        let l = r?;
        if l.size > MAX_SIZE {
            return Err(LayoutError::TooLarge(t));
        }
        self.layouts[t.index()] = Some(l);
        Ok(l)
    }

    /// The offset of `len` in `[dynamic; cap]elem`: the data (`[cap]elem`) rounded up to
    /// `int` alignment (upstream `type_offset_of` of field 1).
    pub fn fixed_dyn_len_offset(&mut self, cap: u64, elem: TypeId) -> Result<u64, LayoutError> {
        let e = self.layout(elem)?;
        let data = if cap == 0 { 0 } else { align_up(e.size, e.align) as u128 * (cap - 1) as u128 + e.size as u128 };
        // Clamped so the rounding cannot overflow; anything above MAX_SIZE is refused by
        // `layout` anyway.
        let data = u64::try_from(data).unwrap_or(u64::MAX).min(MAX_SIZE + 1);
        Ok(align_up(data, INT_SIZE))
    }

    /// Byte offsets of a struct's fields (struct literal or a named struct type).
    pub fn field_offsets(&mut self, t: TypeId) -> Result<std::rc::Rc<[u64]>, LayoutError> {
        let b = self.base(t).ok_or(LayoutError::NoLayout(t))?;
        if let Some(o) = self.offsets.get(&b) {
            return Ok(o.clone());
        }
        self.layout(b)?;
        Ok(self.offsets[&b].clone())
    }

    fn compute(&mut self, t: TypeId) -> Result<Layout, LayoutError> {
        let basic = |size: u64| Layout { size, align: size.next_power_of_two().clamp(1, MAX_ALIGN) };
        if t.is_predeclared() {
            return Ok(match t.core() {
                Core::Int(i) => basic(i.bits() as u64 / 8),
                Core::Bool => basic(1),
                Core::F32 => basic(4),
                Core::F64 => basic(8),
                Core::Cstring | Core::Rawptr => Layout { size: PTR_SIZE, align: PTR_SIZE },
                Core::String | Core::String16 => Layout { size: 2 * INT_SIZE, align: INT_SIZE },
                Core::Cstring16 => Layout { size: PTR_SIZE, align: PTR_SIZE },
                Core::Typeid => basic(8),
                Core::Any => Layout { size: 16, align: 8 },
                Core::F16 => basic(2),
                Core::EndianInt(i, _) => basic(i.bits() as u64 / 8),
                Core::EndianFloat(b, _) => basic(b as u64 / 8),
                // A complex aligns to one component, a quaternion to one of its four.
                Core::Complex(b) => Layout { size: b as u64 / 8, align: b as u64 / 16 },
                Core::Quaternion(b) => Layout { size: b as u64 / 8, align: (b as u64 / 32).min(MAX_ALIGN) },
                Core::B8 => basic(1),
                Core::B16 => basic(2),
                Core::B32 => basic(4),
                Core::B64 => basic(8),
                _ => return Err(LayoutError::NoLayout(t)),
            });
        }
        let kind = self.kind(t).clone();
        Ok(match kind {
            TypeKind::Predeclared => unreachable!(),
            TypeKind::Named { base, .. } => {
                let b = base.ok_or(LayoutError::NoLayout(t))?;
                let l = self.layout(b)?;
                if let Some(o) = self.offsets.get(&b).cloned() {
                    self.offsets.insert(t, o);
                }
                l
            }
            TypeKind::Pointer(_) | TypeKind::MultiPointer(_) | TypeKind::Proc(_) => Layout { size: PTR_SIZE, align: PTR_SIZE },
            TypeKind::Slice(_) => Layout { size: 2 * INT_SIZE, align: INT_SIZE },
            // `{data: ^S, index: int}` (upstream `lb_type`, `Type_SoaPointer`).
            TypeKind::SoaPointer(_) => Layout { size: PTR_SIZE + INT_SIZE, align: PTR_SIZE },
            // Upstream: `Raw_Dynamic_Array` (data, len, cap, allocator) and `Raw_Map`
            // (data, len, allocator).
            TypeKind::DynArray(_) => Layout { size: 3 * INT_SIZE + 2 * PTR_SIZE, align: PTR_SIZE },
            TypeKind::Map { .. } => Layout { size: 4 * PTR_SIZE, align: PTR_SIZE },
            TypeKind::Simd { len, elem } => {
                let e = self.layout(elem)?;
                let size = e.size * len;
                Layout { size, align: size.next_power_of_two().clamp(1, MAX_ALIGN) }
            }
            TypeKind::Array { len, elem } | TypeKind::EnumArray { len, elem, .. } => {
                let e = self.layout(elem)?;
                // In u128: the count may be up to 2^60 (element sizes are at most MAX_SIZE).
                let size = if len == 0 { 0 } else { align_up(e.size, e.align) as u128 * (len - 1) as u128 + e.size as u128 };
                let size = u64::try_from(size).unwrap_or(u64::MAX);
                Layout { size, align: e.align }
            }
            // Upstream: `Raw_Fixed_Capacity_Dynamic_Array` {data: [cap]elem, len: int}; `len`
            // after the data, rounded up to `int` alignment; the whole aligned to
            // max(int, elem).
            TypeKind::FixedDynArray { cap, elem } => {
                let e = self.layout(elem)?;
                let len_at = self.fixed_dyn_len_offset(cap, elem)?;
                let align = e.align.max(INT_SIZE);
                Layout { size: align_up(len_at.saturating_add(INT_SIZE), align), align }
            }
            TypeKind::Enum(e) => self.layout(e.base)?,
            // As its backing type (upstream `type_size_of`/`type_align_of`).
            TypeKind::BitField(bf) => self.layout(bf.backing)?,
            TypeKind::BitSet { lo, hi, underlying, .. } => match underlying {
                Some(u) => self.layout(u)?,
                None => {
                    let bits = (hi - lo + 1) as u64;
                    let size = match bits {
                        0..=8 => 1,
                        9..=16 => 2,
                        17..=32 => 4,
                        33..=64 => 8,
                        65..=128 => 16,
                        _ => 8, // upstream: "Could be an invalid range so limit it for now"
                    };
                    Layout { size, align: size }
                }
            },
            TypeKind::Struct(s) => {
                let mut fl = Vec::with_capacity(s.fields.len());
                for f in s.fields.iter() {
                    fl.push(self.layout(f.ty)?);
                }
                // Alignment (upstream `type_align_of_internal`, Type_Struct).
                let align = if s.align > 0 {
                    s.align
                } else if s.packed {
                    1
                } else {
                    let mut max = fl.iter().map(|l| l.align).max().unwrap_or(1).max(1);
                    if s.min_field_align > 0 {
                        max = max.max(s.min_field_align);
                    }
                    if s.max_field_align != 0 {
                        max = max.min(s.max_field_align);
                    }
                    max
                };
                // Offsets (upstream `type_set_offsets_of`).
                let min_field_align = s.min_field_align.max(1);
                let mut offsets = Vec::with_capacity(fl.len());
                let mut cur = 0u64;
                for l in &fl {
                    if s.raw_union {
                        offsets.push(0);
                    } else if s.packed {
                        offsets.push(cur);
                        cur += l.size;
                    } else {
                        let mut a = l.align.max(min_field_align);
                        if s.max_field_align != 0 {
                            a = a.min(s.max_field_align);
                        }
                        cur = align_up(cur, a);
                        offsets.push(cur);
                        cur += l.size;
                    }
                }
                // Size (upstream `type_size_of_internal`, Type_Struct).
                let size = if s.raw_union {
                    align_up(fl.iter().map(|l| l.size).max().unwrap_or(0), align)
                } else if fl.is_empty() {
                    0
                } else {
                    align_up(offsets[fl.len() - 1] + fl[fl.len() - 1].size, align)
                };
                self.offsets.insert(t, offsets.into());
                Layout { size, align }
            }
            TypeKind::Union(u) => {
                if u.variants.is_empty() {
                    return Ok(Layout { size: 0, align: 1 });
                }
                let mut vl = Vec::with_capacity(u.variants.len());
                for &v in u.variants.iter() {
                    vl.push(self.layout(v)?);
                }
                let max_variant_align = vl.iter().map(|l| l.align).max().unwrap_or(1).max(1);
                let align = if u.align > 0 { u.align } else { max_variant_align };
                let max = vl.iter().map(|l| l.size).max().unwrap_or(0);
                // A single pointer-like variant uses nil as the tag (upstream
                // `is_type_union_maybe_pointer`).
                let maybe_pointer = maybe_pointer_union(&u.variants);
                let size = if maybe_pointer {
                    max
                } else {
                    align_up(max, self.union_tag_size(&u.variants, u.align, &vl)) + self.union_tag_size(&u.variants, u.align, &vl)
                };
                Layout { size: align_up(size, align), align }
            }
        })
    }

    /// Upstream `union_tag_size`.
    fn union_tag_size(&self, variants: &[TypeId], custom_align: u64, layouts: &[Layout]) -> u64 {
        let n = variants.len() as u64;
        let mut max_align = if n < 1 << 8 {
            1
        } else if n < 1 << 16 {
            2
        } else {
            4
        };
        if custom_align > 0 {
            max_align = max_align.max(custom_align);
        } else {
            for l in layouts {
                max_align = max_align.max(l.align);
            }
        }
        max_align.min(MAX_ALIGN).min(8)
    }

    /// The integer type of a union's tag (upstream `union_tag_type`); `None` for a
    /// nil-tagged single-pointer union.
    pub fn union_tag_bytes(&mut self, t: TypeId) -> Result<u64, LayoutError> {
        let b = self.base(t).ok_or(LayoutError::NoLayout(t))?;
        let TypeKind::Union(u) = self.kind(b).clone() else { return Err(LayoutError::NoLayout(t)) };
        if maybe_pointer_union(&u.variants) {
            return Ok(0);
        }
        let mut vl = Vec::new();
        for &v in u.variants.iter() {
            vl.push(self.layout(v)?);
        }
        Ok(self.union_tag_size(&u.variants, u.align, &vl))
    }
}

/// Upstream `is_type_union_maybe_pointer`: one variant that is internally pointer-like
/// (`is_type_internally_pointer_like`: a pointer, including `rawptr`, a multi-pointer, a
/// cstring or a procedure). Such a union has no tag; nil is its nil state.
fn maybe_pointer_union(variants: &[TypeId]) -> bool {
    variants.len() == 1 && matches!(variants[0].core(), Core::Pointer | Core::Rawptr | Core::MultiPointer | Core::Cstring | Core::Proc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::IntTy;
    use crate::types::table::{Field, StructType, UnionType};

    fn strukt(tt: &mut TypeTable, fields: &[TypeId], f: impl FnOnce(&mut StructType)) -> TypeId {
        let mut s = StructType {
            fields: fields.iter().enumerate().map(|(i, &ty)| Field::plain(tt.names.intern(&format!("f{i}")), ty)).collect(),
            ..Default::default()
        };
        f(&mut s);
        tt.intern(TypeKind::Struct(s))
    }
    fn union(tt: &mut TypeTable, variants: &[TypeId], align: u64) -> TypeId {
        tt.intern(TypeKind::Union(UnionType { variants: variants.into(), align, ..Default::default() }))
    }

    const U8: TypeId = TypeId::int(IntTy::U8);
    const U16: TypeId = TypeId::int(IntTy::U16);
    const I32: TypeId = TypeId::int(IntTy::I32);
    const I64: TypeId = TypeId::int(IntTy::I64);

    #[test]
    fn scalars() {
        let mut tt = TypeTable::new();
        for (t, s, a) in
            [(U8, 1, 1), (U16, 2, 2), (I32, 4, 4), (I64, 8, 8), (TypeId::BOOL, 1, 1), (TypeId::F32, 4, 4), (TypeId::STRING, 16, 8), (TypeId::CSTRING, 8, 8)]
        {
            assert_eq!(tt.layout(t), Ok(Layout { size: s, align: a }), "{}", tt.name(t));
        }
        assert!(tt.layout(TypeId::UNTYPED_INT).is_err());
    }

    #[test]
    fn structs() {
        let mut tt = TypeTable::new();
        let s = strukt(&mut tt, &[U8, I64, U16], |_| {});
        assert_eq!(tt.layout(s), Ok(Layout { size: 24, align: 8 }));
        assert_eq!(&*tt.field_offsets(s).unwrap(), &[0, 8, 16]);
        let p = strukt(&mut tt, &[U8, I64, U16], |s| s.packed = true);
        assert_eq!(tt.layout(p), Ok(Layout { size: 11, align: 1 }));
        assert_eq!(&*tt.field_offsets(p).unwrap(), &[0, 1, 9]);
        let r = strukt(&mut tt, &[U8, I64, U16], |s| s.raw_union = true);
        assert_eq!(tt.layout(r), Ok(Layout { size: 8, align: 8 }));
        assert_eq!(&*tt.field_offsets(r).unwrap(), &[0, 0, 0]);
        let al = strukt(&mut tt, &[U8], |s| s.align = 16);
        assert_eq!(tt.layout(al), Ok(Layout { size: 16, align: 16 }));
        let empty = strukt(&mut tt, &[], |_| {});
        assert_eq!(tt.layout(empty), Ok(Layout { size: 0, align: 1 }));
        let maxf = strukt(&mut tt, &[U8, I64], |s| s.max_field_align = 4);
        assert_eq!(tt.layout(maxf), Ok(Layout { size: 12, align: 4 }));
        assert_eq!(&*tt.field_offsets(maxf).unwrap(), &[0, 4]);
        let minf = strukt(&mut tt, &[U8, U8], |s| s.min_field_align = 4);
        assert_eq!(tt.layout(minf), Ok(Layout { size: 8, align: 4 }));
    }

    #[test]
    fn arrays_unions_bitsets() {
        let mut tt = TypeTable::new();
        let a = tt.array(3, U16);
        assert_eq!(tt.layout(a), Ok(Layout { size: 6, align: 2 }));
        let z = tt.array(0, I64);
        assert_eq!(tt.layout(z), Ok(Layout { size: 0, align: 8 }));
        let s = strukt(&mut tt, &[I32, U8], |_| {}); // size 8, align 4
        let sa = tt.array(2, s);
        assert_eq!(tt.layout(sa), Ok(Layout { size: 16, align: 4 }));
        let u = union(&mut tt, &[I32, TypeId::F64], 0);
        assert_eq!(tt.layout(u), Ok(Layout { size: 16, align: 8 }));
        let u8s = union(&mut tt, &[U8, TypeId::BOOL], 0);
        assert_eq!(tt.layout(u8s), Ok(Layout { size: 2, align: 1 }));
        let pi = tt.pointer(I64);
        let maybe = union(&mut tt, &[pi], 0);
        assert_eq!(tt.layout(maybe), Ok(Layout { size: 8, align: 8 }));
        assert_eq!(tt.union_tag_bytes(maybe), Ok(0));
        let empty = union(&mut tt, &[], 0);
        assert_eq!(tt.layout(empty), Ok(Layout { size: 0, align: 1 }));
        for (lo, hi, size) in [(0, 7, 1), (0, 8, 2), (0, 31, 4), (0, 63, 8), (0, 64, 16), (10, 20, 2)] {
            let b = tt.intern(TypeKind::BitSet { elem: TypeId::int(IntTy::Int), lo, hi, underlying: None });
            assert_eq!(tt.size_of(b), Ok(size), "bit_set[{lo}..={hi}]");
        }
        let b = tt.intern(TypeKind::BitSet { elem: TypeId::int(IntTy::Int), lo: 0, hi: 3, underlying: Some(TypeId::int(IntTy::U32)) });
        assert_eq!(tt.layout(b), Ok(Layout { size: 4, align: 4 }));
    }

    #[test]
    fn size_limit() {
        // Sizes above MAX_SIZE are refused, including ones whose product overflows u64
        // (no wrapping: [2^59][32]u8 is 2^64 bytes).
        let mut tt = TypeTable::new();
        let u8t = U8;
        let ok = tt.intern(TypeKind::Array { len: MAX_SIZE, elem: u8t });
        assert_eq!(tt.size_of(ok), Ok(MAX_SIZE));
        let big = tt.intern(TypeKind::Array { len: MAX_SIZE + 1, elem: u8t });
        assert_eq!(tt.size_of(big), Err(LayoutError::TooLarge(big)));
        let row = tt.intern(TypeKind::Array { len: 32, elem: u8t });
        let wrap = tt.intern(TypeKind::Array { len: 1 << 59, elem: row });
        assert_eq!(tt.size_of(wrap), Err(LayoutError::TooLarge(wrap)));
        let s = strukt(&mut tt, &[ok, ok], |_| {});
        assert_eq!(tt.size_of(s), Err(LayoutError::TooLarge(s)));
    }

    #[test]
    fn recursion() {
        let mut tt = TypeTable::new();
        // Node :: struct { next: ^Node, v: u8 } -- fine.
        let node = tt.declare_named("Node", Core::Struct, false);
        let pn = tt.pointer(node);
        let body = strukt(&mut tt, &[pn, U8], |_| {});
        tt.set_base(node, body);
        assert_eq!(tt.layout(node), Ok(Layout { size: 16, align: 8 }));
        assert_eq!(&*tt.field_offsets(node).unwrap(), &[0, 8]);
        // Bad :: struct { inner: [2]Bad } -- illegal cycle.
        let bad = tt.declare_named("Bad", Core::Struct, false);
        let arr = tt.array(2, bad);
        let body = strukt(&mut tt, &[arr], |_| {});
        tt.set_base(bad, body);
        match tt.layout(bad) {
            Err(LayoutError::Cycle(path)) => assert_eq!(path.first(), Some(&bad)),
            r => panic!("expected a cycle, got {r:?}"),
        }
        // The failure is not memoized as a layout, and other types are unaffected.
        assert!(tt.layout(bad).is_err());
        assert_eq!(tt.layout(node), Ok(Layout { size: 16, align: 8 }));
        // Unresolved named type.
        let pending = tt.declare_named("Pending", Core::Struct, false);
        assert_eq!(tt.layout(pending), Err(LayoutError::NoLayout(pending)));
    }
}
