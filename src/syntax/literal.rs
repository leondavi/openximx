// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The literal grammar of the text form and the formation of immediates
//! (spec section 7.2, and section 5.7 rules R5.10 and R5.11).
//!
//! - Integers: `[+-]? (digits | 0[xX] hex | 0[bB] bin)`, with `_` allowed
//!   only between two digits and no sign after a prefix. This replaces the
//!   permissive reading of simpipe's earlier assembler, which took `--5` as
//!   5, `0x-5` as -5 and `_1_` as 1.
//! - Floats: decimal forms (`1.5`, `-2e3`, `.5`, `3.`), and `inf`,
//!   `infinity` and `nan` in any case, each optionally signed.
//! - `0fXXXXXXXX`: exactly eight hexadecimal digits giving a binary32 bit
//!   pattern, NaN payloads included, after the single-precision hexadecimal
//!   constants of NVIDIA, *Parallel Thread Execution ISA*, version 9.5,
//!   section 4.5.2, "Floating-Point Constants"
//!   (<https://docs.nvidia.com/cuda/parallel-thread-execution/>, checked
//!   2026-12-28).
//!
//! An immediate is formed from a literal and the type its slot reads
//! ([`immediate`]). Every function here is total: malformed input gives an
//! error message, never a panic.

use crate::ir::Ty;

/// How an integer literal was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Radix {
    /// Decimal digits.
    Decimal,
    /// `0x` or `0b`: a bit pattern when the slot is float-typed.
    Prefixed,
}

/// An integer literal: its value and how it was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IntLit {
    /// The value; the grammar caps digits so that it always fits.
    pub(crate) value: i128,
    /// The notation.
    pub(crate) radix: Radix,
    /// True if a sign (`+` or `-`) was written.
    pub(crate) signed: bool,
}

/// The digits of a radix with `_` allowed only between two digits, or
/// `None`. Values above `u64::MAX` give `None` as well.
fn digits(body: &str, radix: u32) -> Option<u64> {
    if body.is_empty() || body.starts_with('_') || body.ends_with('_') || body.contains("__") {
        return None;
    }
    body.bytes().filter(|&b| b != b'_').try_fold(0u64, |acc, b| {
        let d = char::from(b).to_digit(radix)?;
        acc.checked_mul(u64::from(radix))?.checked_add(u64::from(d))
    })
}

/// Parses an integer literal (spec section 7.2).
pub(crate) fn parse_int(s: &str) -> Option<IntLit> {
    let (neg, signed, body) = match s.as_bytes().first() {
        Some(b'-') => (true, true, &s[1..]),
        Some(b'+') => (false, true, &s[1..]),
        _ => (false, false, s),
    };
    let prefix = body.get(..2).map(str::to_ascii_lowercase);
    let (radix, value) = match prefix.as_deref() {
        Some("0x") => (Radix::Prefixed, digits(&body[2..], 16)?),
        Some("0b") => (Radix::Prefixed, digits(&body[2..], 2)?),
        _ => (Radix::Decimal, digits(body, 10)?),
    };
    let value = i128::from(value);
    Some(IntLit { value: if neg { -value } else { value }, radix, signed })
}

/// Parses a `count` of spec section 7.3 (decimal or `0x` hexadecimal
/// digits, no sign) that fits a `u32`, as directives take.
pub(crate) fn parse_count(s: &str) -> Option<u32> {
    let is_binary = s.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("0b"));
    parse_int(s).filter(|l| !l.signed && !is_binary).and_then(|l| u32::try_from(l.value).ok())
}

/// True if `s` is `decdigits` of spec section 7.3: digits with `_` only
/// between two digits.
fn is_decdigits(s: &str) -> bool {
    !s.is_empty()
        && s.bytes().all(|b| b.is_ascii_digit() || b == b'_')
        && !s.starts_with('_')
        && !s.ends_with('_')
        && !s.contains("__")
}

/// True if `s` is a `decimal` of spec section 7.3:
/// `( decdigits [ "." [ decdigits ] ] | "." decdigits ) [ exponent ] [ "f" ]`.
fn is_decimal(s: &str) -> bool {
    let s = s.strip_suffix(['f', 'F']).unwrap_or(s);
    let (mantissa, exp) = match s.find(['e', 'E']) {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None => (s, None),
    };
    let mantissa_ok = match mantissa.split_once('.') {
        Some(("", frac)) => is_decdigits(frac),
        Some((int, "")) => is_decdigits(int),
        Some((int, frac)) => is_decdigits(int) && is_decdigits(frac),
        None => is_decdigits(mantissa),
    };
    let exp_ok = exp.is_none_or(|e| is_decdigits(e.strip_prefix(['+', '-']).unwrap_or(e)));
    mantissa_ok && exp_ok
}

/// Parses a float literal of spec section 7.3 (a decimal form, or `inf`,
/// `infinity` or `nan` in any case, each optionally signed) to the nearest
/// binary32 value, ties to even. Returns `None` for anything else,
/// including hexadecimal forms and spellings only Rust accepts.
pub(crate) fn parse_float(s: &str) -> Option<f32> {
    let body = s.strip_prefix(['+', '-']).unwrap_or(s);
    let special = matches!(body.to_ascii_lowercase().as_str(), "inf" | "infinity" | "nan");
    if special {
        return s.parse::<f32>().ok();
    }
    if !is_decimal(body) {
        return None;
    }
    // Rust's parser rounds to nearest, ties to even; it takes no `_` and
    // no `f` suffix.
    let digits: String = s.chars().filter(|&c| c != '_' && c != 'f' && c != 'F').collect();
    digits.parse::<f32>().ok()
}

/// The binary32 pattern of a `0fXXXXXXXX` literal.
pub(crate) fn parse_f32_bits(s: &str) -> Option<u32> {
    let hex = s.strip_prefix("0f").or_else(|| s.strip_prefix("0F"))?;
    (hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u32::from_str_radix(hex, 16).ok())?
}

/// Forms the immediate a literal denotes in a slot of type `ty` (spec
/// section 5.7, R5.10).
///
/// # Errors
///
/// The E204 message when the literal is malformed or does not fit the type.
pub(crate) fn immediate(s: &str, ty: Ty) -> Result<u32, String> {
    if ty.is_float_like() {
        float_immediate(s, ty)
    } else {
        int_immediate(s, ty)
    }
}

fn int_immediate(s: &str, ty: Ty) -> Result<u32, String> {
    let Some(lit) = parse_int(s) else {
        if parse_float(s).is_some() || parse_f32_bits(s).is_some() {
            return Err(format!("float immediate `{s}` used with integer type .{ty}"));
        }
        return Err(format!("bad immediate `{s}`"));
    };
    let (min, max): (i128, i128) = match ty {
        Ty::U8 => (0, 0xff),
        Ty::S8 => (-0x80, 0x7f),
        Ty::U16 => (0, 0xffff),
        Ty::S16 => (-0x8000, 0x7fff),
        _ => (i128::from(i32::MIN), i128::from(u32::MAX)),
    };
    if lit.value < min || lit.value > max {
        let what = if ty.bytes() < 4 { format!("does not fit .{ty}") } else { "does not fit in 32 bits".to_string() };
        return Err(format!("immediate `{s}` {what}"));
    }
    // Two's complement of the value: negative values sign-extend. The mask
    // makes the conversion infallible.
    Ok(u32::try_from(lit.value & 0xffff_ffff).unwrap_or(0))
}

fn float_immediate(s: &str, ty: Ty) -> Result<u32, String> {
    if let Some(lit) = parse_int(s) {
        if lit.radix == Radix::Prefixed {
            if lit.signed {
                return Err(format!(
                    "`{s}`: a hexadecimal or binary immediate of a float type is a bit pattern and takes no sign; \
                     write the number (such as -1.0) or the pattern with the sign bit set (such as 0xbf800000)"
                ));
            }
            let limit = if matches!(ty, Ty::F16 | Ty::Bf16) { 0xffff } else { 0xffff_ffff };
            return u32::try_from(lit.value)
                .ok()
                .filter(|&v| v <= limit)
                .ok_or_else(|| format!("bit pattern `{s}` does not fit .{ty}"));
        }
    }
    let f32_bits = if let Some(bits) = parse_f32_bits(s) {
        bits
    } else if let Some(lit) = parse_int(s) {
        // A decimal integer is a value: rounding to binary32 is the point.
        #[allow(clippy::cast_precision_loss)]
        let v = lit.value as f32;
        v.to_bits()
    } else {
        let v = parse_float(s).ok_or_else(|| format!("bad float immediate `{s}`"))?;
        let lower = s.to_ascii_lowercase();
        if v.is_infinite() && !lower.contains("inf") {
            return Err(format!(
                "float immediate `{s}` is beyond the f32 range (about 3.4e38); write inf or -inf for infinity"
            ));
        }
        v.to_bits()
    };
    Ok(match ty.half() {
        Some(fmt) => {
            let h = u32::from(crate::half::from_f32(f32_bits, fmt));
            if ty.is_packed() {
                h | h << 16
            } else {
                h
            }
        }
        None => f32_bits,
    })
}

/// True if `s` would be read as a number of some kind (for choosing the
/// error message of an operand that is neither a register nor a number).
pub(crate) fn looks_numeric(s: &str) -> bool {
    parse_int(s).is_some() || parse_float(s).is_some() || parse_f32_bits(s).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_grammar_fixes_b6() {
        for bad in ["--5", "+-5", "0x-5", "0x+5", "0b-1", "_1_", "1__0", "0x", "1_", "", "-", "0b2", "12a"] {
            assert!(parse_int(bad).is_none(), "{bad}");
        }
        assert_eq!(parse_int("-0x10").map(|l| l.value), Some(-16));
        assert_eq!(parse_int("1_000").map(|l| l.value), Some(1000));
        assert_eq!(parse_int("0B101").map(|l| l.value), Some(5));
        assert_eq!(parse_int("+7").map(|l| (l.value, l.signed)), Some((7, true)));
        assert!(parse_int("99999999999999999999999").is_none());
        assert_eq!(parse_count("0x40"), Some(64));
        assert_eq!(parse_count("1_024"), Some(1024));
        assert_eq!(parse_count("0b1"), None);
        assert_eq!(parse_count("+1"), None);
    }

    #[test]
    fn integer_immediates_fit_their_type() {
        assert_eq!(immediate("-1", Ty::U32), Ok(0xffff_ffff));
        assert_eq!(immediate("4294967295", Ty::S32), Ok(0xffff_ffff));
        assert!(immediate("4294967296", Ty::U32).is_err());
        assert!(immediate("-2147483649", Ty::U32).is_err());
        assert_eq!(immediate("-1", Ty::S8), Ok(0xffff_ffff));
        assert_eq!(immediate("255", Ty::U8), Ok(255));
        assert!(immediate("256", Ty::U8).is_err());
        assert!(immediate("0xff", Ty::S8).is_err());
        assert!(immediate("-1", Ty::U16).is_err());
        assert_eq!(immediate("1.5", Ty::U32), Err("float immediate `1.5` used with integer type .u32".into()));
        assert_eq!(immediate("x", Ty::U32), Err("bad immediate `x`".into()));
    }

    #[test]
    fn float_spellings_fix_b8() {
        for (s, bits) in [
            ("inf", 0x7f80_0000u32),
            ("INF", 0x7f80_0000),
            ("Infinity", 0x7f80_0000),
            ("-INF", 0xff80_0000),
            ("1.5", 0x3fc0_0000),
            ("-2e3", 0xc4fa_0000),
            (".5", 0x3f00_0000),
            ("3.", 0x4040_0000),
            ("3", 0x4040_0000),
            ("0f7fc00001", 0x7fc0_0001),
            ("0x3f800000", 0x3f80_0000),
            ("-0.0", 0x8000_0000),
        ] {
            assert_eq!(immediate(s, Ty::F32), Ok(bits), "{s}");
        }
        assert!(immediate("NaN", Ty::F32).is_ok_and(|b| f32::from_bits(b).is_nan()));
        assert!(immediate("1e40", Ty::F32).is_err());
        assert!(immediate("-0x1", Ty::F32).is_err());
        assert_eq!(immediate("1.5f", Ty::F32), Ok(0x3fc0_0000));
        assert_eq!(immediate("1_000.5", Ty::F32), Ok(1000.5f32.to_bits()));
        assert_eq!(immediate("2f", Ty::F32), Ok(0x4000_0000));
        assert!(immediate("1._5", Ty::F32).is_err());
        assert!(immediate("inff", Ty::F32).is_err());
        assert!(immediate("2f", Ty::U32).is_err());
        assert!(immediate("0f7fc0000", Ty::F32).is_err());
        assert!(immediate("0x1p3", Ty::F32).is_err());
        assert!(immediate("e5", Ty::F32).is_err());
    }

    #[test]
    fn half_immediates() {
        assert_eq!(immediate("1.0", Ty::F16), Ok(0x3c00));
        assert_eq!(immediate("1.0", Ty::F16x2), Ok(0x3c00_3c00));
        assert_eq!(immediate("1.0", Ty::Bf16), Ok(0x3f80));
        assert_eq!(immediate("0x3c00", Ty::F16), Ok(0x3c00));
        assert!(immediate("0x13c00", Ty::F16).is_err());
        assert_eq!(immediate("0x3c004000", Ty::F16x2), Ok(0x3c00_4000));
    }
}
