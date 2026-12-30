// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Conversions between binary32 and the 16-bit float formats, IEEE 754
//! binary16 and bfloat16, for forming and printing immediates (spec section
//! 5.7, R5.10 item 3).
//!
//! Only round to nearest, ties to even, is needed: the front end rounds a
//! decimal literal to the 16-bit format that way, and the emitter checks
//! that a printed decimal rounds back to the same pattern. Both conversions
//! are exact integer arithmetic on the bit patterns, so they give the same
//! result on every host.

// Bit-field arithmetic on IEEE 754 patterns: every exponent and fraction
// value is bounded by its field width, so these casts cannot wrap.
#![allow(clippy::cast_possible_wrap, clippy::cast_sign_loss, clippy::cast_possible_truncation)]

use crate::ir::HalfFormat;

impl HalfFormat {
    /// Fraction bits.
    const fn frac_bits(self) -> u32 {
        match self {
            HalfFormat::F16 => 10,
            HalfFormat::Bf16 => 7,
        }
    }

    /// Exponent bits.
    const fn exp_bits(self) -> u32 {
        match self {
            HalfFormat::F16 => 5,
            HalfFormat::Bf16 => 8,
        }
    }
}

/// The binary32 exponent bias.
const F32_BIAS: i32 = 127;
/// The binary32 fraction width.
const F32_FRAC: u32 = 23;

/// Rounds the binary32 pattern `bits` to the 16-bit format `fmt`, to
/// nearest with ties to even. NaN gives the quiet NaN with the sign kept
/// and the top fraction bits of the input (the payload's high bits).
#[must_use]
pub(crate) fn from_f32(bits: u32, fmt: HalfFormat) -> u16 {
    let (frac_width, exp_width) = (fmt.frac_bits(), fmt.exp_bits());
    let exp_bias = (1i32 << (exp_width - 1)) - 1;
    let exp_max = (1u32 << exp_width) - 1;
    let sign = (bits >> 31) << (frac_width + exp_width);
    let exp = ((bits >> F32_FRAC) & 0xff) as i32;
    let frac = bits & ((1 << F32_FRAC) - 1);
    let result = if exp == 0xff {
        // Infinity, or a NaN kept quiet.
        let payload = if frac == 0 { 0 } else { (frac >> (F32_FRAC - frac_width)) | 1 << (frac_width - 1) };
        exp_max << frac_width | payload
    } else {
        // The value is mant * 2^(e - 23) with an implicit bit for normals.
        let (mant, e) = if exp == 0 { (frac, 1 - F32_BIAS) } else { (frac | 1 << F32_FRAC, exp - F32_BIAS) };
        // The target exponent field, and the shift that leaves `frac_width` fraction
        // bits (more for subnormal results).
        let target = e + exp_bias;
        let shift =
            if target >= 1 { F32_FRAC - frac_width } else { F32_FRAC - frac_width + (1 - target).unsigned_abs() };
        if mant == 0 || shift > 31 {
            0
        } else {
            let kept = mant >> shift;
            let rem = mant & ((1u32 << shift) - 1);
            let half = 1u32 << (shift - 1);
            let rounded = kept + u32::from(rem > half || (rem == half && kept & 1 == 1));
            if target >= 1 && mant >= 1 << F32_FRAC {
                // Normal: the carry of the rounding moves into the exponent.
                let v = ((target as u32) << frac_width) + (rounded - (1 << frac_width));
                v.min(exp_max << frac_width)
            } else {
                // Subnormal, or a binary32 subnormal kept as a bfloat16
                // subnormal (a carry into the implicit bit gives the
                // smallest normal, which the encoding expresses unchanged).
                rounded
            }
        }
    };
    (sign | result) as u16
}

/// The binary32 pattern of the 16-bit pattern `h` (exact).
#[must_use]
pub(crate) fn to_f32(h: u16, fmt: HalfFormat) -> u32 {
    let (frac_width, exp_width) = (fmt.frac_bits(), fmt.exp_bits());
    let h = u32::from(h);
    let exp_bias = (1i32 << (exp_width - 1)) - 1;
    let exp_max = (1u32 << exp_width) - 1;
    let sign = (h >> (frac_width + exp_width)) << 31;
    let exp = (h >> frac_width) & exp_max;
    let frac = h & ((1 << frac_width) - 1);
    let body = if exp == exp_max {
        0xff << F32_FRAC | frac << (F32_FRAC - frac_width)
    } else if exp == 0 {
        if frac == 0 {
            0
        } else if exp_bias == F32_BIAS {
            // bfloat16 has binary32's exponent range: its subnormals are
            // binary32 subnormals.
            frac << (F32_FRAC - frac_width)
        } else {
            // Normalise the subnormal: shift until the implicit bit appears.
            let lz = frac.leading_zeros() - (31 - frac_width);
            let e = 1 - exp_bias - lz as i32 + F32_BIAS;
            let f = (frac << lz) & ((1 << frac_width) - 1);
            (e as u32) << F32_FRAC | f << (F32_FRAC - frac_width)
        }
    } else {
        ((exp as i32 - exp_bias + F32_BIAS) as u32) << F32_FRAC | frac << (F32_FRAC - frac_width)
    };
    sign | body
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f16(x: f32) -> u16 {
        from_f32(x.to_bits(), HalfFormat::F16)
    }

    #[test]
    fn binary16_rounding() {
        assert_eq!(f16(1.0), 0x3c00);
        assert_eq!(f16(-2.0), 0xc000);
        assert_eq!(f16(65504.0), 0x7bff);
        assert_eq!(f16(65520.0), 0x7c00); // rounds to infinity
        assert_eq!(f16(1e9), 0x7c00);
        assert_eq!(f16(f32::INFINITY), 0x7c00);
        assert_eq!(f16(5.960_464_5e-8), 0x0001); // smallest subnormal
        assert_eq!(f16(2.0e-8), 0x0000);
        assert_eq!(f16(1.0 + 1.0 / 2048.0), 0x3c00); // tie to even
        assert_eq!(f16(1.0 + 3.0 / 2048.0), 0x3c02);
        assert_eq!(f16(6.097_555e-5), 0x03ff); // largest subnormal
        assert!(f16(f32::NAN) & 0x7c00 == 0x7c00 && f16(f32::NAN) & 0x3ff != 0);
        assert_eq!(from_f32(1.0f32.to_bits(), HalfFormat::Bf16), 0x3f80);
        assert_eq!(from_f32(0x3f80_8000, HalfFormat::Bf16), 0x3f80); // tie to even
        assert_eq!(from_f32(0x3f81_8000, HalfFormat::Bf16), 0x3f82);
        assert_eq!(from_f32(0x0001_0000, HalfFormat::Bf16), 0x0001); // f32 subnormal
        assert_eq!(from_f32(0x007f_ffff, HalfFormat::Bf16), 0x0080); // rounds up to normal
    }

    #[test]
    fn widening_is_exact_and_inverts_rounding() {
        for fmt in [HalfFormat::F16, HalfFormat::Bf16] {
            for h in 0..=u16::MAX {
                let w = to_f32(h, fmt);
                let back = from_f32(w, fmt);
                if f32::from_bits(w).is_nan() {
                    assert!(f32::from_bits(to_f32(back, fmt)).is_nan());
                } else {
                    assert_eq!(back, h, "{fmt:?} {h:#06x}");
                }
            }
        }
        assert_eq!(to_f32(0x0001, HalfFormat::F16), 5.960_464_5e-8f32.to_bits());
    }
}
