// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The 128-bit instruction word (spec section 8.2): four little-endian
//! 32-bit words `w0`-`w3`, and the position of every field.
//!
//! Each field is a [`Field`] constant (word, lowest bit, width), named as in
//! the layout table of spec section 8.2.2, so the encoder and decoder never
//! write a shift or a mask themselves. No field crosses a 32-bit word
//! boundary; the tests check that the fields tile all 128 bits exactly
//! once.

use super::limits::WORD_BYTES;

/// A bit field of the instruction word: bits `[lo + width - 1 : lo]` of
/// word `w<word>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Field {
    /// The 32-bit word, 0-3.
    pub(crate) word: usize,
    /// The lowest bit within the word.
    pub(crate) lo: u32,
    /// The width in bits, 1-32.
    pub(crate) width: u32,
    /// The field's name in the spec's layout table, for diagnostics.
    pub(crate) name: &'static str,
}

impl Field {
    const fn new(word: usize, lo: u32, width: u32, name: &'static str) -> Field {
        Field { word, lo, width, name }
    }

    /// The field's largest value: its mask, right-aligned.
    pub(crate) const fn max(self) -> u32 {
        if self.width >= 32 {
            u32::MAX
        } else {
            (1 << self.width) - 1
        }
    }
}

/// OPC, `w0[7:0]`: the major opcode (spec section 8.3).
pub(crate) const OPC: Field = Field::new(0, 0, 8, "OPC");
/// SUB, `w0[15:8]`: sub-opcode and modifiers, laid out per major opcode.
pub(crate) const SUB: Field = Field::new(0, 8, 8, "SUB");
/// TY, `w0[19:16]`: the instruction type (spec section 8.4.1).
pub(crate) const TY: Field = Field::new(0, 16, 4, "TY");
/// RND, `w0[22:20]`: the rounding direction of `cvt` (spec section 8.4.2).
pub(crate) const RND: Field = Field::new(0, 20, 3, "RND");
/// G, `w0[23]`: the instruction is guarded (spec section 8.4.3).
pub(crate) const G: Field = Field::new(0, 23, 1, "G");
/// GN, `w0[24]`: the guard is negated.
pub(crate) const GN: Field = Field::new(0, 24, 1, "GN");
/// GP, `w0[27:25]`: the guard predicate.
pub(crate) const GP: Field = Field::new(0, 25, 3, "GP");
/// VN, `w0[29:28]`: the vector width of `ld` and `st` (spec section 8.4.4).
pub(crate) const VN: Field = Field::new(0, 28, 2, "VN");
/// R0, `w0[31:30]`: reserved, 0 (E811).
pub(crate) const R0: Field = Field::new(0, 30, 2, "R0");
/// MEM, `w1[7:0]`: memory order, scope and cache flags (spec section
/// 8.4.5).
pub(crate) const MEM: Field = Field::new(1, 0, 8, "MEM");
/// R1, `w1[31]`: reserved, 0 (E811).
pub(crate) const R1: Field = Field::new(1, 31, 1, "R1");
/// LIT, `w3[31:0]`: the inline literal (spec sections 8.5.3, 8.5.4).
pub(crate) const LIT: Field = Field::new(3, 0, 32, "LIT");

/// The operand-kind fields `K_D`, `K_S0`-`K_S3`, `w1[10:8]` to `w1[22:20]` (spec
/// section 8.5), in slot order.
pub(crate) const KIND: [Field; 5] = [
    Field::new(1, 8, 3, "K_D"),
    Field::new(1, 11, 3, "K_S0"),
    Field::new(1, 14, 3, "K_S1"),
    Field::new(1, 17, 3, "K_S2"),
    Field::new(1, 20, 3, "K_S3"),
];

/// The operand fields `F_D`, `F_S0`-`F_S2` (`w2`, one byte each) and `F_S3`
/// (`w1[30:23]`), in slot order.
pub(crate) const OPERAND: [Field; 5] = [
    Field::new(2, 0, 8, "F_D"),
    Field::new(2, 8, 8, "F_S0"),
    Field::new(2, 16, 8, "F_S1"),
    Field::new(2, 24, 8, "F_S2"),
    Field::new(1, 23, 8, "F_S3"),
];

/// One 128-bit instruction word, `w0` first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct Word(pub(crate) [u32; 4]);

impl Word {
    /// The word stored in `bytes`: four little-endian 32-bit words (spec
    /// R8.5).
    pub(crate) fn from_le_bytes(bytes: &[u8; WORD_BYTES]) -> Word {
        let w = |i: usize| u32::from_le_bytes([bytes[4 * i], bytes[4 * i + 1], bytes[4 * i + 2], bytes[4 * i + 3]]);
        Word([w(0), w(1), w(2), w(3)])
    }

    /// The 16 bytes of the word in file order.
    pub(crate) fn to_le_bytes(self) -> [u8; WORD_BYTES] {
        let mut out = [0; WORD_BYTES];
        for (chunk, w) in out.chunks_exact_mut(4).zip(self.0) {
            chunk.copy_from_slice(&w.to_le_bytes());
        }
        out
    }

    /// The value of field `f`.
    #[inline]
    pub(crate) const fn get(self, f: Field) -> u32 {
        (self.0[f.word] >> f.lo) & f.max()
    }

    /// The low 8 bits of field `f`: the whole value of the 8-bit fields
    /// (OPC, SUB, MEM and the operand fields) this is used for.
    #[inline]
    pub(crate) const fn byte(self, f: Field) -> u8 {
        (self.get(f) & 0xFF) as u8
    }

    /// Sets field `f` to `value`. Bits of `value` beyond the field's width
    /// are dropped; every caller passes a value that fits.
    #[inline]
    pub(crate) fn set(&mut self, f: Field, value: u32) {
        let m = f.max() << f.lo;
        self.0[f.word] = (self.0[f.word] & !m) | ((value << f.lo) & m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_tile_the_word_exactly() {
        let mut fields = vec![OPC, SUB, TY, RND, G, GN, GP, VN, R0, MEM, R1, LIT];
        fields.extend(KIND);
        fields.extend(OPERAND);
        let mut seen = [0u32; 4];
        for f in fields {
            assert!(f.lo + f.width <= 32, "{} crosses a word boundary", f.name);
            let m = f.max() << f.lo;
            assert_eq!(seen[f.word] & m, 0, "{} overlaps another field", f.name);
            seen[f.word] |= m;
        }
        assert_eq!(seen, [u32::MAX; 4], "the fields cover all 128 bits");
    }

    #[test]
    fn get_set_and_bytes() {
        let mut w = Word::default();
        w.set(TY, 0xF);
        w.set(LIT, 0xDEAD_BEEF);
        w.set(OPERAND[4], 0xAB);
        assert_eq!((w.get(TY), w.get(LIT), w.byte(OPERAND[4])), (0xF, 0xDEAD_BEEF, 0xAB));
        assert_eq!(w.0[1], 0xAB << 23);
        let b = w.to_le_bytes();
        assert_eq!(&b[12..], &[0xEF, 0xBE, 0xAD, 0xDE]);
        assert_eq!(Word::from_le_bytes(&b), w);
    }
}
