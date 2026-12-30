// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The `.xbin` container's frame: the file header, the section table and
//! the section kinds (spec sections 8.8.1-8.8.4), with the checks of steps
//! 1-6 of the decoder's validation order (spec R8.36) and the writer of
//! the canonical frame (R8.32).
//!
//! Every multi-byte integer is little-endian (R8.25). [`read_frame`]
//! checks the frame before anything else is read: length and signature,
//! versions, file size, the CRC (before any structure is interpreted, so a
//! corrupted table is reported as corruption), then the section table.
//! Each check is O(1) or O(sections), plus one pass over the file for the
//! CRC and one for the zero padding; nothing is allocated (the at most 66
//! byte ranges are sorted in a stack array).

use super::crc32::crc32_with_hole;
use super::fault::Locus;
use super::limits::{
    CODE_ALIGN, HEADER_BYTES, KERNEL_ENTRY_BYTES, MAX_SECTIONS, MIN_SECTIONS, SECTION_ALIGN, SECTION_ENTRY_BYTES,
    WORD_BYTES,
};
use crate::diag::{codes, Diagnostic};
use crate::ir::Version;
use crate::ISA_VERSION;

/// The file signature `\x89XBIN\r\n\x1a` (spec section 8.8.2), in the style
/// of PNG's (PNG Third Edition section 5.2).
pub(crate) const SIGNATURE: [u8; 8] = *b"\x89XBIN\r\n\x1a";

/// The container version this crate writes and reads (spec section 8.11).
pub(crate) const CONTAINER_VERSION: Version = Version { major: 1, minor: 0 };

/// Header field offsets (spec section 8.8.2).
mod at {
    pub(super) const CONTAINER_MAJOR: usize = 8;
    pub(super) const CONTAINER_MINOR: usize = 10;
    pub(super) const ISA_MAJOR: usize = 12;
    pub(super) const ISA_MINOR: usize = 13;
    pub(super) const FLAGS: usize = 14;
    pub(super) const SECTION_COUNT: usize = 16;
    pub(super) const CRC32: usize = 20;
    pub(super) const FILE_SIZE: usize = 24;
    pub(super) const SECTION_TABLE: usize = 32;
    pub(super) const RESERVED: usize = 40;
}

/// Bit 0 of a section's `flags`: the section is REQUIRED (spec R8.27).
const REQUIRED: u32 = 1;

/// A section kind of container 1.0 (spec section 8.8.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SectionKind {
    /// `STRS`: NUL-terminated UTF-8 strings.
    Strs,
    /// `KERN`: the kernel table.
    Kern,
    /// `CODE`: the instruction words of every kernel.
    Code,
    /// `LITS`: the literal pools.
    Lits,
    /// `PRMS`: the parameter kinds.
    Prms,
    /// `XOPS`: the extension-unit names.
    Xops,
    /// `SYMS`: the labels.
    Syms,
    /// `LINE`: the source lines.
    Line,
    /// `HINT`: the placement hints.
    Hint,
}

impl SectionKind {
    /// Every kind, in the canonical section order (spec R8.32).
    pub(crate) const ALL: [SectionKind; 9] = [
        SectionKind::Strs,
        SectionKind::Kern,
        SectionKind::Code,
        SectionKind::Lits,
        SectionKind::Prms,
        SectionKind::Xops,
        SectionKind::Syms,
        SectionKind::Line,
        SectionKind::Hint,
    ];

    /// The four ASCII bytes of the kind.
    pub(crate) const fn tag(self) -> [u8; 4] {
        match self {
            SectionKind::Strs => *b"STRS",
            SectionKind::Kern => *b"KERN",
            SectionKind::Code => *b"CODE",
            SectionKind::Lits => *b"LITS",
            SectionKind::Prms => *b"PRMS",
            SectionKind::Xops => *b"XOPS",
            SectionKind::Syms => *b"SYMS",
            SectionKind::Line => *b"LINE",
            SectionKind::Hint => *b"HINT",
        }
    }

    /// The kind's name, for messages.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            SectionKind::Strs => "STRS",
            SectionKind::Kern => "KERN",
            SectionKind::Code => "CODE",
            SectionKind::Lits => "LITS",
            SectionKind::Prms => "PRMS",
            SectionKind::Xops => "XOPS",
            SectionKind::Syms => "SYMS",
            SectionKind::Line => "LINE",
            SectionKind::Hint => "HINT",
        }
    }

    /// The REQUIRED flag the kind carries (spec section 8.8.4).
    pub(crate) const fn required(self) -> bool {
        !matches!(self, SectionKind::Syms | SectionKind::Line | SectionKind::Hint)
    }

    /// True for the sections every file has (spec R8.28).
    pub(crate) const fn mandatory(self) -> bool {
        matches!(self, SectionKind::Strs | SectionKind::Kern | SectionKind::Code)
    }

    /// The size of one entry; a section's size is a multiple of it (1 for
    /// `STRS`, which has no entries).
    pub(crate) const fn entry_bytes(self) -> usize {
        match self {
            SectionKind::Strs => 1,
            SectionKind::Kern => KERNEL_ENTRY_BYTES,
            SectionKind::Code => WORD_BYTES,
            SectionKind::Lits | SectionKind::Prms | SectionKind::Xops => 4,
            SectionKind::Syms | SectionKind::Line | SectionKind::Hint => 8,
        }
    }

    /// The alignment of the section's offset.
    pub(crate) const fn align(self) -> u64 {
        match self {
            SectionKind::Code => CODE_ALIGN,
            _ => SECTION_ALIGN,
        }
    }

    /// The position of the kind in [`SectionKind::ALL`].
    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    /// The kind with tag `tag`, if container 1.0 knows it.
    fn from_tag(tag: [u8; 4]) -> Option<SectionKind> {
        SectionKind::ALL.into_iter().find(|k| k.tag() == tag)
    }
}

/// The sections of a checked file, as slices of it. An absent optional
/// section is empty.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame<'a> {
    /// The module's ISA version (`isa_major.isa_minor`).
    pub(crate) isa: Version,
    sections: [&'a [u8]; 9],
    offsets: [u64; 9],
}

impl<'a> Frame<'a> {
    /// The bytes of section `kind`; empty when it is absent.
    pub(crate) fn section(&self, kind: SectionKind) -> &'a [u8] {
        self.sections[kind.index()]
    }

    /// The file offset of section `kind` (0 when it is absent).
    pub(crate) fn offset(&self, kind: SectionKind) -> u64 {
        self.offsets[kind.index()]
    }
}

/// Reads a little-endian `u16` at `at`; the caller has checked the length.
fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

/// Reads a little-endian `u32` at `at`; the caller has checked the length.
pub(crate) fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Reads a little-endian `u64` at `at`; the caller has checked the length.
fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3], b[at + 4], b[at + 5], b[at + 6], b[at + 7]])
}

/// True if `prefix` is the signature with its bytes swapped in 16-, 32- or
/// 64-bit units: what a big-endian writer of the signature as integers
/// would produce (spec R8.25 asks for a note).
fn byte_swapped_signature(prefix: &[u8]) -> bool {
    [2usize, 4, 8].into_iter().any(|unit| {
        prefix.len() >= 8 && SIGNATURE.chunks(unit).zip(prefix.chunks(unit)).all(|(s, p)| s.iter().rev().eq(p.iter()))
    })
}

/// Steps 1-6 of spec R8.36: the header, the CRC and the section table.
/// `max_size` is the implementation's file-size limit, if any.
///
/// # Errors
///
/// E801-E807, at the first failing check.
pub(crate) fn read_frame(b: &[u8], max_size: Option<u64>) -> Result<Frame<'_>, Diagnostic> {
    let len = b.len() as u64;
    // Step 1: length, then signature.
    if b.len() < HEADER_BYTES {
        return Err(Locus::File
            .diag(codes::E804, format_args!("the file has {len} bytes, fewer than the 64-byte `.xbin` header")));
    }
    if let Some(limit) = max_size.filter(|&m| len > m) {
        return Err(Locus::File.diag(codes::E804, format_args!("the file has {len} bytes, above the limit of {limit}")));
    }
    if b[..8] != SIGNATURE {
        let d =
            Locus::File.diag(codes::E801, "the file does not start with the `.xbin` signature 89 58 42 49 4E 0D 0A 1A");
        return Err(if byte_swapped_signature(&b[..8]) {
            d.with_help("the signature is byte-swapped: big-endian `.xbin` files are not supported (spec R8.25)")
        } else {
            d
        });
    }
    // Step 2: versions.
    let major = u16_at(b, at::CONTAINER_MAJOR);
    if major != u16::from(CONTAINER_VERSION.major) {
        let minor = u16_at(b, at::CONTAINER_MINOR);
        return Err(Locus::Byte(at::CONTAINER_MAJOR as u64).diag(
            codes::E802,
            format_args!("container version {major}.{minor}; this decoder reads container {CONTAINER_VERSION}"),
        ));
    }
    let isa = Version { major: b[at::ISA_MAJOR], minor: b[at::ISA_MINOR] };
    if !ISA_VERSION.reads(isa) {
        return Err(Locus::Byte(at::ISA_MAJOR as u64)
            .diag(codes::E803, format_args!("OpenXIMX {isa}; this decoder implements OpenXIMX {ISA_VERSION}")));
    }
    // Step 3: the file size.
    let file_size = u64_at(b, at::FILE_SIZE);
    if file_size != len {
        return Err(Locus::Byte(at::FILE_SIZE as u64)
            .diag(codes::E804, format_args!("`file_size` is {file_size} but the file has {len} bytes")));
    }
    // Step 4: the CRC, before any structure is interpreted.
    let stored = u32_at(b, at::CRC32);
    let computed = crc32_with_hole(b, at::CRC32);
    if stored != computed {
        return Err(Locus::Byte(at::CRC32 as u64).diag(
            codes::E805,
            format_args!("CRC-32 mismatch: the header holds {stored:#010x}, the file's is {computed:#010x}"),
        ));
    }
    // Steps 5 and 6.
    let (sections, offsets) = read_section_table(b)?;
    Ok(Frame { isa, sections, offsets })
}

/// A byte range of the file, `[start, end)`.
type Range = (u64, u64);

/// Steps 5 and 6: reserved header fields, the section table and its
/// entries, overlaps and padding, unknown REQUIRED sections, mandatory
/// sections and REQUIRED flags.
#[allow(clippy::type_complexity, reason = "the two arrays of `Frame`, returned as a pair")]
fn read_section_table(b: &[u8]) -> Result<([&[u8]; 9], [u64; 9]), Diagnostic> {
    let len = b.len() as u64;
    let e806 = |at: u64, msg: String| Err(Locus::Byte(at).diag(codes::E806, msg));
    if u16_at(b, at::FLAGS) != 0 {
        return e806(at::FLAGS as u64, "the header's `flags` are reserved and must be 0".into());
    }
    if let Some(i) = b[at::RESERVED..HEADER_BYTES].iter().position(|&x| x != 0) {
        return e806((at::RESERVED + i) as u64, "the header's reserved bytes 40-63 must be 0".into());
    }
    let count = u32_at(b, at::SECTION_COUNT);
    if !(MIN_SECTIONS..=MAX_SECTIONS).contains(&count) {
        return e806(at::SECTION_COUNT as u64, format!("`section_count` is {count}, outside 3 to 64"));
    }
    let table = u64_at(b, at::SECTION_TABLE);
    let table_end = table.checked_add(u64::from(count) * SECTION_ENTRY_BYTES as u64);
    if !table.is_multiple_of(SECTION_ALIGN) || table < HEADER_BYTES as u64 || table_end.is_none_or(|e| e > len) {
        return e806(
            at::SECTION_TABLE as u64,
            format!("the section table at {table} is misaligned, overlaps the header or runs past the file"),
        );
    }
    let table_end = table_end.unwrap_or(len);
    // Byte ranges in use: header, table and every non-empty section.
    let mut ranges: [Range; MAX_SECTIONS as usize + 2] = [(0, 0); MAX_SECTIONS as usize + 2];
    ranges[0] = (0, HEADER_BYTES as u64);
    ranges[1] = (table, table_end);
    let mut used = 2;
    let mut sections: [&[u8]; 9] = [&[]; 9];
    let mut offsets = [0u64; 9];
    let mut present = [false; 9];
    let mut flags_of = [0u32; 9];
    let mut unknown_required: Option<([u8; 4], u64)> = None;
    let mut seen_tags: [[u8; 4]; MAX_SECTIONS as usize] = [[0; 4]; MAX_SECTIONS as usize];
    for i in 0..count as usize {
        // The table lies within the file (checked above), so these reads do.
        let at = usize::try_from(table).unwrap_or(usize::MAX).saturating_add(i * SECTION_ENTRY_BYTES);
        let e = read_entry(b, at)?;
        if seen_tags[..i].contains(&e.tag) {
            return e806(at as u64, format!("section `{}` appears twice", e.name()));
        }
        seen_tags[i] = e.tag;
        if let Some(k) = e.kind {
            // Within the file (read_entry checked), so the conversions hold.
            let (lo, hi) = (usize::try_from(e.offset).unwrap_or(0), usize::try_from(e.end).unwrap_or(0));
            sections[k.index()] = b.get(lo..hi).unwrap_or(&[]);
            offsets[k.index()] = e.offset;
            present[k.index()] = true;
            flags_of[k.index()] = e.flags;
        } else if e.flags & REQUIRED != 0 && unknown_required.is_none() {
            unknown_required = Some((e.tag, at as u64));
        }
        if e.end > e.offset {
            ranges[used] = (e.offset, e.end);
            used += 1;
        }
    }
    check_layout(b, &mut ranges[..used])?;
    // Step 6.
    if let Some((tag, at)) = unknown_required {
        return Err(Locus::Byte(at).diag(
            codes::E807,
            format_args!("section `{}` is REQUIRED but this decoder does not know it", String::from_utf8_lossy(&tag)),
        ));
    }
    for k in SectionKind::ALL {
        let i = k.index();
        if k.mandatory() && !present[i] {
            return e806(table, format!("the mandatory section `{}` is missing", k.name()));
        }
        if present[i] && (flags_of[i] & REQUIRED != 0) != k.required() {
            return e806(table, format!("section `{}` must have REQUIRED = {}", k.name(), u8::from(k.required())));
        }
    }
    Ok((sections, offsets))
}

/// One section-table entry, checked on its own.
struct RawEntry {
    tag: [u8; 4],
    kind: Option<SectionKind>,
    flags: u32,
    offset: u64,
    end: u64,
}

impl RawEntry {
    fn name(&self) -> String {
        self.kind.map_or_else(|| String::from_utf8_lossy(&self.tag).into_owned(), |k| k.name().to_string())
    }
}

/// Reads the section-table entry at `at` (which lies within the file) and
/// checks its flags, alignment, extent and entry size (spec R8.26).
fn read_entry(b: &[u8], at: usize) -> Result<RawEntry, Diagnostic> {
    let len = b.len() as u64;
    let tag = [b[at], b[at + 1], b[at + 2], b[at + 3]];
    let (flags, offset, size) = (u32_at(b, at + 4), u64_at(b, at + 8), u64_at(b, at + 16));
    let kind = SectionKind::from_tag(tag);
    let mut e = RawEntry { tag, kind, flags, offset, end: offset };
    let fail = |field: usize, msg: String| Err(Locus::Byte((at + field) as u64).diag(codes::E806, msg));
    if flags & !REQUIRED != 0 {
        return fail(4, format!("section `{}`: flag bits 1-31 are reserved and must be 0", e.name()));
    }
    let align = kind.map_or(SECTION_ALIGN, SectionKind::align);
    match offset.checked_add(size) {
        Some(end) if offset.is_multiple_of(align) && end <= len => e.end = end,
        _ => {
            return fail(
                8,
                format!(
                    "section `{}` at {offset} (size {size}) is not {align}-byte aligned or runs past the file",
                    e.name()
                ),
            )
        }
    }
    if let Some(k) = kind.filter(|k| !size.is_multiple_of(k.entry_bytes() as u64)) {
        return fail(
            16,
            format!("section `{}`: size {size} is not a multiple of its {}-byte entries", k.name(), k.entry_bytes()),
        );
    }
    Ok(e)
}

/// Checks that the byte ranges in use (header, table, sections) do not
/// overlap and that every byte between and after them is zero (R8.26).
fn check_layout(b: &[u8], ranges: &mut [Range]) -> Result<(), Diagnostic> {
    ranges.sort_unstable();
    let mut covered = 0u64;
    for &(start, end) in ranges.iter() {
        if start < covered {
            return Err(Locus::Byte(start).diag(
                codes::E806,
                format_args!("the bytes at {start} belong to two parts of the file (header, table, sections)"),
            ));
        }
        check_zero(b, covered, start)?;
        covered = end;
    }
    check_zero(b, covered, b.len() as u64)
}

/// Checks that the padding `[from, to)` is zero (spec R8.26).
fn check_zero(b: &[u8], from: u64, to: u64) -> Result<(), Diagnostic> {
    let (lo, hi) = (usize::try_from(from).unwrap_or(usize::MAX), usize::try_from(to).unwrap_or(usize::MAX));
    match b.get(lo..hi).and_then(|gap| gap.iter().position(|&x| x != 0)) {
        Some(i) => Err(Locus::Byte(from + i as u64).diag(codes::E806, "padding between sections must be zero")),
        None => Ok(()),
    }
}

/// Writes the 64-byte header of a file of `file_size` bytes with
/// `section_count` sections, the table at offset 64, and CRC 0 (the
/// encoder fills it in last with [`set_crc`]).
pub(crate) fn write_header(out: &mut Vec<u8>, isa: Version, section_count: u32, file_size: u64) {
    out.extend_from_slice(&SIGNATURE);
    out.extend_from_slice(&u16::from(CONTAINER_VERSION.major).to_le_bytes());
    out.extend_from_slice(&u16::from(CONTAINER_VERSION.minor).to_le_bytes());
    out.extend_from_slice(&[isa.major, isa.minor]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&section_count.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&(HEADER_BYTES as u64).to_le_bytes());
    out.extend_from_slice(&[0; HEADER_BYTES - at::RESERVED]);
}

/// Writes one section-table entry.
pub(crate) fn write_section_entry(out: &mut Vec<u8>, kind: SectionKind, offset: u64, size: u64) {
    out.extend_from_slice(&kind.tag());
    out.extend_from_slice(&u32::from(kind.required()).to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
}

/// Stores the CRC-32 of the finished file in its header.
pub(crate) fn set_crc(file: &mut [u8]) {
    let crc = crc32_with_hole(file, at::CRC32);
    if let Some(field) = file.get_mut(at::CRC32..at::CRC32 + 4) {
        field.copy_from_slice(&crc.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(SectionKind::from_tag(*b"STRS"), Some(SectionKind::Strs));
        assert_eq!(SectionKind::from_tag(*b"PROG"), None);
        assert!(SectionKind::Lits.required() && !SectionKind::Hint.required());
        assert_eq!(SectionKind::Code.align(), 16);
        for (i, k) in SectionKind::ALL.into_iter().enumerate() {
            assert_eq!(k.index(), i);
            assert_eq!(k.tag(), *k.name().as_bytes().first_chunk::<4>().unwrap());
        }
    }

    #[test]
    fn frame_checks_in_order() {
        let mut h = Vec::new();
        write_header(&mut h, ISA_VERSION, 3, 64);
        let code = |b: &[u8]| read_frame(b, None).err().map(|d| (d.code(), d.help().unwrap_or("").to_string()));
        assert_eq!(code(&h[..63]).map(|c| c.0), Some(codes::E804), "length before signature (R8.36)");
        assert_eq!(read_frame(&h, Some(63)).err().map(|d| d.code()), Some(codes::E804), "size limit");
        // A big-endian writer's signature, swapped in 32-bit units.
        let mut swapped = h.clone();
        swapped[..8].copy_from_slice(b"IBX\x89\x1a\n\rN");
        let (c, help) = code(&swapped).unwrap();
        assert_eq!(c, codes::E801);
        assert!(help.contains("big-endian"), "{help}");
        let mut text = h.clone();
        text[..8].copy_from_slice(b".ximx 1.");
        assert!(!code(&text).unwrap().1.contains("big-endian"));
        // A valid header with no table: the CRC is checked before the table.
        assert_eq!(code(&h).map(|c| c.0), Some(codes::E805));
        set_crc(&mut h);
        assert_eq!(code(&h).map(|c| c.0), Some(codes::E806));
    }

    #[test]
    fn header_layout() {
        let mut h = Vec::new();
        write_header(&mut h, ISA_VERSION, 3, 4096);
        assert_eq!(h.len(), HEADER_BYTES);
        assert_eq!(&h[..8], b"\x89XBIN\r\n\x1a");
        assert_eq!((u16_at(&h, 8), u16_at(&h, 10), h[12], h[13]), (1, 0, 0, 1));
        assert_eq!((u32_at(&h, 16), u64_at(&h, 24), u64_at(&h, 32)), (3, 4096, 64));
        assert!(byte_swapped_signature(b"BX\x89\x1a\n\rNI") || byte_swapped_signature(b"IBX\x89\x1a\n\rN"));
        assert!(!byte_swapped_signature(&SIGNATURE));
        let mut e = Vec::new();
        write_section_entry(&mut e, SectionKind::Syms, 128, 16);
        assert_eq!(e.len(), SECTION_ENTRY_BYTES);
        assert_eq!((&e[..4], u32_at(&e, 4)), (&b"SYMS"[..], 0));
    }
}
