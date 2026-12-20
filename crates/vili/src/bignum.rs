//! Exact constant arithmetic: arbitrary-precision integers and rationals.
//!
//! Odin evaluates untyped constants exactly (big integers; base-10 float literals as
//! big rationals that are rounded once, when the constant is given a concrete type).
//! This is a small, dependency-free implementation sized for compile-time constants:
//! schoolbook multiplication and bitwise long division are plenty for literals of a
//! few hundred digits.

use std::cmp::Ordering;

/// Sign-magnitude integer. `mag` is little-endian base 2^32 without trailing zeros;
/// zero has an empty magnitude and `neg == false`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BigInt {
    neg: bool,
    mag: Mag,
}

/// Number of limbs stored without a heap allocation (128 bits: every integer type's range).
const INLINE: usize = 4;

/// A trimmed magnitude. Values of up to `INLINE` limbs are always stored inline and longer
/// ones always on the heap, so each value has exactly one representation (M3A: constants
/// are cloned often by the checker, and almost all fit inline).
#[derive(Clone)]
enum Mag {
    Inline(u8, [u32; INLINE]),
    Heap(Vec<u32>),
}

impl Mag {
    const EMPTY: Mag = Mag::Inline(0, [0; INLINE]);
    /// From a trimmed vector.
    fn from_vec(v: Vec<u32>) -> Mag {
        if v.len() <= INLINE { Mag::from_slice(&v) } else { Mag::Heap(v) }
    }
    /// From a trimmed slice.
    fn from_slice(v: &[u32]) -> Mag {
        if v.len() <= INLINE {
            let mut d = [0; INLINE];
            d[..v.len()].copy_from_slice(v);
            Mag::Inline(v.len() as u8, d)
        } else {
            Mag::Heap(v.to_vec())
        }
    }
}

impl std::ops::Deref for Mag {
    type Target = [u32];
    fn deref(&self) -> &[u32] {
        match self {
            Mag::Inline(n, d) => &d[..*n as usize],
            Mag::Heap(v) => v,
        }
    }
}
impl PartialEq for Mag {
    fn eq(&self, o: &Mag) -> bool {
        **self == **o
    }
}
impl Eq for Mag {}
impl std::hash::Hash for Mag {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        (**self).hash(h)
    }
}
impl std::fmt::Debug for Mag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

fn trim(v: &mut Vec<u32>) {
    while v.last() == Some(&0) {
        v.pop();
    }
}

fn mag_cmp(a: &[u32], b: &[u32]) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.iter().rev().cmp(b.iter().rev()))
}

fn mag_add(a: &[u32], b: &[u32]) -> Vec<u32> {
    let (a, b) = if a.len() >= b.len() { (a, b) } else { (b, a) };
    let mut out = Vec::with_capacity(a.len() + 1);
    let mut carry = 0u64;
    for (i, &x) in a.iter().enumerate() {
        let s = x as u64 + *b.get(i).unwrap_or(&0) as u64 + carry;
        out.push(s as u32);
        carry = s >> 32;
    }
    if carry != 0 {
        out.push(carry as u32);
    }
    out
}

/// `a - b` for `a >= b`.
fn mag_sub(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut out = Vec::with_capacity(a.len());
    let mut borrow = 0i64;
    for (i, &x) in a.iter().enumerate() {
        let mut d = x as i64 - *b.get(i).unwrap_or(&0) as i64 - borrow;
        borrow = if d < 0 {
            d += 1 << 32;
            1
        } else {
            0
        };
        out.push(d as u32);
    }
    trim(&mut out);
    out
}

fn mag_mul(a: &[u32], b: &[u32]) -> Vec<u32> {
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    let mut out = vec![0u32; a.len() + b.len()];
    for (i, &x) in a.iter().enumerate() {
        let mut carry = 0u64;
        for (j, &y) in b.iter().enumerate() {
            let t = out[i + j] as u64 + x as u64 * y as u64 + carry;
            out[i + j] = t as u32;
            carry = t >> 32;
        }
        out[i + b.len()] = carry as u32;
    }
    trim(&mut out);
    out
}

fn mag_bits(a: &[u32]) -> u64 {
    match a.last() {
        None => 0,
        Some(&top) => (a.len() as u64 - 1) * 32 + (32 - top.leading_zeros() as u64),
    }
}

fn mag_shl(a: &[u32], n: u64) -> Vec<u32> {
    if a.is_empty() {
        return Vec::new();
    }
    let (words, bits) = ((n / 32) as usize, (n % 32) as u32);
    let mut out = vec![0u32; words];
    let mut carry = 0u32;
    for &x in a {
        if bits == 0 {
            out.push(x);
        } else {
            out.push((x << bits) | carry);
            carry = x >> (32 - bits);
        }
    }
    if carry != 0 {
        out.push(carry);
    }
    trim(&mut out);
    out
}

fn mag_shr(a: &[u32], n: u64) -> Vec<u32> {
    let (words, bits) = ((n / 32) as usize, (n % 32) as u32);
    if words >= a.len() {
        return Vec::new();
    }
    let src = &a[words..];
    let mut out = Vec::with_capacity(src.len());
    for i in 0..src.len() {
        let hi = if bits == 0 { 0 } else { src.get(i + 1).map_or(0, |&h| h << (32 - bits)) };
        out.push((src[i] >> bits) | hi);
    }
    trim(&mut out);
    out
}

#[cfg(test)]
fn mag_bit(a: &[u32], i: u64) -> bool {
    a.get((i / 32) as usize).is_some_and(|w| (w >> (i % 32)) & 1 == 1)
}

/// Truncated division of magnitudes (`b` non-zero).
fn mag_divrem(a: &[u32], b: &[u32]) -> (Vec<u32>, Vec<u32>) {
    if mag_cmp(a, b) == Ordering::Less {
        return (Vec::new(), a.to_vec());
    }
    if b.len() == 1 {
        let d = b[0] as u64;
        let mut q = vec![0u32; a.len()];
        let mut r = 0u64;
        for i in (0..a.len()).rev() {
            let cur = (r << 32) | a[i] as u64;
            q[i] = (cur / d) as u32;
            r = cur % d;
        }
        trim(&mut q);
        let mut rv = vec![r as u32];
        trim(&mut rv);
        return (q, rv);
    }
    knuth_divrem(a, b)
}

/// Long division (Knuth, TAOCP vol. 2, 4.3.1, Algorithm D; limb-level formulation as in
/// Hacker's Delight `divmnu`). Requires `b.len() >= 2`, a normalised top limb and `a >= b`.
/// Independent algorithm from the bit-serial `slow_divrem` kept below as a test oracle.
fn knuth_divrem(a: &[u32], b: &[u32]) -> (Vec<u32>, Vec<u32>) {
    let n = b.len();
    let m = a.len();
    let s = b[n - 1].leading_zeros();
    let shl = |x: &[u32], extra: bool| -> Vec<u32> {
        let mut out = Vec::with_capacity(x.len() + 1);
        let mut carry = 0u32;
        for &w in x {
            out.push(((w as u64) << s) as u32 | carry);
            carry = if s == 0 { 0 } else { w >> (32 - s) };
        }
        if extra {
            out.push(carry);
        }
        out
    };
    let vn = shl(b, false);
    let mut un = shl(a, true); // m + 1 limbs
    let mut q = vec![0u32; m - n + 1];
    let base = 1u64 << 32;
    for j in (0..=m - n).rev() {
        let num = (un[j + n] as u64) << 32 | un[j + n - 1] as u64;
        let mut qhat = num / vn[n - 1] as u64;
        let mut rhat = num % vn[n - 1] as u64;
        while qhat >= base || qhat * vn[n - 2] as u64 > (rhat << 32 | un[j + n - 2] as u64) {
            qhat -= 1;
            rhat += vn[n - 1] as u64;
            if rhat >= base {
                break;
            }
        }
        // Multiply and subtract qhat * vn from un[j..=j+n].
        let mut k: i64 = 0;
        for i in 0..n {
            let p = qhat * vn[i] as u64;
            let t = un[i + j] as i64 - k - (p & 0xffff_ffff) as i64;
            un[i + j] = t as u32;
            k = (p >> 32) as i64 - (t >> 32);
        }
        let t = un[j + n] as i64 - k;
        un[j + n] = t as u32;
        if t < 0 {
            // qhat was one too large: add back.
            qhat -= 1;
            let mut c = 0u64;
            for i in 0..n {
                let t = un[i + j] as u64 + vn[i] as u64 + c;
                un[i + j] = t as u32;
                c = t >> 32;
            }
            un[j + n] = un[j + n].wrapping_add(c as u32);
        }
        q[j] = qhat as u32;
    }
    let mut r: Vec<u32> = (0..n).map(|i| (((un[i + 1] as u64) << 32 | un[i] as u64) >> s) as u32).collect();
    trim(&mut q);
    trim(&mut r);
    (q, r)
}

/// The original bit-serial shift-and-subtract division, retained as an independent oracle
/// for `knuth_divrem` in tests.
#[cfg(test)]
fn slow_divrem(a: &[u32], b: &[u32]) -> (Vec<u32>, Vec<u32>) {
    if mag_cmp(a, b) == Ordering::Less {
        return (Vec::new(), a.to_vec());
    }
    let n = mag_bits(a);
    let mut q = vec![0u32; a.len()];
    let mut r: Vec<u32> = Vec::new();
    for i in (0..n).rev() {
        r = mag_shl(&r, 1);
        if mag_bit(a, i) {
            if r.is_empty() {
                r.push(1);
            } else {
                r[0] |= 1;
            }
        }
        if mag_cmp(&r, b) != Ordering::Less {
            r = mag_sub(&r, b);
            q[(i / 32) as usize] |= 1 << (i % 32);
        }
    }
    trim(&mut q);
    (q, r)
}

impl BigInt {
    fn new(neg: bool, mut mag: Vec<u32>) -> BigInt {
        trim(&mut mag);
        let neg = neg && !mag.is_empty();
        BigInt { neg, mag: Mag::from_vec(mag) }
    }
    fn with_mag(neg: bool, mag: Mag) -> BigInt {
        let neg = neg && !mag.is_empty();
        BigInt { neg, mag }
    }
    pub fn zero() -> BigInt {
        BigInt { neg: false, mag: Mag::EMPTY }
    }
    pub fn from_u128(v: u128) -> BigInt {
        let d = [v as u32, (v >> 32) as u32, (v >> 64) as u32, (v >> 96) as u32];
        let n = d.iter().rposition(|&w| w != 0).map_or(0, |i| i + 1);
        BigInt { neg: false, mag: Mag::Inline(n as u8, d) }
    }
    pub fn from_i128(v: i128) -> BigInt {
        let m = BigInt::from_u128(v.unsigned_abs());
        BigInt::with_mag(v < 0, m.mag)
    }
    pub fn is_zero(&self) -> bool {
        self.mag.is_empty()
    }
    pub fn is_neg(&self) -> bool {
        self.neg
    }
    pub fn is_odd(&self) -> bool {
        self.mag.first().is_some_and(|w| w & 1 == 1)
    }
    pub fn abs(&self) -> BigInt {
        BigInt { neg: false, mag: self.mag.clone() }
    }
    /// Number of significant bits of the magnitude.
    pub fn bits(&self) -> u64 {
        mag_bits(&self.mag)
    }
    /// The low 128 bits in two's complement (M7): `u128` values above `i128::MAX` included;
    /// `None` when the magnitude needs more than 128 bits.
    pub fn to_bits128(&self) -> Option<u128> {
        if self.bits() > 128 {
            return None;
        }
        let mut m: u128 = 0;
        for (i, w) in self.mag.iter().enumerate() {
            m |= (*w as u128) << (32 * i);
        }
        Some(if self.neg { m.wrapping_neg() } else { m })
    }
    /// The low `n` bytes in two's complement, little-endian (M7.5: bit_sets wider than
    /// 128 bits, `bit_set[E; [4]u64]`).
    pub fn le_bytes(&self, n: usize) -> Vec<u8> {
        let mut mag: Vec<u8> = self.mag.iter().flat_map(|w| w.to_le_bytes()).collect();
        mag.resize(n.max(mag.len()), 0);
        if self.neg {
            let mut carry = true;
            for b in mag.iter_mut() {
                let (s, c) = (!*b).overflowing_add(carry as u8);
                *b = s;
                carry = c;
            }
        }
        mag.truncate(n);
        mag
    }
    /// The number of one bits of a non-negative value.
    pub fn count_ones(&self) -> u64 {
        self.mag.iter().map(|w| w.count_ones() as u64).sum()
    }
    pub fn to_i128(&self) -> Option<i128> {
        if self.bits() > 128 {
            return None;
        }
        let mut m: u128 = 0;
        for (i, w) in self.mag.iter().enumerate() {
            m |= (*w as u128) << (32 * i);
        }
        match self.neg {
            true if m <= 1 << 127 => Some((m as i128).wrapping_neg()),
            false if m <= i128::MAX as u128 => Some(m as i128),
            _ => None,
        }
    }
    pub fn neg(&self) -> BigInt {
        BigInt::with_mag(!self.neg, self.mag.clone())
    }
    pub fn add(&self, o: &BigInt) -> BigInt {
        if self.neg == o.neg {
            return BigInt::new(self.neg, mag_add(&self.mag, &o.mag));
        }
        match mag_cmp(&self.mag, &o.mag) {
            Ordering::Less => BigInt::new(o.neg, mag_sub(&o.mag, &self.mag)),
            _ => BigInt::new(self.neg, mag_sub(&self.mag, &o.mag)),
        }
    }
    pub fn sub(&self, o: &BigInt) -> BigInt {
        self.add(&o.neg())
    }
    pub fn mul(&self, o: &BigInt) -> BigInt {
        BigInt::new(self.neg != o.neg, mag_mul(&self.mag, &o.mag))
    }
    /// Truncated division and remainder (like Odin's `/` and `%`). `o` must be non-zero.
    pub fn divrem(&self, o: &BigInt) -> (BigInt, BigInt) {
        let (q, r) = mag_divrem(&self.mag, &o.mag);
        (BigInt::new(self.neg != o.neg, q), BigInt::new(self.neg, r))
    }
    /// `self * 2^n`.
    pub fn shl(&self, n: u64) -> BigInt {
        BigInt::new(self.neg, mag_shl(&self.mag, n))
    }
    /// Arithmetic shift right (rounds toward negative infinity).
    pub fn shr(&self, n: u64) -> BigInt {
        if !self.neg {
            return BigInt::new(false, mag_shr(&self.mag, n));
        }
        // -((|x| - 1) >> n) - 1
        let m1 = mag_sub(&self.mag, &[1]);
        BigInt::new(true, mag_add(&mag_shr(&m1, n), &[1]))
    }
    /// Bitwise operation with infinite two's-complement semantics for negative values.
    pub fn bitwise(&self, o: &BigInt, f: impl Fn(u32, u32) -> u32) -> BigInt {
        let n = self.mag.len().max(o.mag.len()) + 1;
        let twos = |x: &BigInt| -> Vec<u32> {
            let mut v = x.mag.to_vec();
            v.resize(n, 0);
            if x.neg {
                // -m == !m + 1 == !(m - 1)
                let mut borrow = true;
                for w in v.iter_mut() {
                    let (d, b) = w.overflowing_sub(borrow as u32);
                    *w = !d;
                    borrow = b;
                }
            }
            v
        };
        let (a, b) = (twos(self), twos(o));
        let mut r: Vec<u32> = a.iter().zip(&b).map(|(&p, &q)| f(p, q)).collect();
        let neg = r[n - 1] >> 31 == 1;
        if neg {
            // magnitude = !r + 1
            let mut carry = true;
            for w in r.iter_mut() {
                let (s, c) = (!*w).overflowing_add(carry as u32);
                *w = s;
                carry = c;
            }
        }
        BigInt::new(neg, r)
    }
    /// Digits in `radix` (2..=16, no prefix or separators). Chunked multiply-add.
    pub fn parse_radix(digits: &str, radix: u32) -> Option<BigInt> {
        if digits.is_empty() {
            return None;
        }
        let per = match radix {
            2 => 31,
            8 => 10,
            10 => 9,
            12 => 8,
            16 => 7,
            _ => return None,
        };
        let mut acc = BigInt::zero();
        for chunk in digits.as_bytes().chunks(per) {
            let mut v = 0u64;
            let mut scale = 1u64;
            for &c in chunk {
                v = v * radix as u64 + (c as char).to_digit(radix)? as u64;
                scale *= radix as u64;
            }
            acc = acc.mul(&BigInt::from_u128(scale as u128)).add(&BigInt::from_u128(v as u128));
        }
        Some(acc)
    }
    pub fn pow10(n: u32) -> BigInt {
        let mut r = BigInt::from_u128(1);
        let mut base = BigInt::from_u128(10);
        let mut e = n;
        while e > 0 {
            if e & 1 == 1 {
                r = r.mul(&base);
            }
            base = base.mul(&base);
            e >>= 1;
        }
        r
    }
    pub fn to_f64(&self) -> f64 {
        Rat::from_int(self.clone()).to_f64()
    }
    pub fn to_decimal(&self) -> String {
        if self.is_zero() {
            return "0".into();
        }
        // Short division by 10^9 (one limb), O(n) per chunk.
        let mut parts = Vec::new();
        let mut m = self.mag.to_vec();
        while !m.is_empty() {
            let mut rem = 0u64;
            for limb in m.iter_mut().rev() {
                let cur = rem << 32 | *limb as u64;
                *limb = (cur / 1_000_000_000) as u32;
                rem = cur % 1_000_000_000;
            }
            trim(&mut m);
            parts.push(rem as u32);
        }
        let mut s = String::new();
        if self.neg {
            s.push('-');
        }
        s += &parts.last().unwrap().to_string();
        for p in parts.iter().rev().skip(1) {
            s += &format!("{p:09}");
        }
        s
    }
}

impl PartialOrd for BigInt {
    fn partial_cmp(&self, o: &BigInt) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for BigInt {
    fn cmp(&self, o: &BigInt) -> Ordering {
        match (self.neg, o.neg) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => mag_cmp(&self.mag, &o.mag),
            (true, true) => mag_cmp(&o.mag, &self.mag),
        }
    }
}

fn gcd(a: &BigInt, b: &BigInt) -> BigInt {
    let (mut a, mut b) = (a.abs(), b.abs());
    while !b.is_zero() {
        let r = a.divrem(&b).1;
        a = b;
        b = r;
    }
    a
}

/// Exact rational `num / den` with `den > 0` and `gcd(num, den) == 1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rat {
    num: BigInt,
    den: BigInt,
}

/// Largest decimal exponent accepted in a literal (keeps constant evaluation bounded).
/// Largest |decimal exponent| accepted in a float literal (upstream `BIG_RAT_MAX_DECIMAL_EXP`).
pub const MAX_DECIMAL_EXPONENT: i64 = 65_536;
/// Upstream `BIG_RAT_MAX_COMPONENT_BITS`: a folded rational whose numerator or denominator
/// grows beyond this is replaced by its f64 rounding (`exact_value_rational_arith_result`).
pub const MAX_COMPONENT_BITS: u64 = 65_536;

enum Rounded {
    Zero(bool),
    Inf(bool),
    Finite { neg: bool, field: u64, frac: u64 },
}

impl Rat {
    pub fn new(num: BigInt, den: BigInt) -> Rat {
        assert!(!den.is_zero(), "zero denominator");
        let (num, den) = if den.is_neg() { (num.neg(), den.neg()) } else { (num, den) };
        let g = gcd(&num, &den);
        if g.is_zero() || g == BigInt::from_u128(1) {
            return Rat { num, den };
        }
        Rat { num: num.divrem(&g).0, den: den.divrem(&g).0 }
    }
    pub fn from_int(v: BigInt) -> Rat {
        Rat { num: v, den: BigInt::from_u128(1) }
    }
    /// Parse a base-10 literal such as `1.25`, `6.02e23`, `1e-3` (no sign, `_` allowed).
    pub fn from_decimal(text: &str) -> Option<Rat> {
        let clean: String = text.chars().filter(|&c| c != '_').collect::<String>().to_ascii_lowercase();
        let (mant, exp) = match clean.split_once('e') {
            Some((m, e)) => (m.to_string(), e.parse::<i64>().ok()?),
            None => (clean.clone(), 0),
        };
        let (int, frac) = mant.split_once('.').unwrap_or((&mant, ""));
        let digits = format!("{int}{frac}");
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let e = exp - frac.len() as i64;
        if e.abs() > MAX_DECIMAL_EXPONENT {
            return None;
        }
        let mut num = BigInt::zero();
        let ten9 = BigInt::from_u128(1_000_000_000);
        for chunk in digits.as_bytes().chunks(9) {
            let v: u128 = std::str::from_utf8(chunk).ok()?.parse().ok()?;
            let scale = if chunk.len() == 9 { ten9.clone() } else { BigInt::pow10(chunk.len() as u32) };
            num = num.mul(&scale).add(&BigInt::from_u128(v));
        }
        Some(if e >= 0 { Rat::from_int(num.mul(&BigInt::pow10(e as u32))) } else { Rat::new(num, BigInt::pow10((-e) as u32)) })
    }
    pub fn is_zero(&self) -> bool {
        self.num.is_zero()
    }
    /// Approximate binary magnitude (bits of numerator minus bits of denominator).
    pub fn magnitude_bits(&self) -> i64 {
        self.num.bits() as i64 - self.den.bits() as i64
    }
    /// True if upstream would degrade this folded result to f64.
    pub fn too_large(&self) -> bool {
        self.num.bits() > MAX_COMPONENT_BITS || self.den.bits() > MAX_COMPONENT_BITS
    }
    pub fn is_integer(&self) -> bool {
        self.den == BigInt::from_u128(1)
    }
    /// Upstream `write_exact_value_to_string` of a rational: the integer, or `num.0/den`.
    pub fn exact_string(&self) -> String {
        if self.is_integer() { self.num.to_decimal() } else { format!("{}.0/{}", self.num.to_decimal(), self.den.to_decimal()) }
    }
    /// The exact value of a finite f64.
    pub fn from_f64(f: f64) -> Option<Rat> {
        if !f.is_finite() {
            return None;
        }
        let bits = f.to_bits();
        let neg = bits >> 63 != 0;
        let exp = ((bits >> 52) & 0x7ff) as i64;
        let frac = bits & ((1u64 << 52) - 1);
        let (m, e) = if exp == 0 { (frac, -1074) } else { (frac | (1u64 << 52), exp - 1075) };
        let m = BigInt::from_u128(m as u128);
        let m = if neg { m.neg() } else { m };
        let two = BigInt::from_u128(2);
        let mut p = BigInt::from_u128(1);
        for _ in 0..e.unsigned_abs() {
            p = p.mul(&two);
        }
        Some(if e >= 0 { Rat::from_int(m.mul(&p)) } else { Rat::new(m, p) })
    }
    /// The integer part (truncated toward zero).
    pub fn trunc(&self) -> BigInt {
        self.num.divrem(&self.den).0
    }
    pub fn neg(&self) -> Rat {
        Rat { num: self.num.neg(), den: self.den.clone() }
    }
    pub fn add(&self, o: &Rat) -> Rat {
        Rat::new(self.num.mul(&o.den).add(&o.num.mul(&self.den)), self.den.mul(&o.den))
    }
    pub fn sub(&self, o: &Rat) -> Rat {
        self.add(&o.neg())
    }
    pub fn mul(&self, o: &Rat) -> Rat {
        Rat::new(self.num.mul(&o.num), self.den.mul(&o.den))
    }
    /// `o` must be non-zero.
    pub fn div(&self, o: &Rat) -> Rat {
        Rat::new(self.num.mul(&o.den), self.den.mul(&o.num))
    }

    /// Correctly rounded (round-half-to-even) conversion; overflows to ±infinity.
    pub fn to_f64(&self) -> f64 {
        match self.round_binary(52, 1023) {
            Rounded::Zero(neg) => {
                if neg {
                    -0.0
                } else {
                    0.0
                }
            }
            Rounded::Inf(neg) => {
                if neg {
                    f64::NEG_INFINITY
                } else {
                    f64::INFINITY
                }
            }
            Rounded::Finite { neg, field, frac } => f64::from_bits((neg as u64) << 63 | field << 52 | frac),
        }
    }

    /// Correctly rounded conversion straight to binary32 (one rounding, as upstream's
    /// `big_rat_to_float(.., 23, 127)`), never via f64.
    pub fn to_f32(&self) -> f32 {
        match self.round_binary(23, 127) {
            Rounded::Zero(neg) => {
                if neg {
                    -0.0
                } else {
                    0.0
                }
            }
            Rounded::Inf(neg) => {
                if neg {
                    f32::NEG_INFINITY
                } else {
                    f32::INFINITY
                }
            }
            Rounded::Finite { neg, field, frac } => f32::from_bits((neg as u32) << 31 | (field as u32) << 23 | frac as u32),
        }
    }

    /// Correctly rounded conversion straight to binary16 (one rounding, as upstream's
    /// `big_rat_to_float(.., 10, 15)`), as its value in f64 (M5).
    pub fn to_f16(&self) -> f64 {
        let bits: u16 = match self.round_binary(10, 15) {
            Rounded::Zero(neg) => (neg as u16) << 15,
            Rounded::Inf(neg) => (neg as u16) << 15 | 0x7c00,
            Rounded::Finite { neg, field, frac } => (neg as u16) << 15 | (field as u16) << 10 | frac as u16,
        };
        crate::floatbits::f16_to_f64(bits)
    }

    /// Round to an IEEE binary format with `mant` stored fraction bits and exponent bias
    /// `bias` (= emax), ties to even, with subnormals and overflow to infinity.
    fn round_binary(&self, mant: u32, bias: i64) -> Rounded {
        let neg = self.num.is_neg();
        if self.num.is_zero() {
            return Rounded::Zero(false);
        }
        let (a, b) = (self.num.abs(), &self.den);
        let p = mant as u64 + 1;
        let emin = 1 - bias;
        // Scale 2^s chosen so that q = floor(a / (b * 2^s)) has exactly p bits.
        let quot = |s: i64| -> (BigInt, BigInt, BigInt) {
            if s >= 0 {
                let d = b.shl(s as u64);
                let (q, r) = a.divrem(&d);
                (q, r, d)
            } else {
                let (q, r) = a.shl((-s) as u64).divrem(b);
                (q, r, b.clone())
            }
        };
        let mut s = a.bits() as i64 - b.bits() as i64 - p as i64;
        let (mut q, mut r, mut d) = quot(s);
        while q.bits() != p {
            s += if q.bits() > p { 1 } else { -1 };
            (q, r, d) = quot(s);
        }
        if s + (mant as i64) < emin {
            // Below the normal range: every value shares the subnormal quantum 2^(emin - mant).
            s = emin - mant as i64;
            (q, r, d) = quot(s);
        }
        let round_up = match r.shl(1).cmp(&d) {
            Ordering::Greater => true,
            Ordering::Equal => q.is_odd(),
            Ordering::Less => false,
        };
        if round_up {
            q = q.add(&BigInt::from_u128(1));
        }
        let mut m = q.to_i128().expect("at most mant + 2 bits") as u64;
        if m == 0 {
            return Rounded::Zero(neg);
        }
        if m == 1 << p {
            m >>= 1;
            s += 1;
        }
        if m < 1 << mant {
            return Rounded::Finite { neg, field: 0, frac: m }; // subnormal
        }
        let e = s + mant as i64; // exponent of the leading bit
        if e > bias {
            return Rounded::Inf(neg);
        }
        Rounded::Finite { neg, field: (e + bias) as u64, frac: m - (1 << mant) }
    }
    pub fn to_decimal(&self) -> String {
        if self.is_integer() { self.num.to_decimal() } else { format!("{}", self.to_f64()) }
    }
}

// Rationals are kept normalised (gcd-reduced, positive denominator), so the derived
// structural equality agrees with this numeric order.
impl Ord for Rat {
    fn cmp(&self, o: &Rat) -> Ordering {
        self.num.mul(&o.den).cmp(&o.num.mul(&self.den))
    }
}
impl PartialOrd for Rat {
    fn partial_cmp(&self, o: &Rat) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> Rat {
        Rat::from_decimal(s).unwrap()
    }

    #[test]
    fn arithmetic() {
        let a = BigInt::pow10(40);
        let b = BigInt::from_i128(-12345678901234567890123456789);
        assert_eq!(a.mul(&b).divrem(&a), (b.clone(), BigInt::zero()));
        assert_eq!(BigInt::from_i128(-7).divrem(&BigInt::from_i128(2)), (BigInt::from_i128(-3), BigInt::from_i128(-1)));
        assert_eq!(BigInt::from_i128(-8).shr(1), BigInt::from_i128(-4));
        assert_eq!(BigInt::from_i128(-7).shr(1), BigInt::from_i128(-4));
        assert_eq!(BigInt::from_i128(-1).shr(100), BigInt::from_i128(-1));
        assert_eq!(BigInt::pow10(30).to_decimal(), format!("1{}", "0".repeat(30)));
        assert_eq!(BigInt::from_i128(i128::MIN).to_i128(), Some(i128::MIN));
    }

    #[test]
    fn exact_decimal_rounding() {
        // 0.1 + 0.2 is exactly 0.3, rounded once.
        assert_eq!(r("0.1").add(&r("0.2")).to_f64(), 0.3);
        for s in ["0.1", "1e300", "2.2250738585072014e-308", "4.9e-324", "1.7976931348623157e308", "123456789.987654321", "5e-324", "2.5e-324"] {
            assert_eq!(r(s).to_f64(), s.parse::<f64>().unwrap(), "{s}");
        }
        assert_eq!(r("1e310").to_f64(), f64::INFINITY);
        assert_eq!(r("1").div(&r("3")).to_f64(), 1.0 / 3.0);
        assert_eq!(r("9007199254740993").to_f64(), 9007199254740992.0); // tie -> even
    }

    /// Small deterministic PRNG (splitmix64) so the tests need no dependency.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        }
        /// Limbs biased towards edge patterns (0, all-ones, top bit) that stress qhat estimation.
        fn mag(&mut self, max: usize) -> Vec<u32> {
            let n = 1 + (self.next() as usize) % max;
            let mut v: Vec<u32> = (0..n)
                .map(|_| match self.next() % 6 {
                    0 => 0,
                    1 => u32::MAX,
                    2 => 0x8000_0000,
                    3 => 1,
                    _ => self.next() as u32,
                })
                .collect();
            trim(&mut v);
            v
        }
    }

    #[test]
    fn knuth_division_matches_bit_serial_oracle() {
        let mut g = Rng(0x0d1);
        for i in 0..20_000 {
            let a = g.mag(12);
            let mut b = g.mag(if i % 3 == 0 { 3 } else { 10 });
            if b.is_empty() {
                b.push(7);
            }
            let fast = mag_divrem(&a, &b);
            assert_eq!(fast, slow_divrem(&a, &b), "a={a:?} b={b:?}");
            // q*b + r == a and r < b, independently of either implementation.
            let (q, r) = fast;
            assert_eq!(mag_cmp(&r, &b), Ordering::Less);
            let back = BigInt::new(false, q).mul(&BigInt::new(false, b.clone())).add(&BigInt::new(false, r));
            assert_eq!(back, BigInt::new(false, a.clone()));
        }
    }

    #[test]
    fn bitwise_matches_i128() {
        let mut g = Rng(9);
        for _ in 0..20_000 {
            let mut v = || {
                let x = (g.next() as i128) << 64 | g.next() as i128;
                x >> (g.next() % 127)
            };
            let (x, y) = (v(), v());
            let (bx, by) = (BigInt::from_i128(x), BigInt::from_i128(y));
            assert_eq!(bx.bitwise(&by, |a, b| a & b).to_i128(), Some(x & y));
            assert_eq!(bx.bitwise(&by, |a, b| a | b).to_i128(), Some(x | y));
            assert_eq!(bx.bitwise(&by, |a, b| a ^ b).to_i128(), Some(x ^ y));
            assert_eq!(bx.bitwise(&by, |a, b| a & !b).to_i128(), Some(x & !y));
        }
    }

    #[test]
    fn decimal_printing_round_trips() {
        let mut g = Rng(42);
        for _ in 0..500 {
            let x = BigInt::new(g.next().is_multiple_of(2), g.mag(20));
            let text = x.to_decimal();
            let (neg, digits) = match text.strip_prefix('-') {
                Some(d) => (true, d),
                None => (false, text.as_str()),
            };
            let back = Rat::from_decimal(digits).unwrap();
            let back = if neg { back.neg() } else { back };
            assert_eq!(back, Rat::from_int(x));
        }
    }

    /// Exact binary32 rounding: single rounding from the rational, never via f64.
    #[test]
    fn exact_f32_rounding() {
        let two = |e: i32| {
            if e >= 0 { Rat::from_int(BigInt::from_u128(1).shl(e as u64)) } else { Rat::new(BigInt::from_u128(1), BigInt::from_u128(1).shl((-e) as u64)) }
        };
        let one = two(0);
        // 1 + 2^-24 + 2^-60: above the f32 halfway point, but rounds to exactly the halfway
        // point in f64, so rational -> f64 -> f32 would give 1.0 (double rounding).
        let x = one.add(&two(-24)).add(&two(-60));
        assert_eq!(x.to_f64() as f32, 1.0);
        assert_eq!(x.to_f32(), 1.0 + f32::EPSILON);
        assert_eq!(one.add(&two(-24)).to_f32(), 1.0); // tie -> even
        assert_eq!(one.add(&two(-23)).add(&two(-24)).to_f32(), 1.0 + 2.0 * f32::EPSILON); // tie -> even (up)
        assert_eq!(one.add(&two(-24)).neg().sub(&two(-60)).to_f32(), -(1.0 + f32::EPSILON));
        // Subnormals and underflow.
        assert_eq!(two(-149).to_f32(), f32::from_bits(1));
        assert_eq!(two(-150).to_f32(), 0.0); // tie -> even (zero)
        assert_eq!(two(-150).add(&two(-200)).to_f32(), f32::from_bits(1));
        assert_eq!(two(-126).sub(&two(-149)).to_f32(), f32::from_bits(0x007f_ffff));
        assert_eq!(two(-126).sub(&two(-150)).to_f32(), f32::MIN_POSITIVE); // carries into the normal range
        // Max finite and overflow.
        assert_eq!(r("3.4028234663852886e38").to_f32(), f32::MAX);
        let half_to_inf = Rat::from_int(BigInt::from_u128((f32::MAX as f64 as u128) + (1u128 << 103)));
        assert_eq!(half_to_inf.to_f32(), f32::INFINITY);
        assert_eq!(half_to_inf.sub(&one).to_f32(), f32::MAX);
        // Agrees with Rust's correctly rounded parser on ordinary decimals.
        for s in ["0.1", "1e-45", "1.4e-45", "7e-46", "3.4e38", "1.17549435e-38", "16777217", "0.333333333333333333333"] {
            assert_eq!(r(s).to_f32(), s.parse::<f32>().unwrap(), "{s}");
        }
    }
}
