//! `#soa` arrays (M7, upstream `lb_build_addr` for `Addressing_SoaVariable`,
//! `lb_soa_struct_len`): an element is gathered from its columns when read and scattered
//! to them when written; a field of an element is its column's element.

use super::*;
use crate::types::{SoaInfo, SoaKind, StructType};

impl<'a> Lower<'a> {
    /// The `#soa` descriptor and column count of `t`, if it is an `#soa` array.
    pub(super) fn soa_info(&self, t: TypeId) -> Option<(SoaInfo, usize)> {
        match self.base_kind(t) {
            Some(TypeKind::Struct(StructType { soa: Some(s), fields, .. })) => Some((s, s.columns(fields.len()))),
            _ => None,
        }
    }

    /// Whether `e` (parentheses stripped) indexes an `#soa` array (directly or through a
    /// pointer).
    pub(super) fn is_soa_index(&self, e: &Expr) -> bool {
        let ExprKind::Index { x, .. } = self.strip(e).kind else { return false };
        let t = self.ty(self.ex(x));
        let t = match self.base_kind(t) {
            Some(TypeKind::Pointer(inner)) => inner,
            _ => t,
        };
        self.soa_info(t).is_some()
    }

    /// Whether `e` is an `#soa` element: `s[i]`, `p^` of an `#soa` pointer, or the element
    /// variable of `for &v in s` (M7.5). Its place is a [`Place::Soa`].
    pub(super) fn is_soa_elem(&self, e: &Expr) -> bool {
        if self.is_soa_index(e) {
            return true;
        }
        let e = self.strip(e);
        match e.kind {
            ExprKind::Ident(_) => self.ck.ident(e.id).is_some_and(|sid| matches!(self.vars.get(&sid), Some(Var::Soa { .. }))),
            ExprKind::Deref(p) => self.ty(self.ex(p)).core() == Core::SoaPointer,
            _ => false,
        }
    }

    /// `x[j]` where `x` is an `#soa` element of an array type, or an `#soa` pointer to one
    /// (M7.5, upstream: a lane is in a single column): the address of lane `j` within its
    /// column, bounds-checked against the array's length. `None` for any other index.
    pub(super) fn soa_lane_place(&mut self, x: &'a Expr, i: &'a Expr) -> Option<Place> {
        let soa_ptr = self.ty(x).core() == Core::SoaPointer;
        if !soa_ptr && !self.is_soa_elem(x) {
            return None;
        }
        let (base, idx, st) = if soa_ptr {
            self.soa_ptr_parts(x)
        } else {
            let Place::Soa { base, idx, st } = self.place(x) else { unreachable!("an #soa element") };
            (base, idx, st)
        };
        let (soa, _) = self.soa_info(st).expect("an #soa array");
        let Some(TypeKind::Array { len, .. }) = self.base_kind(soa.elem) else { unreachable!("checked: an array element") };
        let it = self.ty(i);
        let (jv, it) = self.index_operand(i, it);
        let jv = self.widen_i64(it, jv);
        let jl = self.local_of(jv);
        let n = self.iconst(Ty::I64, len);
        let j = self.local_get(jl, Ty::I64);
        let b0 = self.local_get(base, Ty::Ptr);
        let _ = self.elem_addr(b0, Some(n), TypeId::int(IntTy::U8), j, Some(i.id.0));
        Some(Place::Mem(self.soa_lane_addr(st, base, idx, jl)))
    }

    /// The address of lane `j` (in a local) of element `idx` of the `#soa` array of type `st`
    /// at `base`, whose element is an array: column `j`'s element `idx`.
    fn soa_lane_addr(&mut self, st: TypeId, base: LocalId, idx: LocalId, jl: LocalId) -> ValueId {
        let (_, cols) = self.soa_info(st).expect("an #soa array");
        if cols == 0 {
            // `[0]T` elements have no lanes: never reached (the loop or bounds check stops).
            return self.iconst(Ty::Ptr, 0);
        }
        let offs = self.tt.field_offsets(st).expect("checked layout");
        let stride = if cols > 1 { (offs[1] - offs[0]) as u32 } else { 0 };
        let Some(TypeKind::Struct(s)) = self.base_kind(st) else { unreachable!() };
        let (inline, ce) = match self.base_kind(s.fields[0].ty) {
            Some(TypeKind::Array { elem, .. }) => (true, elem),
            Some(TypeKind::MultiPointer(elem)) => (false, elem),
            _ => unreachable!("an #soa column"),
        };
        let esz = self.size(ce);
        let b = self.local_get(base, Ty::Ptr);
        let j = self.local_get(jl, Ty::I64);
        let field = self.b.ins(InstKind::PtrAdd { ptr: b, idx: Some(j), scale: stride, off: offs[0] as i32 }, Ty::Ptr);
        let col = if inline { field } else { self.load(Ty::Ptr, field, 0) };
        let k = self.local_get(idx, Ty::I64);
        self.b.ins(InstKind::PtrAdd { ptr: col, idx: Some(k), scale: esz, off: 0 }, Ty::Ptr)
    }

    /// `intrinsics.soa_copy_from_slice(ptr, offset, args)` (M7.5): each element of the
    /// slice `args`, stored into element `offset + j` of the `#soa` dynamic array at `ptr`.
    pub(super) fn soa_copy_from_slice(&mut self, p: &'a Expr, off: &'a Expr, args: &'a Expr) {
        let Some(TypeKind::Pointer(st)) = self.base_kind(self.ty(p)) else { unreachable!("checked: a pointer") };
        let (soa, _) = self.soa_info(st).expect("checked: an #soa array");
        let base = self.expr(p);
        let bl = self.local_of(base);
        let ot = self.ty(off);
        let ov = self.expr(off);
        let ov = self.widen_i64(ot, ov);
        let ol = self.local_of(ov);
        let at = self.ty(args);
        let v = self.val(args);
        let m = self.mem_of(v, at);
        let ml = self.local_of(m);
        let m0 = self.local_get(ml, Ty::Ptr);
        let d = self.load(Ty::Ptr, m0, 0);
        let dl = self.local_of(d);
        let m0 = self.local_get(ml, Ty::Ptr);
        let n = self.load(Ty::I64, m0, 8);
        let nl = self.local_of(n);
        let z = self.iconst(Ty::I64, 0);
        let jl = self.local_of(z);
        let esz = self.size(soa.elem);
        let head = self.b.new_block();
        let body_b = self.b.new_block();
        let done = self.b.new_block();
        self.jump(head);
        self.b.switch_to(head);
        let (j, n) = (self.local_get(jl, Ty::I64), self.local_get(nl, Ty::I64));
        let c = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: j, b: n }, Ty::I8);
        self.b.terminate(Term::Br { cond: c, then_: body_b, else_: done });
        self.b.switch_to(body_b);
        let (d, j) = (self.local_get(dl, Ty::Ptr), self.local_get(jl, Ty::I64));
        let src = self.b.ins(InstKind::PtrAdd { ptr: d, idx: Some(j), scale: esz, off: 0 }, Ty::Ptr);
        let v = self.load_mem(src, soa.elem);
        let (o, j) = (self.local_get(ol, Ty::I64), self.local_get(jl, Ty::I64));
        let k = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: o, b: j }, Ty::I64);
        let kl = self.local_of(k);
        self.soa_store(st, bl, kl, v);
        let j = self.local_get(jl, Ty::I64);
        let one = self.iconst(Ty::I64, 1);
        let j1 = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: j, b: one }, Ty::I64);
        self.b.ins_void(InstKind::LocalSet(jl, j1));
        self.b.terminate(Term::Jump(head));
        self.b.switch_to(done);
    }

    /// `for v, j in x` over the lanes of an `#soa` element `x` of an array type, or of the
    /// element an `#soa` pointer `x` points to (M7.5, upstream `lb_build_range_indexed` on an
    /// `#soa` element): `v` is lane `j`, in place when taken by reference.
    pub(super) fn for_in_soa_lanes(&mut self, label: Option<Name>, names: &'a [Name], by_ref: bool, x: &'a Expr, body: Block) {
        let (base, idx, st) = if self.ty(x).core() == Core::SoaPointer {
            self.soa_ptr_parts(x)
        } else {
            let Place::Soa { base, idx, st } = self.place(x) else { unreachable!("an #soa element") };
            (base, idx, st)
        };
        let (soa, _) = self.soa_info(st).expect("an #soa array");
        let Some(TypeKind::Array { len, elem }) = self.base_kind(soa.elem) else { unreachable!("checked: an array element") };
        let reverse = self.ck.reverse_loops.contains(&self.ck.key(x.id.0));
        let start = if reverse { len } else { 0 };
        let s0 = self.iconst(Ty::I64, start);
        let jl = self.local_of(s0);
        let head = self.b.new_block();
        let body_b = self.b.new_block();
        let post = self.b.new_block();
        let done = self.b.new_block();
        self.jump(head);
        self.b.switch_to(head);
        let j = self.local_get(jl, Ty::I64);
        if reverse {
            let one = self.iconst(Ty::I64, 1);
            let j1 = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: j, b: one }, Ty::I64);
            self.b.ins_void(InstKind::LocalSet(jl, j1));
            let z = self.iconst(Ty::I64, 0);
            let c = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: j1, b: z }, Ty::I8);
            self.b.terminate(Term::Br { cond: c, then_: done, else_: body_b });
        } else {
            let n = self.iconst(Ty::I64, len);
            let c = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: j, b: n }, Ty::I8);
            self.b.terminate(Term::Br { cond: c, then_: body_b, else_: done });
        }
        self.b.switch_to(body_b);
        self.defers.push(Vec::new());
        if let Some(n0) = names.first()
            && let Some((sid, _)) = self.decl_sym(n0)
        {
            let a = self.soa_lane_addr(st, base, idx, jl);
            if by_ref {
                let l = self.local_of(a);
                self.vars.insert(sid, Var::Ind(l));
            } else {
                let var = self.new_var(sid, elem);
                let v = self.load_mem(a, elem);
                self.store_place(Place::Var(var), elem, v);
            }
        }
        if let Some(n1) = names.get(1)
            && let Some((var, _)) = self.sym_var(n1)
        {
            let j = self.local_get(jl, Ty::I64);
            self.store_place(Place::Var(var), TypeId::int(IntTy::Int), V::S(j));
        }
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(post), unlabeled: true, defer_depth: depth });
        self.scoped(body.stmts);
        self.targets.pop();
        self.close_scope();
        self.jump(post);
        self.b.switch_to(post);
        if !reverse {
            let j = self.local_get(jl, Ty::I64);
            let one = self.iconst(Ty::I64, 1);
            let j1 = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: j, b: one }, Ty::I64);
            self.b.ins_void(InstKind::LocalSet(jl, j1));
        }
        self.b.terminate(Term::Jump(head));
        self.b.switch_to(done);
    }

    /// The address of the `#soa` array `x` (through a pointer when it is one) and its type.
    pub(super) fn soa_base(&mut self, x: &'a Expr) -> (ValueId, TypeId) {
        let xt = self.ty(x);
        match self.base_kind(xt) {
            Some(TypeKind::Pointer(inner)) if self.soa_info(inner).is_some() => (self.expr(x), inner),
            _ => {
                let v = self.val(x);
                (self.mem_of(v, xt), xt)
            }
        }
    }

    /// The length of the `#soa` array of type `st` at `base` (`N` of `#soa[N]T`).
    pub(super) fn soa_len(&mut self, st: TypeId, base: ValueId) -> ValueId {
        let (soa, cols) = self.soa_info(st).expect("an #soa array");
        if soa.kind == SoaKind::Fixed {
            return self.iconst(Ty::I64, soa.count);
        }
        let off = self.tt.field_offsets(st).expect("checked layout")[cols] as u32;
        self.load(Ty::I64, base, off)
    }

    /// `cap` of the `#soa` dynamic array of type `st` at `base`.
    pub(super) fn soa_cap(&mut self, st: TypeId, base: ValueId) -> ValueId {
        let (soa, cols) = self.soa_info(st).expect("an #soa array");
        if soa.kind == SoaKind::FixedDynamic {
            return self.iconst(Ty::I64, soa.count);
        }
        let off = self.tt.field_offsets(st).expect("checked layout")[cols + 1] as u32;
        self.load(Ty::I64, base, off)
    }

    /// The array address and index an `#soa` pointer value holds, in locals, and the
    /// `#soa` array type (M7.5).
    pub(super) fn soa_ptr_parts(&mut self, x: &'a Expr) -> (LocalId, LocalId, TypeId) {
        let Some(TypeKind::SoaPointer(st)) = self.base_kind(self.ty(x)) else { unreachable!("an #soa pointer") };
        let v = self.val(x);
        let p = self.mem_of(v, self.ty(x));
        let pl = self.local_of(p);
        let b = self.local_get(pl, Ty::Ptr);
        let base = self.load(Ty::Ptr, b, 0);
        let b = self.local_get(pl, Ty::Ptr);
        let idx = self.load(Ty::I64, b, 8);
        (self.local_of(base), self.local_of(idx), st)
    }

    /// An `#soa` pointer value `{data, index}` in a fresh temporary.
    pub(super) fn soa_ptr_value(&mut self, base: LocalId, idx: LocalId) -> ValueId {
        let s = self.raw_temp(16, 8);
        let d = self.slot_addr(s);
        let b = self.local_get(base, Ty::Ptr);
        let i = self.local_get(idx, Ty::I64);
        self.store_at(Ty::Ptr, d, 0, b);
        self.store_at(Ty::I64, d, 8, i);
        d
    }

    /// `x[i]` of an `#soa` array: the array's address and the (bounds-checked) index, in
    /// locals.
    pub(super) fn soa_index_place(&mut self, x: &'a Expr, i: &'a Expr) -> Place {
        let (base, st) = self.soa_base(x);
        let bl = self.local_of(base);
        let it = self.ty(i);
        let (iv, it) = self.index_operand(i, it);
        let iv = self.index_value(x, it, iv);
        let il = self.local_of(iv);
        let b = self.local_get(bl, Ty::Ptr);
        let n = self.soa_len(st, b);
        let (b, iv) = (self.local_get(bl, Ty::Ptr), self.local_get(il, Ty::I64));
        // The bounds check only (upstream checks against `len`, or `N`).
        let _ = self.elem_addr(b, Some(n), TypeId::int(IntTy::U8), iv, Some(i.id.0));
        Place::Soa { base: bl, idx: il, st }
    }

    /// The byte offset of each column's value within an element of `st`, and each column's
    /// element size.
    fn soa_columns(&mut self, st: TypeId) -> std::rc::Rc<[(u32, u32)]> {
        if let Some(c) = self.soa_cols.get(&st) {
            return c.clone();
        }
        let c: std::rc::Rc<[(u32, u32)]> = self.compute_soa_columns(st).into();
        self.soa_cols.insert(st, c.clone());
        c
    }

    fn compute_soa_columns(&mut self, st: TypeId) -> Vec<(u32, u32)> {
        let (soa, cols) = self.soa_info(st).expect("an #soa array");
        let Some(TypeKind::Struct(s)) = self.base_kind(st) else { unreachable!() };
        let col_elems: Vec<TypeId> = (0..cols)
            .map(|k| match self.base_kind(s.fields[k].ty) {
                Some(TypeKind::Array { elem, .. } | TypeKind::MultiPointer(elem)) => elem,
                _ => unreachable!("an #soa column"),
            })
            .collect();
        let sizes: Vec<u32> = col_elems.iter().map(|&t| self.size(t)).collect();
        match self.base_kind(soa.elem) {
            Some(TypeKind::Array { .. }) => (0..cols).map(|k| (k as u32 * sizes[0], sizes[k])).collect(),
            _ => {
                let offs = self.tt.field_offsets(soa.elem).expect("checked layout");
                (0..cols).map(|k| (offs[k] as u32, sizes[k])).collect()
            }
        }
    }

    /// The address of element `idx` of column `k` of the `#soa` array of type `st` at
    /// `base`.
    fn soa_col_addr(&mut self, st: TypeId, base: LocalId, idx: LocalId, k: usize) -> ValueId {
        let Some(TypeKind::Struct(s)) = self.base_kind(st) else { unreachable!() };
        let off = self.tt.field_offsets(st).expect("checked layout")[k] as u32;
        let (inline, ce) = match self.base_kind(s.fields[k].ty) {
            Some(TypeKind::Array { elem, .. }) => (true, elem),
            Some(TypeKind::MultiPointer(elem)) => (false, elem),
            _ => unreachable!("an #soa column"),
        };
        let esz = self.size(ce);
        let b = self.local_get(base, Ty::Ptr);
        let col = if inline { self.ptr_add(b, off) } else { self.load(Ty::Ptr, b, off) };
        let i = self.local_get(idx, Ty::I64);
        self.b.ins(InstKind::PtrAdd { ptr: col, idx: Some(i), scale: esz, off: 0 }, Ty::Ptr)
    }

    /// Element `idx` of the `#soa` array, gathered from its columns into a temporary.
    pub(super) fn soa_load(&mut self, st: TypeId, base: LocalId, idx: LocalId) -> V {
        let (soa, _) = self.soa_info(st).expect("an #soa array");
        let s = self.temp(soa.elem);
        let tl = {
            let p = self.slot_addr(s);
            self.local_of(p)
        };
        // Padding between the fields is zero (M7.5): a padded element compares bytewise
        // (upstream `is_type_simple_compare`), and upstream's gathered elements have zero
        // padding (tests/core/runtime: `pop(&soa) == want` was false).
        let cols = self.soa_columns(st);
        let esize = self.size(soa.elem);
        if cols.iter().map(|&(_, sz)| sz).sum::<u32>() < esize {
            let p = self.local_get(tl, Ty::Ptr);
            self.memzero(p, esize);
        }
        for (k, &(foff, size)) in cols.iter().enumerate() {
            let src = self.soa_col_addr(st, base, idx, k);
            let d = self.local_get(tl, Ty::Ptr);
            let d = self.ptr_add(d, foff);
            self.copy(d, src, size);
        }
        V::M(self.local_get(tl, Ty::Ptr))
    }

    /// Store the element value `v` into element `idx`: each field into its column.
    pub(super) fn soa_store(&mut self, st: TypeId, base: LocalId, idx: LocalId, v: V) {
        let (soa, _) = self.soa_info(st).expect("an #soa array");
        let p = self.mem_of(v, soa.elem);
        // A copy first: the value may alias the element it replaces.
        let s = self.temp(soa.elem);
        let d = self.slot_addr(s);
        let size = self.size(soa.elem);
        self.copy(d, p, size);
        for (k, &(foff, size)) in self.soa_columns(st).iter().enumerate() {
            let dst = self.soa_col_addr(st, base, idx, k);
            let src = self.slot_addr(s);
            let src = self.ptr_add(src, foff);
            self.copy(dst, src, size);
        }
    }

    /// The place of byte `off` (a field at that offset) of an `#soa` element: within the
    /// column holding it.
    pub(super) fn soa_field_place(&mut self, st: TypeId, base: LocalId, idx: LocalId, off: u32) -> ValueId {
        let cols = self.soa_columns(st);
        let k = cols.iter().rposition(|&(foff, size)| foff <= off && off < foff + size.max(1)).expect("a field within an #soa element");
        let a = self.soa_col_addr(st, base, idx, k);
        self.ptr_add(a, off - cols[k].0)
    }

    /// `s.f` for a column of an `#soa` slice or dynamic array: `[]F` of its `len` elements.
    pub(super) fn soa_column_slice(&mut self, st: TypeId, base: ValueId, k: usize, t: TypeId) -> Place {
        let bl = self.local_of(base);
        let off = self.tt.field_offsets(st).expect("checked layout")[k] as u32;
        let b = self.local_get(bl, Ty::Ptr);
        // `#soa[dynamic; N]T` (M7.5): the column is inline.
        let inline = self.soa_info(st).is_some_and(|(s, _)| s.kind == SoaKind::FixedDynamic);
        let col = if inline { self.ptr_add(b, off) } else { self.load(Ty::Ptr, b, off) };
        let b = self.local_get(bl, Ty::Ptr);
        let n = self.soa_len(st, b);
        let s = self.temp(t);
        let d = self.slot_addr(s);
        self.store_at(Ty::Ptr, d, 0, col);
        self.store_at(Ty::I64, d, 8, n);
        Place::Mem(self.slot_addr(s))
    }

    /// `for v, i in s` over an `#soa` array (M7, upstream `lb_build_range_indexed`): `len` is
    /// read on every iteration of a dynamic array or one behind a pointer, and each element is
    /// gathered into the loop variable.
    pub(super) fn for_in_soa(&mut self, label: Option<Name>, names: &'a [Name], by_ref: bool, x: &'a Expr, body: Block) {
        let xt = self.ty(x);
        let (st, via_ptr) = match self.base_kind(xt) {
            Some(TypeKind::Pointer(inner)) => (inner, true),
            _ => (xt, false),
        };
        let (soa, _) = self.soa_info(st).expect("an #soa array");
        // `#soa[dynamic; N]T` (M7.5) is iterated in place too: its length may change.
        let dynamic = matches!(soa.kind, SoaKind::Dynamic | SoaKind::FixedDynamic);
        let xp = if via_ptr {
            self.expr(x)
        } else if dynamic || by_ref {
            // M7.5: by reference, the elements' `#soa` pointers hold the array's own address.
            match self.place(x) {
                Place::Mem(p) => p,
                Place::Var(var) => self.var_addr(var),
                p => {
                    let v = self.load_place(p, xt);
                    self.mem_of(v, xt)
                }
            }
        } else {
            let v = self.val(x);
            self.mem_of(v, xt)
        };
        let live = dynamic || via_ptr;
        let base = self.local_of(xp);
        let b0 = self.local_get(base, Ty::Ptr);
        let n = self.soa_len(st, b0);
        let len_l = self.local_of(n);
        let reverse = self.ck.reverse_loops.contains(&self.ck.key(x.id.0));
        let z = self.iconst(Ty::I64, 0);
        let idx = self.local_of(if reverse { n } else { z });
        let head = self.b.new_block();
        let body_b = self.b.new_block();
        let post = self.b.new_block();
        let done = self.b.new_block();
        self.jump(head);
        self.b.switch_to(head);
        if reverse {
            let i = self.local_get(idx, Ty::I64);
            let one = self.iconst(Ty::I64, 1);
            let i1 = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: i, b: one }, Ty::I64);
            self.b.ins_void(InstKind::LocalSet(idx, i1));
            let z = self.iconst(Ty::I64, 0);
            let c = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: i1, b: z }, Ty::I8);
            self.b.terminate(Term::Br { cond: c, then_: done, else_: body_b });
        } else {
            let i = self.local_get(idx, Ty::I64);
            let n = if live {
                let p = self.local_get(base, Ty::Ptr);
                self.soa_len(st, p)
            } else {
                self.local_get(len_l, Ty::I64)
            };
            let c = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: i, b: n }, Ty::I8);
            self.b.terminate(Term::Br { cond: c, then_: body_b, else_: done });
        }
        self.b.switch_to(body_b);
        self.defers.push(Vec::new());
        if let Some(n0) = names.first()
            && let Some((sid, _)) = self.decl_sym(n0)
        {
            if by_ref {
                self.vars.insert(sid, Var::Soa { base, idx, st });
            } else {
                let var = self.new_var(sid, soa.elem);
                let v = self.soa_load(st, base, idx);
                self.store_place(Place::Var(var), soa.elem, v);
            }
        }
        if let Some(n1) = names.get(1)
            && let Some((var, _)) = self.sym_var(n1)
        {
            let i = self.local_get(idx, Ty::I64);
            self.store_place(Place::Var(var), TypeId::int(IntTy::Int), V::S(i));
        }
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: Some(post), unlabeled: true, defer_depth: depth });
        self.scoped(body.stmts);
        self.targets.pop();
        self.close_scope();
        self.jump(post);
        self.b.switch_to(post);
        if !reverse {
            let i = self.local_get(idx, Ty::I64);
            let one = self.iconst(Ty::I64, 1);
            let i1 = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: i, b: one }, Ty::I64);
            self.b.ins_void(InstKind::LocalSet(idx, i1));
        }
        self.b.terminate(Term::Jump(head));
        self.b.switch_to(done);
    }

    /// `s[lo:hi]` of any `#soa` array (M7, upstream `lb_build_slice_expr` on `#soa`): an
    /// `#soa` slice whose columns start `lo` elements in, of length `hi - lo`, with the same
    /// bounds check as an ordinary slice.
    pub(super) fn soa_slice(&mut self, e: &'a Expr, x: &'a Expr, lo: Option<&'a Expr>, hi: Option<&'a Expr>) -> V {
        let t = self.ty(e);
        let (base, st) = self.soa_base(x);
        let bl = self.local_of(base);
        let lov = match lo {
            Some(b) => {
                let bt = self.ty(b);
                let v = self.expr(b);
                self.widen_i64(bt, v)
            }
            None => self.iconst(Ty::I64, 0),
        };
        let lol = self.local_of(lov);
        let b0 = self.local_get(bl, Ty::Ptr);
        let n = self.soa_len(st, b0);
        let nl = self.local_of(n);
        let hiv = match hi {
            Some(b) => {
                let bt = self.ty(b);
                let v = self.expr(b);
                self.widen_i64(bt, v)
            }
            None => self.local_get(nl, Ty::I64),
        };
        let hl = self.local_of(hiv);
        match self.ck.check_locs.get(&self.ck.key(e.id.0)).cloned() {
            _ if self.no_bc => {}
            Some(loc) => {
                let (lo1, hi1, n1) = (self.local_get(lol, Ty::I64), self.local_get(hl, Ty::I64), self.local_get(nl, Ty::I64));
                let zero = self.iconst(Ty::I64, 0);
                let le = |s: &mut Self, a: ValueId, b: ValueId| s.b.ins(InstKind::Icmp { cc: IntCC::Sle, ty: Ty::I64, a, b }, Ty::I8);
                let and = |s: &mut Self, a: ValueId, b: ValueId| s.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a, b }, Ty::I8);
                let (a, b, c, d) = (le(self, zero, lo1), le(self, lo1, n1), le(self, lo1, hi1), le(self, hi1, n1));
                let ab = and(self, a, b);
                let cd = and(self, c, d);
                let ok = and(self, ab, cd);
                self.unless(ok, |s| {
                    let (lo2, hi2, n2) = (s.local_get(lol, Ty::I64), s.local_get(hl, Ty::I64), s.local_get(nl, Ty::I64));
                    s.runtime_check("slice_expr_error_lo_hi", &loc, &[lo2, hi2, n2]);
                });
            }
            None => {
                let (lo1, hi1, n1) = (self.local_get(lol, Ty::I64), self.local_get(hl, Ty::I64), self.local_get(nl, Ty::I64));
                self.b.ins_void(InstKind::SliceCheck { lo: lo1, hi: hi1, len: n1 });
            }
        }
        let sizes: Vec<u32> = self.soa_columns(st).iter().map(|&(_, s)| s).collect();
        let offs = self.tt.field_offsets(st).expect("checked layout");
        let fixed = self.soa_info(st).is_some_and(|(s, _)| matches!(s.kind, SoaKind::Fixed | SoaKind::FixedDynamic));
        let (_, rcols) = self.soa_info(t).expect("an #soa slice");
        let r = self.temp(t);
        let rp = self.slot_addr(r);
        for (k, &esize) in sizes.iter().enumerate() {
            let off = offs[k] as u32;
            let b = self.local_get(bl, Ty::Ptr);
            let col = if fixed { self.ptr_add(b, off) } else { self.load(Ty::Ptr, b, off) };
            let lo1 = self.local_get(lol, Ty::I64);
            let p = self.b.ins(InstKind::PtrAdd { ptr: col, idx: Some(lo1), scale: esize, off: 0 }, Ty::Ptr);
            self.store_at(Ty::Ptr, rp, k as u32 * 8, p);
        }
        let (lo1, hi1) = (self.local_get(lol, Ty::I64), self.local_get(hl, Ty::I64));
        let len = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: hi1, b: lo1 }, Ty::I64);
        self.store_at(Ty::I64, rp, rcols as u32 * 8, len);
        V::M(rp)
    }

    /// `soa_zip(..)` (M7, upstream `lb_soa_zip`): each slice's data pointer is a column; the
    /// length is the least of the slices' lengths.
    pub(super) fn soa_zip(&mut self, e: &'a Expr) -> V {
        let ExprKind::Call { args, .. } = e.kind else { unreachable!() };
        let t = self.ty(e);
        let mut parts: Vec<(LocalId, LocalId)> = Vec::new();
        for a in self.exprs(args) {
            let a = match a.kind {
                ExprKind::FieldValue { value, .. } => self.ex(value),
                _ => a,
            };
            let at = self.ty(a);
            let v = self.val(a);
            let m = self.mem_of(v, at);
            let d = self.load(Ty::Ptr, m, 0);
            let n = self.load(Ty::I64, m, 8);
            parts.push((self.local_of(d), self.local_of(n)));
        }
        let len = self.local_get(parts[0].1, Ty::I64);
        let len_l = self.local_of(len);
        for &(_, nl) in &parts[1..] {
            let (a, b) = (self.local_get(len_l, Ty::I64), self.local_get(nl, Ty::I64));
            let lt = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: Ty::I64, a: b, b: a }, Ty::I8);
            let m = self.select(lt, b, a, Ty::I64);
            self.b.ins_void(InstKind::LocalSet(len_l, m));
        }
        let offs = self.tt.field_offsets(t).expect("checked layout");
        let r = self.temp(t);
        let rp = self.slot_addr(r);
        for (k, &(dl, _)) in parts.iter().enumerate() {
            let d = self.local_get(dl, Ty::Ptr);
            self.store_at(Ty::Ptr, rp, offs[k] as u32, d);
        }
        let n = self.local_get(len_l, Ty::I64);
        self.store_at(Ty::I64, rp, offs[parts.len()] as u32, n);
        V::M(rp)
    }

    /// `soa_unzip(s)` (M7, upstream `lb_soa_unzip`): a slice of each column, of `len(s)`.
    pub(super) fn soa_unzip(&mut self, e: &'a Expr) -> Vec<(V, TypeId)> {
        let ExprKind::Call { args, .. } = e.kind else { unreachable!() };
        let a = self.exprs(args)[0];
        let st = self.ty(a);
        let v = self.val(a);
        let m = self.mem_of(v, st);
        let ml = self.local_of(m);
        let (_, cols) = self.soa_info(st).expect("checked #soa slice");
        let Some(TypeKind::Struct(s)) = self.base_kind(st) else { unreachable!() };
        let offs = self.tt.field_offsets(st).expect("checked layout");
        let mut out = Vec::with_capacity(cols);
        for k in 0..cols {
            let Some(TypeKind::MultiPointer(ce)) = self.base_kind(s.fields[k].ty) else { unreachable!("an #soa slice column") };
            let slt = self.tt.slice(ce);
            let p = self.local_get(ml, Ty::Ptr);
            let d = self.load(Ty::Ptr, p, offs[k] as u32);
            let p = self.local_get(ml, Ty::Ptr);
            let n = self.load(Ty::I64, p, offs[cols] as u32);
            let r = self.temp(slt);
            let rp = self.slot_addr(r);
            self.store_at(Ty::Ptr, rp, 0, d);
            self.store_at(Ty::I64, rp, 8, n);
            out.push((V::M(rp), slt));
        }
        out
    }
}
