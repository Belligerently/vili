//! 128-bit integers (`i128`, `u128`; M4). They are memory values in the lowering (16-byte
//! slots, passed like 16-byte aggregates), and their operations are lowered here to 64-bit
//! OIR operations on the two halves (low half at offset 0). Wrapping semantics, as every
//! Odin integer. Division, remainder and float conversions are refused by the checker.

use super::*;
use crate::bignum::BigInt;

pub(super) fn is_wide(t: TypeId) -> bool {
    t.int_ty().is_some_and(|i| i.is_wide())
}

/// The two's-complement bits of `v` modulo 2^128.
fn wide_bits(v: &BigInt) -> u128 {
    match v.to_i128() {
        Some(i) => i as u128,
        // 2^127 ..< 2^128: v - 2^128 fits.
        None => v.sub(&BigInt::from_i128(1).shl(128)).to_i128().expect("a 128-bit constant") as u128,
    }
}

impl<'a> Lower<'a> {
    pub(super) fn halves(&mut self, v: V) -> (ValueId, ValueId) {
        let V::M(p) = v else { unreachable!("a 128-bit integer is a memory value") };
        (self.load(Ty::I64, p, 0), self.load(Ty::I64, p, 8))
    }

    pub(super) fn wide(&mut self, lo: ValueId, hi: ValueId) -> V {
        let s = self.raw_temp(16, 16);
        let a = self.slot_addr(s);
        self.store_at(Ty::I64, a, 0, lo);
        self.store_at(Ty::I64, a, 8, hi);
        V::M(a)
    }

    /// `count_ones`/`count_zeros`/`count_trailing_zeros`/`count_leading_zeros`/`byte_swap`
    /// of a 128-bit integer (M5), from its 64-bit halves.
    pub(super) fn wide_bit_intrinsic(&mut self, i: crate::check::intrinsics::Intr, v: V) -> V {
        use crate::check::intrinsics::Intr;
        if i == Intr::ByteSwap {
            return self.bswap_wide(v);
        }
        if i == Intr::ReverseBits {
            // The reversed halves, exchanged.
            let (lo, hi) = self.halves(v);
            let (nlo, nhi) = (self.reverse_bits(Ty::I64, hi), self.reverse_bits(Ty::I64, lo));
            return self.wide(nlo, nhi);
        }
        let (lo, hi) = self.halves(v);
        let un = |s: &mut Self, op: UnOp, a: ValueId| s.b.ins(InstKind::Un { op, ty: Ty::I64, a }, Ty::I64);
        let zero = self.iconst(Ty::I64, 0);
        let n = match i {
            Intr::CountOnes | Intr::CountZeros => {
                let (a, b) = (self.popcount(lo), self.popcount(hi));
                let ones = self.bin64(BinOp::Add, a, b);
                if i == Intr::CountOnes {
                    ones
                } else {
                    let all = self.iconst(Ty::I64, 128);
                    self.bin64(BinOp::Sub, all, ones)
                }
            }
            // ctz = ctz(lo) + (lo == 0 ? ctz(hi) : 0); clz likewise from the high half
            // (a zero half counts 64).
            Intr::CountTrailingZeros | Intr::CountLeadingZeros => {
                let (first, second, op) = if i == Intr::CountTrailingZeros { (lo, hi, UnOp::Ctz) } else { (hi, lo, UnOp::Clz) };
                let a = un(self, op, first);
                let b = un(self, op, second);
                let z = self.cmp64(IntCC::Eq, first, zero);
                let z = self.bool64(z);
                let mask = self.bin64(BinOp::Sub, zero, z);
                let b = self.bin64(BinOp::And, b, mask);
                self.bin64(BinOp::Add, a, b)
            }
            _ => unreachable!("not a bit intrinsic"),
        };
        self.wide(n, zero)
    }

    /// `intrinsics.reverse_bits` of a scalar integer of OIR type `ty` (M5): the bits of
    /// each byte reversed by three mask-and-shift steps, then the bytes reversed (`Bswap`).
    pub(super) fn reverse_bits(&mut self, ty: Ty, x: ValueId) -> ValueId {
        let mut x = x;
        for (shift, mask) in [(1u64, 0x5555_5555_5555_5555u64), (2, 0x3333_3333_3333_3333), (4, 0x0f0f_0f0f_0f0f_0f0f)] {
            let m = self.iconst(ty, mask);
            let s = self.iconst(ty, shift);
            let hi = self.b.ins(InstKind::Bin { op: BinOp::LShr, ty, a: x, b: s }, ty);
            let hi = self.b.ins(InstKind::Bin { op: BinOp::And, ty, a: hi, b: m }, ty);
            let lo = self.b.ins(InstKind::Bin { op: BinOp::And, ty, a: x, b: m }, ty);
            let lo = self.b.ins(InstKind::Bin { op: BinOp::Shl, ty, a: lo, b: s }, ty);
            x = self.b.ins(InstKind::Bin { op: BinOp::Or, ty, a: hi, b: lo }, ty);
        }
        if ty.bits() > 8 { self.b.ins(InstKind::Un { op: UnOp::Bswap, ty, a: x }, ty) } else { x }
    }

    pub(super) fn bin64(&mut self, op: BinOp, a: ValueId, b: ValueId) -> ValueId {
        self.b.ins(InstKind::Bin { op, ty: Ty::I64, a, b }, Ty::I64)
    }

    fn cmp64(&mut self, cc: IntCC, a: ValueId, b: ValueId) -> ValueId {
        self.b.ins(InstKind::Icmp { cc, ty: Ty::I64, a, b }, Ty::I8)
    }

    fn bool64(&mut self, c: ValueId) -> ValueId {
        self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: c }, Ty::I64)
    }

    pub(super) fn wide_const(&mut self, v: &BigInt) -> V {
        let bits = wide_bits(v);
        let lo = self.iconst(Ty::I64, bits as u64);
        let hi = self.iconst(Ty::I64, (bits >> 64) as u64);
        self.wide(lo, hi)
    }

    /// The high 64 bits of the unsigned product `a * b` (M6: one OIR `umulhi`, `umulh` on
    /// arm64; M4–M5.5 built it from four 32-bit partial products).
    fn umulh(&mut self, a: ValueId, b: ValueId) -> ValueId {
        self.bin64(BinOp::UMulHi, a, b)
    }

    /// A shift amount of type `rt` as 64 bits, saturated (a 128-bit amount of 2^64 or more
    /// shifts everything out).
    pub(super) fn shift_amount(&mut self, rt: TypeId, b: V) -> ValueId {
        if is_wide(rt) {
            let (lo, hi) = self.halves(b);
            let z = self.iconst(Ty::I64, 0);
            let big = self.cmp64(IntCC::Ne, hi, z);
            let big = self.bool64(big);
            let all = self.bin64(BinOp::Sub, z, big);
            return self.bin64(BinOp::Or, lo, all);
        }
        let v = Self::scalar(b);
        let mt = self.mt(rt);
        self.widen_i64(mt, v)
    }

    /// `overflow_add`/`overflow_sub`/`overflow_mul` of 128-bit integers (M7.5, as LLVM's
    /// `*.with.overflow.i128`): the wrapped result and whether it overflowed, branch-free from
    /// the 64-bit halves.
    pub(super) fn wide_overflow(&mut self, i: crate::check::intrinsics::Intr, t: TypeId, a: V, b: V) -> (V, ValueId) {
        use crate::check::intrinsics::Intr;
        let signed = t.signed();
        let op = match i {
            Intr::OverflowAdd => BinaryOp::Add,
            Intr::OverflowSub => BinaryOp::Sub,
            _ => BinaryOp::Mul,
        };
        let r = self.wide_arith(op, t, t, a, b);
        let (al, ah) = self.halves(a);
        let (bl, bh) = self.halves(b);
        let (rl, rh) = self.halves(r);
        let z = self.iconst(Ty::I64, 0);
        let ovf = match op {
            // As the 64-bit forms: the sign of `(a ^ r) & (b ^ r)` (add) or `(a ^ b) & (a ^ r)`
            // (sub), or an unsigned carry/borrow.
            BinaryOp::Add | BinaryOp::Sub if signed => {
                let x = if op == BinaryOp::Add { self.bin64(BinOp::Xor, ah, rh) } else { self.bin64(BinOp::Xor, ah, bh) };
                let y = if op == BinaryOp::Add { self.bin64(BinOp::Xor, bh, rh) } else { self.bin64(BinOp::Xor, ah, rh) };
                let m = self.bin64(BinOp::And, x, y);
                self.cmp64(IntCC::Slt, m, z)
            }
            BinaryOp::Add => self.wide_compare(BinaryOp::Lt, t, r, a),
            BinaryOp::Sub => self.wide_compare(BinaryOp::Lt, t, a, b),
            _ => {
                // The magnitudes' product must fit in 128 bits (unsigned), and for signed
                // operands in 127 bits, or be exactly 2^127 with a negative result.
                let (sa, sb) = if signed {
                    let k = self.iconst(Ty::I64, 63);
                    (self.bin64(BinOp::AShr, ah, k), self.bin64(BinOp::AShr, bh, k))
                } else {
                    (z, z)
                };
                let (ml, mh) = self.abs_halves(al, ah, sa);
                let (nl, nh) = self.abs_halves(bl, bh, sb);
                let ne = |s: &mut Self, x: ValueId| {
                    let z = s.iconst(Ty::I64, 0);
                    let c = s.cmp64(IntCC::Ne, x, z);
                    s.bool64(c)
                };
                // Both high halves non-zero, or either cross product beyond 64 bits.
                let h1 = ne(self, mh);
                let h2 = ne(self, nh);
                let both = self.bin64(BinOp::And, h1, h2);
                let c1h = self.umulh(mh, nl);
                let c2h = self.umulh(ml, nh);
                let c1 = ne(self, c1h);
                let c2 = ne(self, c2h);
                // The sum of the cross products' low halves and the low product's high half
                // must not carry out of 64 bits.
                let x1 = self.bin64(BinOp::Mul, mh, nl);
                let x2 = self.bin64(BinOp::Mul, ml, nh);
                let s1 = self.bin64(BinOp::Add, x1, x2);
                let k1 = self.cmp64(IntCC::Ult, s1, x1);
                let k1 = self.bool64(k1);
                let lh = self.umulh(ml, nl);
                let s2 = self.bin64(BinOp::Add, s1, lh);
                let k2 = self.cmp64(IntCC::Ult, s2, s1);
                let k2 = self.bool64(k2);
                let mut o = self.bin64(BinOp::Or, both, c1);
                o = self.bin64(BinOp::Or, o, c2);
                o = self.bin64(BinOp::Or, o, k1);
                o = self.bin64(BinOp::Or, o, k2);
                if signed {
                    // The magnitude of the product: high half `s2`, low half `ml * nl`.
                    let k = self.iconst(Ty::I64, 63);
                    let top = self.bin64(BinOp::LShr, s2, k);
                    let neg = self.bin64(BinOp::Xor, sa, sb);
                    let neg = self.bin64(BinOp::And, neg, top);
                    let pl = self.bin64(BinOp::Mul, ml, nl);
                    let min = self.iconst(Ty::I64, 1 << 63);
                    let is_min_h = self.cmp64(IntCC::Eq, s2, min);
                    let is_min_h = self.bool64(is_min_h);
                    let z = self.iconst(Ty::I64, 0);
                    let is_min_l = self.cmp64(IntCC::Eq, pl, z);
                    let is_min_l = self.bool64(is_min_l);
                    let exact = self.bin64(BinOp::And, is_min_h, is_min_l);
                    let exact = self.bin64(BinOp::And, exact, neg);
                    // Too large unless exactly 2^127 with a negative result.
                    let one = self.iconst(Ty::I64, 1);
                    let not_exact = self.bin64(BinOp::Xor, exact, one);
                    let big = self.bin64(BinOp::And, top, not_exact);
                    o = self.bin64(BinOp::Or, o, big);
                }
                let one = self.iconst(Ty::I64, 1);
                let o = self.bin64(BinOp::And, o, one);
                let z = self.iconst(Ty::I64, 0);
                self.cmp64(IntCC::Ne, o, z)
            }
        };
        let _ = (rl, rh);
        (r, ovf)
    }

    /// The magnitude of the 128-bit integer `(lo, hi)` whose sign mask is `s` (all ones when
    /// negative): `(x ^ s) - s`, by halves.
    fn abs_halves(&mut self, lo: ValueId, hi: ValueId, s: ValueId) -> (ValueId, ValueId) {
        let lx = self.bin64(BinOp::Xor, lo, s);
        let hx = self.bin64(BinOp::Xor, hi, s);
        let one = self.iconst(Ty::I64, 1);
        let neg = self.bin64(BinOp::And, s, one);
        let l = self.bin64(BinOp::Add, lx, neg);
        let c = self.cmp64(IntCC::Ult, l, neg);
        let c = self.bool64(c);
        let h = self.bin64(BinOp::Add, hx, c);
        (l, h)
    }

    /// `a op b` on 128-bit integers of type `t` (shift amounts of type `rt`).
    pub(super) fn wide_arith(&mut self, op: BinaryOp, t: TypeId, rt: TypeId, a: V, b: V) -> V {
        // Division (M5): the runtime's compiler-rt procedures, as LLVM lowers it. `%%` is
        // upstream's `((a % b) + b) % b` for signed operands (`lb_emit_arith`).
        if matches!(op, BinaryOp::Quo | BinaryOp::Mod | BinaryOp::ModMod) {
            let (q, m) = if t.signed() { ("divti3", "modti3") } else { ("udivti3", "umodti3") };
            let call = |s: &mut Self, name: &str, a: V, b: V| s.runtime_call(name, vec![a, b]).swap_remove(0).0;
            return match op {
                BinaryOp::Quo => call(self, q, a, b),
                BinaryOp::Mod => call(self, m, a, b),
                _ if !t.signed() => call(self, m, a, b),
                _ => {
                    let b2 = self.copy_wide(b);
                    let r = call(self, m, a, b);
                    let s = self.wide_arith(BinaryOp::Add, t, t, r, b2);
                    let b3 = self.copy_wide(b2);
                    call(self, m, s, b3)
                }
            };
        }
        let (al, ah) = self.halves(a);
        let (lo, hi) = match op {
            BinaryOp::Shl | BinaryOp::Shr => {
                let n = self.shift_amount(rt, b);
                let s64 = self.iconst(Ty::I64, 64);
                let inv = self.bin64(BinOp::Sub, s64, n); // 64 - n (wraps: shifts by it yield 0)
                let over = self.bin64(BinOp::Sub, n, s64); // n - 64 (wraps likewise)
                if op == BinaryOp::Shl {
                    // OIR shifts by 64 or more yield 0, so each term vanishes outside its range.
                    let lo = self.bin64(BinOp::Shl, al, n);
                    let h1 = self.bin64(BinOp::Shl, ah, n);
                    let h2 = self.bin64(BinOp::LShr, al, inv);
                    let h3 = self.bin64(BinOp::Shl, al, over);
                    let hi = self.bin64(BinOp::Or, h1, h2);
                    (lo, self.bin64(BinOp::Or, hi, h3))
                } else if t.signed() {
                    let hi = self.bin64(BinOp::AShr, ah, n);
                    let l1 = self.bin64(BinOp::LShr, al, n);
                    let l2 = self.bin64(BinOp::Shl, ah, inv);
                    let small = self.bin64(BinOp::Or, l1, l2);
                    // n >= 64: the high half shifted by n - 64 (sign fill from 128 on).
                    let big = self.bin64(BinOp::AShr, ah, over);
                    let is_big = self.cmp64(IntCC::Uge, n, s64);
                    let is_big = self.bool64(is_big);
                    let z = self.iconst(Ty::I64, 0);
                    let m = self.bin64(BinOp::Sub, z, is_big);
                    let big = self.bin64(BinOp::And, big, m);
                    (self.bin64(BinOp::Or, small, big), hi)
                } else {
                    let hi = self.bin64(BinOp::LShr, ah, n);
                    let l1 = self.bin64(BinOp::LShr, al, n);
                    let l2 = self.bin64(BinOp::Shl, ah, inv);
                    let l3 = self.bin64(BinOp::LShr, ah, over);
                    let lo = self.bin64(BinOp::Or, l1, l2);
                    (self.bin64(BinOp::Or, lo, l3), hi)
                }
            }
            _ => {
                let (bl, bh) = self.halves(b);
                match op {
                    BinaryOp::Add => {
                        let lo = self.bin64(BinOp::Add, al, bl);
                        let carry = self.cmp64(IntCC::Ult, lo, al);
                        let carry = self.bool64(carry);
                        let hi = self.bin64(BinOp::Add, ah, bh);
                        (lo, self.bin64(BinOp::Add, hi, carry))
                    }
                    BinaryOp::Sub => {
                        let borrow = self.cmp64(IntCC::Ult, al, bl);
                        let borrow = self.bool64(borrow);
                        let lo = self.bin64(BinOp::Sub, al, bl);
                        let hi = self.bin64(BinOp::Sub, ah, bh);
                        (lo, self.bin64(BinOp::Sub, hi, borrow))
                    }
                    BinaryOp::Mul => {
                        let lo = self.bin64(BinOp::Mul, al, bl);
                        let h = self.umulh(al, bl);
                        let x = self.bin64(BinOp::Mul, al, bh);
                        let y = self.bin64(BinOp::Mul, ah, bl);
                        let hi = self.bin64(BinOp::Add, h, x);
                        (lo, self.bin64(BinOp::Add, hi, y))
                    }
                    BinaryOp::And | BinaryOp::Or | BinaryOp::Xor => {
                        let o = match op {
                            BinaryOp::And => BinOp::And,
                            BinaryOp::Or => BinOp::Or,
                            _ => BinOp::Xor,
                        };
                        (self.bin64(o, al, bl), self.bin64(o, ah, bh))
                    }
                    BinaryOp::AndNot => {
                        let nl = self.b.ins(InstKind::Un { op: UnOp::Not, ty: Ty::I64, a: bl }, Ty::I64);
                        let nh = self.b.ins(InstKind::Un { op: UnOp::Not, ty: Ty::I64, a: bh }, Ty::I64);
                        (self.bin64(BinOp::And, al, nl), self.bin64(BinOp::And, ah, nh))
                    }
                    _ => unreachable!("checked: 128-bit {op:?} is refused"),
                }
            }
        };
        self.wide(lo, hi)
    }

    /// `-x` and `~x`.
    pub(super) fn wide_unary(&mut self, op: UnaryOp, v: V) -> V {
        match op {
            UnaryOp::Pos => v,
            UnaryOp::Neg => {
                let z = self.iconst(Ty::I64, 0);
                let zero = self.wide(z, z);
                self.wide_arith(BinaryOp::Sub, TypeId::int(IntTy::U128), TypeId::int(IntTy::U128), zero, v)
            }
            _ => {
                let (lo, hi) = self.halves(v);
                let nl = self.b.ins(InstKind::Un { op: UnOp::Not, ty: Ty::I64, a: lo }, Ty::I64);
                let nh = self.b.ins(InstKind::Un { op: UnOp::Not, ty: Ty::I64, a: hi }, Ty::I64);
                self.wide(nl, nh)
            }
        }
    }

    /// A comparison of two 128-bit integers of type `t`.
    pub(super) fn wide_compare(&mut self, op: BinaryOp, t: TypeId, a: V, b: V) -> ValueId {
        let (al, ah) = self.halves(a);
        let (bl, bh) = self.halves(b);
        match op {
            BinaryOp::Eq | BinaryOp::NotEq => {
                let x = self.bin64(BinOp::Xor, al, bl);
                let y = self.bin64(BinOp::Xor, ah, bh);
                let d = self.bin64(BinOp::Or, x, y);
                let z = self.iconst(Ty::I64, 0);
                self.cmp64(if op == BinaryOp::Eq { IntCC::Eq } else { IntCC::Ne }, d, z)
            }
            _ => {
                // x < y: the high halves decide (signed for signed types), then the low
                // halves (unsigned).
                let (x, y) = if matches!(op, BinaryOp::Lt | BinaryOp::GtEq) { ((al, ah), (bl, bh)) } else { ((bl, bh), (al, ah)) };
                let hlt = self.cmp64(if t.signed() { IntCC::Slt } else { IntCC::Ult }, x.1, y.1);
                let heq = self.cmp64(IntCC::Eq, x.1, y.1);
                let llt = self.cmp64(IntCC::Ult, x.0, y.0);
                let e = self.b.ins(InstKind::Bin { op: BinOp::And, ty: Ty::I8, a: heq, b: llt }, Ty::I8);
                let lt = self.b.ins(InstKind::Bin { op: BinOp::Or, ty: Ty::I8, a: hlt, b: e }, Ty::I8);
                if matches!(op, BinaryOp::Lt | BinaryOp::Gt) {
                    lt
                } else {
                    let one = self.iconst(Ty::I8, 1);
                    self.b.ins(InstKind::Bin { op: BinOp::Xor, ty: Ty::I8, a: lt, b: one }, Ty::I8)
                }
            }
        }
    }

    /// A fresh copy of a 128-bit value (its memory may be reused by a call's result).
    fn copy_wide(&mut self, v: V) -> V {
        let (lo, hi) = self.halves(v);
        self.wide(lo, hi)
    }

    /// A conversion between integer types where at least one is 128-bit (M5: or between a
    /// 128-bit integer and a float, through the runtime's compiler-rt procedures).
    pub(super) fn wide_convert(&mut self, from: TypeId, to: TypeId, v: V) -> V {
        if is_wide(from) && is_wide(to) {
            return v;
        }
        if is_wide(from) && to.is_float() {
            let name = if from.signed() { "floattidf" } else { "floattidf_unsigned" };
            let d = self.runtime_call(name, vec![v]).swap_remove(0).0;
            // To `f32` through `f64`, rounding twice, as upstream does (M7).
            return if to.core() == Core::F64 { d } else { V::S(self.convert(TypeId::F64, to, Self::scalar(d))) };
        }
        if is_wide(to) && (from.is_float() || from.core() == Core::F16) {
            let x = Self::scalar(v);
            let d = if from.core() == Core::F16 {
                let f = self.runtime_call("f16_to_f32", vec![V::S(x)]).swap_remove(0).0;
                self.convert(TypeId::F32, TypeId::F64, Self::scalar(f))
            } else {
                self.convert(from, TypeId::F64, x)
            };
            let name = if to.signed() { "fixdfti" } else { "fixunsdfti" };
            return self.runtime_call(name, vec![V::S(d)]).swap_remove(0).0;
        }
        if is_wide(from) {
            let (lo, _) = self.halves(v);
            let ty = self.sty(to);
            return V::S(if ty == Ty::I64 { lo } else { self.b.ins(InstKind::Cast { op: CastOp::Trunc, from: Ty::I64, to: ty, a: lo }, ty) });
        }
        let x = Self::scalar(v);
        let mf = self.mt(from);
        let lo = if self.sty(from) == Ty::Ptr {
            self.b.ins(InstKind::Cast { op: CastOp::PtrToInt, from: Ty::Ptr, to: Ty::I64, a: x }, Ty::I64)
        } else {
            self.widen_i64(mf, x)
        };
        let hi = if mf.signed() {
            let s = self.iconst(Ty::I64, 63);
            self.bin64(BinOp::AShr, lo, s)
        } else {
            self.iconst(Ty::I64, 0)
        };
        self.wide(lo, hi)
    }
}
