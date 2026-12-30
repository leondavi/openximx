// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The kernel table and the string table (spec sections 8.8.4 and 8.8.5):
//! reading and checking the 96-byte kernel entries and the strings they
//! name (step 7 of spec R8.36, E808 and E809), and writing them.
//!
//! **Bounded work (spec R8.37).** Every range is checked against its
//! section's size before anything is allocated. The further bounds of R8.29,
//! R8.30 and R8.37 keep a hostile file from costing more than O(`file_size`)
//! (each is E808):
//!
//! - the ranges of all kernels into each section hold at most as many
//!   entries as the section (R8.29; overlapping ranges would make each
//!   entry be decoded once per kernel);
//! - the names copied out of `STRS` total at most
//!   [`NAME_BYTES_PER_FILE_BYTE`] bytes per byte of file (a long string
//!   referenced by many symbols would be copied once per reference), and an
//!   extension-unit name is at most 16 bytes (R8.30).
//!
//! A canonical file never comes near these bounds.

use super::container::{u32_at, Frame, SectionKind};
use super::fault::Locus;
use super::limits::{
    KERNEL_ENTRY_BYTES, MAX_INSTRS, MAX_KERNELS, MAX_POOL, MAX_UNIT_NAME, MAX_XOPS, NAME_BYTES_PER_FILE_BYTE,
};
use crate::diag::{codes, Diagnostic};
use crate::ir::validate::valid_identifier;
use crate::ir::ParamKind;
use crate::tables::field_codes::MODEL_BITS;

/// A range of entries of one section: `first`, `count`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Range {
    /// The first entry.
    pub(crate) first: usize,
    /// The number of entries.
    pub(crate) count: usize,
}

impl Range {
    /// The range's entries of `section`, whose entries are `entry` bytes.
    /// The range was checked against the section, so the slice exists; an
    /// unchecked range gives an empty slice.
    pub(crate) fn bytes(self, section: &[u8], entry: usize) -> &[u8] {
        section.get(self.first * entry..(self.first + self.count) * entry).unwrap_or(&[])
    }
}

/// One checked kernel-table entry (spec section 8.8.5).
#[derive(Clone, Copy, Debug)]
pub(crate) struct KernelEntry<'a> {
    /// The kernel's name.
    pub(crate) name: &'a str,
    /// Its instruction words in `CODE`.
    pub(crate) code: Range,
    /// Its literal pool in `LITS`.
    pub(crate) lits: Range,
    /// Its labels in `SYMS`.
    pub(crate) syms: Range,
    /// Its parameter kinds in `PRMS`.
    pub(crate) params: Range,
    /// Its extension-unit names in `XOPS`.
    pub(crate) xops: Range,
    /// Its source lines in `LINE`.
    pub(crate) lines: Range,
    /// Its hints in `HINT`.
    pub(crate) hints: Range,
    /// `regs_used`: the `.reg` value, 0 for none.
    pub(crate) regs: u32,
    /// `local_bytes`: the `.local` value.
    pub(crate) local_bytes: u32,
    /// `models`: the `.model` set.
    pub(crate) models: u32,
    /// `progress`: 0 none, 1 `.progress sg`.
    pub(crate) progress: u32,
}

/// Field offsets of a kernel-table entry (spec section 8.8.5; the
/// generated table there reads them).
pub(crate) mod at {
    pub(crate) const NAME: usize = 0;
    pub(crate) const FLAGS: usize = 4;
    pub(crate) const CODE: usize = 8;
    pub(crate) const LITS: usize = 16;
    pub(crate) const SYMS: usize = 24;
    pub(crate) const PRMS: usize = 32;
    pub(crate) const XOPS: usize = 40;
    pub(crate) const LINE: usize = 48;
    pub(crate) const HINT: usize = 56;
    pub(crate) const REGS: usize = 64;
    pub(crate) const LOCAL: usize = 68;
    pub(crate) const MODELS: usize = 72;
    pub(crate) const PROGRESS: usize = 76;
    pub(crate) const RESERVED: usize = 80;
}

/// The string table, with the decoder's budget of name bytes.
#[derive(Debug)]
pub(crate) struct Strings<'a> {
    bytes: &'a [u8],
    budget: u64,
}

impl<'a> Strings<'a> {
    /// The strings of `frame`, with a budget for a file of `file_len` bytes.
    ///
    /// # Errors
    ///
    /// E809 if `STRS` does not start with the NUL of the empty string.
    pub(crate) fn new(frame: &Frame<'a>, file_len: u64) -> Result<Strings<'a>, Diagnostic> {
        let bytes = frame.section(SectionKind::Strs);
        if bytes.first() != Some(&0) {
            return Err(Locus::Byte(frame.offset(SectionKind::Strs))
                .diag(codes::E809, "`STRS` must start with a NUL byte, the empty string at offset 0"));
        }
        Ok(Strings { bytes, budget: file_len.saturating_mul(NAME_BYTES_PER_FILE_BYTE) })
    }

    /// The string at offset `off`, charged to the budget.
    ///
    /// # Errors
    ///
    /// E809 if `off` is outside `STRS`, the string has no NUL inside it or
    /// is not UTF-8; E808 if the budget is spent.
    pub(crate) fn read(&mut self, off: u32, at: &Locus<'_>) -> Result<&'a str, Diagnostic> {
        self.read_bounded(off, usize::MAX, at)
    }

    /// The string at offset `off`, at most `max` bytes long, charged to the
    /// budget. The scan stops after `max + 1` bytes, so a long string costs
    /// no more than a short one.
    ///
    /// # Errors
    ///
    /// As [`Strings::read`], and E808 for a string longer than `max`.
    pub(crate) fn read_bounded(&mut self, off: u32, max: usize, at: &Locus<'_>) -> Result<&'a str, Diagnostic> {
        let start = usize::try_from(off).unwrap_or(usize::MAX);
        let Some(tail) = self.bytes.get(start..).filter(|t| !t.is_empty()) else {
            return Err(at.diag(codes::E809, format_args!("string offset {off} is outside `STRS`")));
        };
        // Scan no further than the budget and `max` allow, so a hostile
        // file costs no more time than it may cost memory.
        let budget = usize::try_from(self.budget).unwrap_or(usize::MAX);
        let limit = budget.min(max).saturating_add(1).min(tail.len());
        let Some(len) = tail[..limit].iter().position(|&c| c == 0) else {
            return Err(if limit == tail.len() {
                at.diag(codes::E809, format_args!("the string at offset {off} has no terminating NUL in `STRS`"))
            } else if max < budget {
                at.diag(codes::E808, format_args!("the string at offset {off} is longer than {max} bytes"))
            } else {
                at.diag(codes::E808, "the names copied out of `STRS` exceed the decoder's bound (R8.37)")
            });
        };
        self.budget = self.budget.saturating_sub(len as u64);
        std::str::from_utf8(&tail[..len])
            .map_err(|_| at.diag(codes::E809, format_args!("the string at offset {off} is not valid UTF-8")))
    }

    /// The string at offset `off` once [`Strings::read`] accepted it.
    pub(crate) fn get(&self, off: u32) -> &'a str {
        let tail = self.bytes.get(usize::try_from(off).unwrap_or(usize::MAX)..).unwrap_or(&[]);
        let len = tail.iter().position(|&c| c == 0).unwrap_or(0);
        std::str::from_utf8(&tail[..len]).unwrap_or("")
    }
}

/// The number of entries of `kind` in `frame`.
fn entries(frame: &Frame<'_>, kind: SectionKind) -> usize {
    frame.section(kind).len() / kind.entry_bytes()
}

/// Step 7: reads and checks every kernel entry, its name, parameter kinds,
/// extension-unit names and symbol names.
///
/// # Errors
///
/// E808 and E809 at the first failing check.
pub(crate) fn read_kernel_table<'a>(
    frame: &Frame<'a>,
    strings: &mut Strings<'a>,
) -> Result<Vec<KernelEntry<'a>>, Diagnostic> {
    let kern = frame.section(SectionKind::Kern);
    let n = kern.len() / KERNEL_ENTRY_BYTES;
    if n > MAX_KERNELS {
        return Err(Locus::Byte(frame.offset(SectionKind::Kern))
            .diag(codes::E808, format_args!("the file has {n} kernels; at most {MAX_KERNELS} are allowed")));
    }
    let mut out = Vec::with_capacity(n);
    let mut totals = [0usize; 7];
    for (index, raw) in kern.chunks_exact(KERNEL_ENTRY_BYTES).enumerate() {
        let entry = read_entry(frame, strings, index, raw)?;
        for (t, c) in totals.iter_mut().zip([
            entry.code,
            entry.lits,
            entry.syms,
            entry.params,
            entry.xops,
            entry.lines,
            entry.hints,
        ]) {
            *t = t.saturating_add(c.count);
        }
        out.push(entry);
    }
    let bounded = [
        SectionKind::Code,
        SectionKind::Lits,
        SectionKind::Syms,
        SectionKind::Prms,
        SectionKind::Xops,
        SectionKind::Line,
        SectionKind::Hint,
    ];
    for (total, kind) in totals.into_iter().zip(bounded) {
        if total > entries(frame, kind) {
            return Err(Locus::Byte(frame.offset(SectionKind::Kern)).diag(
                codes::E808,
                format_args!(
                    "the kernels' ranges into `{}` hold {total} entries but the section has {} (ranges overlap)",
                    kind.name(),
                    entries(frame, kind)
                ),
            ));
        }
    }
    let mut names: Vec<(&str, usize)> = out.iter().enumerate().map(|(i, k)| (k.name, i)).collect();
    names.sort_unstable();
    if let Some(w) = names.windows(2).find(|w| w[0].0 == w[1].0) {
        return Err(Locus::Kernel { index: w[1].1, name: Some(w[1].0) }
            .diag(codes::E808, "the kernel name is not unique in the file"));
    }
    Ok(out)
}

/// Reads and checks one kernel entry (spec R8.29) and the strings it names.
fn read_entry<'a>(
    frame: &Frame<'a>,
    strings: &mut Strings<'a>,
    index: usize,
    raw: &[u8],
) -> Result<KernelEntry<'a>, Diagnostic> {
    let here = Locus::Kernel { index, name: None };
    let e808 = |what: String| Err(here.diag(codes::E808, what));
    let field = |at: usize| u32_at(raw, at);
    if field(at::FLAGS) != 0 || raw[at::RESERVED..].iter().any(|&b| b != 0) {
        return e808("the entry's `flags` and reserved bytes 80-95 must be 0".into());
    }
    let range = |at: usize, kind: SectionKind| -> Result<Range, Diagnostic> {
        let (first, count) = (field(at), field(at + 4));
        let fits = u64::from(first) + u64::from(count) <= entries(frame, kind) as u64;
        if (count == 0 && first != 0) || !fits {
            return Err(here.diag(
                codes::E808,
                format_args!(
                    "range {first}+{count} into `{}` is outside the section or empty with first != 0",
                    kind.name()
                ),
            ));
        }
        Ok(Range { first: first as usize, count: count as usize })
    };
    let code = range(at::CODE, SectionKind::Code)?;
    let lits = range(at::LITS, SectionKind::Lits)?;
    let syms = range(at::SYMS, SectionKind::Syms)?;
    let params = range(at::PRMS, SectionKind::Prms)?;
    let xops = range(at::XOPS, SectionKind::Xops)?;
    let lines = range(at::LINE, SectionKind::Line)?;
    let hints = range(at::HINT, SectionKind::Hint)?;
    let (regs, models, progress) = (field(at::REGS), field(at::MODELS), field(at::PROGRESS));
    if code.count == 0 || code.count > MAX_INSTRS {
        return e808(format!("`code_count` is {}; a kernel has 1 to 2^24 instructions", code.count));
    }
    if lits.count > MAX_POOL || xops.count > MAX_XOPS {
        return e808(format!(
            "`lit_count` {} or `xop_count` {} is above its limit ({MAX_POOL}, {MAX_XOPS})",
            lits.count, xops.count
        ));
    }
    if regs > 255 || models & !MODEL_BITS != 0 || progress > 1 {
        return e808(format!(
            "`regs_used` {regs}, `models` {models:#x} or `progress` {progress} holds a reserved value"
        ));
    }
    let name = strings.read(field(at::NAME), &here)?;
    let here = Locus::Kernel { index, name: Some(name) };
    if !valid_identifier(name) {
        return Err(here.diag(codes::E808, "a kernel name is an identifier `[A-Za-z_][A-Za-z0-9_]*`"));
    }
    let prms = params.bytes(frame.section(SectionKind::Prms), 4);
    for (i, raw) in prms.chunks_exact(4).enumerate() {
        let code = u32_at(raw, 0);
        if param_kind(code).is_none() {
            return Err(here.diag(codes::E808, format_args!("parameter {i} has the reserved kind code {code}")));
        }
    }
    // Unit names are at most 16 bytes (rule V-19), so the scan of each is
    // bounded and the duplicate check compares short strings: O(128^2 * 16).
    let xop_bytes = xops.bytes(frame.section(SectionKind::Xops), 4);
    let mut names = [""; MAX_XOPS];
    for i in 0..xops.count {
        let name = strings.read_bounded(u32_at(xop_bytes, 4 * i), MAX_UNIT_NAME, &here)?;
        if names[..i].contains(&name) {
            return Err(here.diag(codes::E808, format_args!("extension unit `{name}` is named twice")));
        }
        names[i] = name;
    }
    let sym_bytes = syms.bytes(frame.section(SectionKind::Syms), 8);
    for i in 0..syms.count {
        strings.read(u32_at(sym_bytes, 8 * i), &here)?;
    }
    Ok(KernelEntry {
        name,
        code,
        lits,
        syms,
        params,
        xops,
        lines,
        hints,
        regs,
        local_bytes: field(at::LOCAL),
        models,
        progress,
    })
}

/// The parameter kind of `PRMS` code `code` (spec section 8.8.4).
pub(crate) fn param_kind(code: u32) -> Option<ParamKind> {
    ParamKind::ALL.get(usize::try_from(code).ok()?).copied()
}

/// The ranges and fields of one kernel-table entry, as the encoder writes
/// it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct EntryFields {
    /// The name's offset in `STRS`.
    pub(crate) name: u32,
    /// The ranges, in the entry's order: `CODE`, `LITS`, `SYMS`, `PRMS`,
    /// `XOPS`, `LINE`, `HINT`, each `(first, count)`.
    pub(crate) ranges: [(u32, u32); 7],
    /// `regs_used`, `local_bytes`, `models`, `progress`.
    pub(crate) fields: [u32; 4],
}

/// Writes one 96-byte kernel entry.
pub(crate) fn write_entry(out: &mut Vec<u8>, e: &EntryFields) {
    out.extend_from_slice(&e.name.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for (first, count) in e.ranges {
        // An empty range has first = 0 (spec R8.29).
        let first = if count == 0 { 0 } else { first };
        out.extend_from_slice(&first.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
    }
    for f in e.fields {
        out.extend_from_slice(&f.to_le_bytes());
    }
    out.extend_from_slice(&[0; KERNEL_ENTRY_BYTES - at::RESERVED]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_layout() {
        let e = EntryFields {
            name: 1,
            ranges: [(2, 3), (9, 0), (0, 0), (0, 0), (0, 0), (0, 0), (0, 0)],
            fields: [4, 5, 6, 1],
        };
        let mut out = Vec::new();
        write_entry(&mut out, &e);
        assert_eq!(out.len(), KERNEL_ENTRY_BYTES);
        assert_eq!((u32_at(&out, at::NAME), u32_at(&out, at::CODE), u32_at(&out, at::CODE + 4)), (1, 2, 3));
        assert_eq!(u32_at(&out, at::LITS), 0, "an empty range is written with first = 0");
        assert_eq!(
            (u32_at(&out, at::REGS), u32_at(&out, at::LOCAL), u32_at(&out, at::MODELS), u32_at(&out, at::PROGRESS)),
            (4, 5, 6, 1)
        );
        assert_eq!(param_kind(3), Some(ParamKind::Float));
        assert_eq!(param_kind(4), None);
    }
}
