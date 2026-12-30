// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! CRC-32 of a `.xbin` file (spec section 8.8.2): the CRC that PNG
//! specifies, ISO 3309 / ITU-T V.42, with the reflected polynomial
//! 0xEDB88320, initial value 0xFFFFFFFF and final XOR 0xFFFFFFFF.
//!
//! The byte-wise table of PNG's sample code is extended to eight tables, so
//! eight bytes cost eight lookups and no dependent shift chain per byte:
//! the "slicing-by-8" method, which Kounavis and Berry report as about
//! three times faster than the byte-wise table. The CRC is the cost that
//! dominates encoding and the frame check of decoding, so this matters for
//! throughput.
//!
//! References:
//!
//! - W3C, *Portable Network Graphics (PNG) Specification (Third Edition)*,
//!   section 5.5 "CRC algorithm" and Annex D, sample CRC implementation.
//!   <https://www.w3.org/TR/png-3/>
//! - M. E. Kounavis and F. L. Berry, "A Systematic Approach to Building
//!   High Performance Software-based CRC Generators", *Proceedings of the
//!   10th IEEE Symposium on Computers and Communications (ISCC 2005)*,
//!   pp. 855-862, IEEE, 2005. DOI 10.1109/ISCC.2005.18,
//!   <https://doi.org/10.1109/ISCC.2005.18>

/// The reflected generator polynomial (PNG section 5.5).
const POLY: u32 = 0xEDB8_8320;

/// `TABLES[0]` is PNG's `make_crc_table`: the CRC of every byte value.
/// `TABLES[k][n]` is the CRC of byte `n` followed by `k` zero bytes, so one
/// lookup per table advances the CRC over eight bytes (Kounavis and Berry
/// 2005).
const TABLES: [[u32; 256]; 8] = {
    let mut t = [[0u32; 256]; 8];
    let mut n = 0;
    while n < 256 {
        // n < 256, so the conversion is exact.
        #[allow(clippy::cast_possible_truncation, reason = "n < 256")]
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { POLY ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[0][n] = c;
        n += 1;
    }
    let mut k = 1;
    while k < 8 {
        let mut n = 0;
        while n < 256 {
            let prev = t[k - 1][n];
            t[k][n] = (prev >> 8) ^ t[0][(prev & 0xFF) as usize];
            n += 1;
        }
        k += 1;
    }
    t
};

/// A running CRC-32.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Crc32(u32);

impl Crc32 {
    /// A CRC over no bytes yet.
    pub(crate) const fn new() -> Crc32 {
        Crc32(0xFFFF_FFFF)
    }

    /// Adds `bytes`.
    pub(crate) fn update(&mut self, bytes: &[u8]) {
        let t = &TABLES;
        let mut c = self.0;
        let mut chunks = bytes.chunks_exact(8);
        for b in &mut chunks {
            let lo = c ^ u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            let hi = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            let byte = |x: u32, i: u32| ((x >> (8 * i)) & 0xFF) as usize;
            c = t[7][byte(lo, 0)]
                ^ t[6][byte(lo, 1)]
                ^ t[5][byte(lo, 2)]
                ^ t[4][byte(lo, 3)]
                ^ t[3][byte(hi, 0)]
                ^ t[2][byte(hi, 1)]
                ^ t[1][byte(hi, 2)]
                ^ t[0][byte(hi, 3)];
        }
        for &b in chunks.remainder() {
            c = t[0][((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
        }
        self.0 = c;
    }

    /// The CRC of the bytes added.
    pub(crate) const fn finish(self) -> u32 {
        self.0 ^ 0xFFFF_FFFF
    }
}

/// The CRC-32 of `bytes` with the four bytes at `hole` read as zero (the
/// header's `crc32` field, spec section 8.8.2). `hole` must lie within
/// `bytes`.
pub(crate) fn crc32_with_hole(bytes: &[u8], hole: usize) -> u32 {
    let mut c = Crc32::new();
    let (head, rest) = bytes.split_at(hole.min(bytes.len()));
    c.update(head);
    c.update(&[0; 4][..rest.len().min(4)]);
    c.update(rest.get(4..).unwrap_or(&[]));
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_values() {
        // The standard check value of CRC-32/ISO-HDLC (the PNG CRC).
        let mut c = Crc32::new();
        c.update(b"123456789");
        assert_eq!(c.finish(), 0xCBF4_3926);
        assert_eq!(Crc32::new().finish(), 0);
        // PNG's IEND chunk: CRC of "IEND" is AE 42 60 82.
        let mut c = Crc32::new();
        c.update(b"IEND");
        assert_eq!(c.finish(), 0xAE42_6082);
        // Slicing agrees with the byte-wise CRC on every length and offset.
        let data: Vec<u8> = (0..300u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13).to_le_bytes()[0]).collect();
        for len in 0..data.len() {
            let mut slow = 0xFFFF_FFFFu32;
            for &b in &data[..len] {
                slow = TABLES[0][((slow ^ u32::from(b)) & 0xFF) as usize] ^ (slow >> 8);
            }
            let mut fast = Crc32::new();
            fast.update(&data[..len / 3]);
            fast.update(&data[len / 3..len]);
            assert_eq!(fast.finish(), slow ^ 0xFFFF_FFFF, "{len}");
        }
        let bytes = *b"ab\xFF\xFF\xFF\xFFcd";
        assert_eq!(crc32_with_hole(&bytes, 2), {
            let mut c = Crc32::new();
            c.update(b"ab\0\0\0\0cd");
            c.finish()
        });
    }
}
