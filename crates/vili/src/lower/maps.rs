//! Lowering of maps (M4), as the official compiler's `-dynamic-map-calls` mode does
//! (dev-2026-12; see `check/maps.rs`): lookups call `runtime.__dynamic_map_get`, insertions
//! `runtime.__dynamic_map_set`, iteration walks the cells (upstream `lb_build_range_map`).
//! The constant `runtime.Map_Info`/`runtime.Map_Cell_Info` data and the key hasher and
//! equality procedures are generated here (upstream `lb_gen_map_info_ptr`,
//! `lb_gen_map_cell_info_ptr`, `lb_hasher_proc_for_type`, `lb_equal_proc_for_type`).

use super::*;
use crate::check::maps::{KeyHash, key_hash};

/// `runtime.MAP_CACHE_LINE_SIZE`.
const CELL: u64 = 64;

/// Upstream `map_cell_size_and_len`: the bytes in one cell and the elements it holds.
fn cell_size_and_len(elem: u64) -> (u64, u64) {
    let len = if elem > 0 && elem < CELL { CELL / elem } else { 1 };
    ((elem * len).div_ceil(CELL) * CELL, len)
}

impl<'a> Lower<'a> {
    pub(super) fn map_parts(&self, t: TypeId) -> (TypeId, TypeId) {
        match self.base_kind(t) {
            Some(TypeKind::Map { key, value }) => (key, value),
            _ => unreachable!("checked map type"),
        }
    }

    pub(super) fn is_map_index(&self, e: &Expr) -> bool {
        self.ck.map_index.contains(&self.ck.key(e.id.0))
    }

    fn runtime(&self, name: &str) -> usize {
        *self.ck.runtime_procs.get(name).unwrap_or_else(|| panic!("checked: runtime.{name}"))
    }

    /// A direct call of runtime procedure `name`, its arguments already evaluated.
    pub(super) fn runtime_call(&mut self, name: &str, args: Vec<V>) -> Vec<(V, TypeId)> {
        let pid = self.runtime(name);
        let tys = self.ck.procs[pid].params.clone();
        self.call_with(CallKind::Direct(pid), args, tys)
    }

    /// The id of a generated helper function.
    pub(super) fn helper(&mut self, h: Helper) -> FuncId {
        let k = match self.helpers.ids.get(&h) {
            Some(&k) => k,
            None => {
                let k = self.helpers.list.len() as u32;
                self.helpers.list.push(h);
                self.helpers.ids.insert(h, k);
                k
            }
        };
        FuncId(self.nfuncs + 1 + k)
    }

    pub(super) fn new_static(&mut self, prefix: &str, init: Vec<u8>, relocs: Vec<(u32, AddrOf)>) -> StaticId {
        let n = self.m.statics.len();
        self.m.statics.push(oir::Static { name: format!("vili.{prefix}.{n}"), size: init.len() as u32, align: 8, init, relocs, thread_local: false });
        StaticId(n as u32)
    }

    /// A constant `runtime.Map_Cell_Info` for `t`.
    fn cell_info(&mut self, t: TypeId) -> StaticId {
        if let Some(&s) = self.helpers.cell_infos.get(&t) {
            return s;
        }
        let (size, align) = (self.size(t) as u64, self.align(t) as u64);
        let (cell, len) = cell_size_and_len(size);
        let init = [size, align, cell, len].iter().flat_map(|v| v.to_le_bytes()).collect();
        let s = self.new_static("map_cell_info", init, Vec::new());
        self.helpers.cell_infos.insert(t, s);
        s
    }

    /// The address of a constant `runtime.Map_Cell_Info` for `t` (`type_map_cell_info`).
    pub(super) fn cell_info_addr(&mut self, t: TypeId) -> ValueId {
        let s = self.cell_info(t);
        self.b.ins(InstKind::StaticAddr(s), Ty::Ptr)
    }

    /// The address of a constant `runtime.Map_Info` for map type `mt` (`type_map_info`).
    pub(super) fn map_info(&mut self, mt: TypeId) -> ValueId {
        let s = self.map_info_static(mt);
        self.b.ins(InstKind::StaticAddr(s), Ty::Ptr)
    }

    /// The constant `runtime.Map_Info` for map type `mt`.
    pub(super) fn map_info_static(&mut self, mt: TypeId) -> StaticId {
        let (k, v) = self.map_parts(mt);
        match self.helpers.map_infos.get(&(k, v)) {
            Some(&s) => s,
            None => {
                let (ks, vs) = (self.cell_info(k), self.cell_info(v));
                let (h, e) = (self.helper(Helper::Hasher(k)), self.helper(Helper::Equal(k)));
                let relocs = vec![(0, AddrOf::Static(ks, 0)), (8, AddrOf::Static(vs, 0)), (16, AddrOf::Func(h)), (24, AddrOf::Func(e))];
                let s = self.new_static("map_info", vec![0; 32], relocs);
                self.helpers.map_infos.insert((k, v), s);
                s
            }
        }
    }

    /// The hash of the key at `kp` (of type `k`) for the map at `mp` (upstream
    /// `lb_gen_map_key_hash`: the key's hasher, seeded from the map's data pointer).
    fn map_hash(&mut self, mp: ValueId, kp: ValueId, k: TypeId) -> ValueId {
        let raw = self.load(Ty::I64, mp, 0);
        let mask = self.iconst(Ty::I64, !(CELL - 1));
        let data = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a: raw, b: mask }, Ty::I64);
        let seed = self.runtime_call("map_seed_from_map_data", vec![V::S(data)]);
        let seed = Self::scalar(seed[0].0);
        let f = self.helper(Helper::Hasher(k));
        self.b.call_func(f, &[kp, seed], Some(Ty::I64)).expect("hash")
    }

    /// The address of map operand `x` of type `mt`: in place when addressable.
    /// The map `x` (or the map a pointer `x` points to): its type and address.
    fn map_ref(&mut self, x: &'a Expr) -> (TypeId, ValueId) {
        let xt = self.ty(x);
        match self.base_kind(xt) {
            Some(TypeKind::Pointer(inner)) => (inner, self.expr(x)),
            _ => (xt, self.map_addr(x, xt)),
        }
    }

    fn map_addr(&mut self, x: &'a Expr, mt: TypeId) -> ValueId {
        let xs = self.strip(x);
        if !self.is_map_index(xs) {
            match self.place(x) {
                Place::Var(var) => return self.var_addr(var),
                Place::Mem(p) => return p,
                Place::Discard | Place::Map { .. } | Place::Swizzle { .. } | Place::Soa { .. } | Place::BitField { .. } => {}
            }
        }
        let v = self.val(x);
        self.mem_of(v, mt)
    }

    /// The operands of `x[i]` on a map: the map's address (in a local) and a copy of the
    /// key (in a slot), so they outlive the blocks an assigned value may create.
    fn map_operands(&mut self, x: &'a Expr, i: &'a Expr) -> (LocalId, SlotId, TypeId) {
        let (mt, mp) = self.map_ref(x);
        let (k, _) = self.map_parts(mt);
        let ml = self.local_of(mp);
        let kv = self.val_as(i, k);
        let ks = self.temp(k);
        let kp = self.slot_addr(ks);
        self.store_mem(kp, k, kv);
        (ml, ks, mt)
    }

    /// `__dynamic_map_get`: the address of the value for the key in slot `ks`, or null.
    fn map_lookup(&mut self, ml: LocalId, ks: SlotId, mt: TypeId) -> ValueId {
        let (k, _) = self.map_parts(mt);
        let mp = self.local_get(ml, Ty::Ptr);
        let kp = self.slot_addr(ks);
        let h = self.map_hash(mp, kp, k);
        let info = self.map_info(mt);
        let mp = self.local_get(ml, Ty::Ptr);
        let r = self.runtime_call("__dynamic_map_get", vec![V::S(mp), V::S(info), V::S(h), V::S(kp)]);
        Self::scalar(r[0].0)
    }

    /// `&m[k]` (M5): the value's address, or null when `k` is absent (upstream
    /// `lb_internal_dynamic_map_get_ptr`; no insertion).
    pub(super) fn map_get_ptr(&mut self, x: &'a Expr, i: &'a Expr) -> ValueId {
        let (ml, ks, mt) = self.map_operands(x, i);
        self.map_lookup(ml, ks, mt)
    }

    /// The value at `ptr`, or the zero value of `t` when `ptr` is null; an aggregate is
    /// copied out of the map. Without branches: `ptr + zero_addr * (ptr == null)`.
    fn found_or_zero(&mut self, ptr: ValueId, t: TypeId) -> V {
        let size = self.size(t);
        let z = self.temp(t);
        let za = self.slot_addr(z);
        self.memzero(za, size);
        let cast = |s: &mut Self, op, from, to, a| s.b.ins(InstKind::Cast { op, from, to, a }, to);
        let pi = cast(self, CastOp::PtrToInt, Ty::Ptr, Ty::I64, ptr);
        let zi = cast(self, CastOp::PtrToInt, Ty::Ptr, Ty::I64, za);
        let zero = self.iconst(Ty::I64, 0);
        let null = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: pi, b: zero }, Ty::I8);
        let null = cast(self, CastOp::Zext, Ty::I8, Ty::I64, null);
        let sel = self.b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: zi, b: null }, Ty::I64);
        let si = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: pi, b: sel }, Ty::I64);
        let src = cast(self, CastOp::IntToPtr, Ty::I64, Ty::Ptr, si);
        if self.agg(t) {
            let r = self.temp(t);
            let ra = self.slot_addr(r);
            self.copy(ra, src, size);
            V::M(ra)
        } else {
            self.load_mem(src, t)
        }
    }

    /// `v, ok := m[k]`.
    pub(super) fn map_index_ok(&mut self, x: &'a Expr, i: &'a Expr) -> Vec<(V, TypeId)> {
        let (ml, ks, mt) = self.map_operands(x, i);
        let (_, v) = self.map_parts(mt);
        let ptr = self.map_lookup(ml, ks, mt);
        let z = self.iconst(Ty::Ptr, 0);
        let ok = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::Ptr, a: ptr, b: z }, Ty::I8);
        let ok_l = self.local_of(ok);
        let val = self.found_or_zero(ptr, v);
        let ok = self.local_get(ok_l, Ty::I8);
        vec![(val, v), (V::S(ok), TypeId::BOOL)]
    }

    /// `k in m` (`not_in` negates it).
    pub(super) fn map_has(&mut self, l: &'a Expr, r: &'a Expr) -> ValueId {
        let rt = self.ty(r);
        let mt = match self.base_kind(rt) {
            Some(TypeKind::Pointer(inner)) => inner,
            _ => rt,
        };
        let (k, _) = self.map_parts(mt);
        // The key first, as written (upstream `lb_build_binary_in`).
        let kv = self.val_as(l, k);
        let ks = self.temp(k);
        let kp = self.slot_addr(ks);
        self.store_mem(kp, k, kv);
        let (_, mp) = self.map_ref(r);
        let ml = self.local_of(mp);
        let ptr = self.map_lookup(ml, ks, mt);
        let z = self.iconst(Ty::Ptr, 0);
        self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::Ptr, a: ptr, b: z }, Ty::I8)
    }

    /// The assignment target `m[k]` (`at`: the index expression's id).
    pub(super) fn map_place(&mut self, e: &'a Expr, x: &'a Expr, i: &'a Expr) -> Place {
        let (mp, key, mt) = self.map_operands(x, i);
        Place::Map { mp, key, mt, at: e.id.0 }
    }

    /// Read through a map target (compound assignment).
    pub(super) fn map_load(&mut self, mp: LocalId, key: SlotId, mt: TypeId) -> V {
        let (_, v) = self.map_parts(mt);
        let ptr = self.map_lookup(mp, key, mt);
        self.found_or_zero(ptr, v)
    }

    /// `m[k] = v`: `__dynamic_map_set` (upstream `lb_internal_dynamic_map_set`).
    pub(super) fn map_store(&mut self, ml: LocalId, ks: SlotId, mt: TypeId, at: u32, v: V) {
        let (k, vt) = self.map_parts(mt);
        let vs = self.temp(vt);
        let vp = self.slot_addr(vs);
        self.store_mem(vp, vt, v);
        let loc = self.ck.map_locs.get(&self.ck.key(at)).expect("checked map insertion").clone();
        let ls = self.location_value(&loc);
        let lp = self.slot_addr(ls);
        let mp = self.local_get(ml, Ty::Ptr);
        let kp = self.slot_addr(ks);
        let h = self.map_hash(mp, kp, k);
        let info = self.map_info(mt);
        let mp = self.local_get(ml, Ty::Ptr);
        let kp = self.slot_addr(ks);
        let vp = self.slot_addr(vs);
        self.runtime_call("__dynamic_map_set", vec![V::S(mp), V::S(info), V::S(h), V::S(kp), V::S(vp), V::M(lp)]);
    }

    /// `len(m)`, `cap(m)` of the map at `mp`.
    pub(super) fn map_len_cap(&mut self, mp: ValueId, cap: bool) -> ValueId {
        if !cap {
            return self.load(Ty::I64, mp, 8);
        }
        let raw = self.load(Ty::I64, mp, 0);
        self.cap_of(raw)
    }

    /// Upstream `lb_map_cap`: `data == 0 ? 0 : 1 << (data & 63)`.
    fn cap_of(&mut self, raw: ValueId) -> ValueId {
        let m = self.iconst(Ty::I64, CELL - 1);
        let log2 = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a: raw, b: m }, Ty::I64);
        let one = self.iconst(Ty::I64, 1);
        let c = self.b.ins(InstKind::Bin { op: BinOp::Shl, ty: Ty::I64, a: one, b: log2 }, Ty::I64);
        let zero = self.iconst(Ty::I64, 0);
        let nz = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::I64, a: raw, b: zero }, Ty::I8);
        let nz = self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: nz }, Ty::I64);
        self.b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: c, b: nz }, Ty::I64)
    }

    /// Upstream `lb_map_cell_index_static`: the address (as an integer) of element `idx`
    /// of type `t` in the cells starting at `base`.
    fn cell_index(&mut self, t: TypeId, base: ValueId, idx: ValueId) -> ValueId {
        let elem = self.size(t) as u64;
        let (size, len) = cell_size_and_len(elem);
        let bin = |s: &mut Self, op, a, b| s.b.ins(InstKind::Bin { op, ty: Ty::I64, a, b }, Ty::I64);
        if size == len * elem {
            let e = self.iconst(Ty::I64, elem);
            let off = bin(self, BinOp::Mul, idx, e);
            return bin(self, BinOp::Add, base, off);
        }
        let (ci, di) = if len.is_power_of_two() {
            let sh = self.iconst(Ty::I64, len.trailing_zeros() as u64);
            let m = self.iconst(Ty::I64, len - 1);
            (bin(self, BinOp::LShr, idx, sh), bin(self, BinOp::And, idx, m))
        } else {
            let l = self.iconst(Ty::I64, len);
            (bin(self, BinOp::UDiv, idx, l), bin(self, BinOp::URem, idx, l))
        };
        let sz = self.iconst(Ty::I64, size);
        let e = self.iconst(Ty::I64, elem);
        let co = bin(self, BinOp::Mul, ci, sz);
        let eo = bin(self, BinOp::Mul, di, e);
        let a = bin(self, BinOp::Add, base, co);
        bin(self, BinOp::Add, a, eo)
    }

    /// The key, value and hash cell bases of the map whose data word is `raw`, for
    /// capacity `cap` (upstream `lb_build_range_map`).
    fn kvh(&mut self, k: TypeId, v: TypeId, raw: ValueId, cap: ValueId) -> (ValueId, ValueId, ValueId) {
        let mask = self.iconst(Ty::I64, !(CELL - 1));
        let ks = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a: raw, b: mask }, Ty::I64);
        let vs = self.cell_index(k, ks, cap);
        let hs = self.cell_index(v, vs, cap);
        (ks, vs, hs)
    }

    /// `for k, v in m` / `for k, &v in m`: every cell whose hash is valid, in cell order.
    pub(super) fn for_in_map(&mut self, label: Option<Name>, names: &'a [Name], by_ref: bool, x: &'a Expr, body: Block) {
        let (mt, mp) = self.map_ref(x);
        let (k, v) = self.map_parts(mt);
        let ml = self.local_of(mp);
        let start = self.iconst(Ty::I64, u64::MAX);
        let idx = self.local_of(start);
        let (head, check, body_b, done) = (self.b.new_block(), self.b.new_block(), self.b.new_block(), self.b.new_block());
        self.jump(head);
        // head: idx += 1; idx < cap(m)
        self.b.switch_to(head);
        let i = self.local_get(idx, Ty::I64);
        let one = self.iconst(Ty::I64, 1);
        let i = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: i, b: one }, Ty::I64);
        self.b.ins_void(InstKind::LocalSet(idx, i));
        let mp = self.local_get(ml, Ty::Ptr);
        let raw = self.load(Ty::I64, mp, 0);
        let cap = self.cap_of(raw);
        let c = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: i, b: cap }, Ty::I8);
        self.b.terminate(Term::Br { cond: c, then_: check, else_: done });
        // check: the cell's hash is valid (neither empty nor a tombstone).
        self.b.switch_to(check);
        let i = self.local_get(idx, Ty::I64);
        let mp = self.local_get(ml, Ty::Ptr);
        let raw = self.load(Ty::I64, mp, 0);
        let cap = self.cap_of(raw);
        let (_, _, hs) = self.kvh(k, v, raw, cap);
        let hs = self.b.ins(InstKind::Cast { op: CastOp::IntToPtr, from: Ty::I64, to: Ty::Ptr, a: hs }, Ty::Ptr);
        let hp = self.b.ins(InstKind::PtrAdd { ptr: hs, idx: Some(i), scale: 8, off: 0 }, Ty::Ptr);
        let hash = self.load(Ty::I64, hp, 0);
        let zero = self.iconst(Ty::I64, 0);
        let nonempty = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::I64, a: hash, b: zero }, Ty::I8);
        let live = self.b.ins(InstKind::Icmp { cc: IntCC::Sge, ty: Ty::I64, a: hash, b: zero }, Ty::I8);
        let valid = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: nonempty, b: live }, Ty::I8);
        self.b.terminate(Term::Br { cond: valid, then_: body_b, else_: head });
        // body: bind the key and the value.
        self.b.switch_to(body_b);
        self.defers.push(Vec::new());
        let i = self.local_get(idx, Ty::I64);
        let mp = self.local_get(ml, Ty::Ptr);
        let raw = self.load(Ty::I64, mp, 0);
        let cap = self.cap_of(raw);
        let (ks, vs, _) = self.kvh(k, v, raw, cap);
        let kp = self.cell_index(k, ks, i);
        let vp = self.cell_index(v, vs, i);
        let kp = self.b.ins(InstKind::Cast { op: CastOp::IntToPtr, from: Ty::I64, to: Ty::Ptr, a: kp }, Ty::Ptr);
        let vp = self.b.ins(InstKind::Cast { op: CastOp::IntToPtr, from: Ty::I64, to: Ty::Ptr, a: vp }, Ty::Ptr);
        if let Some(n0) = names.first()
            && let Some((sid, _)) = self.decl_sym(n0)
        {
            let var = self.new_var(sid, k);
            let kv = self.load_mem(kp, k);
            self.store_place(Place::Var(var), k, kv);
        }
        if let Some(n1) = names.get(1)
            && let Some((sid, _)) = self.decl_sym(n1)
        {
            if by_ref {
                let l = self.local_of(vp);
                self.vars.insert(sid, Var::Ind(l));
            } else {
                let var = self.new_var(sid, v);
                let vv = self.load_mem(vp, v);
                self.store_place(Place::Var(var), v, vv);
            }
        }
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(head), unlabeled: true, defer_depth: depth });
        self.scoped(body.stmts);
        self.targets.pop();
        self.close_scope();
        self.jump(head);
        self.b.switch_to(done);
    }

    // ------------------------------------------------------------- generated procedures

    /// The body of a generated key hasher or equality procedure (both "contextless").
    pub(super) fn key_helper(&mut self, h: Helper) {
        let p0 = self.local_get(LocalId(self.lowered.params[0].1), Ty::Ptr);
        let r = match h {
            Helper::Hasher(k) => {
                let seed = self.local_get(LocalId(self.lowered.params[1].1), Ty::I64);
                let hk = key_hash(self.tt, k).expect("checked key type");
                if hk == KeyHash::Composite {
                    return self.composite_hasher(k, p0, seed);
                }
                let args = match hk {
                    KeyHash::Composite => unreachable!(),
                    KeyHash::Fixed => {
                        let n = self.size(k) as u64;
                        vec![V::S(p0), V::S(seed), V::S(self.iconst(Ty::I64, n))]
                    }
                    KeyHash::String => vec![V::S(p0), V::S(seed)],
                    KeyHash::Float => {
                        let x = Self::scalar(self.load_mem(p0, k));
                        let x = if k.core() == Core::F32 {
                            self.b.ins(InstKind::Cast { op: CastOp::FPromote, from: Ty::F32, to: Ty::F64, a: x }, Ty::F64)
                        } else {
                            x
                        };
                        vec![V::S(x), V::S(seed)]
                    }
                };
                Self::scalar(self.runtime_call(hk.runtime_proc().expect("a runtime hasher"), args)[0].0)
            }
            Helper::Equal(k) if matches!(k.core(), Core::Struct | Core::Union | Core::Array) => {
                let p1 = self.local_get(LocalId(self.lowered.params[1].1), Ty::Ptr);
                return self.equal_proc_body(k, p0, p1);
            }
            Helper::Equal(k) => {
                let p1 = self.local_get(LocalId(self.lowered.params[1].1), Ty::Ptr);
                let (a, b) = (self.load_mem(p0, k), self.load_mem(p1, k));
                self.compare_v(BinaryOp::Eq, k, a, b)
            }
            Helper::StrCmp => unreachable!("not a key helper"),
        };
        self.b.terminate(Term::Ret(Some(r)));
    }
}

impl<'a> Lower<'a> {
    /// The body of the hasher of composite key type `k` (M7, upstream
    /// `lb_hasher_proc_for_type`): a struct's fields in order, the seed threaded through each
    /// field's hasher; a union's held variant hashed at the union's address (nil: the seed
    /// itself); an array's elements in order.
    fn composite_hasher(&mut self, k: TypeId, p0: ValueId, seed: ValueId) {
        let pl = self.local_of(p0);
        let sl = self.local_of(seed);
        let call = |l: &mut Self, t: TypeId, ptr: ValueId, seed: ValueId| -> ValueId {
            let f = l.helper(Helper::Hasher(t));
            l.b.call_func(f, &[ptr, seed], Some(Ty::I64)).expect("hash")
        };
        match self.base_kind(k) {
            Some(TypeKind::Struct(st)) => {
                let offs = self.tt.field_offsets(k).expect("checked layout");
                for (i, f) in st.fields.iter().enumerate() {
                    let p = self.local_get(pl, Ty::Ptr);
                    let fp = self.ptr_add(p, offs[i] as u32);
                    let s = self.local_get(sl, Ty::I64);
                    let r = call(self, f.ty, fp, s);
                    self.b.ins_void(InstKind::LocalSet(sl, r));
                }
                let s = self.local_get(sl, Ty::I64);
                self.b.terminate(Term::Ret(Some(s)));
            }
            Some(TypeKind::Union(u)) => {
                let p = self.local_get(pl, Ty::Ptr);
                let tag = self.read_tag(k, p);
                let tl = self.local_of(tag);
                for &v in u.variants.iter() {
                    let want = self.variant_tag(k, v);
                    let t = self.local_get(tl, Ty::I64);
                    let w = self.iconst(Ty::I64, want);
                    let c = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: t, b: w }, Ty::I8);
                    let (case_b, next) = (self.b.new_block(), self.b.new_block());
                    self.b.terminate(Term::Br { cond: c, then_: case_b, else_: next });
                    self.b.switch_to(case_b);
                    let p = self.local_get(pl, Ty::Ptr);
                    let s = self.local_get(sl, Ty::I64);
                    let r = call(self, v, p, s);
                    self.b.terminate(Term::Ret(Some(r)));
                    self.b.switch_to(next);
                }
                let s = self.local_get(sl, Ty::I64);
                self.b.terminate(Term::Ret(Some(s)));
            }
            Some(TypeKind::Array { len, elem }) => {
                let es = self.size(elem);
                let z = self.iconst(Ty::I64, 0);
                let il = self.local_of(z);
                let (head, body, done) = (self.b.new_block(), self.b.new_block(), self.b.new_block());
                self.b.terminate(Term::Jump(head));
                self.b.switch_to(head);
                let i = self.local_get(il, Ty::I64);
                let n = self.iconst(Ty::I64, len);
                let c = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: i, b: n }, Ty::I8);
                self.b.terminate(Term::Br { cond: c, then_: body, else_: done });
                self.b.switch_to(body);
                let p = self.local_get(pl, Ty::Ptr);
                let i = self.local_get(il, Ty::I64);
                let ep = self.b.ins(InstKind::PtrAdd { ptr: p, idx: Some(i), scale: es, off: 0 }, Ty::Ptr);
                let s = self.local_get(sl, Ty::I64);
                let r = call(self, elem, ep, s);
                self.b.ins_void(InstKind::LocalSet(sl, r));
                let i = self.local_get(il, Ty::I64);
                let one = self.iconst(Ty::I64, 1);
                let i1 = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: i, b: one }, Ty::I64);
                self.b.ins_void(InstKind::LocalSet(il, i1));
                self.b.terminate(Term::Jump(head));
                self.b.switch_to(done);
                let s = self.local_get(sl, Ty::I64);
                self.b.terminate(Term::Ret(Some(s)));
            }
            _ => unreachable!("composite key"),
        }
    }
}
