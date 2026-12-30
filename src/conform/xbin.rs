// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! An `.xbin` reader and patcher written from spec chapter 8 alone,
//! independent of the crate's encoder and decoder, for the `encoding` kind:
//! the header fields, the section table, the instruction words of `CODE`,
//! the literal pool and the header CRC.
//!
//! An `encoding` case patches the encoded file at positions derived from
//! the layout tables (§8.2.2, §8.8.2-§8.8.5), then decodes it. Because the
//! positions and the CRC come from here and not from the encoder, a case
//! cannot pass merely because the crate agrees with itself. Every access
//! is bounds-checked: a case that points outside the file is a FAIL with a
//! message, never a panic.
//!
//! Public but hidden from the documentation: the crate's own encoding tests
//! (`tests/support/xbin.rs`) use this one copy instead of a second patcher.
//! It is not part of the stable API.

/// The header's `crc32` field (spec §8.8.2): bytes 20..24.
const CRC_FIELD: std::ops::Range<usize> = 20..24;
/// The header's `section_count` field.
const SECTION_COUNT_AT: usize = 16;
/// The header's `file_size` field.
pub const FILE_SIZE_AT: usize = 24;
/// The header's `section_table` offset field.
const SECTION_TABLE_AT: usize = 32;
/// The size of one section-table entry (tag, flags, offset, size).
const ENTRY_SIZE: usize = 24;
/// The size of one instruction (four 32-bit words, §8.2).
const INSTR_SIZE: usize = 16;
/// The reflected CRC-32 polynomial of ISO 3309 and PNG (§8.8.2): ISO/IEC
/// 13239:2002, *High-level data link control (HDLC) procedures* (the
/// successor of ISO 3309); W3C, *Portable Network Graphics (PNG)
/// Specification (Second Edition)*, 2003, Annex D,
/// <https://www.w3.org/TR/2003/REC-PNG-20031110/>.
const CRC32_POLY: u32 = 0xEDB8_8320;

/// The CRC-32 of PNG, bit by bit, over `bytes` with the header's `crc32`
/// field read as zero (spec §8.8.2).
#[must_use]
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut c = u32::MAX;
    for (i, &b) in bytes.iter().enumerate() {
        let b = if CRC_FIELD.contains(&i) { 0 } else { b };
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 { CRC32_POLY ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// Rewrites the header's CRC (a file of fewer than 24 bytes is left as is).
pub fn fix_crc(bytes: &mut [u8]) {
    let c = crc32(bytes);
    if let Some(field) = bytes.get_mut(CRC_FIELD) {
        field.copy_from_slice(&c.to_le_bytes());
    }
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(at..at.checked_add(8)?)?.try_into().ok()?))
}

/// Writes the low `size` bytes of `v` at `at`, little-endian.
pub fn put(b: &mut [u8], at: usize, size: usize, v: u64) -> Result<(), String> {
    let bytes = v.to_le_bytes();
    let src = bytes.get(..size).ok_or_else(|| format!("a patch of {size} bytes is wider than 8"))?;
    let len = b.len();
    let dst = at
        .checked_add(size)
        .and_then(|end| b.get_mut(at..end))
        .ok_or_else(|| format!("bytes {at}..{} are outside the {len}-byte file", at.saturating_add(size)))?;
    dst.copy_from_slice(src);
    Ok(())
}

/// The section-table entry of kind `tag`: (entry offset, section offset,
/// size).
#[must_use]
pub fn section(b: &[u8], tag: [u8; 4]) -> Option<(usize, usize, usize)> {
    let count = usize::try_from(u32_at(b, SECTION_COUNT_AT)?).ok()?;
    let table = usize::try_from(u64_at(b, SECTION_TABLE_AT)?).ok()?;
    // Checked offsets: a hostile table offset or count ends the search at
    // the first entry past the address space or the file, never a panic.
    (0..count)
        .map_while(|i| table.checked_add(ENTRY_SIZE.checked_mul(i)?))
        .take_while(|&e| e < b.len())
        .find(|&e| e.checked_add(4).and_then(|end| b.get(e..end)) == Some(&tag[..]))
        .and_then(|e| {
            let off = usize::try_from(u64_at(b, e.checked_add(8)?)?).ok()?;
            let size = usize::try_from(u64_at(b, e.checked_add(16)?)?).ok()?;
            Some((e, off, size))
        })
}

/// The contents of section `tag`.
fn section_bytes(b: &[u8], tag: [u8; 4]) -> Option<&[u8]> {
    let (_, off, size) = section(b, tag)?;
    b.get(off..off.checked_add(size)?)
}

/// The instruction words of `CODE`, each as `[w0, w1, w2, w3]`.
#[must_use]
pub fn words(b: &[u8]) -> Option<Vec<[u32; 4]>> {
    let code = section_bytes(b, *b"CODE")?;
    code.chunks_exact(INSTR_SIZE).map(|c| Some([u32_at(c, 0)?, u32_at(c, 4)?, u32_at(c, 8)?, u32_at(c, 12)?])).collect()
}

/// The 32-bit values of `LITS` (empty without the section).
#[must_use]
pub fn pool(b: &[u8]) -> Vec<u32> {
    section_bytes(b, *b"LITS").map_or_else(Vec::new, |s| s.chunks_exact(4).filter_map(|c| u32_at(c, 0)).collect())
}

/// Replaces instruction `i` of `CODE`.
pub fn set_word(b: &mut [u8], i: usize, w: [u32; 4]) -> Result<(), String> {
    let (_, off, size) = section(b, *b"CODE").ok_or("the file has no CODE section")?;
    if i.checked_add(1).and_then(|n| n.checked_mul(INSTR_SIZE)).is_none_or(|end| end > size) {
        return Err(format!("CODE has no instruction {i}"));
    }
    for (k, v) in w.into_iter().enumerate() {
        put(b, off + INSTR_SIZE * i + 4 * k, 4, u64::from(v))?;
    }
    Ok(())
}

/// Sets bits `[lo + width - 1 : lo]` of word `word` of instruction `i`.
pub fn set_field(b: &mut [u8], i: usize, word: usize, lo: u32, width: u32, value: u32) -> Result<(), String> {
    if word > 3 || width == 0 || lo.checked_add(width).is_none_or(|end| end > 32) {
        return Err(format!("w{word}, {width} bits from bit {lo}, is not a field of a 32-bit word"));
    }
    let mut w = words(b).and_then(|ws| ws.get(i).copied()).ok_or_else(|| format!("CODE has no instruction {i}"))?;
    let mask = if width == 32 { u32::MAX } else { ((1u32 << width) - 1) << lo };
    w[word] = (w[word] & !mask) | ((value << lo) & mask);
    set_word(b, i, w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_of_the_check_string() {
        // The CRC-32 check value of "123456789" is 0xCBF43926 (ISO 3309);
        // the field at bytes 20..24 lies past this input.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn out_of_range_patches_are_errors() {
        let mut b = vec![0u8; 8];
        assert!(put(&mut b, 6, 4, 1).is_err());
        assert!(put(&mut b, 4, 9, 1).is_err());
        assert!(set_word(&mut b, 0, [0; 4]).is_err());
        assert!(set_field(&mut b, 0, 4, 0, 1, 0).is_err());
        assert!(set_field(&mut b, 0, 0, 0, 0, 0).is_err(), "a zero width does not underflow");
        assert!(set_field(&mut b, 0, 0, u32::MAX, 2, 0).is_err(), "lo + width does not overflow");
        assert!(set_word(&mut b, usize::MAX, [0; 4]).is_err());
        // A section table at the end of the address space.
        let mut hostile = vec![0u8; 40];
        hostile[16] = 2;
        hostile[32..40].copy_from_slice(&u64::MAX.to_le_bytes());
        assert_eq!(section(&hostile, *b"CODE"), None);
        assert_eq!(section(&b, *b"CODE"), None);
        assert!(pool(&b).is_empty());
    }
}
