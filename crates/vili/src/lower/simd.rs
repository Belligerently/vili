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
use crate::check::intrinsics::{SimdOp, TargetOp};

impl<'a> Lower<'a> {
    /// The lanes of `t` when it is a 128-bit `#simd` vector that the OIR vector
    /// instructions handle (M7.5): integer lanes of 8 to 64 bits or `f32`/`f64` lanes.
    /// `f16`, endian-specific, boolean, pointer and 128-bit lanes keep the per-lane scalar
    /// lowering, as do vectors of other sizes.
    pub(super) fn v128_lanes(&mut self, t: TypeId) -> Option<(Lanes, TypeId)> {
        let Some(TypeKind::Simd { len, elem }) = self.base_kind(t) else { return None };
        if !matches!(elem.core(), Core::Int(_) | Core::F32 | Core::F64) || self.size(elem) > 8 {
            return None;
        }
        let ety = self.sty(elem);
        Lanes::of(ety, len as u32).map(|l| (l, elem))
    }

    /// The `V128` of a vector operand of type `t`, or the scalar operand `x` (a lane value)
    /// in every lane.
    pub(super) fn v128_of(&mut self, x: (V, TypeId), t: TypeId, l: Lanes) -> ValueId {
        if self.tt.identical(x.1, t) {
            let p = self.mem_of(x.0, t);
            self.load(Ty::V128, p, 0)
        } else {
            let a = match x.0 {
                V::S(v) => v,
                V::M(p) => self.load(l.lane(), p, 0),
            };
            self.b.ins(InstKind::VSplat { lanes: l, a }, Ty::V128)
        }
    }

    /// A new value of the 128-bit `#simd` type `t` holding `v`.
    pub(super) fn v128_result(&mut self, t: TypeId, v: ValueId) -> V {
        let s = self.temp(t);
        let p = self.slot_addr(s);
        self.store_at(Ty::V128, p, 0, v);
        V::M(self.slot_addr(s))
    }

    /// `a op b` lane by lane with one vector instruction, when the lanes allow it.
    pub(super) fn v128_binary(&mut self, op: BinaryOp, t: TypeId, a: (V, TypeId), b: (V, TypeId)) -> Option<V> {
        let (l, _) = self.v128_lanes(t)?;
        let vop = match op {
            BinaryOp::Add => VecOp::Add,
            BinaryOp::Sub => VecOp::Sub,
            BinaryOp::Mul => VecOp::Mul,
            BinaryOp::Quo => VecOp::Div,
            BinaryOp::And => VecOp::And,
            BinaryOp::Or => VecOp::Or,
            BinaryOp::Xor => VecOp::Xor,
            BinaryOp::AndNot => VecOp::AndNot,
            _ => return None,
        };
        if !vop.allows(l) {
            return None;
        }
        let x = self.v128_of(a, t, l);
        let y = self.v128_of(b, t, l);
        let r = self.b.ins(InstKind::VBin { op: vop, lanes: l, a: x, b: y }, Ty::V128);
        Some(self.v128_result(t, r))
    }

    pub(super) fn simd_parts(&self, t: TypeId) -> (u32, TypeId) {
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
        if op as u32 >= SatAdd as u32 {
            return self.simd_more(op, e);
        }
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
                let mut v = vec![self.ty(args[0]), self.ty(args[1])];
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
                        let p = {
                            let it = self.sty(tys[1]);
                            let iv = self.resize_int(Self::scalar(vals[1]), it, Ty::I64);
                            self.dynamic_lane(pa, iv, n, es)
                        };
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
                        _ if ety.is_float() => self.reduce_fminmax(op == ReduceMin, elem, acc, x),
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
                    let p = {
                        let it = self.sty(tys[1]);
                        let iv = self.resize_int(Self::scalar(vals[1]), it, Ty::I64);
                        self.dynamic_lane(res, iv, n, es)
                    };
                    self.store_at(ety, p, 0, v);
                }
            }
            return vec![(V::M(res), t)];
        }
        let pb = ptrs.get(1).copied().flatten();
        if let Some(v) = self.simd_v128(op, t, vt, &vals, &tys) {
            return vec![(v, t)];
        }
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
                _ => unreachable!("handled above or by `simd_more`"),
            };
            let res_es = self.size(relem);
            self.store_at(rty, res, k * res_es, r);
        }
        vec![(V::M(res), t)]
    }

    /// A lane-wise `simd_*` operation as vector instructions (M7.5), when the operand
    /// (and result) lanes allow it; `None` keeps the per-lane lowering.
    fn simd_v128(&mut self, op: SimdOp, t: TypeId, vt: TypeId, vals: &[V], tys: &[TypeId]) -> Option<V> {
        use SimdOp::*;
        let (l, elem) = self.v128_lanes(vt)?;
        let arg = |s: &mut Self, k: usize| s.v128_of((vals[k], tys[k]), tys[k], l);
        let bin = |op| match op {
            Add => Some(BinaryOp::Add),
            Sub => Some(BinaryOp::Sub),
            Mul => Some(BinaryOp::Mul),
            Div => Some(BinaryOp::Quo),
            BitAnd => Some(BinaryOp::And),
            BitOr => Some(BinaryOp::Or),
            BitXor => Some(BinaryOp::Xor),
            BitAndNot => Some(BinaryOp::AndNot),
            _ => None,
        };
        if let Some(b) = bin(op) {
            return self.v128_binary(b, t, (vals[0], tys[0]), (vals[1], tys[1]));
        }
        let r = match op {
            Neg => {
                let x = arg(self, 0);
                self.b.ins(InstKind::VUn { op: VecUn::Neg, lanes: l, a: x }, Ty::V128)
            }
            Min | Max => {
                let vop = match (op, l.is_float(), elem.signed()) {
                    (Min, true, _) => VecOp::FMin,
                    (Max, true, _) => VecOp::FMax,
                    (Min, false, true) => VecOp::SMin,
                    (Max, false, true) => VecOp::SMax,
                    (Min, false, false) => VecOp::UMin,
                    _ => VecOp::UMax,
                };
                if !vop.allows(l) {
                    return None;
                }
                let (x, y) = (arg(self, 0), arg(self, 1));
                self.b.ins(InstKind::VBin { op: vop, lanes: l, a: x, b: y }, Ty::V128)
            }
            LanesEq | LanesNe | LanesLt | LanesLe | LanesGt | LanesGe => {
                // The result: unsigned lanes of the same size, all ones or zero.
                let cc = if l.is_float() {
                    VecCC::Float(match op {
                        LanesEq => FloatCC::Eq,
                        LanesNe => FloatCC::Ne,
                        LanesLt => FloatCC::Lt,
                        LanesLe => FloatCC::Le,
                        LanesGt => FloatCC::Gt,
                        _ => FloatCC::Ge,
                    })
                } else {
                    let sg = elem.signed();
                    VecCC::Int(match op {
                        LanesEq => IntCC::Eq,
                        LanesNe => IntCC::Ne,
                        LanesLt if sg => IntCC::Slt,
                        LanesLt => IntCC::Ult,
                        LanesLe if sg => IntCC::Sle,
                        LanesLe => IntCC::Ule,
                        LanesGt if sg => IntCC::Sgt,
                        LanesGt => IntCC::Ugt,
                        LanesGe if sg => IntCC::Sge,
                        _ => IntCC::Uge,
                    })
                };
                let (x, y) = (arg(self, 0), arg(self, 1));
                self.b.ins(InstKind::VCmp { cc, lanes: l, a: x, b: y }, Ty::V128)
            }
            Shl | Shr | ShlMasked | ShrMasked => {
                // NEON `ushl`/`sshl` by per-lane amounts (M7.5). The masked forms use the
                // amount modulo the lane width; the others give 0 (or, for a signed `>>`,
                // the sign fill) when the amount is the lane width or more.
                let (bl, _) = self.v128_lanes(tys[1])?;
                if l.is_float() || bl.lane().bits() != l.lane().bits() {
                    return None;
                }
                let right = matches!(op, Shr | ShrMasked);
                let masked = matches!(op, ShlMasked | ShrMasked);
                let arith = right && elem.signed();
                let x = arg(self, 0);
                let y = self.v128_of((vals[1], tys[1]), tys[1], bl);
                let w = self.iconst(l.lane(), l.lane().bits() as u64 - 1);
                let w = self.b.ins(InstKind::VSplat { lanes: l, a: w }, Ty::V128);
                let mut a = self.b.ins(InstKind::VBin { op: VecOp::And, lanes: l, a: y, b: w }, Ty::V128);
                let over = (!masked).then(|| self.b.ins(InstKind::VCmp { cc: VecCC::Int(IntCC::Ugt), lanes: l, a: y, b: w }, Ty::V128));
                if let (Some(m), true) = (over, arith) {
                    // Out of range: shift by width - 1, which fills with the sign.
                    let mw = self.b.ins(InstKind::VBin { op: VecOp::And, lanes: l, a: m, b: w }, Ty::V128);
                    a = self.b.ins(InstKind::VBin { op: VecOp::Or, lanes: l, a, b: mw }, Ty::V128);
                }
                if right {
                    a = self.b.ins(InstKind::VUn { op: VecUn::Neg, lanes: l, a }, Ty::V128);
                }
                let sop = if arith { VecOp::Sshl } else { VecOp::Ushl };
                let r = self.b.ins(InstKind::VBin { op: sop, lanes: l, a: x, b: a }, Ty::V128);
                match over {
                    Some(m) if !arith => self.b.ins(InstKind::VBin { op: VecOp::AndNot, lanes: l, a: r, b: m }, Ty::V128),
                    _ => r,
                }
            }
            Select => {
                // `cond` lanes (integers of the values' lane size) select where non-zero.
                let (vl, _) = self.v128_lanes(tys[1])?;
                if l.lane().bits() != vl.lane().bits() || l.is_float() {
                    return None;
                }
                let il = Lanes::of(Self::int_view(l.lane()), l.count())?;
                let c = arg(self, 0);
                let z = self.iconst(il.lane(), 0);
                let zero = self.b.ins(InstKind::VSplat { lanes: il, a: z }, Ty::V128);
                let mask = self.b.ins(InstKind::VCmp { cc: VecCC::Int(IntCC::Ne), lanes: il, a: c, b: zero }, Ty::V128);
                let x = self.v128_of((vals[1], tys[1]), tys[1], vl);
                let y = self.v128_of((vals[2], tys[2]), tys[2], vl);
                self.b.ins(InstKind::VSelect { mask, a: x, b: y }, Ty::V128)
            }
            _ => return None,
        };
        Some(self.v128_result(t, r))
    }

    /// A new value of the `#simd` type `t` whose lane `k` is lane `picks[k].1` of
    /// `srcs[picks[k].0]`, or zero for `None` (lanes of `es` bytes).
    fn pick_lanes(&mut self, t: TypeId, srcs: &[ValueId], es: u32, picks: &[Option<(usize, u32)>]) -> V {
        let s = self.temp(t);
        let d = self.slot_addr(s);
        if picks.iter().any(|p| p.is_none()) {
            let size = self.size(t);
            self.memzero(d, size);
        }
        for (k, p) in picks.iter().enumerate() {
            if let Some((j, l)) = *p {
                let dst = self.ptr_add(d, k as u32 * es);
                let src = self.ptr_add(srcs[j], l * es);
                self.copy(dst, src, es);
            }
        }
        V::M(self.slot_addr(s))
    }

    /// `c ? a : b` for pointers (through their integer values, which keep provenance).
    fn sel_ptr(&mut self, c: ValueId, a: ValueId, b: ValueId) -> ValueId {
        let ai = self.b.ins(InstKind::Cast { op: CastOp::PtrToInt, from: Ty::Ptr, to: Ty::I64, a }, Ty::I64);
        let bi = self.b.ins(InstKind::Cast { op: CastOp::PtrToInt, from: Ty::Ptr, to: Ty::I64, a: b }, Ty::I64);
        let r = self.sel_int(c, ai, bi, Ty::I64);
        self.b.ins(InstKind::Cast { op: CastOp::IntToPtr, from: Ty::I64, to: Ty::Ptr, a: r }, Ty::Ptr)
    }

    fn fconst(&mut self, ty: Ty, value: f64) -> ValueId {
        self.b.ins(InstKind::Fconst { ty, value }, ty)
    }

    /// The constant integer argument `a` (checked).
    fn const_int_arg(&self, a: &Expr) -> i128 {
        match self.ck.const_of(a.id) {
            Some(ConstVal::Int(i)) => i.to_i128().expect("checked constant"),
            _ => unreachable!("checked constant argument"),
        }
    }

    /// M7.5: the `simd_*` intrinsics added after M7, lane by lane (upstream
    /// `lb_build_builtin_simd_proc`; each case notes the LLVM operation it reproduces).
    fn simd_more(&mut self, op: SimdOp, e: &'a Expr) -> Vec<(V, TypeId)> {
        use SimdOp::*;
        let ExprKind::Call { args, .. } = e.kind else { unreachable!() };
        let args = self.exprs(args);
        if matches!(op, Gather | Scatter | MaskedLoad | MaskedStore | MaskedExpandLoad | MaskedCompressStore) {
            return self.simd_memory(op, &args);
        }
        let vt = self.ty(args[0]);
        let (n, elem) = self.simd_parts(vt);
        let es = self.size(elem);
        // Vector operands: all arguments but a constant count, offset or divisor.
        let nvec = match op {
            SumsOfN | LanesRotateLeft | LanesRotateRight | LanesShiftLeft | LanesShiftRight | Deinterleave => 1,
            _ => args.len(),
        };
        let tys = vec![vt; nvec];
        let vals = self.vals_list(&args[..nvec], Some(&tys));
        let mut ps = Vec::with_capacity(nvec);
        for v in vals {
            ps.push(self.mem_of(v, vt));
        }
        let t = self.ty(e);
        let one = |k: u32| Some((0usize, k));
        match op {
            ToBits | ToBitsSigned => {
                // A bit cast.
                let picks: Vec<_> = (0..n).map(one).collect();
                return vec![(self.pick_lanes(t, &ps, es, &picks), t)];
            }
            LanesReverse => {
                let picks: Vec<_> = (0..n).map(|k| one(n - 1 - k)).collect();
                return vec![(self.pick_lanes(t, &ps, es, &picks), t)];
            }
            LanesRotateLeft | LanesRotateRight => {
                let mut by = self.const_int_arg(args[1]);
                if op == LanesRotateRight {
                    by = -by;
                }
                let by = by.rem_euclid(n as i128) as u32;
                let picks: Vec<_> = (0..n).map(|k| one((k + by) % n)).collect();
                return vec![(self.pick_lanes(t, &ps, es, &picks), t)];
            }
            LanesShiftLeft | LanesShiftRight => {
                // Lanes move towards lane 0 (left) or away from it; zeros come in.
                let by = self.const_int_arg(args[1]).min(n as i128) as u32;
                let picks: Vec<_> = (0..n)
                    .map(|k| match op {
                        LanesShiftLeft if k + by < n => one(k + by),
                        LanesShiftRight if k >= by => one(k - by),
                        _ => None,
                    })
                    .collect();
                return vec![(self.pick_lanes(t, &ps, es, &picks), t)];
            }
            OddEven => {
                // Odd lanes from the first operand, even lanes from the second.
                let picks: Vec<_> = (0..n).map(|k| Some((if k % 2 == 1 { 0 } else { 1 }, k))).collect();
                return vec![(self.pick_lanes(t, &ps, es, &picks), t)];
            }
            Interleave => {
                // Lane `k * m + j` is lane `k` of operand `j` (upstream's riffle of shuffles).
                let m = ps.len() as u32;
                let picks: Vec<_> = (0..n * m).map(|q| Some(((q % m) as usize, q / m))).collect();
                return vec![(self.pick_lanes(t, &ps, es, &picks), t)];
            }
            Deinterleave => {
                // Output `j` takes lanes `j`, `j + d`, `j + 2d`, ...
                let d = self.const_int_arg(args[1]) as u32;
                let part = self.tt.intern(TypeKind::Simd { len: (n / d) as u64, elem });
                return (0..d)
                    .map(|j| {
                        let picks: Vec<_> = (0..n / d).map(|i| one(i * d + j)).collect();
                        (self.pick_lanes(part, &ps, es, &picks), part)
                    })
                    .collect();
            }
            _ => {}
        }
        let ety = self.sty(elem);
        let ity = Self::int_view(ety);
        let m = self.mt(elem);
        let lanes = |s: &mut Self, p: ValueId, ty: Ty| -> Vec<ValueId> { (0..n).map(|k| s.load(ty, p, k * es)).collect() };
        // An ordered sum or product (`llvm.vector.reduce.fadd/fmul` from 0.0/1.0 without
        // reassociation, or the integer reduction).
        let ordered = |s: &mut Self, xs: &[ValueId], mul: bool| -> ValueId {
            let bop = if mul { BinaryOp::Mul } else { BinaryOp::Add };
            let (mut acc, rest) = if elem.is_float() { (s.fconst(ety, if mul { 1.0 } else { 0.0 }), xs) } else { (xs[0], &xs[1..]) };
            for &x in rest {
                acc = s.arith(bop, m, m, acc, x);
            }
            acc
        };
        match op {
            ReduceAddBisect | ReduceMulBisect | ReduceAddPairs | ReduceMulPairs | ReduceAddOrdered | ReduceMulOrdered => {
                let mul = matches!(op, ReduceMulBisect | ReduceMulPairs | ReduceMulOrdered);
                let bop = if mul { BinaryOp::Mul } else { BinaryOp::Add };
                let mut v = lanes(self, ps[0], ety);
                let r = match op {
                    ReduceAddOrdered | ReduceMulOrdered => ordered(self, &v, mul),
                    _ => {
                        let pairs = matches!(op, ReduceAddPairs | ReduceMulPairs);
                        while v.len() > 1 {
                            let h = v.len() / 2;
                            v = (0..h)
                                .map(|i| {
                                    let (x, y) = if pairs { (v[2 * i], v[2 * i + 1]) } else { (v[i], v[i + h]) };
                                    self.arith(bop, m, m, x, y)
                                })
                                .collect();
                        }
                        v[0]
                    }
                };
                return vec![(V::S(r), elem)];
            }
            ReduceAny | ReduceAll => {
                let v = lanes(self, ps[0], ity);
                let bop = if op == ReduceAny { BinOp::Or } else { BinOp::And };
                let acc = v[1..].iter().fold(v[0], |acc, &x| self.b.ins(InstKind::Bin { op: bop, ty: ity, a: acc, b: x }, ity));
                let zero = self.iconst(ity, 0);
                let c = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: ity, a: acc, b: zero }, Ty::I8);
                let rt = if t.is_untyped() { TypeId::BOOL } else { t };
                let rty = self.sty(rt);
                return vec![(V::S(self.resize_int(c, Ty::I8, rty)), rt)];
            }
            SumsOfN => {
                let k = self.const_int_arg(args[1]) as u32;
                let v = lanes(self, ps[0], ety);
                let groups = n / k;
                let sums: Vec<ValueId> = if k == n {
                    vec![ordered(self, &v, false)]
                } else if k == 2 {
                    (0..groups).map(|i| self.arith(BinaryOp::Add, m, m, v[2 * i as usize], v[2 * i as usize + 1])).collect()
                } else {
                    (0..groups).map(|i| ordered(self, &v[(i * k) as usize..((i + 1) * k) as usize], false)).collect()
                };
                if groups == 1 {
                    return vec![(V::S(sums[0]), elem)];
                }
                let s = self.temp(t);
                let d = self.slot_addr(s);
                for (i, &x) in sums.iter().enumerate() {
                    self.store_at(ety, d, i as u32 * es, x);
                }
                return vec![(V::M(self.slot_addr(s)), t)];
            }
            _ => {}
        }
        // Saturating arithmetic on a 16-byte vector: one NEON instruction (M7.5).
        if matches!(op, SatAdd | SatSub)
            && let Some((l, _)) = self.v128_lanes(vt)
            && !l.is_float()
        {
            let vop = match (op, elem.signed()) {
                (SatAdd, true) => VecOp::SAddSat,
                (SatAdd, false) => VecOp::UAddSat,
                (_, true) => VecOp::SSubSat,
                _ => VecOp::USubSat,
            };
            let x = self.load(Ty::V128, ps[0], 0);
            let y = self.load(Ty::V128, ps[1], 0);
            let r = self.b.ins(InstKind::VBin { op: vop, lanes: l, a: x, b: y }, Ty::V128);
            return vec![(self.v128_result(t, r), t)];
        }
        // Lane-wise operations with a vector result of type `t`.
        let s = self.temp(t);
        let res = self.slot_addr(s);
        for k in 0..n {
            let x = self.load(ety, ps[0], k * es);
            let r = match op {
                SatAdd | SatSub => {
                    let y = self.load(ety, ps[1], k * es);
                    let add = op == SatAdd;
                    let bop = if add { BinOp::Add } else { BinOp::Sub };
                    let r = self.b.ins(InstKind::Bin { op: bop, ty: ety, a: x, b: y }, ety);
                    let bits = ety.bits();
                    if elem.signed() {
                        // Overflow when the operands' signs (for subtraction: differ and)
                        // the result's sign differs from the first operand's.
                        let t1 = self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: ety, a: x, b: r }, ety);
                        let t2 = if add {
                            self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: ety, a: y, b: r }, ety)
                        } else {
                            self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: ety, a: x, b: y }, ety)
                        };
                        let o = self.b.ins(InstKind::Bin { op: BinOp::And, ty: ety, a: t1, b: t2 }, ety);
                        let zero = self.iconst(ety, 0);
                        let ovf = self.b.ins(InstKind::Icmp { cc: IntCC::Slt, ty: ety, a: o, b: zero }, Ty::I8);
                        let sh = self.iconst(ety, (bits - 1) as u64);
                        let sign = self.b.ins(InstKind::Bin { op: BinOp::AShr, ty: ety, a: x, b: sh }, ety);
                        let maxv = self.iconst(ety, (1u64 << (bits - 1)) - 1);
                        let sat = self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: ety, a: sign, b: maxv }, ety);
                        self.sel_int(ovf, sat, r, ety)
                    } else if add {
                        let ovf = self.b.ins(InstKind::Icmp { cc: IntCC::Ult, ty: ety, a: r, b: x }, Ty::I8);
                        let ones = self.iconst(ety, u64::MAX);
                        self.sel_int(ovf, ones, r, ety)
                    } else {
                        let ovf = self.b.ins(InstKind::Icmp { cc: IntCC::Ult, ty: ety, a: x, b: y }, Ty::I8);
                        let zero = self.iconst(ety, 0);
                        self.sel_int(ovf, zero, r, ety)
                    }
                }
                PairwiseAdd | PairwiseSub => {
                    // Lanes of `a ++ b` in pairs: the first half of the result from `a`.
                    let half = n / 2;
                    let (src, j) = if k < half { (ps[0], 2 * k) } else { (ps[1], 2 * (k - half)) };
                    let x = self.load(ety, src, j * es);
                    let y = self.load(ety, src, (j + 1) * es);
                    let bop = if op == PairwiseAdd { BinaryOp::Add } else { BinaryOp::Sub };
                    self.arith(bop, m, m, x, y)
                }
                Clamp => {
                    // `v < lo ? lo : v`, then `v > hi ? hi : v` (a NaN `v` stays).
                    let lo = self.load(ety, ps[1], k * es);
                    let hi = self.load(ety, ps[2], k * es);
                    let c = self.compare(BinaryOp::Lt, elem, x, lo);
                    let v = self.select_lane(c, lo, x, ety);
                    let c = self.compare(BinaryOp::Gt, elem, v, hi);
                    self.select_lane(c, hi, v, ety)
                }
                RuntimeSwizzle => {
                    // The index modulo the length; for byte lanes and 16, 32 or 64 lanes, NEON
                    // `tbl` as upstream: an index beyond the table gives 0.
                    let idx = self.load(ity, ps[1], k * es);
                    let wide = self.resize_int(idx, ity, Ty::I64);
                    let p = self.dynamic_lane(ps[0], wide, n, es);
                    let v = self.load(ity, p, 0);
                    if es == 1 && matches!(n, 16 | 32 | 64) {
                        let lim = self.iconst(Ty::I64, n as u64);
                        let inr = self.b.ins(InstKind::Icmp { cc: IntCC::Ult, ty: Ty::I64, a: wide, b: lim }, Ty::I8);
                        let zero = self.iconst(ity, 0);
                        self.sel_int(inr, v, zero, ity)
                    } else {
                        v
                    }
                }
                Ceil | Floor | Trunc | Nearest => {
                    let u = match op {
                        Ceil => UnOp::FCeil,
                        Floor => UnOp::FFloor,
                        Trunc => UnOp::FTrunc,
                        _ => UnOp::FNearest,
                    };
                    self.b.ins(InstKind::Un { op: u, ty: ety, a: x }, ety)
                }
                ApproxRecip => {
                    // AArch64 has no approximation in upstream's lowering: `1 / x`.
                    let one = self.fconst(ety, 1.0);
                    self.arith(BinaryOp::Quo, m, m, one, x)
                }
                ApproxRecipSqrt if ety == Ty::F32 => {
                    let r = self.b.ins(InstKind::Un { op: UnOp::FSqrt, ty: ety, a: x }, ety);
                    let one = self.fconst(ety, 1.0);
                    self.arith(BinaryOp::Quo, m, m, one, r)
                }
                ApproxRecipSqrt => {
                    // `f64`: upstream's magic-constant guess and one Newton step with `fma`.
                    let half = self.fconst(ety, 0.5);
                    let hv = self.arith(BinaryOp::Mul, m, m, x, half);
                    let bits = self.load(Ty::I64, ps[0], k * es);
                    let one = self.iconst(Ty::I64, 1);
                    let i = self.b.ins(InstKind::Bin { op: BinOp::LShr, ty: Ty::I64, a: bits, b: one }, Ty::I64);
                    let magic = self.iconst(Ty::I64, 0x5FE6_EB50_C7B5_37A9);
                    let g = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: magic, b: i }, Ty::I64);
                    self.store_at(Ty::I64, res, k * es, g);
                    let g = self.load(ety, res, k * es);
                    let hg = self.arith(BinaryOp::Mul, m, m, hv, g);
                    let hg = self.b.ins(InstKind::Un { op: UnOp::FNeg, ty: ety, a: hg }, ety);
                    let three_halves = self.fconst(ety, 1.5);
                    let p = AbiParam::new(Ty::F64);
                    let fma = self.libc("fma", vec![p, p, p], Some(p));
                    let nma = self.b.call_extern(fma, &[hg, g, three_halves], 3, Some(Ty::F64)).expect("fma result");
                    self.arith(BinaryOp::Mul, m, m, g, nma)
                }
                _ => unreachable!("{op:?}"),
            };
            self.store_at(ety, res, k * es, r);
        }
        vec![(V::M(self.slot_addr(s)), t)]
    }

    /// `simd_gather/scatter/masked_load/masked_store/masked_expand_load/
    /// masked_compress_store(ptr, values, mask)` (M7.5, `llvm.masked.*`): a lane takes part
    /// when bit 0 of its mask lane is set. Without branches: a lane that does not take
    /// part reads its passthrough value or writes to a scratch slot instead of the memory.
    fn simd_memory(&mut self, op: SimdOp, args: &[&'a Expr]) -> Vec<(V, TypeId)> {
        use SimdOp::*;
        let tys: Vec<TypeId> = args.iter().map(|a| self.ty(a)).collect();
        let vals = self.vals_list(args, Some(&tys));
        let vt = tys[1];
        let (n, elem) = self.simd_parts(vt);
        let es = self.size(elem);
        let (_, me) = self.simd_parts(tys[2]);
        let mes = self.size(me);
        let pv = self.mem_of(vals[1], vt);
        let pm = self.mem_of(vals[2], tys[2]);
        let base = if matches!(op, Gather | Scatter) { self.mem_of(vals[0], tys[0]) } else { Self::scalar(vals[0]) };
        let loads = matches!(op, Gather | MaskedLoad | MaskedExpandLoad);
        let counted = matches!(op, MaskedExpandLoad | MaskedCompressStore);
        let res = if loads {
            self.temp(vt)
        } else {
            let a = self.align(elem);
            self.raw_temp(es, a)
        };
        let mut next = self.iconst(Ty::I64, 0);
        for i in 0..n {
            let mb = self.load(Ty::I8, pm, i * mes);
            let one = self.iconst(Ty::I8, 1);
            let bit = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: mb, b: one }, Ty::I8);
            let target = match op {
                Gather | Scatter => self.load(Ty::Ptr, base, i * 8),
                MaskedLoad | MaskedStore => self.ptr_add(base, i * es),
                _ => self.b.ins(InstKind::PtrAdd { ptr: base, idx: Some(next), scale: es, off: 0 }, Ty::Ptr),
            };
            let r = self.slot_addr(res);
            if loads {
                let alt = self.ptr_add(pv, i * es);
                let src = self.sel_ptr(bit, target, alt);
                let dst = self.ptr_add(r, i * es);
                self.copy(dst, src, es);
            } else {
                let dst = self.sel_ptr(bit, target, r);
                let src = self.ptr_add(pv, i * es);
                self.copy(dst, src, es);
            }
            if counted {
                let w = self.resize_int(bit, Ty::I8, Ty::I64);
                next = self.b.ins(InstKind::Bin { op: BinOp::Add, ty: Ty::I64, a: next, b: w }, Ty::I64);
            }
        }
        if loads { vec![(V::M(self.slot_addr(res)), vt)] } else { Vec::new() }
    }

    /// A call to a foreign `llvm.aarch64.*` intrinsic (M7.5, [`TargetOp`]), expanded inline
    /// into ordinary operations: the semantics of the instruction LLVM selects for it
    /// (Arm ARM pseudocode), not the instruction itself.
    pub(super) fn target_op(&mut self, op: TargetOp, args: &[V], tys: &[TypeId], rt: TypeId) -> V {
        let bin = |s: &mut Self, op: BinOp, ty: Ty, a: ValueId, b: ValueId| s.b.ins(InstKind::Bin { op, ty, a, b }, ty);
        match op {
            TargetOp::Crc32 { bits, castagnoli } => {
                // The reflected bitwise CRC: the data's bits enter low bit first.
                let poly = self.iconst(Ty::I32, if castagnoli { 0x82F6_3B78 } else { 0xEDB8_8320 });
                let one = self.iconst(Ty::I32, 1);
                let zero = self.iconst(Ty::I32, 0);
                let mut crc = Self::scalar(args[0]);
                let data = Self::scalar(args[1]);
                let dty = self.sty(tys[1]);
                for chunk in 0..bits.div_ceil(32) {
                    let part = if dty == Ty::I64 {
                        let sh = self.iconst(Ty::I64, 32 * chunk as u64);
                        let x = bin(self, BinOp::LShr, Ty::I64, data, sh);
                        self.b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: Ty::I32, a: x }, Ty::I32)
                    } else if bits < 32 {
                        let m = self.iconst(Ty::I32, (1u64 << bits) - 1);
                        bin(self, BinOp::And, Ty::I32, data, m)
                    } else {
                        data
                    };
                    crc = bin(self, BinOp::Xor, Ty::I32, crc, part);
                    for _ in 0..bits.min(32) {
                        let low = bin(self, BinOp::And, Ty::I32, crc, one);
                        let mask = bin(self, BinOp::Sub, Ty::I32, zero, low);
                        let t = bin(self, BinOp::And, Ty::I32, poly, mask);
                        let shifted = bin(self, BinOp::LShr, Ty::I32, crc, one);
                        crc = bin(self, BinOp::Xor, Ty::I32, shifted, t);
                    }
                }
                V::S(crc)
            }
            TargetOp::Pmull64 => {
                let (a, b) = (Self::scalar(args[0]), Self::scalar(args[1]));
                let one = self.iconst(Ty::I64, 1);
                let zero = self.iconst(Ty::I64, 0);
                let mut lo = zero;
                let mut hi = zero;
                for i in 0..64u64 {
                    let sh = self.iconst(Ty::I64, i);
                    let bit = bin(self, BinOp::LShr, Ty::I64, b, sh);
                    let bit = bin(self, BinOp::And, Ty::I64, bit, one);
                    let mask = bin(self, BinOp::Sub, Ty::I64, zero, bit);
                    let l = bin(self, BinOp::Shl, Ty::I64, a, sh);
                    let l = bin(self, BinOp::And, Ty::I64, l, mask);
                    lo = bin(self, BinOp::Xor, Ty::I64, lo, l);
                    if i > 0 {
                        let rs = self.iconst(Ty::I64, 64 - i);
                        let h = bin(self, BinOp::LShr, Ty::I64, a, rs);
                        let h = bin(self, BinOp::And, Ty::I64, h, mask);
                        hi = bin(self, BinOp::Xor, Ty::I64, hi, h);
                    }
                }
                let s = self.temp(rt);
                let d = self.slot_addr(s);
                self.store_at(Ty::I64, d, 0, lo);
                self.store_at(Ty::I64, d, 8, hi);
                V::M(self.slot_addr(s))
            }
            TargetOp::Dot { signed } => {
                let (n, _) = self.simd_parts(tys[0]);
                let acc = self.mem_of(args[0], tys[0]);
                let a = self.mem_of(args[1], tys[1]);
                let b = self.mem_of(args[2], tys[2]);
                let ext = if signed { CastOp::Sext } else { CastOp::Zext };
                let s = self.temp(rt);
                let d = self.slot_addr(s);
                for i in 0..n {
                    let mut sum = self.load(Ty::I32, acc, 4 * i);
                    for j in 0..4 {
                        let x = self.load(Ty::I8, a, 4 * i + j);
                        let y = self.load(Ty::I8, b, 4 * i + j);
                        let x = self.b.ins(InstKind::Cast { op: ext, from: Ty::I8, to: Ty::I32, a: x }, Ty::I32);
                        let y = self.b.ins(InstKind::Cast { op: ext, from: Ty::I8, to: Ty::I32, a: y }, Ty::I32);
                        let p = bin(self, BinOp::Mul, Ty::I32, x, y);
                        sum = bin(self, BinOp::Add, Ty::I32, sum, p);
                    }
                    self.store_at(Ty::I32, d, 4 * i, sum);
                }
                V::M(self.slot_addr(s))
            }
            TargetOp::Crypto(c) => self.crypto_op(c, args, tys, rt),
            TargetOp::AddLongPairwise { signed } => {
                let (n, elem) = self.simd_parts(tys[0]);
                let es = self.size(elem);
                let (nt, wt) = match es {
                    1 => (Ty::I8, Ty::I16),
                    2 => (Ty::I16, Ty::I32),
                    _ => (Ty::I32, Ty::I64),
                };
                let ext = if signed { CastOp::Sext } else { CastOp::Zext };
                let a = self.mem_of(args[0], tys[0]);
                let s = self.temp(rt);
                let d = self.slot_addr(s);
                for i in 0..n / 2 {
                    let x = self.load(nt, a, 2 * i * es);
                    let y = self.load(nt, a, (2 * i + 1) * es);
                    let x = self.b.ins(InstKind::Cast { op: ext, from: nt, to: wt, a: x }, wt);
                    let y = self.b.ins(InstKind::Cast { op: ext, from: nt, to: wt, a: y }, wt);
                    let r = bin(self, BinOp::Add, wt, x, y);
                    self.store_at(wt, d, i * 2 * es, r);
                }
                V::M(self.slot_addr(s))
            }
        }
    }

    /// `c ? a : b` for one lane of type `ty` (floats are selected through their bits).
    /// One step of a float `simd_reduce_min`/`simd_reduce_max`, with the semantics of
    /// upstream's `llvm.vector.reduce.fmin`/`fmax` on arm64 (`fminnmv`/`fmaxnmv`): a NaN
    /// lane is skipped (the result is NaN only if every lane is), and -0.0 orders below
    /// +0.0. For equal values the bits are combined: OR for min (keeps a -0.0), AND for max
    /// (keeps a +0.0); other equal values have identical bits. (M7.5 audit: the plain
    /// compare-and-select kept a NaN in lane 0 and ignored the sign of zero.)
    fn reduce_fminmax(&mut self, min: bool, elem: TypeId, acc: ValueId, x: ValueId) -> ValueId {
        let ety = self.sty(elem);
        let ity = if ety == Ty::F32 { Ty::I32 } else { Ty::I64 };
        let better = self.compare(if min { BinaryOp::Lt } else { BinaryOp::Gt }, elem, x, acc);
        let acc_nan = self.compare(BinaryOp::NotEq, elem, acc, acc);
        let take = self.b.ins(InstKind::Bin { op: BinOp::Or, ty: Ty::I8, a: better, b: acc_nan }, Ty::I8);
        let equal = self.compare(BinaryOp::Eq, elem, x, acc);
        let ab = self.bits_as(ety, ity, acc);
        let xb = self.bits_as(ety, ity, x);
        let bop = if min { BinOp::Or } else { BinOp::And };
        let both = self.b.ins(InstKind::Bin { op: bop, ty: ity, a: ab, b: xb }, ity);
        let both = self.bits_as(ity, ety, both);
        let kept = self.select_lane(equal, both, acc, ety);
        self.select_lane(take, x, kept, ety)
    }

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
