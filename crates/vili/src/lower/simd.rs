//! Lowering of the `simd_*` intrinsics (M4). `#simd[N]T` values are memory aggregates;
//! each operation is expanded into straight-line per-lane scalar code with the official
//! compiler's lane semantics (`lb_build_builtin_simd_proc`, dev-2026-12):
//! - `simd_shl`/`simd_shr`: Odin shifts (an amount >= the bit width gives 0, or the sign
//!   fill for signed `shr`); the `_masked` forms mask the amount to `bits-1` first;
//! - `simd_lanes_*`: all-ones or zero lanes of the unsigned integer of the lane's size
//!   (float `ne` is unordered, the others ordered);
//! - `simd_min`/`simd_max`: `a < b ? a : b` (ordered for floats);
//! - `simd_extract_msbs`/`lsbs`: a `bit_set[0..<N]` of the lanes' top/bottom bits;
//! - `simd_select`: a lane's condition is true when non-zero.
//!
//! The reductions are folded in lane order. Upstream calls `llvm.vector.reduce.fmin/fmax`
//! for float `simd_reduce_min/max`, whose NaN handling may differ (documented limitation).

use super::*;
use crate::check::intrinsics::SimdOp;

impl<'a> Lower<'a> {
    fn simd_parts(&self, t: TypeId) -> (u32, TypeId) {
        match self.base_kind(t) {
            Some(TypeKind::Simd { len, elem }) => (len as u32, elem),
            _ => unreachable!("checked #simd type"),
        }
    }

    /// The integer type of `ty`'s size (lane bits viewed as an integer).
    fn int_view(ty: Ty) -> Ty {
        match ty.bytes() {
            1 => Ty::I8,
            2 => Ty::I16,
            4 => Ty::I32,
            _ => Ty::I64,
        }
    }

    /// The address of lane `idx & (n - 1)` of the vector at `p` (M7: a non-constant
    /// `simd_extract`/`simd_replace` index; out of range is poison upstream, and the mask
    /// keeps the access inside the vector, whose length is a power of two).
    fn dynamic_lane(&mut self, p: ValueId, idx: ValueId, n: u32, es: u32) -> ValueId {
        let m = self.iconst(Ty::I64, (n - 1) as u64);
        let i = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a: idx, b: m }, Ty::I64);
        self.b.ins(InstKind::PtrAdd { ptr: p, idx: Some(i), scale: es, off: 0 }, Ty::Ptr)
    }

    /// A new value of type `t` whose element `k` is element `idx[k]` of the concatenated
    /// `srcs` (each `n` elements of `elem`); the indices are checked constants (M7:
    /// `swizzle`, `simd_shuffle`).
    pub(super) fn permute_lanes(&mut self, srcs: &[ValueId], n: u32, elem: TypeId, idx: &[&'a Expr], t: TypeId) -> V {
        let es = self.size(elem);
        let s = self.temp(t);
        for (k, i) in idx.iter().enumerate() {
            let i = match self.ck.const_of(i.id) {
                Some(ConstVal::Int(v)) => v.to_i128().expect("checked index") as u32,
                _ => unreachable!("checked constant index"),
            };
            let src = self.ptr_add(srcs[(i / n) as usize], (i % n) * es);
            let d = self.slot_addr(s);
            let d = self.ptr_add(d, k as u32 * es);
            self.copy(d, src, es);
        }
        V::M(self.slot_addr(s))
    }

    /// `swizzle(x, idx..)` (M7): a new array or `#simd` value of the picked elements.
    pub(super) fn swizzle_call(&mut self, e: &'a Expr) -> V {
        let ExprKind::Call { args, .. } = e.kind else { unreachable!() };
        let args = self.exprs(args);
        let xt = self.ty(args[0]);
        let (n, elem) = match self.base_kind(xt) {
            Some(TypeKind::Array { len, elem } | TypeKind::Simd { len, elem }) => (len as u32, elem),
            _ => unreachable!("checked swizzle operand"),
        };
        let v = self.val(args[0]);
        let src = self.mem_of(v, xt);
        let t = self.ty(e);
        self.permute_lanes(&[src], n, elem, &args[1..], t)
    }

    pub(super) fn simd(&mut self, op: SimdOp, e: &'a Expr) -> Vec<(V, TypeId)> {
        use SimdOp::*;
        let ExprKind::Call { args, .. } = e.kind else { unreachable!() };
        let args = self.exprs(args);
        let t = self.ty(e);
        // `simd_shuffle(a, b, idx..)` (M7): lanes of `a` then `b`, picked by constants.
        if op == Shuffle {
            let vt = self.ty(args[0]);
            let vals = self.vals_list(&args[..2], Some(&[vt, vt]));
            let srcs: Vec<ValueId> = vals.into_iter().map(|v| self.mem_of(v, vt)).collect();
            let (n, elem) = self.simd_parts(vt);
            return vec![(self.permute_lanes(&srcs, n, elem, &args[2..], t), t)];
        }
        if op == Indices {
            let (n, elem) = self.simd_parts(t);
            let ety = self.sty(elem);
            let es = self.size(elem);
            let s = self.temp(t);
            for k in 0..n {
                let bits = match ety {
                    Ty::F32 => (k as f32).to_bits() as u64,
                    Ty::F64 => (k as f64).to_bits(),
                    _ => k as u64,
                };
                let it = Self::int_view(ety);
                let v = self.iconst(it, bits);
                let p = self.slot_addr(s);
                self.store_at(it, p, k * es, v);
            }
            return vec![(V::M(self.slot_addr(s)), t)];
        }
        let tys: Vec<TypeId> = match op {
            Extract | Replace => {
                let mut v = vec![self.ty(args[0]), TypeId::int(IntTy::Uint)];
                if op == Replace {
                    v.push(self.simd_parts(self.ty(args[0])).1);
                }
                v
            }
            // A scalar operand was broadcast by the checker: it takes the vector type of its
            // position (the result's for `simd_select`'s values, the first operand's else).
            _ => {
                let vt = if op == Select { t } else { self.ty(args[0]) };
                args.iter().map(|a| if self.ty(a).core() == Core::Simd { self.ty(a) } else { vt }).collect()
            }
        };
        let vals = self.vals_list(&args, Some(&tys));
        let vt = tys[0];
        let (n, elem) = self.simd_parts(vt);
        let ety = self.sty(elem);
        let ity = Self::int_view(ety);
        let es = self.size(elem);
        let ptrs: Vec<Option<ValueId>> = vals
            .iter()
            .zip(&tys)
            .map(|(&v, &t)| match v {
                V::M(p) if t.core() == Core::Simd => Some(p),
                _ => None,
            })
            .collect();
        let pa = ptrs[0].expect("vector operand in memory");
        let lane = |s: &mut Self, p: ValueId, ty: Ty, k: u32| s.load(ty, p, k * es);
        match op {
            Extract => {
                let k = self.ck.const_of(args[1].id).and_then(|v| match v {
                    ConstVal::Int(i) => i.to_i128(),
                    _ => None,
                });
                let v = match k {
                    Some(k) => lane(self, pa, ety, k as u32),
                    None => {
                        let p = self.dynamic_lane(pa, Self::scalar(vals[1]), n, es);
                        self.load(ety, p, 0)
                    }
                };
                return vec![(V::S(v), elem)];
            }
            ReduceMin | ReduceMax | ReduceAnd | ReduceOr | ReduceXor => {
                let mut acc = lane(self, pa, ety, 0);
                for k in 1..n {
                    let x = lane(self, pa, ety, k);
                    acc = match op {
                        ReduceAnd => self.b.ins(InstKind::Bin { op: BinOp::And, ty: ety, a: acc, b: x }, ety),
                        ReduceOr => self.b.ins(InstKind::Bin { op: BinOp::Or, ty: ety, a: acc, b: x }, ety),
                        ReduceXor => self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: ety, a: acc, b: x }, ety),
                        _ => {
                            let rel = if op == ReduceMin { BinaryOp::Lt } else { BinaryOp::Gt };
                            let c = self.compare(rel, elem, x, acc);
                            self.select_lane(c, x, acc, ety)
                        }
                    };
                }
                return vec![(V::S(acc), elem)];
            }
            ExtractLsbs | ExtractMsbs => {
                let rty = self.sty(t);
                let mut acc = self.iconst(rty, 0);
                for k in 0..n {
                    let x = lane(self, pa, ity, k);
                    let bit = if op == ExtractMsbs {
                        let sh = self.iconst(ity, ity.bits() as u64 - 1);
                        self.b.ins(InstKind::Bin { op: BinOp::LShr, ty: ity, a: x, b: sh }, ity)
                    } else {
                        let one = self.iconst(ity, 1);
                        self.b.ins(InstKind::Bin { op: BinOp::And, ty: ity, a: x, b: one }, ity)
                    };
                    let bit = self.resize_int(bit, ity, rty);
                    let sh = self.iconst(rty, k as u64);
                    let bit = self.b.ins(InstKind::Bin { op: BinOp::Shl, ty: rty, a: bit, b: sh }, rty);
                    acc = self.b.ins(InstKind::Bin { op: BinOp::Or, ty: rty, a: acc, b: bit }, rty);
                }
                return vec![(V::S(acc), t)];
            }
            _ => {}
        }
        // Lane-wise operations with a vector result.
        let s = self.temp(t);
        let (_, relem) = self.simd_parts(t);
        let rty = self.sty(relem);
        let res = self.slot_addr(s);
        if op == Replace {
            let size = self.size(t);
            self.copy(res, pa, size);
            let v = Self::scalar(vals[2]);
            match self.ck.const_of(args[1].id) {
                Some(ConstVal::Int(i)) => {
                    let k = i.to_i128().expect("checked index") as u32;
                    self.store_at(ety, res, k * es, v);
                }
                _ => {
                    let p = self.dynamic_lane(res, Self::scalar(vals[1]), n, es);
                    self.store_at(ety, p, 0, v);
                }
            }
            return vec![(V::M(res), t)];
        }
        let pb = ptrs.get(1).copied().flatten();
        let m = self.mt(elem);
        for k in 0..n {
            let r = match op {
                Add | Sub | Mul | Div | BitAnd | BitOr | BitXor | BitAndNot => {
                    let bop = match op {
                        Add => BinaryOp::Add,
                        Sub => BinaryOp::Sub,
                        Mul => BinaryOp::Mul,
                        Div => BinaryOp::Quo,
                        BitAnd => BinaryOp::And,
                        BitOr => BinaryOp::Or,
                        BitXor => BinaryOp::Xor,
                        _ => BinaryOp::AndNot,
                    };
                    let x = lane(self, pa, ety, k);
                    let y = lane(self, pb.unwrap(), ety, k);
                    self.arith(bop, m, m, x, y)
                }
                Shl | Shr | ShlMasked | ShrMasked => {
                    let (_, belem) = self.simd_parts(tys[1]);
                    let bty = self.sty(belem);
                    let bes = self.size(belem);
                    let x = lane(self, pa, ety, k);
                    let mut y = self.load(bty, pb.unwrap(), k * bes);
                    if matches!(op, ShlMasked | ShrMasked) {
                        let mask = self.iconst(bty, ety.bits() as u64 - 1);
                        y = self.b.ins(InstKind::Bin { op: BinOp::And, ty: bty, a: y, b: mask }, bty);
                    }
                    let bop = if matches!(op, Shl | ShlMasked) { BinaryOp::Shl } else { BinaryOp::Shr };
                    self.arith(bop, m, belem, x, y)
                }
                Neg => {
                    let x = lane(self, pa, ety, k);
                    let u = if ety.is_float() { UnOp::FNeg } else { UnOp::Neg };
                    self.b.ins(InstKind::Un { op: u, ty: ety, a: x }, ety)
                }
                Abs if ety.is_float() => {
                    // Clear the sign bit.
                    let x = lane(self, pa, ity, k);
                    let mask = self.iconst(ity, (1u64 << (ity.bits() - 1)) - 1);
                    let r = self.b.ins(InstKind::Bin { op: BinOp::And, ty: ity, a: x, b: mask }, ity);
                    self.store_at(ity, res, k * es, r);
                    continue;
                }
                Abs if elem.signed() => {
                    let x = lane(self, pa, ety, k);
                    let zero = self.iconst(ety, 0);
                    let neg = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: ety, a: x, b: zero }, Ty::I8);
                    let nx = self.b.ins(InstKind::Un { op: UnOp::Neg, ty: ety, a: x }, ety);
                    self.sel_int(neg, nx, x, ety)
                }
                Abs => lane(self, pa, ety, k),
                Min | Max => {
                    let x = lane(self, pa, ety, k);
                    let y = lane(self, pb.unwrap(), ety, k);
                    let rel = if op == Min { BinaryOp::Lt } else { BinaryOp::Gt };
                    let c = self.compare(rel, elem, x, y);
                    self.select_lane(c, x, y, ety)
                }
                LanesEq | LanesNe | LanesLt | LanesLe | LanesGt | LanesGe => {
                    let rel = match op {
                        LanesEq => BinaryOp::Eq,
                        LanesNe => BinaryOp::NotEq,
                        LanesLt => BinaryOp::Lt,
                        LanesLe => BinaryOp::LtEq,
                        LanesGt => BinaryOp::Gt,
                        _ => BinaryOp::GtEq,
                    };
                    let x = lane(self, pa, ety, k);
                    let y = lane(self, pb.unwrap(), ety, k);
                    let c = self.compare(rel, elem, x, y);
                    let w = self.resize_int(c, Ty::I8, rty);
                    self.b.ins(InstKind::Un { op: UnOp::Neg, ty: rty, a: w }, rty)
                }
                Select => {
                    // args: cond, true-values, false-values.
                    let cty = ety;
                    let c = lane(self, pa, cty, k);
                    let zero = self.iconst(cty, 0);
                    let nz = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: cty, a: c, b: zero }, Ty::I8);
                    let (_, xe) = self.simd_parts(tys[1]);
                    let xes = self.size(xe);
                    let xty = Self::int_view(self.sty(xe));
                    let x = self.load(xty, pb.unwrap(), k * xes);
                    let y = self.load(xty, ptrs[2].unwrap(), k * xes);
                    let r = self.sel_int(nz, x, y, xty);
                    self.store_at(xty, res, k * xes, r);
                    continue;
                }
                Extract | Replace | ReduceMin | ReduceMax | ReduceAnd | ReduceOr | ReduceXor | ExtractLsbs | ExtractMsbs | Indices | Shuffle => unreachable!(),
            };
            let res_es = self.size(relem);
            self.store_at(rty, res, k * res_es, r);
        }
        vec![(V::M(res), t)]
    }

    /// `c ? a : b` for one lane of type `ty` (floats are selected through their bits).
    fn select_lane(&mut self, c: ValueId, a: ValueId, b: ValueId, ty: Ty) -> ValueId {
        if !ty.is_float() {
            return self.sel_int(c, a, b, ty);
        }
        let it = Self::int_view(ty);
        let s = self.raw_temp(2 * ty.bytes(), ty.bytes());
        let p = self.slot_addr(s);
        self.store_at(ty, p, 0, a);
        self.store_at(ty, p, ty.bytes(), b);
        let ai = self.load(it, p, 0);
        let bi = self.load(it, p, ty.bytes());
        let r = self.sel_int(c, ai, bi, it);
        self.store_at(it, p, 0, r);
        self.load(ty, p, 0)
    }

    /// Zero-extend or truncate integer `v` from `from` to `to`.
    pub(super) fn resize_int(&mut self, v: ValueId, from: Ty, to: Ty) -> ValueId {
        if from.bits() == to.bits() {
            return v;
        }
        let op = if to.bits() > from.bits() { CastOp::Zext } else { CastOp::Trunc };
        self.b.ins(InstKind::Cast { op, from, to, a: v }, to)
    }
}
