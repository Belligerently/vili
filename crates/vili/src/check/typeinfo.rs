//! `typeid`, `any` and type information (M4).
//!
//! The checker records the types whose run-time type information the program needs
//! (upstream `add_type_info_type`); the lowering emits their `runtime.Type_Info` records and
//! the `runtime.type_table` hash table (`lower/typeinfo.rs`).

use super::*;
use crate::types::TypeKind;

impl<'a> Checker<'a> {
    /// Record that `t` needs run-time type information.
    pub(super) fn need_type_info(&mut self, t: TypeId) {
        if t.is_untyped() || t == TypeId::INVALID {
            return;
        }
        self.out.type_info_types.insert(t);
    }

    /// The (implicit) conversion of `e` to `any`: an addressable operand is referred to
    /// in place, anything else is copied to a temporary (upstream
    /// `lb_address_from_load_or_generate_local`).
    pub(super) fn convert_to_any(&mut self, e: &Expr, op: &Operand) -> PResult<()> {
        if op.ty == TypeId::UNTYPED_NIL {
            return Ok(()); // the nil `any`
        }
        let src = if op.ty.is_untyped() {
            let dt = self.default_type_of(e, op)?;
            self.convert(e, op, dt, "conversion to 'any'")?;
            dt
        } else {
            self.default_type_of(e, op)?;
            op.ty
        };
        self.need_type_info(src);
        if op.addr {
            let inner = strip_parens(self.file, e);
            self.note_addr_taken(inner);
            self.out.any_refs.insert(self.out.key(e.id.0));
        }
        Ok(())
    }
}

/// Where a named type is declared.
#[derive(Clone, Debug)]
pub struct NamedDecl {
    pub pkg: Box<str>,
    /// Source offset of its name.
    pub lo: u32,
    /// The enclosing procedure's name (empty at package scope).
    pub procedure: Box<str>,
}

/// An entry of `runtime.type_table`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TiEntry {
    Type(TypeId),
    /// The parameters (or results) of a procedure type (upstream: a tuple type).
    Params {
        proc: TypeId,
        results: bool,
    },
}

/// The run-time type information the program needs (upstream `type_info_types` and
/// `type_info_types_hash_map`).
#[derive(Clone, Debug)]
pub struct Rtti {
    /// Unique entries with their typeids, ordered by typeid.
    pub entries: Vec<(TiEntry, u64)>,
    /// The hash table: per slot, 1 + an index into `entries`, or 0 (empty). Slot 0 holds
    /// the invalid type's record (returned for unknown typeids).
    pub slots: Vec<u32>,
    /// Runtime types the records use, by name (`Type_Info`, `Type_Info_Struct`, ...).
    pub rec: FxHashMap<&'static str, TypeId>,
    /// `runtime.type_table`'s global index.
    pub table_global: Option<usize>,
    /// The declaration of each named type (`Type_Info_Named.loc`).
    pub locs: FxHashMap<TypeId, Location>,
    /// Entries left out of `entries` because another has the same typeid, with the index of
    /// that one: their records are its record (M5.5, audit A-07: a procedure's results
    /// tuple with the same typeid as another's parameters was left without a record, so its
    /// type information said it had no results).
    pub aliases: Vec<(TiEntry, usize)>,
}

/// The runtime types the type information records are built from.
pub const RECORD_TYPES: &[&str] = &[
    "Type_Info",
    "Type_Info_Named",
    "Type_Info_Integer",
    "Type_Info_Rune",
    "Type_Info_Float",
    "Type_Info_String",
    "Type_Info_Boolean",
    "Type_Info_Any",
    "Type_Info_Type_Id",
    "Type_Info_Pointer",
    "Type_Info_Multi_Pointer",
    "Type_Info_Soa_Pointer",
    "Type_Info_Procedure",
    "Type_Info_Array",
    "Type_Info_Dynamic_Array",
    "Type_Info_Slice",
    "Type_Info_Parameters",
    "Type_Info_Struct",
    "Type_Info_Union",
    "Type_Info_Enum",
    "Type_Info_Map",
    "Type_Info_Bit_Set",
    "Type_Info_Simd_Vector",
    // M5.
    "Type_Info_Complex",
    "Type_Info_Quaternion",
    "Type_Info_Enumerated_Array",
    // M7.
    "Type_Info_Fixed_Capacity_Dynamic_Array",
    "Type_Info_Bit_Field",
    "Source_Code_Location",
    "Allocator",
    "Map_Info",
];

impl<'a> Checker<'a> {
    /// With the runtime: the closure of the types needing type information (upstream
    /// `add_type_info_type_internal`, from every basic type and each recorded type) and
    /// the layout of `runtime.type_table`.
    pub(super) fn finish_type_info(&mut self) -> PResult<()> {
        let Some(rt) = self.prog.runtime else { return Ok(()) };
        let sp = Span::default();
        let mut rec = FxHashMap::default();
        for &name in RECORD_TYPES {
            rec.insert(name, self.runtime_type(name, sp)?);
        }
        let table_sym = self.runtime_sym("type_table", sp)?;
        let table_global = match self.out.syms[table_sym].kind {
            SymKind::Var { storage: Storage::Global(g), .. } => Some(g),
            _ => None,
        };
        let _ = rt;
        // Roots: the types that checked declarations recorded. Upstream gathers the
        // `type_info_deps` of the declarations in the minimum dependency set
        // (`add_dependency_to_set`). It also records every basic type, but on the builtin
        // context, whose declaration is never in that set, so they are not roots either. Vili
        // checks (and emits) only reached library procedures, but every user procedure, so an
        // unreachable user procedure's types are kept, as its code is.
        let mut work: Vec<TypeId> = self.out.type_info_types.iter().copied().collect();
        work.sort();
        let ti_ptr = self.out.tt.pointer(rec["Type_Info"]);
        let mut seen: FxHashSet<TypeId> = FxHashSet::default();
        let mut entries: Vec<TiEntry> = Vec::new();
        let any_slice = self.out.tt.slice(TypeId::ANY);
        while let Some(t) = work.pop() {
            if !seen.insert(t) {
                continue;
            }
            entries.push(TiEntry::Type(t));
            let u8p = self.out.tt.pointer(TypeId::int(IntTy::U8));
            let int = TypeId::int(IntTy::Int);
            match self.out.tt.kind(t).clone() {
                TypeKind::Predeclared => match t {
                    TypeId::STRING => work.extend([u8p, int]),
                    TypeId::CSTRING => work.push(u8p),
                    TypeId::ANY => work.extend([ti_ptr, TypeId::RAWPTR]),
                    _ => {}
                },
                TypeKind::Named { base, .. } => work.extend(base),
                TypeKind::Pointer(e) | TypeKind::MultiPointer(e) | TypeKind::SoaPointer(e) => work.push(e),
                TypeKind::Array { elem, .. } | TypeKind::Slice(elem) => {
                    let p = self.out.tt.pointer(elem);
                    work.extend([elem, p, int]);
                }
                TypeKind::EnumArray { elem, index, .. } => work.extend([elem, index]),
                // Upstream `add_min_dep_type_info`: the element, a pointer to it, the inline
                // `[cap]elem` and `int`.
                TypeKind::FixedDynArray { cap, elem } => {
                    let (p, a) = (self.out.tt.pointer(elem), self.out.tt.array(cap, elem));
                    work.extend([elem, p, a, int]);
                }
                TypeKind::DynArray(elem) => {
                    let p = self.out.tt.pointer(elem);
                    work.extend([elem, p, int, rec["Allocator"]]);
                }
                TypeKind::Struct(st) => {
                    work.extend(st.fields.iter().map(|f| f.ty));
                    // An `#soa` array's `soa_base_type` (M7).
                    work.extend(st.soa.map(|s| s.elem));
                }
                TypeKind::Union(u) => {
                    match self.out.tt.union_tag_bytes(t) {
                        Ok(n) if n > 0 => work.push(uint_of_size(n)),
                        _ => work.push(ti_ptr),
                    }
                    work.extend(u.variants.iter().copied());
                }
                TypeKind::Enum(en) => work.push(en.declared),
                // Upstream `add_min_dep_type_info` (M7).
                TypeKind::BitField(bf) => {
                    work.push(bf.backing);
                    work.extend(bf.fields.iter().map(|f| f.ty));
                }
                TypeKind::BitSet { elem, .. } => {
                    work.push(elem);
                    work.push(bit_set_int(&mut self.out.tt, t));
                }
                TypeKind::Proc(p) => {
                    for results in [false, true] {
                        let n = if results { p.results.len() } else { p.params.len() + p.variadic as usize };
                        if n > 0 {
                            entries.push(TiEntry::Params { proc: t, results });
                        }
                    }
                    work.extend(p.params.iter().chain(p.results.iter()).copied());
                    if p.variadic {
                        work.push(any_slice);
                    }
                }
                TypeKind::Map { key, value } => work.extend([key, value, TypeId::int(IntTy::Uintptr), rec["Allocator"]]),
                TypeKind::Simd { elem, .. } => work.push(elem),
            }
        }
        // Unique by typeid, ordered by typeid, then placed by linear probing from the home
        // index (upstream `type_info_table_home_index`), never in slot 0.
        let mut hashed: Vec<(TiEntry, u64)> = entries
            .into_iter()
            .map(|en| {
                let id = match en {
                    TiEntry::Type(t) => self.out.tt.typeid_of(t),
                    TiEntry::Params { proc, results } => self.out.tt.params_typeid(proc, results),
                };
                (en, id)
            })
            .collect();
        hashed.sort_by_key(|&(_, id)| id);
        let all = hashed.clone();
        hashed.dedup_by_key(|&mut (_, id)| id);
        let aliases: Vec<(TiEntry, usize)> = all
            .into_iter()
            .filter_map(|(en, id)| {
                let i = hashed.binary_search_by_key(&id, |&(_, h)| h).expect("kept entry");
                (hashed[i].0 != en).then_some((en, i))
            })
            .collect();
        let n = hashed.len() * 2 + 1;
        let mut slots = vec![0u32; n];
        for (i, &(_, id)) in hashed.iter().enumerate() {
            let mut k = (((id << 1) as u128 * n as u128) >> 64) as usize;
            while k == 0 || slots[k] != 0 {
                k = (k + 1) % n;
            }
            slots[k] = i as u32 + 1;
        }
        // A map's record points at its `Map_Info`, whose hasher calls the runtime.
        for &(en, _) in &hashed {
            if let TiEntry::Type(t) = en
                && let TypeKind::Map { key, .. } = self.out.tt.kind(t).clone()
            {
                self.need_key(key, sp)?;
            }
        }
        let mut locs = FxHashMap::default();
        for &(en, _) in &hashed {
            if let TiEntry::Type(t) = en
                && let Some(d) = self.out.named_decls.get(&t).cloned()
            {
                let fi = self.file.file_of(d.lo);
                let (line, column) = self.line_col_of(d.lo);
                let loc = Location {
                    file_path: self.file_path(fi),
                    line: line as i32,
                    column: column as i32,
                    procedure: d.procedure.to_string(),
                    ty: rec["Source_Code_Location"],
                };
                locs.insert(t, loc);
            }
        }
        self.out.rtti = Some(Rtti { entries: hashed, slots, rec, table_global, locs, aliases });
        Ok(())
    }
}

/// The unsigned integer type of `n` bytes.
pub fn uint_of_size(n: u64) -> TypeId {
    TypeId::int(match n {
        1 => IntTy::U8,
        2 => IntTy::U16,
        4 => IntTy::U32,
        8 => IntTy::U64,
        _ => IntTy::U128,
    })
}

/// Upstream `bit_set_to_int`: a bit_set's underlying integer type.
pub fn bit_set_int(tt: &mut crate::types::TypeTable, t: TypeId) -> TypeId {
    let b = tt.base(t).unwrap_or(t);
    if let TypeKind::BitSet { underlying: Some(u), .. } = tt.kind(b) {
        return *u;
    }
    let n = tt.size_of(t).unwrap_or(8);
    uint_of_size(n)
}
