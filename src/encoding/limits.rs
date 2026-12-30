// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The sizes and limits of the binary form, each with its spec reference
//! (spec chapter 8, sections 8.2, 8.8 and the limits table of 8.8.9).
//!
//! The architectural limits (registers, vector length, extension units,
//! instructions, kernels) are the IR's own constants, re-read here so that
//! the encoder and decoder name one value; the container limits (literal
//! pool, section count) exist only in the binary form.

use crate::ir::{Kernel, Module, VecRef, XopUnit};

/// Bytes of one instruction word: four 32-bit words (spec R8.5).
pub(crate) const WORD_BYTES: usize = 16;

/// Bytes of the file header (spec section 8.8.2).
pub(crate) const HEADER_BYTES: usize = 64;

/// Bytes of one section-table entry (spec section 8.8.3).
pub(crate) const SECTION_ENTRY_BYTES: usize = 24;

/// Bytes of one kernel-table entry (spec section 8.8.5).
pub(crate) const KERNEL_ENTRY_BYTES: usize = 96;

/// The fewest sections a file has: `STRS`, `KERN` and `CODE` (spec section
/// 8.8.2, `section_count`; E806).
pub(crate) const MIN_SECTIONS: u32 = 3;

/// The most sections a file may have (spec section 8.8.9; E806).
pub(crate) const MAX_SECTIONS: u32 = 64;

/// The alignment of the section table and of every section's offset (spec
/// sections 8.8.2 and 8.8.3).
pub(crate) const SECTION_ALIGN: u64 = 8;

/// The alignment of the `CODE` section (spec R8.5, section 8.8.3).
pub(crate) const CODE_ALIGN: u64 = 16;

/// The most literal-pool entries one kernel may have: the pool field values
/// 0x00-0xFE (spec sections 8.5.2 and 8.8.9; encoder E817, decoder E808).
pub(crate) const MAX_POOL: usize = 255;

/// The operand field value that refers to the inline literal LIT instead of
/// a pool entry (spec section 8.5.2, kind 4).
pub(crate) const INLINE_LITERAL: u8 = 0xFF;

/// The memory-operand base field value meaning "no base register" (spec
/// section 8.5.2, kind 5).
pub(crate) const NO_BASE: u8 = 0xFF;

/// The most extension-unit names per kernel: OPC 0x80-0xFF (spec section
/// 8.8.9; decoder E808).
pub(crate) const MAX_XOPS: usize = XopUnit::MAX_UNITS;

/// The longest extension-unit name, in bytes (rule V-19 of spec section
/// 6.6). The decoder refuses a longer one at step 7 (E808), before copying
/// or comparing it.
pub(crate) const MAX_UNIT_NAME: usize = 16;

/// The most instructions per kernel, 2^24 (spec section 8.8.9; decoder
/// E808).
pub(crate) const MAX_INSTRS: usize = Kernel::MAX_INSTRS;

/// The most kernels per file (spec section 8.8.9; decoder E808).
pub(crate) const MAX_KERNELS: usize = Module::MAX_KERNELS;

/// The longest register vector (spec R8.20; decoder E812).
pub(crate) const MAX_VECTOR: u32 = VecRef::MAX_COUNT as u32;

/// The decoder's bound on the bytes of the names (kernel names, extension
/// unit names, labels) it copies out of `STRS`, as a multiple of the file
/// size. A string is stored once but may be referenced many times, so
/// without a bound a small file could make a decoder copy a long string
/// once per reference and allocate O(`file_size`^2) bytes, against spec
/// R8.37. A canonical file of real kernels uses well under one byte of
/// names per byte of file; 16 leaves a wide margin. Exceeding it is E808.
pub(crate) const NAME_BYTES_PER_FILE_BYTE: u64 = 16;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_match_the_spec_table() {
        // Spec section 8.8.9.
        assert_eq!(MAX_INSTRS, 1 << 24);
        assert_eq!(MAX_KERNELS, 65_535);
        assert_eq!(MAX_XOPS, 128);
        assert_eq!(MAX_POOL, 255);
        assert_eq!(MAX_VECTOR, 64);
        assert_eq!((MIN_SECTIONS, MAX_SECTIONS), (3, 64));
        // "The kernel table stays under 6.3 MiB."
        const { assert!(MAX_KERNELS * KERNEL_ENTRY_BYTES * 10 < 63 * (1 << 20)) };
        // The extension range has room for every unit.
        assert_eq!(0x80 + MAX_XOPS, 0x100);
    }
}
