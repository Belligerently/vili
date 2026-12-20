//! Static data for constant aggregate initializers (M4): the bytes and relocations of a
//! global or `@(static)` variable initialized with a constant compound literal, as
//! upstream emits constant initializers (`lb_const_value`). The checker accepts only
//! initializers this module can serialize (`Checker::static_foldable`).

use super::*;

pub(super) struct StaticInit<'x> {
    pub f: &'x File,
    pub ck: &'x Checked,
    pub tt: &'x mut TypeTable,
    pub m: &'x mut oir::Module,
    pub strings: &'x mut FxHashMap<Vec<u8>, DataId>,
    pub callees: &'x [Callee],
}

impl StaticInit<'_> {
    /// Write the value of `e` (of target type `t`) at `off` in `st`.
    pub fn fill(&mut self, e: &Expr, t: TypeId, off: u32, st: &mut oir::Static) {
        let mut e = e;
        while let ExprKind::Paren(x) = e.kind {
            e = self.f.expr(x);
        }
        if let Some(v) = self.ck.const_of(e.id).cloned() {
            // A constant of a variant type stored in a union (M5): the value, then the
            // variant's tag. As upstream's constant path, a nil value of a `#shared_nil`
            // union keeps its tag (only run-time stores make it nil).
            if t.core() == Core::Union {
                let vt = self.ck.ty(e.id);
                let vt = if vt.is_untyped() { vt.default_type() } else { vt };
                if vt.core() != Core::Union {
                    self.scalar(&v, vt, off, st);
                    self.union_tag(t, vt, off, st);
                    return;
                }
            }
            // A constant stored in an `any` (M7.5; was an internal error): the value, at its
            // default type, in a static of its own, and the `any` refers to it with that
            // type's id (upstream emits the same constant global).
            if t.core() == Core::Any {
                let vt = self.ck.ty(e.id);
                let vt = if vt.is_untyped() { vt.default_type() } else { vt };
                let l = self.tt.layout(vt).expect("checked layout");
                let n = self.m.statics.len();
                let mut data = oir::Static {
                    name: format!("__vili$any_constant{n}"),
                    size: l.size as u32,
                    align: l.align as u32,
                    init: vec![0; l.size as usize],
                    relocs: Vec::new(),
                    thread_local: false,
                };
                self.scalar(&v, vt, 0, &mut data);
                let id = StaticId(self.m.statics.len() as u32);
                self.m.statics.push(data);
                st.relocs.push((off, AddrOf::Static(id, 0)));
                let tid = self.tt.typeid_of(vt);
                st.init[off as usize + 8..off as usize + 16].copy_from_slice(&tid.to_le_bytes());
                return;
            }
            return self.scalar(&v, t, off, st);
        }
        match e.kind {
            ExprKind::Ident(_) | ExprKind::Selector { .. } => {
                let sid = self.ck.ident(e.id).expect("checked static initializer");
                match self.ck.syms[sid].kind {
                    SymKind::Nil => {}
                    SymKind::ConstExpr { expr, inst, .. } => {
                        let saved = self.ck.inst.replace(inst);
                        let x = self.f.expr(expr);
                        self.fill(x, t, off, st);
                        self.ck.inst.set(saved);
                    }
                    SymKind::Proc(pid) => {
                        let target = match self.callees[pid] {
                            Callee::Func(f) => AddrOf::Func(f),
                            Callee::Extern(x) => AddrOf::Extern(x),
                        };
                        st.relocs.push((off, target));
                    }
                    ref k => unreachable!("static initializer symbol {k:?}"),
                }
            }
            ExprKind::Proc(_) => {
                let pid = *self.ck.proc_lits.get(&self.ck.key(e.id.0)).expect("checked procedure literal");
                let target = match self.callees[pid] {
                    Callee::Func(f) => AddrOf::Func(f),
                    Callee::Extern(x) => AddrOf::Extern(x),
                };
                st.relocs.push((off, target));
            }
            ExprKind::Compound { elems, .. } => {
                let elems = self.f.list(elems);
                match self.tt.kind(self.tt.base(t).unwrap_or(t)).clone() {
                    TypeKind::Struct(s) if s.soa.is_some() => self.fill_soa(elems, t, off, st),
                    TypeKind::Struct(s) => {
                        let offs = self.tt.field_offsets(t).expect("checked layout");
                        for &el in elems {
                            let idx = *self.ck.field_elems.get(&self.ck.key(el.0)).expect("checked field") as usize;
                            let ve = match self.f.expr(el).kind {
                                ExprKind::FieldValue { value, .. } => self.f.expr(value),
                                _ => self.f.expr(el),
                            };
                            self.fill(ve, s.fields[idx].ty, off + offs[idx] as u32, st);
                        }
                    }
                    TypeKind::Array { elem, .. } | TypeKind::Simd { elem, .. } | TypeKind::EnumArray { elem, .. } => {
                        let es = self.tt.layout(elem).expect("checked layout").size as u32;
                        for (k, &el) in elems.iter().enumerate() {
                            let (idx, ve) = match self.f.expr(el).kind {
                                ExprKind::FieldValue { value, .. } => {
                                    (*self.ck.field_elems.get(&self.ck.key(el.0)).expect("checked index") as usize, self.f.expr(value))
                                }
                                _ => (k, self.f.expr(el)),
                            };
                            let n = self.ck.field_ranges.get(&self.ck.key(el.0)).copied().unwrap_or(1);
                            for j in 0..n {
                                self.fill(ve, elem, off + (idx as u32 + j) * es, st);
                            }
                        }
                    }
                    k => unreachable!("static compound literal of {k:?}"),
                }
            }
            ref k => unreachable!("static initializer {k:?}"),
        }
    }

    /// An `#soa[N]T{..}` literal (M7.5): each element filled as a `T` into a scratch
    /// buffer, then each of its fields copied to its column, with its relocations.
    fn fill_soa(&mut self, elems: &[ExprId], t: TypeId, off: u32, st: &mut oir::Static) {
        let Some(TypeKind::Struct(s)) = self.tt.base(t).map(|b| self.tt.kind(b).clone()) else { unreachable!() };
        let soa = s.soa.expect("an #soa type");
        let cols = soa.columns(s.fields.len());
        let col_offs = self.tt.field_offsets(t).expect("checked layout");
        let elem_size = self.tt.layout(soa.elem).expect("checked layout").size as u32;
        // Each column's (offset in an element, element size).
        let parts: Vec<(u32, u32)> = match self.tt.kind(self.tt.base(soa.elem).unwrap_or(soa.elem)).clone() {
            TypeKind::Array { elem, .. } => {
                let es = self.tt.layout(elem).expect("checked layout").size as u32;
                (0..cols as u32).map(|k| (k * es, es)).collect()
            }
            TypeKind::Struct(es) => {
                let offs = self.tt.field_offsets(soa.elem).expect("checked layout");
                (0..cols).map(|k| (offs[k] as u32, self.tt.layout(es.fields[k].ty).expect("checked layout").size as u32)).collect()
            }
            k => unreachable!("#soa element {k:?}"),
        };
        for (k, &el) in elems.iter().enumerate() {
            let (idx, ve) = match self.f.expr(el).kind {
                ExprKind::FieldValue { value, .. } => ((*self.ck.field_elems.get(&self.ck.key(el.0)).expect("checked index")), self.f.expr(value)),
                _ => (k as u32, self.f.expr(el)),
            };
            let mut tmp =
                oir::Static { name: String::new(), size: elem_size, align: 1, init: vec![0; elem_size as usize], relocs: Vec::new(), thread_local: false };
            self.fill(ve, soa.elem, 0, &mut tmp);
            let n = self.ck.field_ranges.get(&self.ck.key(el.0)).copied().unwrap_or(1);
            for j in 0..n {
                for (c, &(foff, size)) in parts.iter().enumerate() {
                    let dst = off + col_offs[c] as u32 + (idx + j) * size;
                    st.init[dst as usize..(dst + size) as usize].copy_from_slice(&tmp.init[foff as usize..(foff + size) as usize]);
                    for &(r, target) in &tmp.relocs {
                        if (foff..foff + size).contains(&r) {
                            st.relocs.push((dst + (r - foff), target));
                        }
                    }
                }
            }
        }
    }

    /// Write the tag of variant `vt` into the union of type `t` at `off` (as
    /// `Lower::union_tag` / `variant_tag`).
    fn union_tag(&mut self, t: TypeId, vt: TypeId, off: u32, st: &mut oir::Static) {
        let tb = self.tt.union_tag_bytes(t).expect("checked layout") as usize;
        if tb == 0 {
            return; // a single-pointer union: the pointer is the tag
        }
        let Some(TypeKind::Union(u)) = self.tt.base(t).map(|b| self.tt.kind(b).clone()) else { unreachable!() };
        let max = u.variants.iter().map(|&x| self.tt.layout(x).expect("checked layout").size).max().unwrap_or(0) as usize;
        let i = u.variants.iter().position(|&x| x == vt).or_else(|| u.variants.iter().position(|&x| self.tt.variant_matches(x, vt))).expect("variant") as u64;
        let tag = if u.no_nil { i } else { i + 1 };
        let at = off as usize + max.next_multiple_of(tb);
        st.init[at..at + tb].copy_from_slice(&tag.to_le_bytes()[..tb]);
    }

    fn scalar(&mut self, v: &ConstVal, t: TypeId, off: u32, st: &mut oir::Static) {
        let size = self.tt.layout(t).expect("checked layout").size as usize;
        let at = off as usize;
        // A scalar constant of an array or `#simd` type (M5): the element value in every
        // element.
        if let Some(TypeKind::Array { len, elem } | TypeKind::Simd { len, elem }) = self.tt.base(t).map(|b| self.tt.kind(b).clone())
            && !matches!(v, ConstVal::Str(_))
        {
            let es = self.tt.layout(elem).expect("checked layout").size as u32;
            for k in 0..len as u32 {
                self.scalar(v, elem, off + k * es, st);
            }
            return;
        }
        // An enum or bit_set of a big-endian type (M7): the value's bytes reversed.
        if self.tt.swapped_in_memory(t) {
            let native = match self.tt.kind(self.tt.base(t).unwrap_or(t)) {
                TypeKind::Enum(e) => e.base,
                _ => crate::check::typeinfo::uint_of_size(size as u64),
            };
            self.scalar(v, native, off, st);
            st.init[at..at + size].reverse();
            return;
        }
        // An endian-specific constant (M5): the native bytes, reversed for big-endian.
        if t.is_endian() && !matches!(v, ConstVal::Str(_)) {
            self.scalar(v, t.native(), off, st);
            if matches!(t.core(), crate::types::Core::EndianInt(_, crate::types::Endian::Big) | crate::types::Core::EndianFloat(_, crate::types::Endian::Big)) {
                st.init[at..at + size].reverse();
            }
            return;
        }
        match v {
            ConstVal::Str(s) if matches!(t.core(), Core::String16 | Core::Cstring16) => {
                // An empty `string16` has a null data pointer (upstream).
                if !(s.is_empty() && t.core() == Core::String16) {
                    let id = intern_str16(self.m, self.strings, s);
                    st.relocs.push((off, AddrOf::Data(id, 0)));
                }
                if t.core() == Core::String16 {
                    st.init[at + 8..at + 16].copy_from_slice(&(utf16_units(s).len() as u64).to_le_bytes());
                }
            }
            ConstVal::Str(s) if let Some((align, es)) = byte_slice_layout(&mut *self.tt, t) => {
                if !s.is_empty() {
                    let id = intern_blob(self.m, self.strings, s, align);
                    st.relocs.push((off, AddrOf::Data(id, 0)));
                }
                st.init[at + 8..at + 16].copy_from_slice(&(s.len() as u64 / es).to_le_bytes());
            }
            // A string constant of a `u8`, `u16` or `rune` array type (M7): its elements.
            ConstVal::Str(s)
                if let Some(TypeKind::Array { elem, .. }) = self.tt.base(t).map(|b| self.tt.kind(b).clone())
                    && let Some((_, bytes)) = crate::lower::string_array_elems(s, elem.core()) =>
            {
                st.init[at..at + bytes.len()].copy_from_slice(&bytes);
            }
            ConstVal::Str(s) => {
                // An empty `string` has a null data pointer (upstream).
                if !(s.is_empty() && t.core() == Core::String) {
                    let id = intern_str(self.m, self.strings, s);
                    st.relocs.push((off, AddrOf::Data(id, 0)));
                }
                if t.core() == Core::String {
                    st.init[at + 8..at + 16].copy_from_slice(&(s.len() as u64).to_le_bytes());
                }
            }
            // A bit_set of more than 128 bits (M7.5): its bytes.
            ConstVal::Int(i) if size > 16 => st.init[at..at + size].copy_from_slice(&i.le_bytes(size)),
            _ => {
                let bytes: [u8; 16] = match (v, t.core()) {
                    (ConstVal::Float(f), Core::F32) => {
                        let mut b = [0; 16];
                        b[..4].copy_from_slice(&crate::floatbits::f64_to_f32(f.to_f64()).to_bits().to_le_bytes());
                        b
                    }
                    // `f16` (M5): its binary16 bits.
                    (ConstVal::Float(f), Core::F16) => {
                        let mut b = [0; 16];
                        b[..2].copy_from_slice(&crate::floatbits::f64_to_f16(f.to_f64()).to_le_bytes());
                        b
                    }
                    (ConstVal::Int(i), Core::F16) => {
                        let mut b = [0; 16];
                        b[..2].copy_from_slice(&crate::floatbits::f64_to_f16(i.to_i128().expect("int constant") as f64).to_le_bytes());
                        b
                    }
                    (ConstVal::Float(f), _) => {
                        let mut b = [0; 16];
                        b[..8].copy_from_slice(&f.to_f64().to_bits().to_le_bytes());
                        b
                    }
                    (ConstVal::Int(i), Core::F32) => {
                        let mut b = [0; 16];
                        b[..4].copy_from_slice(&(i.to_i128().expect("int constant") as f32).to_bits().to_le_bytes());
                        b
                    }
                    (ConstVal::Int(i), Core::F64) => {
                        let mut b = [0; 16];
                        b[..8].copy_from_slice(&(i.to_i128().expect("int constant") as f64).to_bits().to_le_bytes());
                        b
                    }
                    // Two's complement modulo 2^128 (u128 constants of 2^127 and more).
                    (ConstVal::Int(i), _) => {
                        i.to_i128().or_else(|| i.sub(&crate::bignum::BigInt::from_i128(1).shl(128)).to_i128()).expect("int constant").to_le_bytes()
                    }
                    (ConstVal::Bool(b), _) => (*b as i128).to_le_bytes(),
                    (ConstVal::Typeid(x), _) => (self.tt.typeid_of(*x) as i128).to_le_bytes(),
                    (ConstVal::Str(_), _) => unreachable!(),
                };
                st.init[at..at + size].copy_from_slice(&bytes[..size]);
            }
        }
    }
}
