//! Unions: tags, construction and type switches (moved from `lower.rs`, M4).

use super::*;

impl<'a> Lower<'a> {
    /// A union's tag: (offset, OIR type), or None for a nil-tagged single-pointer union.
    pub(super) fn union_tag(&mut self, t: TypeId) -> Option<(u32, Ty)> {
        let tb = self.tt.union_tag_bytes(t).expect("checked layout") as u32;
        if tb == 0 {
            return None;
        }
        let Some(TypeKind::Union(u)) = self.base_kind(t) else { unreachable!() };
        let max = u.variants.iter().map(|&v| self.size(v)).max().unwrap_or(0);
        let ty = match tb {
            1 => Ty::I8,
            2 => Ty::I16,
            4 => Ty::I32,
            _ => Ty::I64,
        };
        Some((max.next_multiple_of(tb), ty))
    }

    /// The tag value of variant `v` (upstream `union_variant_index`: 1-based, 0-based for
    /// `#no_nil` unions; 1 for a non-nil single-pointer union).
    pub(super) fn variant_tag(&mut self, t: TypeId, v: TypeId) -> u64 {
        if self.union_tag(t).is_none() {
            return 1;
        }
        let Some(TypeKind::Union(u)) = self.base_kind(t) else { unreachable!() };
        let i = u.variants.iter().position(|&x| x == v).expect("variant") as u64;
        if u.no_nil { i } else { i + 1 }
    }

    /// The tag of the union at `p` widened to `I64` (pointer unions: 1 when non-nil).
    pub(super) fn read_tag(&mut self, t: TypeId, p: ValueId) -> ValueId {
        match self.union_tag(t) {
            Some((off, ty)) => {
                let v = self.load(ty, p, off);
                if ty == Ty::I64 { v } else { self.b.ins(InstKind::Cast { op: CastOp::Zext, from: ty, to: Ty::I64, a: v }, Ty::I64) }
            }
            None => {
                let v = self.load(Ty::Ptr, p, 0);
                let z = self.iconst(Ty::Ptr, 0);
                let ne = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::Ptr, a: v, b: z }, Ty::I8);
                self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: ne }, Ty::I64)
            }
        }
    }

    /// Does the union at `p` hold variant `vt`?
    pub(super) fn has_variant(&mut self, ut: TypeId, p: ValueId, vt: TypeId) -> ValueId {
        let tag = self.read_tag(ut, p);
        let want = self.variant_tag(ut, vt);
        let w = self.iconst(Ty::I64, want);
        self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: tag, b: w }, Ty::I8)
    }

    /// Build a union of type `t` holding `v` of variant type `vt`.
    pub(super) fn make_union(&mut self, t: TypeId, vt: TypeId, v: V) -> V {
        let s = self.temp(t);
        let p = self.slot_addr(s);
        let size = self.size(t);
        self.memzero(p, size);
        self.store_mem(p, vt, v);
        if let Some((off, ty)) = self.union_tag(t) {
            let tag = self.variant_tag(t, vt);
            let tv = self.iconst(ty, tag);
            self.store_at(ty, p, off, tv);
        }
        V::M(p)
    }

    pub(super) fn type_switch(&mut self, label: Option<Name>, by_ref: bool, x: &'a Expr, clauses: &'a [CaseClause]) {
        let ut = self.ty(x);
        let xv = self.val(x);
        let up = self.mem_of(xv, ut);
        // `switch v in u` switches on a copy, `switch &v in u` on the union itself.
        let up = if by_ref {
            up
        } else {
            let s = self.temp(ut);
            let d = self.slot_addr(s);
            let size = self.size(ut);
            self.copy(d, up, size);
            d
        };
        let ul = self.local_of(up);
        // An `any` switches on its typeid.
        let is_any = ut.core() == Core::Any;
        let tag = if is_any { self.load(Ty::I64, up, 8) } else { self.read_tag(ut, up) };
        let tagl = self.local_of(tag);
        let bodies: Vec<BlockId> = clauses.iter().map(|_| self.b.new_block()).collect();
        let done = self.b.new_block();
        let default = clauses.iter().position(|c| c.items.is_empty());
        for (ci, cl) in clauses.iter().enumerate() {
            for &item in self.ls(cl.items) {
                let CaseItem::Single(te) = item else { unreachable!() };
                let te = self.ex(te);
                let vt = self.ty(te);
                let want = match vt {
                    TypeId::UNTYPED_NIL => 0,
                    _ if is_any => self.tt.typeid_of(vt),
                    _ => self.variant_tag(ut, vt),
                };
                let next = self.b.new_block();
                let tv = self.local_get(tagl, Ty::I64);
                let w = self.iconst(Ty::I64, want);
                let c = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: tv, b: w }, Ty::I8);
                self.b.terminate(Term::Br { cond: c, then_: bodies[ci], else_: next });
                self.b.switch_to(next);
            }
        }
        self.jump(default.map_or(done, |d| bodies[d]));
        let depth = self.defers.len();
        self.targets.push(Target { label: label.map(|l| l.sym), brk: done, cont: None, unlabeled: true, defer_depth: depth });
        for (ci, cl) in clauses.iter().enumerate() {
            self.b.switch_to(bodies[ci]);
            self.defers.push(Vec::new());
            if let Some(&sid) = self.ck.clause_syms.get(&self.ck.key(cl.span.lo))
                && let SymKind::Var { ty, .. } = self.ck.syms[sid].kind
                && self.ck.syms[sid].name.is_some_and(|n| self.f.str(n) != "_")
            {
                let up = self.local_get(ul, Ty::Ptr);
                // An `any` case of one type binds what its data points to.
                let up = if is_any && ty.core() != Core::Any { self.load(Ty::Ptr, up, 0) } else { up };
                if by_ref {
                    let l = self.local_of(up);
                    self.vars.insert(sid, Var::Ind(l));
                } else {
                    let var = self.new_var(sid, ty);
                    let v = self.load_mem(up, ty);
                    self.store_place(Place::Var(var), ty, v);
                }
            }
            for &st in self.ls(cl.body) {
                self.stmt(self.st(st));
            }
            self.close_scope();
            self.jump(done);
        }
        self.targets.pop();
        self.b.switch_to(done);
    }

    pub(super) fn branch(&mut self, cond: &'a Expr, then_: BlockId, else_: BlockId) {
        let c = self.expr(cond);
        self.b.terminate(Term::Br { cond: c, then_, else_ });
    }
}
