//! Maps (M4). They are lowered the way the official compiler's `-dynamic-map-calls` mode
//! lowers them (dev-2026-12): a lookup calls `runtime.__dynamic_map_get` and an insertion
//! `runtime.__dynamic_map_set`, each given the key's hash and a constant `runtime.Map_Info`
//! (the key and value cell layouts, the key's hasher and equality procedures). Upstream's
//! default instead generates a lookup and an insertion procedure for each map type
//! (`lb_map_get_proc_for_type`/`lb_map_set_proc_for_type`), which inline the same probing;
//! the observable behaviour is the same (checked by `tests/odin/runtime`).
//!
//! Key types are the ones Vili can compare and hash as upstream does: integers, booleans,
//! enums, bit_sets, pointers, floats and strings, and (M7) comparable structs, unions and
//! fixed arrays of such types. Other key types are refused as unsupported.

use super::*;
use crate::types::TypeKind;

/// How a key is hashed (upstream `lb_hasher_proc_for_type`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyHash {
    /// Its bytes: `runtime.default_hasher_fixed(data, seed, size_of(K))` (upstream
    /// `is_type_simple_compare`).
    Fixed,
    /// `runtime.default_hasher_string(data, seed)`.
    String,
    /// `runtime.default_hasher_f64(f64(key), seed)`.
    Float,
    /// M7: a struct, union or fixed array that is not compared bytewise: its fields, its
    /// held variant or its elements hashed in turn, each by its own hasher, the seed
    /// threaded through (upstream `lb_hasher_proc_for_type`).
    Composite,
}

impl KeyHash {
    pub fn runtime_proc(self) -> Option<&'static str> {
        match self {
            KeyHash::Fixed => Some("default_hasher_fixed"),
            KeyHash::String => Some("default_hasher_string"),
            KeyHash::Float => Some("default_hasher_f64"),
            KeyHash::Composite => None,
        }
    }
}

/// How keys of type `t` are hashed, if Vili supports them (a composite's parts are checked
/// by `Checker::need_key`).
pub fn key_hash(tt: &crate::types::TypeTable, t: TypeId) -> Option<KeyHash> {
    match t.core() {
        Core::Struct | Core::Union | Core::Array | Core::EnumArray if tt.comparable(t) => {
            Some(if tt.simple_compare(t) { KeyHash::Fixed } else { KeyHash::Composite })
        }
        Core::Int(_) | Core::Bool | Core::B8 | Core::B16 | Core::B32 | Core::B64 => Some(KeyHash::Fixed),
        Core::Enum | Core::BitSet | Core::Pointer | Core::MultiPointer | Core::Rawptr => Some(KeyHash::Fixed),
        // M5 (`core:fmt` keeps a `map[typeid]User_Formatter`): upstream hashes both with
        // `default_hasher` over their size.
        Core::Typeid | Core::Proc => Some(KeyHash::Fixed),
        Core::String => Some(KeyHash::String),
        Core::F32 | Core::F64 => Some(KeyHash::Float),
        _ => None,
    }
}

impl<'a> Checker<'a> {
    /// The key and value types of map type `t`.
    pub(super) fn map_parts(&self, t: TypeId) -> Option<(TypeId, TypeId)> {
        match self.base_kind(t) {
            Some(TypeKind::Map { key, value }) => Some((key, value)),
            _ => None,
        }
    }

    /// Keys of type `k` are hashed and compared by procedures the lowering generates; reach
    /// the runtime procedure they call.
    pub(super) fn need_key(&mut self, k: TypeId, span: Span) -> PResult<KeyHash> {
        let Some(h) = key_hash(&self.out.tt, k) else {
            return err(at(span), Category::Unsupported, format!("maps with keys of type '{}' are not supported by Vili yet", self.tname(k)));
        };
        match h.runtime_proc() {
            Some(p) => {
                self.runtime_proc(p, span)?;
            }
            // Every part needs a hasher of its own (M7).
            None => {
                let parts: Vec<TypeId> = match self.base_kind(k) {
                    Some(TypeKind::Struct(st)) => st.fields.iter().map(|f| f.ty).collect(),
                    Some(TypeKind::Union(u)) => u.variants.to_vec(),
                    Some(TypeKind::Array { elem, .. } | TypeKind::EnumArray { elem, .. }) => vec![elem],
                    _ => unreachable!("composite key"),
                };
                for p in parts {
                    self.need_key(p, span).map_err(|_| {
                        Diag::new(at(span), Category::Unsupported, format!("maps with keys of type '{}' are not supported by Vili yet", self.tname(k)))
                    })?;
                }
            }
        }
        Ok(h)
    }

    /// A lookup in (or, with `insert`, an insertion into) a map of type `mt`.
    pub(super) fn need_map(&mut self, mt: TypeId, span: Span, insert: bool) -> PResult<()> {
        if self.prog.runtime.is_none() {
            return err(at(span), Category::Unsupported, "maps need the runtime ('--runtime')");
        }
        let (k, _) = self.map_parts(mt).expect("map type");
        self.need_key(k, span)?;
        self.runtime_proc("map_seed_from_map_data", span)?;
        self.runtime_proc("__dynamic_map_get", span)?;
        if insert {
            // `__dynamic_map_set` is an "odin" procedure.
            self.need_context();
            self.runtime_proc("__dynamic_map_set", span)?;
        }
        Ok(())
    }

    /// `m[k]` on map operand `mo`: the value for key `k` (the zero value when absent). Not
    /// addressable; assignable (an insertion, checked by `assign`).
    /// `m[k]` (`mt` is the map type, `m` may be a pointer to it).
    pub(super) fn map_index(&mut self, e: &Expr, mt: TypeId, x: &Expr, i: &Expr) -> PResult<Operand> {
        let (k, v) = self.map_parts(mt).expect("map type");
        let ko = self.expr(i, Some(k))?;
        self.expect_value_for(i, &ko, k)?;
        self.convert(i, &ko, k, "map index")?;
        self.need_map(mt, x.span, false)?;
        self.out.map_index.insert(self.out.key(e.id.0));
        Ok(Operand::value(v, None))
    }

    /// Is `e` a map index `m[k]`?
    pub(super) fn is_map_index(&self, e: &Expr) -> bool {
        self.out.map_index.contains(&self.out.key(e.id.0))
    }

    /// Is `e` an address that can give two values: `&m[k]`, the element pointer
    /// and whether it is not nil (M7, upstream `Addressing_OptionalOkPtr`; ols uses
    /// `(&m[k]) or_break`)?
    /// Also `&u.(T)` / `&u.?` (M7, upstream `lb_build_unary_and` with a tuple type): the
    /// payload's address (nil when `u` holds another type) and whether it does.
    pub(super) fn is_two_value_addr_of(&self, e: &Expr) -> bool {
        matches!(e.kind, ExprKind::AddrOf(x) if {
            let xi = strip_parens(self.file, self.ex(x));
            self.is_map_index(xi) || matches!(xi.kind, ExprKind::TypeAssert { .. } | ExprKind::MaybeUnwrap(_))
        })
    }

    /// The assignment target `m[k]` (already checked as an expression): an insertion.
    pub(super) fn map_insert_target(&mut self, l: &Expr) -> PResult<()> {
        let ExprKind::Index { x, .. } = l.kind else { unreachable!("map index") };
        let x = self.ex(x);
        let mt = self.out.ty(x.id);
        let mt = match self.base_kind(mt) {
            Some(TypeKind::Pointer(inner)) => inner,
            _ => mt,
        };
        self.need_map(mt, x.span, true)?;
        let loc = self.location_of(l.span)?;
        self.out.map_locs.insert(self.out.key(l.id.0), Rc::new(loc));
        Ok(())
    }

    /// `k in m` / `k not_in m`.
    pub(super) fn map_in(&mut self, l: &Expr, r: &Expr, mt: TypeId) -> PResult<Operand> {
        let (k, _) = self.map_parts(mt).expect("map type");
        let ko = self.expr(l, Some(k))?;
        self.expect_value_for(l, &ko, k)?;
        self.convert(l, &ko, k, "'in' expression")?;
        self.need_map(mt, r.span, false)?;
        Ok(Operand::value(TypeId::BOOL, None))
    }

    /// The type of a `runtime.Map_Info` field: 2 is the key hasher, 3 the key equality
    /// procedure.
    pub(super) fn map_info_field(&mut self, field: usize, span: Span) -> PResult<TypeId> {
        let mi = self.runtime_type("Map_Info", span)?;
        match self.base_kind(mi) {
            Some(TypeKind::Struct(s)) if s.fields.len() == 4 => Ok(s.fields[field].ty),
            _ => err(at(span), Category::InvalidOp, "runtime.Map_Info is not the expected struct"),
        }
    }
}
