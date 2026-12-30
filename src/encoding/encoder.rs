// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The encoder: an IR module to its canonical `.xbin` file (spec sections
//! 8.6, 8.8.7 and 8.9.3).
//!
//! The file is canonical (R8.32): the section table at offset 64, sections
//! in the order `STRS`, `KERN`, `CODE`, `LITS`, `PRMS`, `XOPS`, `SYMS`,
//! `LINE`, `HINT` with the empty optional ones left out, each at the next
//! aligned offset; strings deduplicated in first-use order (all kernel
//! names, then per kernel its extension-unit names and its label names);
//! kernels in module order with contiguous ranges. Every word is canonical
//! (R8.21), so `encode(decode(b)) = b` for every canonical file `b`.
//!
//! Encoding is linear in the module's size. A module container 1.0 cannot
//! hold is refused with E817 (R8.34, R8.38).

use super::container::{set_crc, write_header, write_section_entry, SectionKind};
use super::instr::{encode_instr, Refusal};
use super::kernel_table::{write_entry, EntryFields};
use super::limits::{HEADER_BYTES, SECTION_ENTRY_BYTES};
use super::side_tables::{write_hints, write_labels, write_lines};
use crate::diag::{codes, short, Diagnostic};
use crate::error::{Error, Result};
use crate::ir::{Kernel, Module};
use crate::tables::field_codes::{param_kind_code, progress_code};
use crate::ISA_VERSION;
use std::collections::HashMap;

/// The string table being built: deduplicated, in first-use order.
struct StringTable<'m> {
    bytes: Vec<u8>,
    offsets: HashMap<&'m str, u32>,
}

impl<'m> StringTable<'m> {
    fn new() -> StringTable<'m> {
        // Byte 0 is the NUL of the empty string (spec section 8.8.4).
        StringTable { bytes: vec![0], offsets: HashMap::new() }
    }

    /// The offset of `s`, added if new.
    fn offset(&mut self, s: &'m str) -> Result<u32> {
        if let Some(&off) = self.offsets.get(s) {
            return Ok(off);
        }
        let off = u32::try_from(self.bytes.len()).map_err(|_| {
            Diagnostic::error(codes::E817, "the module's names exceed the 4 GiB a string offset reaches")
        })?;
        self.bytes.extend_from_slice(s.as_bytes());
        self.bytes.push(0);
        self.offsets.insert(s, off);
        Ok(off)
    }

    /// The offset of a string already added.
    fn get(&self, s: &str) -> u32 {
        self.offsets.get(s).copied().unwrap_or(0)
    }
}

/// The contents of every section, before layout.
#[derive(Default)]
struct Sections {
    bytes: [Vec<u8>; 9],
}

impl Sections {
    fn of(&mut self, kind: SectionKind) -> &mut Vec<u8> {
        &mut self.bytes[kind.index()]
    }

    /// The number of entries of `kind` written so far, as a `u32` range
    /// bound.
    fn count(&self, kind: SectionKind) -> Result<u32> {
        u32::try_from(self.bytes[kind.index()].len() / kind.entry_bytes()).map_err(|_| {
            Diagnostic::error(codes::E817, format!("the module needs more than 2^32 `{}` entries", kind.name())).into()
        })
    }
}

/// Converts `n` to `u32`, which every count of a valid module fits.
fn small(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Encodes `m` as its canonical `.xbin` file.
///
/// # Errors
///
/// E817 if `m` has programs, roles or channels, or a kernel needs more than
/// 255 distinct pool literals.
pub(crate) fn encode_module(m: &Module) -> Result<Vec<u8>> {
    if let Some(p) = m.programs().first() {
        return Err(Diagnostic::error(
            codes::E817,
            format!(
                "`.program {}`: programs, roles and channels are not encodable in container 1.0 (spec R8.34); \
                 keep the module as `.ximx` text",
                short(&p.name)
            ),
        )
        .into());
    }
    let v = m.version();
    if !ISA_VERSION.reads(v) {
        return Err(Diagnostic::error(
            codes::E817,
            format!("the module is OpenXIMX {v}; this encoder writes OpenXIMX {ISA_VERSION}"),
        )
        .into());
    }
    let mut strings = StringTable::new();
    for k in m.kernels() {
        strings.offset(k.name())?;
    }
    let mut s = Sections::default();
    let mut pool = Vec::new();
    for k in m.kernels() {
        for unit in k.xop_units() {
            strings.offset(unit)?;
        }
        for l in k.labels() {
            strings.offset(&l.name)?;
        }
        encode_kernel(k, &strings, &mut s, &mut pool)?;
    }
    *s.of(SectionKind::Strs) = strings.bytes;
    Ok(layout(m, &s))
}

/// Appends kernel `k` to every section: its words, pool, parameter kinds,
/// extension-unit names, labels, lines, hints and kernel-table entry.
fn encode_kernel(k: &Kernel, strings: &StringTable<'_>, s: &mut Sections, pool: &mut Vec<u32>) -> Result<()> {
    if let Some(c) = k.channels().first() {
        return Err(refused(
            k,
            None,
            format_args!("uses channel `{}`; channels are not encodable in container 1.0", short(c)),
        ));
    }
    let first = [
        s.count(SectionKind::Code)?,
        s.count(SectionKind::Lits)?,
        s.count(SectionKind::Syms)?,
        s.count(SectionKind::Prms)?,
        s.count(SectionKind::Xops)?,
        s.count(SectionKind::Line)?,
        s.count(SectionKind::Hint)?,
    ];
    pool.clear();
    let code = s.of(SectionKind::Code);
    code.reserve(k.instrs().len() * 16);
    for (pc, instr) in k.instrs().iter().enumerate() {
        let w = encode_instr(instr, small(pc), k.xop_units().len(), pool).map_err(|r| refusal(k, pc, r))?;
        code.extend_from_slice(&w.to_le_bytes());
    }
    let lits = s.of(SectionKind::Lits);
    for v in pool.iter() {
        lits.extend_from_slice(&v.to_le_bytes());
    }
    let params = k.meta().params.as_deref().unwrap_or(&[]);
    let prms = s.of(SectionKind::Prms);
    for &p in params {
        prms.extend_from_slice(&u32::from(param_kind_code(p)).to_le_bytes());
    }
    let xops = s.of(SectionKind::Xops);
    for u in k.xop_units() {
        xops.extend_from_slice(&strings.get(u).to_le_bytes());
    }
    write_labels(s.of(SectionKind::Syms), k, |n| strings.get(n));
    let lines = write_lines(s.of(SectionKind::Line), k);
    write_hints(s.of(SectionKind::Hint), k);
    let counts = [
        small(k.instrs().len()),
        small(pool.len()),
        small(k.labels().len()),
        small(params.len()),
        small(k.xop_units().len()),
        small(lines),
        small(k.hints().len()),
    ];
    let ranges = std::array::from_fn(|i| (first[i], counts[i]));
    let meta = k.meta();
    let entry = EntryFields {
        name: strings.get(k.name()),
        ranges,
        fields: [
            meta.regs.map_or(0, |r| u32::from(r.get())),
            meta.local_bytes,
            u32::from(meta.models.bits()),
            progress_code(meta.progress),
        ],
    };
    write_entry(s.of(SectionKind::Kern), &entry);
    Ok(())
}

/// The E817 diagnostic for a refused instruction.
fn refusal(k: &Kernel, pc: usize, r: Refusal) -> Error {
    let mn = k.instrs().get(pc).map_or("?", |i| i.opcode().mnemonic());
    match r {
        Refusal::Channel => refused(
            k,
            Some(pc),
            format_args!(
                "`{mn}` is a channel instruction; programs, roles and channels are not encodable in container 1.0"
            ),
        ),
        Refusal::ProgramSreg(sreg) => refused(
            k,
            Some(pc),
            format_args!("`{mn}` reads the program special register `{sreg}`, which container 1.0 cannot encode"),
        ),
        Refusal::PoolFull => refused(
            k,
            Some(pc),
            format_args!("`{mn}` needs a 256th distinct pool literal; container 1.0 holds 255 per kernel (spec R8.38)"),
        ),
        Refusal::XopUnit(u) => refused(
            k,
            Some(pc),
            format_args!("`{mn}` names extension unit {u}, but the kernel names {} units", k.xop_units().len()),
        ),
    }
}

/// An E817 error naming kernel `k` and, if given, the PC.
fn refused(k: &Kernel, pc: Option<usize>, what: std::fmt::Arguments<'_>) -> Error {
    let at = pc.map_or_else(String::new, |pc| format!(", pc {pc}"));
    Diagnostic::error(codes::E817, format!("kernel `{}`{at}: {what}", short(k.name()))).into()
}

/// Rounds `n` up to a multiple of `align`.
const fn align_up(n: u64, align: u64) -> u64 {
    n.div_ceil(align) * align
}

/// Lays the sections out canonically and writes the file (spec R8.32).
fn layout(m: &Module, s: &Sections) -> Vec<u8> {
    let present: Vec<SectionKind> =
        SectionKind::ALL.into_iter().filter(|k| k.mandatory() || !s.bytes[k.index()].is_empty()).collect();
    let mut offsets = Vec::with_capacity(present.len());
    let mut end = (HEADER_BYTES + present.len() * SECTION_ENTRY_BYTES) as u64;
    for k in &present {
        let at = align_up(end, k.align());
        offsets.push(at);
        end = at + s.bytes[k.index()].len() as u64;
    }
    let mut out = Vec::with_capacity(usize::try_from(end).unwrap_or(0));
    write_header(&mut out, m.version(), small(present.len()), end);
    for (k, &at) in present.iter().zip(&offsets) {
        write_section_entry(&mut out, *k, at, s.bytes[k.index()].len() as u64);
    }
    for (k, &at) in present.iter().zip(&offsets) {
        out.resize(usize::try_from(at).unwrap_or(out.len()), 0);
        out.extend_from_slice(&s.bytes[k.index()]);
    }
    set_crc(&mut out);
    out
}
