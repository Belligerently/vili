//! Equality of structs, unions and arrays (M4).
//!
//! As upstream `lb_compare_records` and the array case of `lb_emit_comp`: a type that is
//! simply comparable (`is_type_simple_compare`) is compared bytewise; a struct or union
//! otherwise calls its generated equality procedure (upstream
//! `lb_equal_proc_generate_body`, also the `equal` of its `Type_Info` record); an array
//! compares element by element.

use super::*;

impl<'a> Lower<'a> {
    /// `a == b` or `a != b` for two aggregates of type `t`.
    pub(super) fn compare_aggr(&mut self, op: BinaryOp, t: TypeId, a: V, b: V) -> ValueId {
        let (pa, pb) = (self.mem_of(a, t), self.mem_of(b, t));
        let eq = self.equal_at(t, pa, pb);
        if op == BinaryOp::NotEq {
            let one = self.iconst(Ty::I8, 1);
            self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I8, a: eq, b: one }, Ty::I8)
        } else {
            eq
        }
    }

    /// Whether the values of type `t` at `pa` and `pb` are equal (an `I8` truth value).
    fn equal_at(&mut self, t: TypeId, pa: ValueId, pb: ValueId) -> ValueId {
        let size = self.size(t) as u64;
        if size == 0 {
            return self.iconst(Ty::I8, 1);
        }
        if self.tt.simple_compare(t) {
            // Bytewise (upstream `runtime.memory_equal`).
            let f = self.helper(Helper::StrCmp);
            let n = self.iconst(Ty::I64, size);
            let c = self.b.call_func(f, &[pa, n, pb, n], Some(Ty::I64)).expect("comparison");
            let z = self.iconst(Ty::I64, 0);
            return self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: c, b: z }, Ty::I8);
        }
        // A generated procedure (the comparison creates no blocks here).
        let b = self.tt.base(t).unwrap_or(t);
        let f = self.helper(Helper::Equal(b));
        self.b.call_func(f, &[pa, pb], Some(Ty::I8)).expect("equality")
    }

    /// Element by element: the conjunction of the elements' equalities.
    fn array_equal(&mut self, len: u64, elem: TypeId, pa: ValueId, pb: ValueId) -> ValueId {
        let (la, lb) = (self.local_of(pa), self.local_of(pb));
        let one = self.iconst(Ty::I8, 1);
        let res = self.local_of(one);
        let zero = self.iconst(Ty::I64, 0);
        let i = self.local_of(zero);
        let (head, body, exit) = (self.b.new_block(), self.b.new_block(), self.b.new_block());
        self.b.terminate(Term::Jump(head));
        self.b.switch_to(head);
        let iv = self.local_get(i, Ty::I64);
        let n = self.iconst(Ty::I64, len);
        let lt = self.b.ins(InstKind::Icmp { cc: IntCC::Ult, ty: Ty::I64, a: iv, b: n }, Ty::I8);
        self.b.terminate(Term::Br { cond: lt, then_: body, else_: exit });
        self.b.switch_to(body);
        let es = self.size(elem);
        let iv = self.local_get(i, Ty::I64);
        let (a, b) = (self.local_get(la, Ty::Ptr), self.local_get(lb, Ty::Ptr));
        let xa = self.b.ins(InstKind::PtrAdd { ptr: a, idx: Some(iv), scale: es, off: 0 }, Ty::Ptr);
        let xb = self.b.ins(InstKind::PtrAdd { ptr: b, idx: Some(iv), scale: es, off: 0 }, Ty::Ptr);
        let (x, y) = (self.load_mem(xa, elem), self.load_mem(xb, elem));
        let c = self.compare_v(BinaryOp::Eq, elem, x, y);
        let r = self.local_get(res, Ty::I8);
        let r = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: r, b: c }, Ty::I8);
        self.b.ins_void(InstKind::LocalSet(res, r));
        let iv = self.local_get(i, Ty::I64);
        let one = self.iconst(Ty::I64, 1);
        let next = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: iv, b: one }, Ty::I64);
        self.b.ins_void(InstKind::LocalSet(i, next));
        self.b.terminate(Term::Jump(head));
        self.b.switch_to(exit);
        self.local_get(res, Ty::I8)
    }

    /// The body of the equality procedure of struct, union or array `t` (parameters: the
    /// two value pointers): upstream `lb_equal_proc_generate_body`.
    pub(super) fn equal_proc_body(&mut self, t: TypeId, pa: ValueId, pb: ValueId) {
        if let Some(TypeKind::Array { len, elem } | TypeKind::EnumArray { len, elem, .. }) = self.base_kind(t) {
            let r = self.array_equal(len, elem, pa, pb);
            self.b.terminate(Term::Ret(Some(r)));
            return;
        }
        let ret = |l: &mut Self, v: u64| {
            let r = l.iconst(Ty::I8, v);
            l.b.terminate(Term::Ret(Some(r)));
        };
        let (la, lb) = (self.local_of(pa), self.local_of(pb));
        let same = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::Ptr, a: pa, b: pb }, Ty::I8);
        let (yes, diff, no) = (self.b.new_block(), self.b.new_block(), self.b.new_block());
        self.b.terminate(Term::Br { cond: same, then_: yes, else_: diff });
        self.b.switch_to(yes);
        ret(self, 1);
        self.b.switch_to(no);
        ret(self, 0);
        self.b.switch_to(diff);
        match self.base_kind(t) {
            Some(TypeKind::Struct(st)) => {
                let offs = self.tt.field_offsets(t).expect("checked layout");
                for (i, f) in st.fields.iter().enumerate() {
                    let (a, b) = (self.local_get(la, Ty::Ptr), self.local_get(lb, Ty::Ptr));
                    let (fa, fb) = (self.ptr_add(a, offs[i] as u32), self.ptr_add(b, offs[i] as u32));
                    let (x, y) = (self.load_mem(fa, f.ty), self.load_mem(fb, f.ty));
                    let ok = self.compare_v(BinaryOp::Eq, f.ty, x, y);
                    let next = self.b.new_block();
                    self.b.terminate(Term::Br { cond: ok, then_: next, else_: no });
                    self.b.switch_to(next);
                }
                ret(self, 1);
            }
            Some(TypeKind::Union(u)) => {
                let (a, b) = (self.local_get(la, Ty::Ptr), self.local_get(lb, Ty::Ptr));
                let (ta, tb) = (self.read_tag(t, a), self.read_tag(t, b));
                let tl = self.local_of(ta);
                let same_tag = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: ta, b: tb }, Ty::I8);
                let cases = self.b.new_block();
                self.b.terminate(Term::Br { cond: same_tag, then_: cases, else_: no });
                self.b.switch_to(cases);
                if !u.no_nil {
                    // Both nil.
                    let tag = self.local_get(tl, Ty::I64);
                    let z = self.iconst(Ty::I64, 0);
                    let is_nil = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: tag, b: z }, Ty::I8);
                    let next = self.b.new_block();
                    self.b.terminate(Term::Br { cond: is_nil, then_: yes, else_: next });
                    self.b.switch_to(next);
                }
                for &v in u.variants.iter() {
                    let want = self.variant_tag(t, v);
                    let tag = self.local_get(tl, Ty::I64);
                    let w = self.iconst(Ty::I64, want);
                    let hit = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: Ty::I64, a: tag, b: w }, Ty::I8);
                    let (case, next) = (self.b.new_block(), self.b.new_block());
                    self.b.terminate(Term::Br { cond: hit, then_: case, else_: next });
                    self.b.switch_to(case);
                    let (a, b) = (self.local_get(la, Ty::Ptr), self.local_get(lb, Ty::Ptr));
                    let (x, y) = (self.load_mem(a, v), self.load_mem(b, v));
                    let ok = self.compare_v(BinaryOp::Eq, v, x, y);
                    self.b.terminate(Term::Ret(Some(ok)));
                    self.b.switch_to(next);
                }
                ret(self, 0);
            }
            _ => unreachable!("equality procedure of a non-record type"),
        }
    }
}
