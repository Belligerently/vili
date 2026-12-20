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
            // `fused_mul_add` and `sqrt` of `#simd` vectors (M7.5): the C library's
            // correctly rounded `fma`/`fmaf` (upstream: `llvm.fma`, the same function) and
            // `fsqrt`, lane by lane for vectors.
            Intr::FusedMulAdd | Intr::Sqrt if i == Intr::FusedMulAdd || t.core() == Core::Simd => {
                let nargs = if i == Intr::Sqrt { 1 } else { 3 };
                let tys = vec![t; nargs];
                let vals = self.vals_list(&args[..nargs], Some(&tys));
                let simd = (t.core() == Core::Simd).then(|| self.simd_parts(t));
                let (n, elem) = simd.unwrap_or((1, t));
                let ety = self.sty(elem);
                let lane = |s: &mut Self, xs: &[ValueId]| -> ValueId {
                    if i == Intr::Sqrt {
                        return s.b.ins(InstKind::Un { op: UnOp::FSqrt, ty: ety, a: xs[0] }, ety);
                    }
                    let p = AbiParam::new(ety);
                    let f = s.libc(if ety == Ty::F32 { "fmaf" } else { "fma" }, vec![p, p, p], Some(p));
                    s.b.call_extern(f, xs, 3, Some(ety)).expect("fma result")
                };
                if simd.is_none() {
                    let xs: Vec<ValueId> = vals.into_iter().map(Self::scalar).collect();
                    let r = lane(self, &xs);
                    return vec![(V::S(r), t)];
                }
                let ps: Vec<ValueId> = vals.into_iter().map(|v| self.mem_of(v, t)).collect();
                let es = self.size(elem);
                let slot = self.temp(t);
                let res = self.slot_addr(slot);
                for k in 0..n {
                    let xs: Vec<ValueId> = ps.iter().map(|&p| self.load(ety, p, k * es)).collect();
                    let r = lane(self, &xs);
                    self.store_at(ety, res, k * es, r);
                }
                vec![(V::M(self.slot_addr(slot)), t)]
            }
            Intr::SoaCopyFromSlice => {
                self.soa_copy_from_slice(args[0], args[1], args[2]);
                Vec::new()
            }
            Intr::CpuRelax => {
                self.b.ins_void(InstKind::SpinHint);
                Vec::new()
            }
            // `c_va_*` (M7): darwin arm64's `va_list` is a pointer to the next stacked argument,
            // each in a slot of 8 bytes (16-aligned for a type aligned to more), as LLVM's
            // `va_arg` there; `c_va_end` does nothing.
            Intr::CVa(op) => {
                use crate::check::intrinsics::CVaOp;
                let p = self.expr(args[0]);
                match op {
                    CVaOp::End => {}
                    CVaOp::Copy => {
                        let src = self.expr(args[1]);
                        let v = self.load(Ty::Ptr, src, 0);
                        self.store_at(Ty::Ptr, p, 0, v);
                    }
                    CVaOp::Arg => {
                        let (size, align) = (self.size(t), self.align(t));
                        let mut cur = self.load(Ty::Ptr, p, 0);
                        if align > 8 {
                            let a = self.ptr_add(cur, align - 1);
                            let a = self.b.ins(InstKind::Cast { op: CastOp::PtrToInt, a, from: Ty::Ptr, to: Ty::I64 }, Ty::I64);
                            let m = self.iconst(Ty::I64, (align as u64).wrapping_neg());
                            let a = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I64, a, b: m }, Ty::I64);
                            cur = self.b.ins(InstKind::Cast { op: CastOp::IntToPtr, a, from: Ty::I64, to: Ty::Ptr }, Ty::Ptr);
                        }
                        let next = self.ptr_add(cur, size.div_ceil(8) * 8);
                        self.store_at(Ty::Ptr, p, 0, next);
                        let s = self.temp(t);
                        let d = self.slot_addr(s);
                        self.copy(d, cur, size);
                        let d = self.slot_addr(s);
                        return vec![(self.load_mem(d, t), t)];
                    }
                    CVaOp::Start => unreachable!("refused by the checker"),
                }
                Vec::new()
            }
            Intr::ReadCycleCounter(frequency) => {
                vec![(V::S(self.b.ins(InstKind::ReadCycleCounter { frequency }, Ty::I64)), TypeId::int(IntTy::I64))]
            }
            Intr::Prefetch => {
                // A hint without observable effect: the address is evaluated, nothing is
                // emitted (M7).
                let _ = self.expr(args[0]);
                Vec::new()
            }
            Intr::Alloca => {
                // Upstream `LLVMBuildArrayAlloca` with the constant alignment (0: natural).
                let st = self.ty(args[0]);
                let v = self.expr(args[0]);
                let size = self.widen_i64(st, v);
                let align = match self.ck.const_of(args[1].id) {
                    Some(ConstVal::Int(a)) => a.to_i128().unwrap_or(1).max(1) as u32,
                    _ => unreachable!("checked: constant alignment"),
                };
                vec![(V::S(self.b.ins(InstKind::Alloca { size, align }, Ty::Ptr)), t)]
            }
            Intr::AtomicThreadFence | Intr::AtomicSignalFence => {
                let order = self.atomic_order(args[0]);
                self.b.ins_void(InstKind::Fence { order, thread: i == Intr::AtomicThreadFence });
                Vec::new()
            }
            Intr::AtomicLoad(explicit) => {
                let order = if explicit { self.atomic_order(args[1]) } else { AtomicOrder::SeqCst };
                let ptr = self.expr(args[0]);
                let bt = self.atomic_ty(t);
                let bits = self.b.ins(InstKind::AtomicLoad { ty: bt, ptr, order }, bt);
                vec![(self.value_of_atomic_bits(t, bits), t)]
            }
            Intr::AtomicStore(explicit) | Intr::AtomicRmw(_, explicit) => {
                let elem = match self.base_kind(self.ty(args[0])) {
                    Some(TypeKind::Pointer(x)) => x,
                    _ => unreachable!("checked pointer"),
                };
                let tys = [self.ty(args[0]), elem];
                let vals = self.vals_list(&args[..2], Some(&tys));
                let order = if explicit { self.atomic_order(args[2]) } else { AtomicOrder::SeqCst };
                let ptr = Self::scalar(vals[0]);
                let bt = self.atomic_ty(elem);
                let val = self.atomic_bits_of(elem, vals[1]);
                if let Intr::AtomicRmw(op, _) = i {
                    let old = self.b.ins(InstKind::AtomicRmw { op, ty: bt, ptr, val, order }, bt);
                    vec![(self.value_of_atomic_bits(elem, old), elem)]
                } else {
                    self.b.ins_void(InstKind::AtomicStore { ty: bt, ptr, val, order });
                    Vec::new()
                }
            }
            Intr::AtomicCas { explicit, .. } => {
                // A weak compare-exchange may fail spuriously; never failing is allowed.
                let elem = match self.base_kind(self.ty(args[0])) {
                    Some(TypeKind::Pointer(x)) => x,
                    _ => unreachable!("checked pointer"),
                };
                let tys = [self.ty(args[0]), elem, elem];
                let vals = self.vals_list(&args[..3], Some(&tys));
                let (success, failure) =
                    if explicit { (self.atomic_order(args[3]), self.atomic_order(args[4])) } else { (AtomicOrder::SeqCst, AtomicOrder::SeqCst) };
                let ptr = Self::scalar(vals[0]);
                let bt = self.atomic_ty(elem);
                let expected = self.atomic_bits_of(elem, vals[1]);
                let new = self.atomic_bits_of(elem, vals[2]);
                let old = self.b.ins(InstKind::AtomicCas { ty: bt, ptr, expected, new, success, failure }, bt);
                // Upstream compares bits too (LLVM `cmpxchg`; floats by their bits).
                let ok = self.b.ins(InstKind::Icmp { cc: IntCC::Eq, ty: bt, a: old, b: expected }, Ty::I8);
                vec![(self.value_of_atomic_bits(elem, old), elem), (V::S(ok), TypeId::BOOL)]
            }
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
                // 128-bit operands (M7.5: an internal error, found by tests/core/runtime).
                if is_wide(vt) {
                    let vals = self.vals_list(&args, Some(&[vt, vt]));
                    let (r, ovf) = self.wide_overflow(i, vt, vals[0], vals[1]);
                    return vec![(r, vt), (V::S(ovf), TypeId::BOOL)];
                }
                let vals: Vec<ValueId> = self.vals_list(&args, Some(&[vt, vt])).into_iter().map(Self::scalar).collect();
                let (r, ovf) = self.overflow(i, vt, vals[0], vals[1]);
                vec![(V::S(r), vt), (V::S(ovf), TypeId::BOOL)]
            }
            Intr::CountOnes | Intr::CountZeros | Intr::CountTrailingZeros | Intr::CountLeadingZeros | Intr::ByteSwap | Intr::ReverseBits if is_wide(t) => {
                let x = self.val(args[0]);
                vec![(self.wide_bit_intrinsic(i, x), t)]
            }
            Intr::CountOnes | Intr::CountZeros | Intr::CountTrailingZeros | Intr::CountLeadingZeros | Intr::ByteSwap | Intr::ReverseBits
                if matches!(t.core(), Core::EndianInt(..)) =>
            {
                // An endian-specific integer (M7): as upstream, computed on the stored bits
                // (in their byte order), the result read in that byte order too.
                let x = self.expr(args[0]);
                let ty = self.sty(t);
                let r = self.scalar_bit_intrinsic(i, ty, x);
                vec![(V::S(r), t)]
            }
            Intr::CountOnes | Intr::CountZeros | Intr::CountTrailingZeros | Intr::CountLeadingZeros | Intr::ByteSwap | Intr::ReverseBits | Intr::Sqrt => {
                let x = self.expr(args[0]);
                let ty = self.sty(t);
                let r = self.scalar_bit_intrinsic(i, ty, x);
                vec![(V::S(r), t)]
            }
            Intr::TypeSoaFieldSizes => {
                // A read-only table of the element size of each column (M7).
                let st = self.ty(args[0]);
                let Some(TypeKind::Struct(s)) = self.base_kind(st) else { unreachable!("checked #soa type") };
                let (_, cols) = self.soa_info(st).expect("checked #soa type");
                let elems: Vec<TypeId> = s.fields[..cols]
                    .iter()
                    .map(|f| match self.base_kind(f.ty) {
                        Some(TypeKind::Array { elem, .. } | TypeKind::MultiPointer(elem)) => elem,
                        _ => unreachable!("an #soa column"),
                    })
                    .collect();
                let mut init = Vec::with_capacity(cols * 8);
                for e in elems {
                    let sz = self.size(e) as u64;
                    init.extend_from_slice(&sz.to_le_bytes());
                }
                let sid = self.new_static("soa_field_sizes", init, Vec::new());
                vec![(V::S(self.b.ins(InstKind::StaticAddr(sid), Ty::Ptr)), t)]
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
            Intr::Likely => {
                let v = self.expr(args[0]);
                vec![(V::S(v), t)]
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

    /// `count_*`, `byte_swap`, `reverse_bits` or `sqrt` of a scalar of OIR type `ty`.
    fn scalar_bit_intrinsic(&mut self, i: Intr, ty: Ty, x: ValueId) -> ValueId {
        let un = |s: &mut Self, op: UnOp, a: ValueId| s.b.ins(InstKind::Un { op, ty, a }, ty);
        match i {
            Intr::CountTrailingZeros => un(self, UnOp::Ctz, x),
            Intr::CountLeadingZeros => un(self, UnOp::Clz, x),
            Intr::Sqrt => un(self, UnOp::FSqrt, x),
            Intr::ByteSwap if ty.is_float() => {
                let it = if ty == Ty::F32 { Ty::I32 } else { Ty::I64 };
                let bits = self.bits_as(ty, it, x);
                let sw = self.b.ins(InstKind::Un { op: UnOp::Bswap, ty: it, a: bits }, it);
                self.bits_as(it, ty, sw)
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

// ------------------------------------------------------------ atomics (M7)

impl<'a> Lower<'a> {
    /// The constant `Atomic_Memory_Order` argument `e` (checked).
    fn atomic_order(&self, e: &Expr) -> AtomicOrder {
        match self.ck.const_of(e.id) {
            Some(ConstVal::Int(v)) => v.to_i128().and_then(|v| AtomicOrder::from_odin(v as i64)).expect("checked ordering"),
            _ => unreachable!("checked constant ordering"),
        }
    }

    /// The integer OIR type an atomic on values of type `t` operates on (its size: 1, 2, 4
    /// or 8 bytes, checked).
    fn atomic_ty(&mut self, t: TypeId) -> Ty {
        match self.size(t) {
            1 => Ty::I8,
            2 => Ty::I16,
            4 => Ty::I32,
            _ => Ty::I64,
        }
    }

    /// The bits of `v` (of type `t`) as `atomic_ty(t)`.
    fn atomic_bits_of(&mut self, t: TypeId, v: V) -> ValueId {
        let st = self.sty(t);
        let bt = self.atomic_ty(t);
        let x = Self::scalar(v);
        match st {
            Ty::Ptr => self.b.ins(InstKind::Cast { op: CastOp::PtrToInt, from: Ty::Ptr, to: Ty::I64, a: x }, Ty::I64),
            Ty::F32 | Ty::F64 => self.bits_as(st, bt, x),
            _ => x,
        }
    }

    /// The value of type `t` whose bits are `bits`.
    fn value_of_atomic_bits(&mut self, t: TypeId, bits: ValueId) -> V {
        let st = self.sty(t);
        let bt = self.atomic_ty(t);
        V::S(match st {
            Ty::Ptr => self.b.ins(InstKind::Cast { op: CastOp::IntToPtr, from: Ty::I64, to: Ty::Ptr, a: bits }, Ty::Ptr),
            Ty::F32 | Ty::F64 => self.bits_as(bt, st, bits),
            _ => bits,
        })
    }
}
