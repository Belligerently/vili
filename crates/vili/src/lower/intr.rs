//! Lowering of `base:intrinsics` calls (M4). Semantics follow the official compiler's
//! LLVM lowering (`lb_build_builtin_proc`, dev-2026-12): the memory intrinsics call the C
//! library's `memmove`/`memcpy`/`memset` as LLVM's do, overflow intrinsics return the
//! wrapped result and a flag, `trap` is `brk #1`.

use super::*;
use crate::check::intrinsics::Intr;

impl<'a> Lower<'a> {
    /// The results of intrinsic call `e` (empty when it has none).
    pub(super) fn intrinsic(&mut self, i: Intr, e: &'a Expr) -> Vec<(V, TypeId)> {
        let ExprKind::Call { args, .. } = e.kind else { unreachable!() };
        let args = self.exprs(args);
        let t = self.ty(e);
        if let Intr::Simd(op) = i {
            return self.simd(op, e);
        }
        match i {
            Intr::EntryPoint => {
                let main = self.ck.main_proc;
                self.call(CallKind::Direct(main), &[]);
                Vec::new()
            }
            Intr::PtrOffset => {
                let pt = self.ty(args[0]);
                let Some(TypeKind::Pointer(elem) | TypeKind::MultiPointer(elem)) = self.base_kind(pt) else { unreachable!("checked pointer") };
                let ot = self.ty(args[1]);
                let vals = self.vals_list(&args, None);
                let (ptr, n) = (Self::scalar(vals[0]), Self::scalar(vals[1]));
                let n = if ot.is_untyped() || ot.oir() == Ty::I64 { n } else { self.convert(ot, TypeId::int(IntTy::Int), n) };
                let size = self.size(elem);
                vec![(V::S(self.b.ins(InstKind::PtrAdd { ptr, idx: Some(n), scale: size, off: 0 }, Ty::Ptr)), pt)]
            }
            Intr::PtrSub => {
                let Some(TypeKind::Pointer(elem) | TypeKind::MultiPointer(elem)) = self.base_kind(self.ty(args[0])) else { unreachable!("checked pointer") };
                let vals = self.vals_list(&args, None);
                let w: Vec<ValueId> = vals
                    .into_iter()
                    .map(|v| self.b.ins(InstKind::Cast { op: CastOp::PtrToInt, from: Ty::Ptr, to: Ty::I64, a: Self::scalar(v) }, Ty::I64))
                    .collect();
                let diff = self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: w[0], b: w[1] }, Ty::I64);
                let size = u64::from(self.size(elem).max(1));
                let sz = self.iconst(Ty::I64, size);
                let int = TypeId::int(IntTy::Int);
                vec![(V::S(self.b.ins(InstKind::Bin { op: BinOp::SDiv, ty: Ty::I64, a: diff, b: sz }, Ty::I64)), int)]
            }
            Intr::MemCopy | Intr::MemCopyNonOverlapping | Intr::MemZero | Intr::MemZeroVolatile => {
                let n = args.len();
                let tys: Vec<TypeId> = (0..n).map(|k| if k + 1 == n { self.ty(args[k]) } else { TypeId::RAWPTR }).collect();
                let vals: Vec<ValueId> = self.vals_list(&args, Some(&tys)).into_iter().map(Self::scalar).collect();
                let lt = tys[n - 1];
                let len = if lt.is_untyped() || lt.oir() == Ty::I64 { vals[n - 1] } else { self.convert(lt, TypeId::int(IntTy::Int), vals[n - 1]) };
                let p = AbiParam::new;
                // `mem_zero_volatile`: the same call; neither backend removes calls or
                // stores (M5.5).
                if matches!(i, Intr::MemZero | Intr::MemZeroVolatile) {
                    let zero = self.iconst(Ty::I32, 0);
                    let x = self.libc("memset", vec![p(Ty::Ptr), p(Ty::I32), p(Ty::I64)], Some(p(Ty::Ptr)));
                    self.b.call_extern(x, &[vals[0], zero, len], 3, Some(Ty::Ptr));
                } else {
                    let name = if i == Intr::MemCopy { "memmove" } else { "memcpy" };
                    let x = self.libc(name, vec![p(Ty::Ptr), p(Ty::Ptr), p(Ty::I64)], Some(p(Ty::Ptr)));
                    self.b.call_extern(x, &[vals[0], vals[1], len], 3, Some(Ty::Ptr));
                }
                Vec::new()
            }
            Intr::UnalignedLoad | Intr::VolatileLoad => {
                // AArch64 loads need no alignment; the backends neither merge nor elide
                // memory accesses, so a plain load is also volatile.
                let ptr = self.expr(args[0]);
                vec![(self.load_mem(ptr, t), t)]
            }
            Intr::UnalignedStore | Intr::VolatileStore => {
                let elem = match self.base_kind(self.ty(args[0])) {
                    Some(TypeKind::Pointer(x) | TypeKind::MultiPointer(x)) => x,
                    _ => unreachable!("checked pointer"),
                };
                let tys = [self.ty(args[0]), elem];
                let vals = self.vals_list(&args, Some(&tys));
                let ptr = Self::scalar(vals[0]);
                self.store_mem(ptr, elem, vals[1]);
                if i == Intr::UnalignedStore { vec![(vals[1], elem)] } else { Vec::new() }
            }
            Intr::OverflowAdd | Intr::OverflowSub | Intr::OverflowMul => {
                let vt = self.ty(args[0]);
                let vt = if vt.is_untyped() { self.ty(args[1]) } else { vt };
                let vals: Vec<ValueId> = self.vals_list(&args, Some(&[vt, vt])).into_iter().map(Self::scalar).collect();
                let (r, ovf) = self.overflow(i, vt, vals[0], vals[1]);
                vec![(V::S(r), vt), (V::S(ovf), TypeId::BOOL)]
            }
            Intr::CountOnes | Intr::CountZeros | Intr::CountTrailingZeros | Intr::CountLeadingZeros | Intr::ByteSwap | Intr::ReverseBits if is_wide(t) => {
                let x = self.val(args[0]);
                vec![(self.wide_bit_intrinsic(i, x), t)]
            }
            Intr::CountOnes | Intr::CountZeros | Intr::CountTrailingZeros | Intr::CountLeadingZeros | Intr::ByteSwap | Intr::ReverseBits | Intr::Sqrt => {
                let x = self.expr(args[0]);
                let ty = self.sty(t);
                let un = |s: &mut Self, op: UnOp, a: ValueId| s.b.ins(InstKind::Un { op, ty, a }, ty);
                let r = match i {
                    Intr::CountTrailingZeros => un(self, UnOp::Ctz, x),
                    Intr::CountLeadingZeros => un(self, UnOp::Clz, x),
                    Intr::Sqrt => un(self, UnOp::FSqrt, x),
                    Intr::ByteSwap if ty.is_float() => {
                        // Reinterpret through memory.
                        let it = if ty == Ty::F32 { Ty::I32 } else { Ty::I64 };
                        let s = self.raw_temp(ty.bytes(), ty.bytes());
                        let a = self.slot_addr(s);
                        self.store_at(ty, a, 0, x);
                        let bits = self.load(it, a, 0);
                        let sw = self.b.ins(InstKind::Un { op: UnOp::Bswap, ty: it, a: bits }, it);
                        self.store_at(it, a, 0, sw);
                        self.load(ty, a, 0)
                    }
                    Intr::ByteSwap => un(self, UnOp::Bswap, x),
                    Intr::ReverseBits => self.reverse_bits(ty, x),
                    _ => {
                        let wide = if ty == Ty::I64 { x } else { self.b.ins(InstKind::Cast { op: CastOp::Zext, from: ty, to: Ty::I64, a: x }, Ty::I64) };
                        let ones = self.popcount(wide);
                        let n = if i == Intr::CountZeros {
                            let bits = self.iconst(Ty::I64, ty.bits() as u64);
                            self.b.ins(InstKind::Bin { op: BinOp::Sub, ty: Ty::I64, a: bits, b: ones }, Ty::I64)
                        } else {
                            ones
                        };
                        if ty == Ty::I64 { n } else { self.b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: ty, a: n }, ty) }
                    }
                };
                vec![(V::S(r), t)]
            }
            Intr::TypeMapInfo | Intr::TypeMapCellInfo | Intr::TypeHasherProc | Intr::TypeEqualProc => {
                // Constant data and generated procedures (`lower/maps.rs`).
                let a = self.ty(args[0]);
                let p = match i {
                    Intr::TypeMapInfo => self.map_info(a),
                    Intr::TypeMapCellInfo => self.cell_info_addr(a),
                    _ => {
                        let f = self.helper(if i == Intr::TypeHasherProc { Helper::Hasher(a) } else { Helper::Equal(a) });
                        self.b.ins(InstKind::FuncAddr(f), Ty::Ptr)
                    }
                };
                vec![(V::S(p), t)]
            }
            Intr::Expect => {
                let vals = self.vals_list(&args, Some(&[t, t]));
                vec![(vals[0], t)]
            }
            Intr::Trap => {
                self.b.terminate(Term::Unreachable);
                Vec::new()
            }
            Intr::DebugTrap => unreachable!("refused by the checker"),
            // Compile-time intrinsics are constants (handled before lowering).
            _ => unreachable!("constant intrinsic {i:?} reached the lowering"),
        }
    }

    /// `(a op b, overflowed)` with wrapping `op` on type `t` (upstream `llvm.*.with.overflow`).
    fn overflow(&mut self, i: Intr, t: TypeId, a: ValueId, b: ValueId) -> (ValueId, ValueId) {
        let ty = self.sty(t);
        let signed = t.signed();
        let bin = |s: &mut Self, op: BinOp, x: ValueId, y: ValueId| s.b.ins(InstKind::Bin { op, ty, a: x, b: y }, ty);
        let cmp = |s: &mut Self, cc: IntCC, x: ValueId, y: ValueId| s.b.ins(InstKind::Icmp { cc, ty, a: x, b: y }, Ty::I8);
        let zero = self.iconst(ty, 0);
        match i {
            Intr::OverflowAdd => {
                let r = bin(self, BinOp::Add, a, b);
                let o = if signed {
                    // Both operands' signs differ from the result's.
                    let x = bin(self, BinOp::Xor, a, r);
                    let y = bin(self, BinOp::Xor, b, r);
                    let z = bin(self, BinOp::And, x, y);
                    cmp(self, IntCC::Slt, z, zero)
                } else {
                    cmp(self, IntCC::Ult, r, a)
                };
                (r, o)
            }
            Intr::OverflowSub => {
                let r = bin(self, BinOp::Sub, a, b);
                let o = if signed {
                    let x = bin(self, BinOp::Xor, a, b);
                    let y = bin(self, BinOp::Xor, a, r);
                    let z = bin(self, BinOp::And, x, y);
                    cmp(self, IntCC::Slt, z, zero)
                } else {
                    cmp(self, IntCC::Ult, a, b)
                };
                (r, o)
            }
            _ => {
                let r = bin(self, BinOp::Mul, a, b);
                if ty.bits() < 64 {
                    // Exact product in 64 bits; overflow when it does not fit `t`.
                    let op = if signed { CastOp::Sext } else { CastOp::Zext };
                    let wa = self.b.ins(InstKind::Cast { op, from: ty, to: Ty::I64, a }, Ty::I64);
                    let wb = self.b.ins(InstKind::Cast { op, from: ty, to: Ty::I64, a: b }, Ty::I64);
                    let p = self.b.ins(InstKind::Bin { op: BinOp::Mul, ty: Ty::I64, a: wa, b: wb }, Ty::I64);
                    let back = self.b.ins(InstKind::Cast { op, from: ty, to: Ty::I64, a: r }, Ty::I64);
                    let o = self.b.ins(InstKind::Icmp { cc: IntCC::Ne, ty: Ty::I64, a: p, b: back }, Ty::I8);
                    return (r, o);
                }
                // 64 bits: r / a != b, with a == 0 (no overflow) and, signed, a == -1
                // (overflow exactly for b == MIN) divided by 1 instead.
                let one = self.iconst(ty, 1);
                let is0 = cmp(self, IntCC::Eq, a, zero);
                let (bad, m1) = if signed {
                    let neg1 = self.iconst(ty, u64::MAX);
                    let m1 = cmp(self, IntCC::Eq, a, neg1);
                    (self.b.ins(InstKind::Bin { op: BinOp::Or, ty: Ty::I8, a: is0, b: m1 }, Ty::I8), Some(m1))
                } else {
                    (is0, None)
                };
                let safe = self.sel_int(bad, one, a, ty);
                let q = bin(self, if signed { BinOp::SDiv } else { BinOp::UDiv }, r, safe);
                let ne = cmp(self, IntCC::Ne, q, b);
                let one8 = self.iconst(Ty::I8, 1);
                let good = self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I8, a: bad, b: one8 }, Ty::I8);
                let mut o = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: good, b: ne }, Ty::I8);
                if let Some(m1) = m1 {
                    let min = self.iconst(ty, 1u64 << 63);
                    let bmin = cmp(self, IntCC::Eq, b, min);
                    let o2 = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: m1, b: bmin }, Ty::I8);
                    o = self.b.ins(InstKind::Bin { op: BinOp::Or, ty: Ty::I8, a: o, b: o2 }, Ty::I8);
                }
                (r, o)
            }
        }
    }

    /// `cond ? a : b` for integers without a branch (`cond` is an `I8` 0 or 1).
    pub(super) fn sel_int(&mut self, cond: ValueId, a: ValueId, b: ValueId, ty: Ty) -> ValueId {
        let c = if ty == Ty::I8 { cond } else { self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: ty, a: cond }, ty) };
        let mask = self.b.ins(InstKind::Un { op: UnOp::Neg, ty, a: c }, ty);
        let x = self.b.ins(InstKind::Bin { op: BinOp::Xor, ty, a, b }, ty);
        let x = self.b.ins(InstKind::Bin { op: BinOp::And, ty, a: x, b: mask }, ty);
        self.b.ins(InstKind::Bin { op: BinOp::Xor, ty, a: b, b: x }, ty)
    }

    /// A C library function, declared once per module.
    pub(super) fn libc(&mut self, name: &'static str, params: Vec<AbiParam>, ret: Option<AbiParam>) -> ExternId {
        if let Some(&x) = self.helpers.externs.get(name) {
            return x;
        }
        let sig = Sig::simple(params, ret, CallConv::C);
        self.m.externs.push(oir::Extern { name: name.to_string(), sig, variadic: false });
        let x = ExternId(self.m.externs.len() as u32 - 1);
        self.helpers.externs.insert(name, x);
        x
    }
}
