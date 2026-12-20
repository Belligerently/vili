//! Lowering of the ARMv8 cryptographic extension intrinsics (M7.5): `llvm.aarch64.crypto.*`,
//! which `core:simd/arm` declares and `core:crypto`'s SHA-1, SHA-2 and AES hardware paths
//! call. Each is expanded into scalar OIR following the instruction's pseudocode in the Arm
//! Architecture Reference Manual, so every backend and the interpreter run it; the official
//! compiler emits the instruction itself, which makes it an exact oracle for the tests
//! (`tests/odin/runtime/215_m75_arm_crypto.odin`).
//!
//! Operands are in instruction order `d, n, m` (the intrinsic's first argument is `d`);
//! lane 0 is the low-order element.

use super::*;
use crate::check::intrinsics::CryptoOp;

impl<'a> Lower<'a> {
    pub(super) fn crypto_op(&mut self, op: CryptoOp, args: &[V], tys: &[TypeId], rt: TypeId) -> V {
        use CryptoOp::*;
        match op {
            Sha1Hash(kind) => {
                let mut x = self.crypto_lanes(args[0], tys[0], Ty::I32);
                let mut y = Self::scalar(args[1]);
                let w = self.crypto_lanes(args[2], tys[2], Ty::I32);
                for &we in &w {
                    let t = match kind {
                        0 => self.choose(Ty::I32, x[1], x[2], x[3]),
                        1 => {
                            let p = self.cb(BinOp::Xor, Ty::I32, x[1], x[2]);
                            self.cb(BinOp::Xor, Ty::I32, p, x[3])
                        }
                        _ => self.majority(Ty::I32, x[1], x[2], x[3]),
                    };
                    let r = self.ror(Ty::I32, x[0], 27);
                    y = self.sum(Ty::I32, &[y, r, t, we]);
                    x[1] = self.ror(Ty::I32, x[1], 2);
                    // (Y, X) = ROL(Y:X, 32)
                    let top = x[3];
                    x = vec![y, x[0], x[1], x[2]];
                    y = top;
                }
                self.crypto_result(rt, Ty::I32, &x)
            }
            Sha1H => {
                let r = self.ror(Ty::I32, Self::scalar(args[0]), 2);
                V::S(r)
            }
            Sha1Su0 => {
                let d = self.crypto_lanes(args[0], tys[0], Ty::I32);
                let n = self.crypto_lanes(args[1], tys[1], Ty::I32);
                let m = self.crypto_lanes(args[2], tys[2], Ty::I32);
                let t = [d[2], d[3], n[0], n[1]];
                let r: Vec<_> = (0..4)
                    .map(|i| {
                        let a = self.cb(BinOp::Xor, Ty::I32, t[i], d[i]);
                        self.cb(BinOp::Xor, Ty::I32, a, m[i])
                    })
                    .collect();
                self.crypto_result(rt, Ty::I32, &r)
            }
            Sha1Su1 => {
                let d = self.crypto_lanes(args[0], tys[0], Ty::I32);
                let n = self.crypto_lanes(args[1], tys[1], Ty::I32);
                // T = d EOR LSR(n, 32)
                let t: Vec<_> = (0..4).map(|i| if i < 3 { self.cb(BinOp::Xor, Ty::I32, d[i], n[i + 1]) } else { d[3] }).collect();
                let mut r: Vec<_> = t.iter().map(|&e| self.ror(Ty::I32, e, 31)).collect();
                let t0 = self.ror(Ty::I32, t[0], 30);
                r[3] = self.cb(BinOp::Xor, Ty::I32, r[3], t0);
                self.crypto_result(rt, Ty::I32, &r)
            }
            Sha256H | Sha256H2 => {
                let d = self.crypto_lanes(args[0], tys[0], Ty::I32);
                let n = self.crypto_lanes(args[1], tys[1], Ty::I32);
                let w = self.crypto_lanes(args[2], tys[2], Ty::I32);
                let part1 = op == Sha256H;
                let (mut x, mut y) = if part1 { (d, n) } else { (n, d) };
                for &we in &w {
                    let chs = self.choose(Ty::I32, y[0], y[1], y[2]);
                    let maj = self.majority(Ty::I32, x[0], x[1], x[2]);
                    let s1 = self.sigma(Ty::I32, y[0], [6, 11, 25], None);
                    let t1 = self.sum(Ty::I32, &[y[3], s1, chs, we]);
                    x[3] = self.cb(BinOp::Add, Ty::I32, t1, x[3]);
                    let s0 = self.sigma(Ty::I32, x[0], [2, 13, 22], None);
                    y[3] = self.sum(Ty::I32, &[t1, s0, maj]);
                    // (Y, X) = ROL(Y:X, 32)
                    let (x3, y3) = (x[3], y[3]);
                    x = vec![y3, x[0], x[1], x[2]];
                    y = vec![x3, y[0], y[1], y[2]];
                }
                self.crypto_result(rt, Ty::I32, if part1 { &x } else { &y })
            }
            Sha256Su0 => {
                let d = self.crypto_lanes(args[0], tys[0], Ty::I32);
                let n = self.crypto_lanes(args[1], tys[1], Ty::I32);
                let t = [d[1], d[2], d[3], n[0]];
                let r: Vec<_> = (0..4)
                    .map(|e| {
                        let s = self.sigma(Ty::I32, t[e], [7, 18, 0], Some(3));
                        self.cb(BinOp::Add, Ty::I32, s, d[e])
                    })
                    .collect();
                self.crypto_result(rt, Ty::I32, &r)
            }
            Sha256Su1 => {
                let d = self.crypto_lanes(args[0], tys[0], Ty::I32);
                let n = self.crypto_lanes(args[1], tys[1], Ty::I32);
                let m = self.crypto_lanes(args[2], tys[2], Ty::I32);
                let t0 = [n[1], n[2], n[3], m[0]];
                let mut r: Vec<ValueId> = Vec::new();
                for e in 0..4 {
                    let src = if e < 2 { m[2 + e] } else { r[e - 2] };
                    let s = self.sigma(Ty::I32, src, [17, 19, 0], Some(10));
                    r.push(self.sum(Ty::I32, &[s, d[e], t0[e]]));
                }
                self.crypto_result(rt, Ty::I32, &r)
            }
            Sha512H => {
                let w = self.crypto_lanes(args[0], tys[0], Ty::I64);
                let x = self.crypto_lanes(args[1], tys[1], Ty::I64);
                let y = self.crypto_lanes(args[2], tys[2], Ty::I64);
                let s1 = self.sigma(Ty::I64, y[1], [14, 18, 41], None);
                let ch = self.choose(Ty::I64, y[1], x[0], x[1]);
                let hi = self.sum(Ty::I64, &[ch, s1, w[1]]);
                let tmp = self.cb(BinOp::Add, Ty::I64, hi, y[0]);
                let s1 = self.sigma(Ty::I64, tmp, [14, 18, 41], None);
                let ch = self.choose(Ty::I64, tmp, y[1], x[0]);
                let lo = self.sum(Ty::I64, &[ch, s1, w[0]]);
                self.crypto_result(rt, Ty::I64, &[lo, hi])
            }
            Sha512H2 => {
                let w = self.crypto_lanes(args[0], tys[0], Ty::I64);
                let x = self.crypto_lanes(args[1], tys[1], Ty::I64);
                let y = self.crypto_lanes(args[2], tys[2], Ty::I64);
                let s0 = self.sigma(Ty::I64, y[0], [28, 34, 39], None);
                let maj = self.majority(Ty::I64, x[0], y[1], y[0]);
                let hi = self.sum(Ty::I64, &[maj, s0, w[1]]);
                let s0 = self.sigma(Ty::I64, hi, [28, 34, 39], None);
                let maj = self.majority(Ty::I64, hi, y[0], y[1]);
                let lo = self.sum(Ty::I64, &[maj, s0, w[0]]);
                self.crypto_result(rt, Ty::I64, &[lo, hi])
            }
            Sha512Su0 => {
                let w = self.crypto_lanes(args[0], tys[0], Ty::I64);
                let x = self.crypto_lanes(args[1], tys[1], Ty::I64);
                let s = self.sigma(Ty::I64, w[1], [1, 8, 0], Some(7));
                let lo = self.cb(BinOp::Add, Ty::I64, w[0], s);
                let s = self.sigma(Ty::I64, x[0], [1, 8, 0], Some(7));
                let hi = self.cb(BinOp::Add, Ty::I64, w[1], s);
                self.crypto_result(rt, Ty::I64, &[lo, hi])
            }
            Sha512Su1 => {
                let w = self.crypto_lanes(args[0], tys[0], Ty::I64);
                let x = self.crypto_lanes(args[1], tys[1], Ty::I64);
                let y = self.crypto_lanes(args[2], tys[2], Ty::I64);
                let r: Vec<_> = (0..2)
                    .map(|i| {
                        let s = self.sigma(Ty::I64, x[i], [19, 61, 0], Some(6));
                        self.sum(Ty::I64, &[w[i], s, y[i]])
                    })
                    .collect();
                self.crypto_result(rt, Ty::I64, &r)
            }
            Aese | Aesd => {
                let d = self.crypto_lanes(args[0], tys[0], Ty::I8);
                let n = self.crypto_lanes(args[1], tys[1], Ty::I8);
                let s: Vec<_> = (0..16).map(|i| self.cb(BinOp::Xor, Ty::I8, d[i], n[i])).collect();
                let table = self.cstr_data(if op == Aese { &SBOX } else { &INV_SBOX });
                let mut r = Vec::with_capacity(16);
                for i in 0..16 {
                    let (row, col) = (i % 4, i / 4);
                    // ShiftRows moves row r left by r columns; InvShiftRows right.
                    let from = if op == Aese { (col + row) % 4 } else { (col + 4 - row) % 4 };
                    let b = s[row + 4 * from];
                    let idx = self.b.ins(InstKind::Cast { op: CastOp::Zext, from: Ty::I8, to: Ty::I64, a: b }, Ty::I64);
                    let p = self.b.ins(InstKind::PtrAdd { ptr: table, idx: Some(idx), scale: 1, off: 0 }, Ty::Ptr);
                    r.push(self.load(Ty::I8, p, 0));
                }
                self.crypto_result(rt, Ty::I8, &r)
            }
            Aesmc | Aesimc => {
                let a = self.crypto_lanes(args[0], tys[0], Ty::I8);
                // Coefficients of each output row on the column's rows r, r+1, r+2, r+3.
                let coef: [u8; 4] = if op == Aesmc { [2, 3, 1, 1] } else { [14, 11, 13, 9] };
                let mut r = vec![a[0]; 16];
                for col in 0..4 {
                    // Multiples of each byte of the column: x1, x2, x4, x8.
                    let mults: Vec<[ValueId; 4]> = (0..4)
                        .map(|row| {
                            let x1 = a[4 * col + row];
                            let x2 = self.xtime(x1);
                            let x4 = self.xtime(x2);
                            let x8 = self.xtime(x4);
                            [x1, x2, x4, x8]
                        })
                        .collect();
                    for row in 0..4 {
                        let mut acc = None;
                        for k in 0..4 {
                            let m = mults[(row + k) % 4];
                            let c = coef[k];
                            for (bit, &mb) in m.iter().enumerate().take(4) {
                                if c & (1 << bit) != 0 {
                                    acc = Some(match acc {
                                        None => mb,
                                        Some(v) => self.cb(BinOp::Xor, Ty::I8, v, mb),
                                    });
                                }
                            }
                        }
                        r[4 * col + row] = acc.expect("non-zero coefficients");
                    }
                }
                self.crypto_result(rt, Ty::I8, &r)
            }
        }
    }

    fn cb(&mut self, op: BinOp, ty: Ty, a: ValueId, b: ValueId) -> ValueId {
        self.b.ins(InstKind::Bin { op, ty, a, b }, ty)
    }

    fn sum(&mut self, ty: Ty, xs: &[ValueId]) -> ValueId {
        xs[1..].iter().fold(xs[0], |acc, &x| self.cb(BinOp::Add, ty, acc, x))
    }

    /// Rotate right by `n` bits.
    fn ror(&mut self, ty: Ty, x: ValueId, n: u32) -> ValueId {
        let bits = if ty == Ty::I64 { 64 } else { 32 };
        let a = self.iconst(ty, n as u64);
        let b = self.iconst(ty, (bits - n) as u64);
        let r = self.cb(BinOp::LShr, ty, x, a);
        let l = self.cb(BinOp::Shl, ty, x, b);
        self.cb(BinOp::Or, ty, r, l)
    }

    /// `ror(x, r0) ^ ror(x, r1) ^ (ror(x, r2) or x >> shr)`.
    fn sigma(&mut self, ty: Ty, x: ValueId, rots: [u32; 3], shr: Option<u32>) -> ValueId {
        let a = self.ror(ty, x, rots[0]);
        let b = self.ror(ty, x, rots[1]);
        let c = match shr {
            Some(s) => {
                let k = self.iconst(ty, s as u64);
                self.cb(BinOp::LShr, ty, x, k)
            }
            None => self.ror(ty, x, rots[2]),
        };
        let ab = self.cb(BinOp::Xor, ty, a, b);
        self.cb(BinOp::Xor, ty, ab, c)
    }

    /// `(x & y) | (!x & z)`, as `((y ^ z) & x) ^ z`.
    fn choose(&mut self, ty: Ty, x: ValueId, y: ValueId, z: ValueId) -> ValueId {
        let yz = self.cb(BinOp::Xor, ty, y, z);
        let a = self.cb(BinOp::And, ty, yz, x);
        self.cb(BinOp::Xor, ty, a, z)
    }

    /// `(x & y) | ((x | y) & z)`.
    fn majority(&mut self, ty: Ty, x: ValueId, y: ValueId, z: ValueId) -> ValueId {
        let xy = self.cb(BinOp::And, ty, x, y);
        let o = self.cb(BinOp::Or, ty, x, y);
        let oz = self.cb(BinOp::And, ty, o, z);
        self.cb(BinOp::Or, ty, xy, oz)
    }

    /// Multiplication by 2 in GF(2^8) with the AES polynomial.
    fn xtime(&mut self, x: ValueId) -> ValueId {
        let one = self.iconst(Ty::I8, 1);
        let seven = self.iconst(Ty::I8, 7);
        let poly = self.iconst(Ty::I8, 0x1b);
        let zero = self.iconst(Ty::I8, 0);
        let hi = self.cb(BinOp::LShr, Ty::I8, x, seven);
        let mask = self.cb(BinOp::Sub, Ty::I8, zero, hi);
        let red = self.cb(BinOp::And, Ty::I8, poly, mask);
        let sh = self.cb(BinOp::Shl, Ty::I8, x, one);
        self.cb(BinOp::Xor, Ty::I8, sh, red)
    }

    fn crypto_lanes(&mut self, v: V, t: TypeId, ty: Ty) -> Vec<ValueId> {
        let p = self.mem_of(v, t);
        let size = ty.bytes();
        (0..16 / size).map(|i| self.load(ty, p, i * size)).collect()
    }

    fn crypto_result(&mut self, rt: TypeId, ty: Ty, lanes: &[ValueId]) -> V {
        let s = self.temp(rt);
        let d = self.slot_addr(s);
        let size = ty.bytes();
        for (i, &l) in lanes.iter().enumerate() {
            self.store_at(ty, d, i as u32 * size, l);
        }
        V::M(self.slot_addr(s))
    }
}

const SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76, 0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4,
    0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0, 0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15, 0x04, 0xc7, 0x23, 0xc3,
    0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75, 0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3,
    0x2f, 0x84, 0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf, 0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85,
    0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8, 0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2, 0xcd, 0x0c,
    0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73, 0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14,
    0xde, 0x5e, 0x0b, 0xdb, 0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79, 0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5,
    0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08, 0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e, 0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e,
    0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf, 0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];
const INV_SBOX: [u8; 256] = [
    0x52, 0x09, 0x6a, 0xd5, 0x30, 0x36, 0xa5, 0x38, 0xbf, 0x40, 0xa3, 0x9e, 0x81, 0xf3, 0xd7, 0xfb, 0x7c, 0xe3, 0x39, 0x82, 0x9b, 0x2f, 0xff, 0x87, 0x34, 0x8e,
    0x43, 0x44, 0xc4, 0xde, 0xe9, 0xcb, 0x54, 0x7b, 0x94, 0x32, 0xa6, 0xc2, 0x23, 0x3d, 0xee, 0x4c, 0x95, 0x0b, 0x42, 0xfa, 0xc3, 0x4e, 0x08, 0x2e, 0xa1, 0x66,
    0x28, 0xd9, 0x24, 0xb2, 0x76, 0x5b, 0xa2, 0x49, 0x6d, 0x8b, 0xd1, 0x25, 0x72, 0xf8, 0xf6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xd4, 0xa4, 0x5c, 0xcc, 0x5d, 0x65,
    0xb6, 0x92, 0x6c, 0x70, 0x48, 0x50, 0xfd, 0xed, 0xb9, 0xda, 0x5e, 0x15, 0x46, 0x57, 0xa7, 0x8d, 0x9d, 0x84, 0x90, 0xd8, 0xab, 0x00, 0x8c, 0xbc, 0xd3, 0x0a,
    0xf7, 0xe4, 0x58, 0x05, 0xb8, 0xb3, 0x45, 0x06, 0xd0, 0x2c, 0x1e, 0x8f, 0xca, 0x3f, 0x0f, 0x02, 0xc1, 0xaf, 0xbd, 0x03, 0x01, 0x13, 0x8a, 0x6b, 0x3a, 0x91,
    0x11, 0x41, 0x4f, 0x67, 0xdc, 0xea, 0x97, 0xf2, 0xcf, 0xce, 0xf0, 0xb4, 0xe6, 0x73, 0x96, 0xac, 0x74, 0x22, 0xe7, 0xad, 0x35, 0x85, 0xe2, 0xf9, 0x37, 0xe8,
    0x1c, 0x75, 0xdf, 0x6e, 0x47, 0xf1, 0x1a, 0x71, 0x1d, 0x29, 0xc5, 0x89, 0x6f, 0xb7, 0x62, 0x0e, 0xaa, 0x18, 0xbe, 0x1b, 0xfc, 0x56, 0x3e, 0x4b, 0xc6, 0xd2,
    0x79, 0x20, 0x9a, 0xdb, 0xc0, 0xfe, 0x78, 0xcd, 0x5a, 0xf4, 0x1f, 0xdd, 0xa8, 0x33, 0x88, 0x07, 0xc7, 0x31, 0xb1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xec, 0x5f,
    0x60, 0x51, 0x7f, 0xa9, 0x19, 0xb5, 0x4a, 0x0d, 0x2d, 0xe5, 0x7a, 0x9f, 0x93, 0xc9, 0x9c, 0xef, 0xa0, 0xe0, 0x3b, 0x4d, 0xae, 0x2a, 0xf5, 0xb0, 0xc8, 0xeb,
    0xbb, 0x3c, 0x83, 0x53, 0x99, 0x61, 0x17, 0x2b, 0x04, 0x7e, 0xba, 0x77, 0xd6, 0x26, 0xe1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0c, 0x7d,
];
