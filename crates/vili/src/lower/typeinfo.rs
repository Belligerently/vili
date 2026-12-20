//! `typeid`, `any` and run-time type information (M4; see `check/typeinfo.rs`).

use super::*;

impl<'a> Lower<'a> {
    /// The `any` `{data, id}` for a value of type `t` stored at `data`.
    fn make_any(&mut self, data: ValueId, t: TypeId) -> V {
        let s = self.temp(TypeId::ANY);
        let a = self.slot_addr(s);
        self.store_at(Ty::Ptr, a, 0, data);
        let id = self.tt.typeid_of(t);
        let id = self.iconst(Ty::I64, id);
        self.store_at(Ty::I64, a, 8, id);
        V::M(a)
    }

    /// `e` (of type `from`) converted to `any`.
    pub(super) fn box_any(&mut self, e: &'a Expr, from: TypeId) -> V {
        if self.ck.any_refs.contains(&self.ck.key(e.id.0)) {
            let p = match self.place(e) {
                Place::Var(var) => Some(self.var_addr(var)),
                Place::Mem(p) => Some(p),
                Place::Discard | Place::Map { .. } | Place::Swizzle { .. } | Place::Soa { .. } | Place::BitField { .. } => None,
            };
            if let Some(p) = p {
                return self.make_any(p, from);
            }
        }
        let v = self.val(e);
        self.box_value(v, from)
    }

    /// A value of type `from` converted to `any`, through a temporary copy.
    pub(super) fn box_value(&mut self, v: V, from: TypeId) -> V {
        // In a global's initializer the boxed value lives as long as the program (M5.5).
        if let Some(st) = self.global_literal(from) {
            let p = self.b.ins(InstKind::StaticAddr(st), Ty::Ptr);
            self.store_mem(p, from, v);
            let p = self.b.ins(InstKind::StaticAddr(st), Ty::Ptr);
            return self.make_any(p, from);
        }
        let s = self.temp(from);
        let p = self.slot_addr(s);
        self.store_mem(p, from, v);
        let p = self.slot_addr(s);
        self.make_any(p, from)
    }
}

use crate::check::typeinfo::{TiEntry, bit_set_int, uint_of_size};
use crate::types::table::CallConv as TyCallConv;

/// A constant record being built.
struct Rec {
    init: Vec<u8>,
    relocs: Vec<(u32, AddrOf)>,
}

impl Rec {
    fn new(size: u64) -> Rec {
        Rec { init: vec![0; size as usize], relocs: Vec::new() }
    }
    fn put(&mut self, off: u64, n: u64, v: u64) {
        let o = off as usize;
        self.init[o..o + n as usize].copy_from_slice(&v.to_le_bytes()[..n as usize]);
    }
    fn addr(&mut self, off: u64, a: AddrOf) {
        self.relocs.push((off as u32, a));
    }
}

/// Allocates the (still empty) record of each type information entry, the invalid type's
/// record and the table, and points `runtime.type_table` at the table (upstream
/// `lb_setup_type_info_data`).
pub(super) fn alloc_records(ck: &Checked, tt: &mut TypeTable, m: &mut oir::Module, helpers: &mut Helpers, globals: &[Var]) {
    let Some(r) = &ck.rtti else { return };
    let new = |m: &mut oir::Module, name: String, init: Vec<u8>, relocs: Vec<(u32, AddrOf)>| {
        m.statics.push(oir::Static { name, size: init.len().max(1) as u32, align: 8, init, relocs, thread_local: false });
        StaticId(m.statics.len() as u32 - 1)
    };
    let mut by_index = Vec::with_capacity(r.entries.len());
    for (i, &(en, _)) in r.entries.iter().enumerate() {
        let s = new(m, format!("vili.type_info.{i}"), Vec::new(), Vec::new());
        helpers.ti_records.insert(en, s);
        by_index.push(s);
    }
    for &(en, i) in &r.aliases {
        helpers.ti_records.insert(en, by_index[i]);
    }
    let ti_size = tt.size_of(r.rec["Type_Info"]).expect("checked layout");
    let invalid = new(m, "vili.type_info.invalid".into(), vec![0; ti_size as usize], Vec::new());
    helpers.ti_invalid = Some(invalid);
    let mut relocs = vec![(0, AddrOf::Static(invalid, 0))];
    for (k, &e) in r.slots.iter().enumerate().skip(1) {
        if e != 0 {
            relocs.push(((k * 8) as u32, AddrOf::Static(helpers.ti_records[&r.entries[e as usize - 1].0], 0)));
        }
    }
    let table = new(m, "vili.type_table".into(), vec![0; r.slots.len() * 8], relocs);
    if let Some(g) = r.table_global
        && let Var::Static(s) = globals[g]
    {
        let st = &mut m.statics[s.index()];
        st.init = vec![0; 16];
        st.init[8..16].copy_from_slice(&(r.slots.len() as u64).to_le_bytes());
        st.relocs = vec![(0, AddrOf::Static(table, 0))];
    }
}

impl<'a> Lower<'a> {
    /// `type_info_of(x)`: the record of a constant type, else `runtime.__type_info_of(id)`.
    pub(super) fn type_info_of(&mut self, e: &'a Expr, x: &'a Expr) -> V {
        if let Some(&t) = self.ck.type_info_consts.get(&self.ck.key(e.id.0)) {
            let s = self.helpers.ti_records[&TiEntry::Type(t)];
            return V::S(self.b.ins(InstKind::StaticAddr(s), Ty::Ptr));
        }
        let id = self.val_as(x, TypeId::TYPEID);
        self.runtime_call("__type_info_of", vec![id])[0].0
    }

    /// The offset of field `name` of runtime struct `rec`.
    fn fld(&mut self, rec: TypeId, name: &str) -> u64 {
        let sym = self.tt.names.lookup(name).expect("runtime field name");
        let Some(TypeKind::Struct(st)) = self.base_kind(rec) else { unreachable!("runtime record") };
        let i = st.fields.iter().position(|f| f.name == sym).unwrap_or_else(|| panic!("runtime field '{name}'"));
        self.tt.field_offsets(rec).expect("checked layout")[i]
    }

    fn ti_addr(&self, rec: &mut Rec, off: u64, en: TiEntry) {
        if let Some(&s) = self.helpers.ti_records.get(&en) {
            rec.addr(off, AddrOf::Static(s, 0));
        }
    }

    fn str_at(&mut self, rec: &mut Rec, off: u64, s: &[u8]) {
        if s.is_empty() {
            return;
        }
        let id = intern_str(self.m, self.strings, s);
        rec.addr(off, AddrOf::Data(id, 0));
        rec.put(off + 8, 8, s.len() as u64);
    }

    /// A slice field at `off` over a new constant array.
    fn array_at(&mut self, rec: &mut Rec, off: u64, what: &str, arr: Rec, len: usize) -> Option<StaticId> {
        if len == 0 {
            return None;
        }
        let s = self.new_static(what, arr.init, arr.relocs);
        rec.addr(off, AddrOf::Static(s, 0));
        rec.put(off + 8, 8, len as u64);
        Some(s)
    }

    /// Fills every type information record (upstream `lb_setup_type_info_data_giant_array`).
    pub(super) fn fill_records(&mut self) {
        let ck: &'a Checked = self.ck;
        let r = ck.rtti.as_ref().expect("type information");
        for &(en, id) in &r.entries {
            let rec = self.record(en, id);
            let s = self.helpers.ti_records[&en];
            let st = &mut self.m.statics[s.index()];
            st.size = rec.init.len().max(1) as u32;
            st.init = rec.init;
            st.relocs = rec.relocs;
        }
    }

    fn record(&mut self, en: TiEntry, id: u64) -> Rec {
        let ck: &'a Checked = self.ck;
        let r = ck.rtti.as_ref().expect("type information");
        let (name, size, align, flags) = match en {
            TiEntry::Type(t) => {
                let name = record_name(self.tt, t);
                let (size, align) = (self.size(t) as u64, self.align(t) as u64);
                let mut flags = 0;
                if self.tt.comparable(t) {
                    flags |= 1;
                }
                if self.tt.simple_compare(t) {
                    flags |= 3;
                }
                (name, size, align, flags)
            }
            TiEntry::Params { proc, results } => {
                let tys = params_types(self.tt, proc, results);
                let (mut size, mut align) = (0u64, 1u64);
                for &t in &tys {
                    let (s, a) = (self.size(t) as u64, self.align(t) as u64);
                    size = size.next_multiple_of(a) + s;
                    align = align.max(a);
                }
                let flags = if tys.len() == 1 && self.tt.simple_compare(tys[0]) { 3 } else { 0 };
                ("Type_Info_Parameters", size.next_multiple_of(align), align, flags)
            }
        };
        let rt = r.rec[name];
        let mut rec = Rec::new(self.size(rt) as u64);
        // The header (`using header: Type_Info` at offset 0).
        let ti = r.rec["Type_Info"];
        let (o_size, o_align, o_flags, o_id, o_var) =
            (self.fld(ti, "size"), self.fld(ti, "align"), self.fld(ti, "type_flags"), self.fld(ti, "id"), self.fld(ti, "variant"));
        rec.put(o_size, 8, size);
        rec.put(o_align, 8, align);
        rec.put(o_flags, 4, flags);
        rec.put(o_id, 8, id);
        let vt = {
            let Some(TypeKind::Struct(st)) = self.base_kind(ti) else { unreachable!() };
            let sym = self.tt.names.lookup("variant").unwrap();
            st.fields.iter().find(|f| f.name == sym).unwrap().ty
        };
        let Some(TypeKind::Union(u)) = self.base_kind(vt) else { unreachable!("Type_Info.variant") };
        let want = self.tt.pointer(rt);
        let tag = u.variants.iter().position(|&v| v == want).expect("record variant") as u64 + 1;
        let (tag_off, _) = self.union_tag(vt).expect("tagged variant union");
        let tag_bytes = self.tt.union_tag_bytes(vt).expect("checked layout");
        rec.addr(o_var, AddrOf::Static(self.helpers.ti_records[&en], 0));
        rec.put(o_var + tag_off as u64, tag_bytes, tag);
        let f = |l: &mut Self, n: &str| l.fld(rt, n);
        let t = match en {
            TiEntry::Type(t) => t,
            TiEntry::Params { proc, results } => {
                let tys = params_types(self.tt, proc, results);
                let names = params_names(self.tt, proc, results);
                let mut types = Rec::new(tys.len() as u64 * 8);
                let mut nm = Rec::new(tys.len() as u64 * 16);
                for (i, &pt) in tys.iter().enumerate() {
                    self.ti_addr(&mut types, i as u64 * 8, TiEntry::Type(pt));
                    self.str_at(&mut nm, i as u64 * 16, names[i].as_bytes());
                }
                let (ot, on) = (f(self, "types"), f(self, "names"));
                self.array_at(&mut rec, ot, "type_info_types", types, tys.len());
                self.array_at(&mut rec, on, "type_info_names", nm, tys.len());
                return rec;
            }
        };
        let b = self.tt.base(t).unwrap_or(t);
        match self.tt.kind(t).clone() {
            TypeKind::Named { name: tname, base, .. } => {
                let (on, ob, op, ol) = (f(self, "name"), f(self, "base"), f(self, "pkg"), f(self, "loc"));
                self.str_at(&mut rec, on, tname.as_bytes());
                if let Some(base) = base {
                    self.ti_addr(&mut rec, ob, TiEntry::Type(base));
                }
                if let Some(d) = ck.named_decls.get(&t) {
                    self.str_at(&mut rec, op, d.pkg.as_bytes());
                }
                if let Some(loc) = r.locs.get(&t) {
                    let lt = loc.ty;
                    let mut l = Rec::new(self.size(lt) as u64);
                    let (fp, ln, co, pr) = (self.fld(lt, "file_path"), self.fld(lt, "line"), self.fld(lt, "column"), self.fld(lt, "procedure"));
                    self.str_at(&mut l, fp, loc.file_path.as_bytes());
                    l.put(ln, 4, loc.line as u32 as u64);
                    l.put(co, 4, loc.column as u32 as u64);
                    self.str_at(&mut l, pr, loc.procedure.as_bytes());
                    let s = self.new_static("type_info_loc", l.init, l.relocs);
                    rec.addr(ol, AddrOf::Static(s, 0));
                }
            }
            TypeKind::Predeclared => match t.core() {
                Core::Int(i) if i != IntTy::Rune => {
                    let o = f(self, "signed");
                    rec.put(o, 1, i.signed() as u64);
                }
                // `endianness`: `.Little` = 1, `.Big` = 2 (M5).
                Core::EndianInt(i, e) => {
                    let (os, oe) = (f(self, "signed"), f(self, "endianness"));
                    rec.put(os, 1, i.signed() as u64);
                    rec.put(oe, 1, if e == crate::types::Endian::Little { 1 } else { 2 });
                }
                Core::EndianFloat(_, e) => {
                    let oe = f(self, "endianness");
                    rec.put(oe, 1, if e == crate::types::Endian::Little { 1 } else { 2 });
                }
                Core::String | Core::Cstring | Core::String16 | Core::Cstring16 => {
                    let (oc, oe) = (f(self, "is_cstring"), f(self, "encoding"));
                    rec.put(oc, 1, matches!(t.core(), Core::Cstring | Core::Cstring16) as u64);
                    rec.put(oe, 1, matches!(t.core(), Core::String16 | Core::Cstring16) as u64);
                }
                _ => {}
            },
            TypeKind::Pointer(e) | TypeKind::MultiPointer(e) => {
                let o = f(self, "elem");
                self.ti_addr(&mut rec, o, TiEntry::Type(e));
            }
            TypeKind::Array { len, elem } | TypeKind::Simd { len, elem } => {
                let (oe, os, oc) = (f(self, "elem"), f(self, "elem_size"), f(self, "count"));
                self.ti_addr(&mut rec, oe, TiEntry::Type(elem));
                rec.put(os, 8, self.size(elem) as u64);
                rec.put(oc, 8, len);
            }
            TypeKind::EnumArray { elem, index, min, len, sparse } => {
                let (oe, oi, os, oc) = (f(self, "elem"), f(self, "index"), f(self, "elem_size"), f(self, "count"));
                let (omin, omax, osp) = (f(self, "min_value"), f(self, "max_value"), f(self, "is_sparse"));
                self.ti_addr(&mut rec, oe, TiEntry::Type(elem));
                self.ti_addr(&mut rec, oi, TiEntry::Type(index));
                rec.put(os, 8, self.size(elem) as u64);
                rec.put(oc, 8, len);
                rec.put(omin, 8, min as i64 as u64);
                rec.put(omax, 8, (min + len as i128 - 1).max(min) as i64 as u64);
                rec.put(osp, 1, sparse as u64);
            }
            // Upstream `lb_setup_type_info_data`: elem, elem_size, capacity, len_offset.
            TypeKind::FixedDynArray { cap, elem } => {
                let (oe, os, oc, ol) = (f(self, "elem"), f(self, "elem_size"), f(self, "capacity"), f(self, "len_offset"));
                self.ti_addr(&mut rec, oe, TiEntry::Type(elem));
                rec.put(os, 8, self.size(elem) as u64);
                rec.put(oc, 8, cap);
                let len_at = self.tt.fixed_dyn_len_offset(cap, elem).expect("laid out by the checker");
                rec.put(ol, 8, len_at);
            }
            TypeKind::Slice(elem) | TypeKind::DynArray(elem) => {
                let (oe, os) = (f(self, "elem"), f(self, "elem_size"));
                self.ti_addr(&mut rec, oe, TiEntry::Type(elem));
                rec.put(os, 8, self.size(elem) as u64);
            }
            TypeKind::Proc(p) => {
                let (opa, ore, ov, oc) = (f(self, "params"), f(self, "results"), f(self, "variadic"), f(self, "convention"));
                self.ti_addr(&mut rec, opa, TiEntry::Params { proc: t, results: false });
                self.ti_addr(&mut rec, ore, TiEntry::Params { proc: t, results: true });
                let odin_variadic = self.tt.proc_names(t).is_some_and(|n| n.variadic.is_some());
                rec.put(ov, 1, (p.variadic || odin_variadic) as u64);
                let cc = match p.cc {
                    TyCallConv::Odin => 1,
                    TyCallConv::Contextless => 2,
                    TyCallConv::C => 3,
                };
                rec.put(oc, 1, cc);
            }
            TypeKind::Struct(st) => {
                let n = st.fields.len();
                let offs = self.tt.field_offsets(t).expect("checked layout");
                let (mut types, mut names, mut offsets, mut fflags, mut tags) =
                    (Rec::new(n as u64 * 8), Rec::new(n as u64 * 16), Rec::new(n as u64 * 8), Rec::new(n as u64), Rec::new(n as u64 * 16));
                for (i, fl) in st.fields.iter().enumerate() {
                    let i8 = i as u64;
                    self.ti_addr(&mut types, i8 * 8, TiEntry::Type(fl.ty));
                    let name = self.tt.names.get(fl.name).to_string();
                    {
                        self.str_at(&mut names, i8 * 16, name.as_bytes());
                    }
                    offsets.put(i8 * 8, 8, if st.raw_union { 0 } else { offs[i] });
                    fflags.put(i8, 1, fl.using as u64);
                    if let Some(tag) = &fl.tag {
                        self.str_at(&mut tags, i8 * 16, tag.as_bytes());
                    }
                }
                let ofs: Vec<u64> = ["types", "names", "offsets", "field_flags", "tags"].iter().map(|n| f(self, n)).collect();
                if n > 0 {
                    for (k, arr) in [types, names, offsets, fflags, tags].into_iter().enumerate() {
                        let s = self.new_static("type_info_fields", arr.init, arr.relocs);
                        rec.addr(ofs[k], AddrOf::Static(s, 0));
                    }
                }
                let (oc, ofl, oeq) = (f(self, "field_count"), f(self, "flags"), f(self, "equal"));
                rec.put(oc, 4, n as u64);
                let fl = st.packed as u64 | (st.raw_union as u64) << 1 | (st.all_or_none as u64) << 2 | ((st.align != 0) as u64) << 3;
                rec.put(ofl, 1, fl);
                if self.tt.comparable(t) && !self.tt.simple_compare(t) {
                    let h = self.helper(Helper::Equal(b));
                    rec.addr(oeq, AddrOf::Func(h));
                }
                // `soa_kind`, `soa_len` and `soa_base_type` of an `#soa` array (M7).
                if let Some(soa) = st.soa {
                    let (ok, ol, ob) = (f(self, "soa_kind"), f(self, "soa_len"), f(self, "soa_base_type"));
                    rec.put(ok, 1, soa.kind as u64);
                    rec.put(ol, 4, soa.count);
                    self.ti_addr(&mut rec, ob, TiEntry::Type(soa.elem));
                }
            }
            TypeKind::Union(u) => {
                let n = u.variants.len();
                let mut types = Rec::new(n as u64 * 8);
                for (i, &v) in u.variants.iter().enumerate() {
                    self.ti_addr(&mut types, i as u64 * 8, TiEntry::Type(v));
                }
                let ov = f(self, "variants");
                self.array_at(&mut rec, ov, "type_info_variants", types, n);
                let (oto, ott, oeq, oca, onn, osn) =
                    (f(self, "tag_offset"), f(self, "tag_type"), f(self, "equal"), f(self, "custom_align"), f(self, "no_nil"), f(self, "shared_nil"));
                if let Some((off, _)) = self.union_tag(t) {
                    let tb = self.tt.union_tag_bytes(t).expect("checked layout");
                    rec.put(oto, 8, off as u64);
                    self.ti_addr(&mut rec, ott, TiEntry::Type(uint_of_size(tb)));
                }
                if self.tt.comparable(t) && !self.tt.simple_compare(t) {
                    let h = self.helper(Helper::Equal(b));
                    rec.addr(oeq, AddrOf::Func(h));
                }
                rec.put(oca, 1, (u.align != 0) as u64);
                rec.put(onn, 1, u.no_nil as u64);
                rec.put(osn, 1, u.shared_nil as u64);
            }
            TypeKind::Enum(en) => {
                let (ob, on, ov) = (f(self, "base"), f(self, "names"), f(self, "values"));
                self.ti_addr(&mut rec, ob, TiEntry::Type(en.declared));
                let n = en.fields.len();
                let mut names = Rec::new(n as u64 * 16);
                let mut values = Rec::new(n as u64 * 8);
                for (i, &(s, v)) in en.fields.iter().enumerate() {
                    let name = self.tt.names.get(s).to_string();
                    self.str_at(&mut names, i as u64 * 16, name.as_bytes());
                    values.put(i as u64 * 8, 8, v as i64 as u64);
                }
                self.array_at(&mut rec, on, "type_info_enum_names", names, n);
                self.array_at(&mut rec, ov, "type_info_enum_values", values, n);
            }
            TypeKind::Map { key, value } => {
                let (ok, ov, om) = (f(self, "key"), f(self, "value"), f(self, "map_info"));
                self.ti_addr(&mut rec, ok, TiEntry::Type(key));
                self.ti_addr(&mut rec, ov, TiEntry::Type(value));
                let s = self.map_info_static(t);
                rec.addr(om, AddrOf::Static(s, 0));
            }
            // Upstream `lb_setup_type_info_data` (M7): backing type, then per field its name,
            // type, bit size, bit offset and tag.
            TypeKind::BitField(bf) => {
                let n = bf.fields.len();
                let (mut names, mut types, mut sizes, mut offsets, mut tags) =
                    (Rec::new(n as u64 * 16), Rec::new(n as u64 * 8), Rec::new(n as u64 * 8), Rec::new(n as u64 * 8), Rec::new(n as u64 * 16));
                for (i, fl) in bf.fields.iter().enumerate() {
                    let i8 = i as u64;
                    let name = self.tt.names.get(fl.name).to_string();
                    self.str_at(&mut names, i8 * 16, name.as_bytes());
                    self.ti_addr(&mut types, i8 * 8, TiEntry::Type(fl.ty));
                    sizes.put(i8 * 8, 8, fl.bits as u64);
                    offsets.put(i8 * 8, 8, fl.offset as u64);
                    if let Some(tag) = &fl.tag {
                        self.str_at(&mut tags, i8 * 16, tag.as_bytes());
                    }
                }
                let ob = f(self, "backing_type");
                self.ti_addr(&mut rec, ob, TiEntry::Type(bf.backing));
                if n > 0 {
                    for (name, arr) in [("names", names), ("types", types), ("bit_sizes", sizes), ("bit_offsets", offsets), ("tags", tags)] {
                        let o = f(self, name);
                        let s = self.new_static("type_info_fields", arr.init, arr.relocs);
                        rec.addr(o, AddrOf::Static(s, 0));
                    }
                }
                let oc = f(self, "field_count");
                rec.put(oc, 8, n as u64);
            }
            TypeKind::BitSet { elem, lo, hi, underlying } => {
                let (oe, ou, ox, ol, oh) = (f(self, "elem"), f(self, "underlying"), f(self, "explicit_underlying"), f(self, "lower"), f(self, "upper"));
                self.ti_addr(&mut rec, oe, TiEntry::Type(elem));
                let ut = bit_set_int(self.tt, t);
                self.ti_addr(&mut rec, ou, TiEntry::Type(ut));
                rec.put(ox, 1, underlying.is_some() as u64);
                rec.put(ol, 8, lo as u64);
                rec.put(oh, 8, hi as u64);
            }
        }
        rec
    }
}

/// The runtime record type of `t` (upstream `lb_type_info_record_type`).
fn record_name(tt: &TypeTable, t: TypeId) -> &'static str {
    match tt.kind(t) {
        TypeKind::Named { .. } => "Type_Info_Named",
        TypeKind::Predeclared => match t.core() {
            Core::Int(IntTy::Rune) => "Type_Info_Rune",
            Core::Int(_) => "Type_Info_Integer",
            Core::EndianInt(..) => "Type_Info_Integer",
            Core::F16 | Core::F32 | Core::F64 | Core::EndianFloat(..) => "Type_Info_Float",
            Core::Complex(_) => "Type_Info_Complex",
            Core::Quaternion(_) => "Type_Info_Quaternion",
            Core::String | Core::Cstring | Core::String16 | Core::Cstring16 => "Type_Info_String",
            Core::Bool | Core::B8 | Core::B16 | Core::B32 | Core::B64 => "Type_Info_Boolean",
            Core::Rawptr => "Type_Info_Pointer",
            Core::Any => "Type_Info_Any",
            Core::Typeid => "Type_Info_Type_Id",
            c => unreachable!("type information of {c:?}"),
        },
        TypeKind::Pointer(_) => "Type_Info_Pointer",
        TypeKind::MultiPointer(_) => "Type_Info_Multi_Pointer",
        TypeKind::Array { .. } => "Type_Info_Array",
        TypeKind::Slice(_) => "Type_Info_Slice",
        TypeKind::DynArray(_) => "Type_Info_Dynamic_Array",
        TypeKind::FixedDynArray { .. } => "Type_Info_Fixed_Capacity_Dynamic_Array",
        TypeKind::Struct(_) => "Type_Info_Struct",
        TypeKind::Union(_) => "Type_Info_Union",
        TypeKind::Enum(_) => "Type_Info_Enum",
        TypeKind::BitSet { .. } => "Type_Info_Bit_Set",
        TypeKind::BitField(_) => "Type_Info_Bit_Field",
        TypeKind::Proc(_) => "Type_Info_Procedure",
        TypeKind::Map { .. } => "Type_Info_Map",
        TypeKind::Simd { .. } => "Type_Info_Simd_Vector",
        TypeKind::EnumArray { .. } => "Type_Info_Enumerated_Array",
    }
}

/// The types of a procedure's parameters (`#c_vararg` included, as `[]any`) or results.
fn params_types(tt: &mut TypeTable, proc: TypeId, results: bool) -> Vec<TypeId> {
    let b = tt.base(proc).unwrap_or(proc);
    let TypeKind::Proc(p) = tt.kind(b).clone() else { unreachable!() };
    if results {
        return p.results.to_vec();
    }
    let mut v = p.params.to_vec();
    if p.variadic {
        v.push(tt.slice(TypeId::ANY));
    }
    v
}

fn params_names(tt: &TypeTable, proc: TypeId, results: bool) -> Vec<String> {
    let names = tt.proc_names(proc);
    let n = params_types_len(tt, proc, results);
    (0..n)
        .map(|i| {
            let Some(pn) = names else { return String::new() };
            if results {
                pn.results.get(i).map(|s| s.to_string()).unwrap_or_default()
            } else if i < pn.params.len() {
                pn.params[i].to_string()
            } else {
                pn.c_vararg.as_deref().unwrap_or("args").to_string()
            }
        })
        .collect()
}

fn params_types_len(tt: &TypeTable, proc: TypeId, results: bool) -> usize {
    let b = tt.base(proc).unwrap_or(proc);
    let TypeKind::Proc(p) = tt.kind(b) else { unreachable!() };
    if results { p.results.len() } else { p.params.len() + p.variadic as usize }
}
