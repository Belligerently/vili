//! Lowering of array programming (M7, `check::arrayops`): the operators on fixed arrays,
//! enumerated arrays and `#simd` vectors, as straight-line scalar code per element (the
//! checker bounds the count). An operand of another type is broadcast to every element
//! (upstream `lb_emit_arith_array`, which also works element by element).

use super::*;

impl<'a> Lower<'a> {
    /// (count, element) of a fixed array, enumerated array or `#simd` vector.
    pub(super) fn vector_parts(&self, t: TypeId) -> Option<(u64, TypeId)> {
        self.tt.vector_shape(t)
    }

    /// The innermost element type of `t`.
    pub(super) fn innermost(&self, t: TypeId) -> TypeId {
        let mut t = t;
        while let Some((_, e)) = self.vector_parts(t) {
            t = e;
        }
        t
    }

    /// `l op r` with the result type `t`, an array or `#simd` vector.
    pub(super) fn array_binary(&mut self, op: BinaryOp, l: &'a Expr, r: &'a Expr, t: TypeId) -> V {
        let core = self.innermost(t);
        // An untyped constant operand takes the innermost element type.
        let target = |s: &Self, x: &Expr| {
            let xt = s.ty(x);
            if xt.is_untyped() { core } else { xt }
        };
        let (lt, rt) = (target(self, l), target(self, r));
        let ab = self.vals_list(&[l, r], Some(&[lt, rt]));
        self.elementwise(op, t, (ab[0], lt), (ab[1], rt))
    }

    /// `a op b` of type `t`: element by element where an operand has type `t`, else that
    /// operand (a value of an element type) broadcast.
    pub(super) fn elementwise(&mut self, op: BinaryOp, t: TypeId, a: (V, TypeId), b: (V, TypeId)) -> V {
        let Some((len, elem)) = self.vector_parts(t) else {
            let (x, y) = (self.scalar_of(a.0, t), self.scalar_of(b.0, t));
            return V::S(self.arith_any(op, t, t, x, y));
        };
        // A 128-bit `#simd` vector: one vector instruction (M7.5).
        if let Some(v) = self.v128_binary(op, t, a, b) {
            return v;
        }
        let es = self.size(elem);
        let res = self.temp(t);
        let (pa, pb) = (self.part_base(a, t), self.part_base(b, t));
        for i in 0..len as u32 {
            let ai = self.part(a, pa, elem, i * es);
            let bi = self.part(b, pb, elem, i * es);
            let v = self.elementwise(op, elem, ai, bi);
            let d = self.slot_addr(res);
            let d = self.ptr_add(d, i * es);
            self.store_mem(d, elem, v);
        }
        V::M(self.slot_addr(res))
    }

    /// The address of an operand that has the type `t` (indexed), else None (broadcast).
    fn part_base(&mut self, x: (V, TypeId), t: TypeId) -> Option<ValueId> {
        if self.tt.identical(x.1, t) { Some(self.mem_of(x.0, t)) } else { None }
    }

    /// Element at `off` of an operand whose address is `base`, or the operand itself.
    fn part(&mut self, x: (V, TypeId), base: Option<ValueId>, elem: TypeId, off: u32) -> (V, TypeId) {
        match base {
            Some(p) => {
                let a = self.ptr_add(p, off);
                let v = if self.agg(elem) { V::M(a) } else { self.load_mem(a, elem) };
                (v, elem)
            }
            None => x,
        }
    }

    /// A scalar value of type `t` (loaded when it is in memory).
    fn scalar_of(&mut self, v: V, t: TypeId) -> ValueId {
        match v {
            V::S(x) => x,
            V::M(p) => Self::scalar(self.load_mem(p, t)),
        }
    }

    /// `op x` of the array or `#simd` type `t`, element by element.
    pub(super) fn array_unary(&mut self, op: UnaryOp, x: &'a Expr, t: TypeId) -> V {
        let v = self.val(x);
        self.unary_elements(op, t, v)
    }

    fn unary_elements(&mut self, op: UnaryOp, t: TypeId, v: V) -> V {
        let Some((len, elem)) = self.vector_parts(t) else {
            if self.mt(t).core() == Core::F16 {
                return if op == UnaryOp::Neg { self.float_like_neg(t, v) } else { v };
            }
            let x = self.scalar_of(v, t);
            return V::S(self.unary_scalar(op, t, x));
        };
        if let (Some((l, _)), UnaryOp::Neg | UnaryOp::BitNot) = (self.v128_lanes(t), op) {
            // One vector instruction (M7.5).
            let p = self.mem_of(v, t);
            let x = self.load(Ty::V128, p, 0);
            let vop = if op == UnaryOp::Neg { VecUn::Neg } else { VecUn::Not };
            let r = self.b.ins(InstKind::VUn { op: vop, lanes: l, a: x }, Ty::V128);
            return self.v128_result(t, r);
        }
        let es = self.size(elem);
        let res = self.temp(t);
        let p = self.mem_of(v, t);
        for i in 0..len as u32 {
            let a = self.ptr_add(p, i * es);
            let e = if self.agg(elem) { V::M(a) } else { self.load_mem(a, elem) };
            let r = self.unary_elements(op, elem, e);
            let d = self.slot_addr(res);
            let d = self.ptr_add(d, i * es);
            self.store_mem(d, elem, r);
        }
        V::M(self.slot_addr(res))
    }
}
