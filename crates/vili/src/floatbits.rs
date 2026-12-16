//! Bit-exact conversions between the IEEE binary16, binary32 and binary64 formats, for
//! constants (M5).
//!
//! The official compiler keeps the exact bit pattern of a hexadecimal float literal,
//! signalling NaNs included (`f16(0h7C01)` stays `0x7c01`), and a constant conversion
//! between float types keeps a NaN's sign and payload (`f32(f16(0h7C01))` is `0x7f802000`:
//! the payload moves to the top of the wider fraction and the NaN stays signalling). Rust's
//! `as` between float types follows the hardware, which quietens signalling NaNs, so every
//! constant float conversion goes through these functions instead. Finite values and
//! infinities round to nearest, ties to even, as `as` does.

/// The value of a binary16 bit pattern, exactly (NaN payloads are kept).
pub fn f16_to_f64(b: u16) -> f64 {
    let sign = ((b >> 15) as u64) << 63;
    let exp = ((b >> 10) & 0x1f) as i64;
    let frac = (b & 0x3ff) as u64;
    match exp {
        0x1f => f64::from_bits(sign | 0x7ff0_0000_0000_0000 | (frac << 42)),
        0 if frac == 0 => f64::from_bits(sign),
        0 => {
            // Subnormal: frac * 2^-24, exact in f64.
            let v = frac as f64 * 2f64.powi(-24);
            if sign != 0 { -v } else { v }
        }
        _ => f64::from_bits(sign | (((exp - 15 + 1023) as u64) << 52) | (frac << 42)),
    }
}

/// `x` widened exactly (NaN payloads are kept).
pub fn f32_to_f64(x: f32) -> f64 {
    if x.is_nan() {
        let b = x.to_bits();
        let sign = ((b >> 31) as u64) << 63;
        return f64::from_bits(sign | 0x7ff0_0000_0000_0000 | (((b & 0x007f_ffff) as u64) << 29));
    }
    x as f64
}

/// `x` rounded to binary32; a NaN keeps its sign and the top of its payload.
pub fn f64_to_f32(x: f64) -> f32 {
    if x.is_nan() {
        let b = x.to_bits();
        let sign = ((b >> 63) as u32) << 31;
        let mut frac = ((b >> 29) & 0x007f_ffff) as u32;
        if frac == 0 {
            // The payload was all in the dropped bits: stay a NaN.
            frac = 0x0040_0000;
        }
        return f32::from_bits(sign | 0x7f80_0000 | frac);
    }
    x as f32
}

/// `x` rounded to binary16 (round to nearest, ties to even; overflow gives infinity); a NaN
/// keeps its sign and the top of its payload.
pub fn f64_to_f16(x: f64) -> u16 {
    let b = x.to_bits();
    let sign = ((b >> 63) as u16) << 15;
    if x.is_nan() {
        let mut frac = ((b >> 42) & 0x3ff) as u16;
        if frac == 0 {
            frac = 0x200;
        }
        return sign | 0x7c00 | frac;
    }
    let a = x.abs();
    if a.is_infinite() {
        return sign | 0x7c00;
    }
    if a == 0.0 {
        return sign;
    }
    // Scale to an integer number of units in the last place of the target format, then round
    // half to even. The smallest subnormal is 2^-24; the largest finite value is 65504.
    let exp = ((b >> 52) & 0x7ff) as i32 - 1023; // a is normal in f64 here (f16 range)
    let e = exp.max(-14); // binary16 exponent (subnormals share -14)
    let ulp = 2f64.powi(e - 10);
    let q = a / ulp; // exact: a power-of-two division
    let mut m = q.trunc();
    let rest = q - m;
    if rest > 0.5 || (rest == 0.5 && (m as u64) & 1 == 1) {
        m += 1.0;
    }
    // m is the significand (with the implicit bit) at exponent e: renormalize if rounding
    // carried into the next binade.
    let mut m = m as u32;
    let mut e = e;
    if m >= 2048 {
        m >>= 1;
        e += 1;
    }
    if e > 15 {
        return sign | 0x7c00;
    }
    if m < 1024 {
        // Subnormal (e == -14).
        return sign | m as u16;
    }
    sign | (((e + 15) as u16) << 10) | (m as u16 & 0x3ff)
}

/// `f16_to_f64(f64_to_f16(x))`: a constant given type f16.
pub fn round_to_f16(x: f64) -> f64 {
    f16_to_f64(f64_to_f16(x))
}

/// `f32_to_f64(f64_to_f32(x))`: a constant given type f32.
pub fn round_to_f32(x: f64) -> f64 {
    f32_to_f64(f64_to_f32(x))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nan_payloads_survive() {
        // The official compiler's results (dev-2026-12): f16(0h7C01) is 0x7c01, and
        // f32(f16(0h7C01)) is 0x7f802000.
        let s = f16_to_f64(0x7c01);
        assert!(s.is_nan());
        assert_eq!(f64_to_f16(s), 0x7c01);
        assert_eq!(f64_to_f32(s).to_bits(), 0x7f80_2000);
        assert_eq!(f64_to_f32(f32_to_f64(f32::from_bits(0x7f80_0001))).to_bits(), 0x7f80_0001);
        assert_eq!(f64_to_f16(f16_to_f64(0xfe01)), 0xfe01);
    }

    #[test]
    fn f16_rounding_matches_every_pattern() {
        // Every finite binary16 value round-trips, and halfway points round to even.
        for b in 0..=0xffffu16 {
            let x = f16_to_f64(b);
            if x.is_nan() {
                continue;
            }
            assert_eq!(f64_to_f16(x), b, "{b:#06x}");
            let mag = b & 0x7fff;
            if mag < 0x7bff {
                let next = f16_to_f64(b + 1);
                let mid = (x + next) / 2.0;
                let even = if b & 1 == 0 { b } else { b + 1 };
                assert_eq!(f64_to_f16(mid), even, "mid {b:#06x}");
            }
        }
        assert_eq!(f64_to_f16(65520.0), 0x7c00); // halfway to 2^16 rounds to infinity
        assert_eq!(f64_to_f16(65519.99), 0x7bff);
        assert_eq!(f64_to_f16(2f64.powi(-25)), 0); // half the smallest subnormal: to even (0)
        assert_eq!(f64_to_f16(2f64.powi(-25) * 1.5), 1);
    }
}
