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
    fn halves(&mut self, v: V) -> (ValueId, ValueId) {
        let V::M(p) = v else { unreachable!("a 128-bit integer is a memory value") };
        (self.load(Ty::I64, p, 0), self.load(Ty::I64, p, 8))
    }

    fn wide(&mut self, lo: ValueId, hi: ValueId) -> V {
        let s = self.raw_temp(16, 16);
        let a = self.slot_addr(s);
        self.store_at(Ty::I64, a, 0, lo);
        self.store_at(Ty::I64, a, 8, hi);
        V::M(a)
    }

    fn bin64(&mut self, op: BinOp, a: ValueId, b: ValueId) -> ValueId {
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

    /// The high 64 bits of the unsigned product `a * b`, from 32-bit partial products.
    fn umulh(&mut self, a: ValueId, b: ValueId) -> ValueId {
        let m32 = self.iconst(Ty::I64, 0xffff_ffff);
        let s32 = self.iconst(Ty::I64, 32);
        let (a0, a1) = (self.bin64(BinOp::And, a, m32), self.bin64(BinOp::LShr, a, s32));
        let (b0, b1) = (self.bin64(BinOp::And, b, m32), self.bin64(BinOp::LShr, b, s32));
        let p00 = self.bin64(BinOp::Mul, a0, b0);
        let p01 = self.bin64(BinOp::Mul, a0, b1);
        let p10 = self.bin64(BinOp::Mul, a1, b0);
        let p11 = self.bin64(BinOp::Mul, a1, b1);
        // mid = (p00 >> 32) + lo32(p01) + lo32(p10) (at most 3 * (2^32 - 1): no overflow)
        let c = self.bin64(BinOp::LShr, p00, s32);
        let l01 = self.bin64(BinOp::And, p01, m32);
        let l10 = self.bin64(BinOp::And, p10, m32);
        let mid = self.bin64(BinOp::Add, c, l01);
        let mid = self.bin64(BinOp::Add, mid, l10);
        let h01 = self.bin64(BinOp::LShr, p01, s32);
        let h10 = self.bin64(BinOp::LShr, p10, s32);
        let hm = self.bin64(BinOp::LShr, mid, s32);
        let r = self.bin64(BinOp::Add, p11, h01);
        let r = self.bin64(BinOp::Add, r, h10);
        self.bin64(BinOp::Add, r, hm)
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

    /// `a op b` on 128-bit integers of type `t` (shift amounts of type `rt`).
    pub(super) fn wide_arith(&mut self, op: BinaryOp, t: TypeId, rt: TypeId, a: V, b: V) -> V {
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

    /// A conversion between integer types where at least one is 128-bit.
    pub(super) fn wide_convert(&mut self, from: TypeId, to: TypeId, v: V) -> V {
        if is_wide(from) && is_wide(to) {
            return v;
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
