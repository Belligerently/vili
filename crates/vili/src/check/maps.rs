//! Maps (M4). They are lowered the way the official compiler's `-dynamic-map-calls` mode
//! lowers them (dev-2026-12): a lookup calls `runtime.__dynamic_map_get` and an insertion
//! `runtime.__dynamic_map_set`, each given the key's hash and a constant `runtime.Map_Info`
//! (the key and value cell layouts, the key's hasher and equality procedures). Upstream's
//! default instead generates a lookup and an insertion procedure for each map type
//! (`lb_map_get_proc_for_type`/`lb_map_set_proc_for_type`), which inline the same probing;
//! the observable behaviour is the same (checked by `tests/odin/runtime`).
//!
//! Key types are limited to the ones Vili can compare: integers, booleans, enums, bit_sets,
//! pointers, floats and strings. Other key types are refused as unsupported.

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
}

impl KeyHash {
    pub fn runtime_proc(self) -> &'static str {
        match self {
            KeyHash::Fixed => "default_hasher_fixed",
            KeyHash::String => "default_hasher_string",
            KeyHash::Float => "default_hasher_f64",
        }
    }
}

/// How keys of type `t` are hashed, if Vili supports them.
pub fn key_hash(t: TypeId) -> Option<KeyHash> {
    match t.core() {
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
        let Some(h) = key_hash(k) else {
            return err(at(span), Category::Unsupported, format!("maps with keys of type '{}' are not supported by Vili yet", self.tname(k)));
        };
        self.runtime_proc(h.runtime_proc(), span)?;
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
