// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The buffer value language and the deterministic inputs of conformance
//! tests (`conformance/FORMAT.md` §2.2 and §2.3).
//!
//! A buffer has an element type ([`ElemType`]) and a count. Its initial
//! contents come from an [`Init`]; an expectation is a list of *items*
//! (an integer, a float, a hex string `"0x7fffffff"`, or `"V*N"`, V
//! repeated N times) that concatenate to exactly `count` elements. Both
//! are turned into little-endian bytes, the form a [`super::Target`]
//! reads and writes, so comparing a buffer is comparing bytes (with the
//! two opt-in float relaxations of [`Compare`]).
//!
//! `seed:N` draws from xorshift32 with state N, one step per element, the
//! element being the state after the step (truncated to the element's
//! width). The generator is the 32-bit shift triple (13, 17, 5) of
//! G. Marsaglia, "Xorshift RNGs", *Journal of Statistical Software* 8(14),
//! 2003, doi:10.18637/jss.v008.i14. It is specified so that every
//! implementation generates the same inputs.

use crate::ir::HalfFormat;
use std::fmt;

/// The element type of a buffer (`type = "u32"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ElemType {
    /// 32-bit unsigned integer.
    U32,
    /// 32-bit two's-complement integer.
    S32,
    /// IEEE 754 binary32.
    F32,
    /// 8-bit unsigned integer.
    U8,
    /// IEEE 754 binary16.
    F16,
}

impl ElemType {
    /// Every element type, in the order of FORMAT.md §2.
    pub const ALL: [ElemType; 5] = [ElemType::U32, ElemType::S32, ElemType::F32, ElemType::U8, ElemType::F16];

    /// The type's name in a test file.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            ElemType::U32 => "u32",
            ElemType::S32 => "s32",
            ElemType::F32 => "f32",
            ElemType::U8 => "u8",
            ElemType::F16 => "f16",
        }
    }

    /// The type named `name`, if any.
    #[must_use]
    pub fn parse(name: &str) -> Option<ElemType> {
        ElemType::ALL.into_iter().find(|t| t.name() == name)
    }

    /// The size of one element in bytes.
    #[must_use]
    pub const fn size(self) -> usize {
        match self {
            ElemType::U32 | ElemType::S32 | ElemType::F32 => 4,
            ElemType::U8 => 1,
            ElemType::F16 => 2,
        }
    }

    const fn is_float(self) -> bool {
        matches!(self, ElemType::F32 | ElemType::F16)
    }
}

impl fmt::Display for ElemType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The initial contents of a buffer (`init = "zero"`, FORMAT.md §2).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Init {
    /// Every element 0.
    Zero,
    /// Every element the value 1 (1.0 for a float type).
    Ones,
    /// Element `i` has the value `i`.
    Iota,
    /// Every element holds these bits (`const:N`; N is a value, or `0x` bits).
    Const(u64),
    /// xorshift32 from state N (`seed:N`, N != 0).
    Seed(u32),
    /// The raw little-endian bytes of a file next to the test (`file:NAME`).
    File(Vec<u8>),
}

impl Init {
    /// Parses an initializer for elements of type `ty`; `read_file`
    /// supplies the bytes of a `file:NAME` initializer.
    ///
    /// # Errors
    ///
    /// A message naming the problem: an unknown form, a zero seed, a
    /// constant that does not fit the element type, or an unreadable file.
    pub fn parse(
        text: &str,
        ty: ElemType,
        read_file: impl FnOnce(&str) -> Result<Vec<u8>, String>,
    ) -> Result<Init, String> {
        match text {
            "zero" => return Ok(Init::Zero),
            "ones" => return Ok(Init::Ones),
            "iota" => return Ok(Init::Iota),
            _ => {}
        }
        if let Some(n) = text.strip_prefix("const:") {
            return item_bits(&Item::parse_str(n)?, ty).map(Init::Const);
        }
        if let Some(n) = text.strip_prefix("seed:") {
            let seed = parse_u32(n).ok_or_else(|| format!("bad seed `{n}`"))?;
            if seed == 0 {
                return Err("`seed:0` never leaves state 0; use a non-zero seed".into());
            }
            return Ok(Init::Seed(seed));
        }
        if let Some(name) = text.strip_prefix("file:") {
            return read_file(name).map(Init::File);
        }
        Err(format!("unknown initializer `{text}` (zero, ones, iota, const:N, seed:N or file:NAME)"))
    }

    /// The `count` elements of type `ty` as little-endian bytes.
    ///
    /// # Errors
    ///
    /// For `file:`, when the file does not hold exactly `count` elements.
    pub fn bytes(&self, ty: ElemType, count: usize) -> Result<Vec<u8>, String> {
        let size = ty.size();
        let mut out = Vec::with_capacity(count * size);
        match self {
            Init::File(bytes) if bytes.len() == count * size => out.extend_from_slice(bytes),
            Init::File(bytes) => {
                return Err(format!(
                    "the file holds {} bytes; {count} {ty} elements need {}",
                    bytes.len(),
                    count * size
                ))
            }
            Init::Seed(seed) => {
                let mut state = *seed;
                for _ in 0..count {
                    state = xorshift32(state);
                    push_le(&mut out, u64::from(state), size);
                }
            }
            Init::Zero | Init::Ones | Init::Iota | Init::Const(_) => {
                for i in 0..count {
                    let bits = match self {
                        Init::Ones => value_bits(1.0, ty),
                        #[allow(clippy::cast_precision_loss, reason = "iota of a float buffer is the rounded index")]
                        Init::Iota if ty.is_float() => value_bits(i as f64, ty),
                        Init::Iota => i as u64,
                        Init::Const(bits) => *bits,
                        _ => 0,
                    };
                    push_le(&mut out, bits, size);
                }
            }
        }
        Ok(out)
    }
}

/// One step of xorshift32 (Marsaglia 2003, shift triple 13, 17, 5).
#[must_use]
pub const fn xorshift32(mut x: u32) -> u32 {
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    x
}

/// One item of an expectation list (FORMAT.md §2.2).
#[derive(Clone, Debug, PartialEq)]
enum Item {
    /// An integer value.
    Int(i64),
    /// A float value.
    Float(f64),
    /// Raw bits (`"0x..."`).
    Bits(u64),
}

impl Item {
    fn parse_str(s: &str) -> Result<Item, String> {
        let t = s.trim();
        if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
            return u64::from_str_radix(&h.replace('_', ""), 16)
                .map(Item::Bits)
                .map_err(|_| format!("bad hex value `{t}`"));
        }
        if let Ok(i) = t.replace('_', "").parse::<i64>() {
            return Ok(Item::Int(i));
        }
        t.parse::<f64>().map(Item::Float).map_err(|_| format!("bad value `{t}`"))
    }
}

fn parse_u32(s: &str) -> Option<u32> {
    let t = s.trim();
    match t.strip_prefix("0x") {
        Some(h) => u32::from_str_radix(h, 16).ok(),
        None => t.parse().ok(),
    }
}

/// The bits of the value `v` as an element of type `ty` (callers pass
/// whole numbers for integer types).
fn value_bits(v: f64, ty: ElemType) -> u64 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "IEEE round-to-nearest narrowing for floats; whole numbers for integers"
    )]
    match ty {
        ElemType::F32 => u64::from((v as f32).to_bits()),
        ElemType::F16 => u64::from(crate::half::from_f32((v as f32).to_bits(), HalfFormat::F16)),
        _ => v as i64 as u64,
    }
}

/// The element bits of one item for type `ty`.
fn item_bits(item: &Item, ty: ElemType) -> Result<u64, String> {
    let max = (1u64 << (8 * ty.size())) - 1;
    let bits = match (item, ty) {
        (Item::Bits(b), _) => *b,
        (Item::Int(i), ElemType::S32) => {
            if i32::try_from(*i).is_err() {
                return Err(format!("{i} does not fit s32"));
            }
            #[allow(clippy::cast_sign_loss, reason = "the two's-complement bits of an in-range value")]
            let b = (*i as u64) & max;
            b
        }
        #[allow(clippy::cast_precision_loss, reason = "test literals are small")]
        (Item::Int(i), t) if t.is_float() => value_bits(*i as f64, t),
        (Item::Int(i), _) => u64::try_from(*i).map_err(|_| format!("{i} is negative; write it as 0x bits"))?,
        (Item::Float(f), t) if t.is_float() => value_bits(*f, t),
        (Item::Float(f), t) => return Err(format!("{f} is a float, but the buffer type is {t}")),
    };
    if bits > max {
        return Err(format!("value 0x{bits:x} does not fit {ty}"));
    }
    Ok(bits)
}

fn push_le(out: &mut Vec<u8>, bits: u64, size: usize) {
    out.extend_from_slice(&bits.to_le_bytes()[..size]);
}

/// A TOML scalar as it appears in a value list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Raw<'a> {
    Int(i64),
    Float(f64),
    Str(&'a str),
}

/// Parses an expectation list of type `ty` into exactly `count` elements
/// of little-endian bytes.
///
/// # Errors
///
/// A message naming the bad item, or the element count when it differs
/// from `count`.
pub(crate) fn parse_list(items: &[Raw<'_>], ty: ElemType, count: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(count * ty.size());
    let mut n = 0usize;
    for raw in items {
        let (item, times) = match *raw {
            Raw::Int(i) => (Item::Int(i), 1),
            Raw::Float(f) => (Item::Float(f), 1),
            Raw::Str(s) => match s.rsplit_once('*') {
                Some((v, t)) => {
                    let times: usize = t.trim().parse().map_err(|_| format!("bad repeat count in `{s}`"))?;
                    (Item::parse_str(v)?, times)
                }
                None => (Item::parse_str(s)?, 1),
            },
        };
        let bits = item_bits(&item, ty)?;
        n = n.saturating_add(times);
        if n > count {
            return Err(format!("the list has more than the buffer's {count} elements"));
        }
        for _ in 0..times {
            push_le(&mut out, bits, ty.size());
        }
    }
    if n != count {
        return Err(format!("the list has {n} elements; the buffer has {count}"));
    }
    Ok(out)
}

/// How a float buffer is compared (`compare = { out = "ulp:1" }`,
/// FORMAT.md §2.2). Integer buffers always compare bit-exactly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Compare {
    /// Bit-exact (the default).
    #[default]
    Exact,
    /// Within N units in the last place (`f32` only); NaNs compare by bits.
    Ulp(u32),
    /// Bit-exact, except that any NaN equals any NaN.
    NanAny,
}

impl Compare {
    /// Parses `exact`, `ulp:N` or `nan-any`.
    ///
    /// # Errors
    ///
    /// A message for any other text.
    pub fn parse(text: &str) -> Result<Compare, String> {
        match text {
            "exact" => Ok(Compare::Exact),
            "nan-any" => Ok(Compare::NanAny),
            _ => text
                .strip_prefix("ulp:")
                .and_then(|n| n.parse().ok())
                .map(Compare::Ulp)
                .ok_or_else(|| format!("unknown comparison `{text}` (exact, ulp:N or nan-any)")),
        }
    }
}

/// A difference between two buffers: the first element index where they
/// differ, with the two elements' bits (`None` past the shorter one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Difference {
    pub(crate) index: usize,
    pub(crate) got: Option<u64>,
    pub(crate) want: Option<u64>,
}

/// The first difference between `got` and `want` (both of type `ty`) under
/// `cmp`; `None` when they agree. O(n) in the buffer length.
#[must_use]
pub(crate) fn first_difference(got: &[u8], want: &[u8], ty: ElemType, cmp: Compare) -> Option<Difference> {
    let size = ty.size();
    let n = got.len().max(want.len()).div_ceil(size);
    (0..n).find_map(|index| {
        let (g, w) = (element(got, index, size), element(want, index, size));
        match (g, w) {
            (Some(a), Some(b)) if equal(a, b, ty, cmp) => None,
            _ => Some(Difference { index, got: g, want: w }),
        }
    })
}

/// Element `i` of `bytes`, little-endian.
pub(crate) fn element(bytes: &[u8], i: usize, size: usize) -> Option<u64> {
    let chunk = bytes.get(i * size..(i + 1) * size)?;
    let mut b = [0u8; 8];
    b[..size].copy_from_slice(chunk);
    Some(u64::from_le_bytes(b))
}

fn equal(g: u64, w: u64, ty: ElemType, cmp: Compare) -> bool {
    if g == w {
        return true;
    }
    match (ty, cmp) {
        (ElemType::F16, Compare::NanAny) => is_nan16(g) && is_nan16(w),
        (ElemType::F32, Compare::NanAny | Compare::Ulp(_)) => {
            #[allow(clippy::cast_possible_truncation, reason = "f32 elements are 32-bit")]
            let (a, b) = (f32::from_bits(g as u32), f32::from_bits(w as u32));
            match cmp {
                Compare::NanAny => a.is_nan() && b.is_nan(),
                Compare::Ulp(n) => !a.is_nan() && !b.is_nan() && ulp_distance(a, b) <= u64::from(n),
                Compare::Exact => false,
            }
        }
        _ => false,
    }
}

const fn is_nan16(b: u64) -> bool {
    (b & 0x7c00) == 0x7c00 && (b & 0x03ff) != 0
}

/// The distance in units in the last place between two non-NaN floats,
/// on the monotonic integer line of IEEE 754 bit patterns (both zeros map
/// to 0).
fn ulp_distance(a: f32, b: f32) -> u64 {
    fn line(x: f32) -> i64 {
        let bits = i64::from(x.to_bits());
        if bits & 0x8000_0000 == 0 {
            bits
        } else {
            0x8000_0000 - bits
        }
    }
    line(a).abs_diff(line(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[Raw<'_>], ty: ElemType, count: usize) -> Vec<u64> {
        let b = parse_list(items, ty, count).unwrap();
        (0..count).map(|i| element(&b, i, ty.size()).unwrap()).collect()
    }

    #[test]
    fn repeat_hex_and_negative_items() {
        let items = [Raw::Str("0*2"), Raw::Int(7), Raw::Str("0xfffffffd")];
        assert_eq!(list(&items, ElemType::U32, 4), [0, 0, 7, 0xffff_fffd]);
        assert_eq!(list(&[Raw::Int(-3)], ElemType::S32, 1), [0xffff_fffd]);
        assert_eq!(list(&[Raw::Float(2.5)], ElemType::F32, 1), [0x4020_0000]);
        assert_eq!(list(&[Raw::Int(1)], ElemType::F32, 1), [0x3f80_0000]);
        assert_eq!(list(&[Raw::Float(1.0)], ElemType::F16, 1), [0x3c00]);
    }

    #[test]
    fn list_length_and_type_errors() {
        assert!(parse_list(&[Raw::Str("1*3")], ElemType::U32, 2).unwrap_err().contains("more than"));
        assert!(parse_list(&[Raw::Int(1)], ElemType::U32, 2).unwrap_err().contains("1 elements"));
        assert!(parse_list(&[Raw::Float(1.5)], ElemType::U32, 1).unwrap_err().contains("float"));
        assert!(parse_list(&[Raw::Int(-1)], ElemType::U32, 1).unwrap_err().contains("negative"));
        assert!(parse_list(&[Raw::Int(256)], ElemType::U8, 1).unwrap_err().contains("fit"));
        assert!(parse_list(&[Raw::Str("1*x")], ElemType::U32, 1).unwrap_err().contains("repeat"));
    }

    #[test]
    fn xorshift32_follows_the_three_shifts() {
        // By hand from state 1: x ^= x << 13 gives 0x2001; x ^= x >> 17
        // leaves it; x ^= x << 5 gives 0x2001 ^ 0x40020 = 0x42021.
        assert_eq!(xorshift32(1), 0x0004_2021);
        let b = Init::Seed(1).bytes(ElemType::U32, 2).unwrap();
        assert_eq!(element(&b, 0, 4), Some(0x0004_2021));
        assert_eq!(element(&b, 1, 4), Some(u64::from(xorshift32(0x0004_2021))));
    }

    #[test]
    fn initializers() {
        let no_file = |_: &str| Err("no files".to_string());
        assert_eq!(Init::parse("const:57005", ElemType::U32, no_file).unwrap(), Init::Const(57005));
        assert!(Init::parse("seed:0", ElemType::U32, no_file).is_err());
        assert!(Init::parse("rand", ElemType::U32, no_file).is_err());
        let iota = Init::Iota.bytes(ElemType::F32, 3).unwrap();
        assert_eq!(element(&iota, 2, 4), Some(u64::from(2.0f32.to_bits())));
        assert_eq!(Init::Ones.bytes(ElemType::U8, 2).unwrap(), [1, 1]);
        let file = Init::parse("file:x.bin", ElemType::U8, |n| Ok(n.as_bytes().to_vec())).unwrap();
        assert_eq!(file.bytes(ElemType::U8, 5).unwrap(), b"x.bin");
        assert!(file.bytes(ElemType::U8, 4).is_err());
    }

    #[test]
    fn float_comparisons() {
        let (one, next) = (1.0f32.to_bits(), 1.0f32.to_bits() + 1);
        let (a, b) = (one.to_le_bytes(), next.to_le_bytes());
        let diff = first_difference(&a, &b, ElemType::F32, Compare::Exact).unwrap();
        assert_eq!((diff.index, diff.got, diff.want), (0, Some(u64::from(one)), Some(u64::from(next))));
        assert_eq!(first_difference(&a, &b, ElemType::F32, Compare::Ulp(1)), None);
        let (qnan, snan) = (0x7fc0_0000u32.to_le_bytes(), 0x7f80_0001u32.to_le_bytes());
        assert!(first_difference(&qnan, &snan, ElemType::F32, Compare::Exact).is_some());
        assert_eq!(first_difference(&qnan, &snan, ElemType::F32, Compare::NanAny), None);
        assert_eq!(ulp_distance(-0.0, 0.0), 0);
        assert_eq!(first_difference(&a, &[], ElemType::F32, Compare::Exact).unwrap().want, None);
        assert_eq!(Compare::parse("ulp:2"), Ok(Compare::Ulp(2)));
        assert!(Compare::parse("close").is_err());
    }
}
