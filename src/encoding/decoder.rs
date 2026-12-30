// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The decoder: a `.xbin` file to an IR module, in the validation order of
//! spec R8.36.
//!
//! | Step | What | Codes | Where |
//! |---|---|---|---|
//! | 1-6 | length, signature, versions, file size, CRC, section table | E801-E807 | `container::read_frame` |
//! | 7 | kernel table, names, strings | E808, E809 | `kernel_table::read_kernel_table` |
//! | 8 | every word of every kernel, stage A | E810-E813, E816 | `instr::decode_word` |
//! | 9 | per kernel: branch targets; pool and extension references; pool order; labels, lines, hints | E815, E814, E816, E808 | here, `side_tables` |
//! | 10 | per kernel: stage B, the IR validator shared with text | E2xx-E5xx | `Instr` and `Kernel` builders |
//!
//! Every step finishes for the whole file before the next begins, so the
//! first failure in this order is the one reported (R8.22, R8.36).
//!
//! **Cost (R8.37).** Time and memory are O(`file_size`): every count is
//! checked against its section before anything is allocated, and decoding
//! a word allocates nothing (a pool of at most 255 literals lives in a
//! stack array). Step 8 keeps only the 24 bytes per word that step 9 reads
//! (targets, references, whether it is a `bra`), and step 10 runs stage A
//! again, which is pure and O(1) per word, rather than keep a decoded copy
//! of every word: peak memory is the decoded module plus about 1.5 bytes
//! per byte of `CODE`. Stage B reports at most
//! `ir::validate::kernel::MAX_VIOLATIONS` instruction violations, so a file whose
//! every word breaks a V-rule costs no more.
//!
use super::container::{read_frame, u32_at, Frame, SectionKind};
use super::fault::Locus;
use super::instr::{decode_word, with_target, Decoded};
use super::kernel_table::{param_kind, read_kernel_table, KernelEntry, Strings};
use super::limits::{INLINE_LITERAL, MAX_POOL, WORD_BYTES};
use super::side_tables::{read_hints, read_labels, read_lines};
use super::word::Word;
use super::DecodeOptions;
use crate::diag::{codes, Diagnostic};
use crate::error::{Error, Result};
use crate::ids::Pc;
use crate::ir::{Hint, Kernel, KernelMeta, ModelSet, Module, Opcode, Progress, Site};
use std::num::NonZeroU8;

/// What step 9 reads for one kernel, kept for step 10.
struct SideTables<'a> {
    labels: Vec<(&'a str, Pc)>,
    lines: Vec<u32>,
    hints: Vec<(Pc, Hint)>,
}

/// The words of one kernel, decoded on demand: stage A is pure and O(1) per
/// word, so step 10 runs it again instead of every decoded word being kept
/// alive from step 8.
struct KernelCode<'a, 'f> {
    frame: &'a Frame<'f>,
    e: &'a KernelEntry<'f>,
    pool: [u32; MAX_POOL],
}

impl<'a, 'f> KernelCode<'a, 'f> {
    fn new(frame: &'a Frame<'f>, e: &'a KernelEntry<'f>) -> KernelCode<'a, 'f> {
        let raw = e.lits.bytes(frame.section(SectionKind::Lits), 4);
        let mut pool = [0u32; MAX_POOL];
        for (slot, chunk) in pool.iter_mut().zip(raw.chunks_exact(4)) {
            *slot = u32_at(chunk, 0);
        }
        KernelCode { frame, e, pool }
    }

    /// The kernel's literal pool.
    fn pool(&self) -> &[u32] {
        &self.pool[..self.e.lits.count.min(MAX_POOL)]
    }

    /// The number of instructions.
    fn len(&self) -> usize {
        self.e.code.count
    }

    /// Where instruction `pc` is, for diagnostics.
    fn at(&self, pc: usize) -> Locus<'f> {
        let offset = self.frame.offset(SectionKind::Code) + ((self.e.code.first + pc) * WORD_BYTES) as u64;
        Locus::Instr { kernel: self.e.name, pc: u32::try_from(pc).unwrap_or(u32::MAX), offset }
    }

    /// Stage A on instruction `pc` (spec section 8.9.2).
    fn decode(&self, pc: usize) -> Result<Decoded> {
        let code = self.e.code.bytes(self.frame.section(SectionKind::Code), WORD_BYTES);
        let raw = code.get(pc * WORD_BYTES..).and_then(|r| r.first_chunk()).unwrap_or(&[0; WORD_BYTES]);
        let pc32 = u32::try_from(pc).unwrap_or(u32::MAX);
        decode_word(Word::from_le_bytes(raw), pc32, self.pool()).map_err(|f| f.diagnostic(&self.at(pc)).into())
    }
}

/// Decodes a `.xbin` file (spec R8.36). Each step finishes for every
/// kernel before the next begins.
///
/// # Errors
///
/// The first failure in the order of R8.36; stage B may report several
/// violations of one kernel.
pub(crate) fn decode_module(bytes: &[u8], options: DecodeOptions) -> Result<Module> {
    let frame = read_frame(bytes, options.max_file_size_limit())?;
    let mut strings = Strings::new(&frame, bytes.len() as u64)?;
    let entries = read_kernel_table(&frame, &mut strings)?;
    // Step 8: stage A on every word of every kernel, keeping only what
    // step 9 reads (at most one entry per word of `CODE`: the kernels'
    // counts are bounded by it).
    let mut pending = Vec::with_capacity(entries.iter().map(|e| e.code.count).sum());
    for e in &entries {
        let code = KernelCode::new(&frame, e);
        for pc in 0..code.len() {
            pending.push(Pending::of(&code.decode(pc)?));
        }
    }
    // Step 9.
    let mut side = Vec::with_capacity(entries.len());
    let mut rest = pending.as_slice();
    for (index, e) in entries.iter().enumerate() {
        let (mine, tail) = rest.split_at(e.code.count.min(rest.len()));
        rest = tail;
        side.push(step_9(&KernelCode::new(&frame, e), mine, &strings, index)?);
    }
    drop(pending);
    // Step 10.
    let mut module = Module::new(frame.isa);
    for (index, (e, side)) in entries.iter().zip(side).enumerate() {
        let kernel = stage_b(&KernelCode::new(&frame, e), &strings, index, side)?;
        module
            .push_kernel(kernel)
            .map_err(|d| Locus::Kernel { index, name: Some(e.name) }.diag(d.code(), d.message()))?;
    }
    if options.canonical_check() {
        check_canonical(bytes, &module)?;
    }
    Ok(module)
}

/// What step 9 needs of a decoded word: 24 bytes instead of the whole
/// instruction, so the words need not be kept.
#[derive(Clone, Copy, Debug)]
struct Pending {
    target: Option<i64>,
    pool_refs: [u8; 5],
    unit: Option<u8>,
    is_bra: bool,
}

impl Pending {
    fn of(d: &Decoded) -> Pending {
        Pending {
            target: d.target,
            pool_refs: d.pool_refs,
            unit: d.unit,
            is_bra: d.builder.peek().opcode() == Opcode::Bra,
        }
    }
}

/// Step 9 for one kernel: branch targets (E815); pool and extension-unit
/// references (E814); the pool's first-use order and distinct values
/// (E816); then the units' first-use order, labels, lines and hints (E808).
fn step_9<'f>(
    code: &KernelCode<'_, 'f>,
    pending: &[Pending],
    strings: &Strings<'f>,
    index: usize,
) -> Result<SideTables<'f>> {
    let e = code.e;
    let frame = code.frame;
    let here = Locus::Kernel { index, name: Some(e.name) };
    let n = code.len();
    for (pc, d) in pending.iter().enumerate() {
        if let Some(t) = d.target.filter(|&t| usize::try_from(t).is_ok_and(|t| t >= n) || t < 0) {
            return Err(code
                .at(pc)
                .diag(codes::E815, format_args!("the branch target {t} is outside the kernel's {n} instructions"))
                .into());
        }
    }
    let pool = code.pool();
    let (mut next_lit, mut next_unit) = (0, 0);
    let mut unit_order: Option<(usize, u8)> = None;
    for (pc, d) in pending.iter().enumerate() {
        if let Some(u) = d.unit {
            if usize::from(u) >= e.xops.count {
                return Err(code
                    .at(pc)
                    .diag(codes::E814, format_args!("extension unit {u} is past the kernel's {} names", e.xops.count))
                    .into());
            }
            if usize::from(u) > next_unit && unit_order.is_none() {
                unit_order = Some((pc, u));
            }
            next_unit += usize::from(usize::from(u) == next_unit);
        }
        for (s, &r) in d.pool_refs.iter().enumerate() {
            if r == INLINE_LITERAL {
                continue;
            }
            let r = usize::from(r);
            if r >= pool.len() {
                return Err(code
                    .at(pc)
                    .diag(codes::E814, format_args!("slot {s} refers to pool entry {r}; the pool has {}", pool.len()))
                    .into());
            }
            if r > next_lit {
                return Err(code
                    .at(pc)
                    .diag(
                        codes::E816,
                        format_args!("pool entry {r} is used before entry {next_lit}: pools are in first-use order"),
                    )
                    .into());
            }
            next_lit += usize::from(r == next_lit);
        }
    }
    if next_lit < pool.len() {
        return Err(here.diag(codes::E816, format_args!("pool entry {next_lit} is never used")).into());
    }
    let mut sorted = [0u32; MAX_POOL];
    let sorted = &mut sorted[..pool.len()];
    sorted.copy_from_slice(pool);
    sorted.sort_unstable();
    if let Some(&[v, _]) = sorted.windows(2).find(|w| w[0] == w[1]) {
        return Err(here.diag(codes::E816, format_args!("the pool holds {v:#x} twice")).into());
    }
    // R8.30: units are first used in index order, and every unit is used.
    if let Some((pc, u)) = unit_order {
        return Err(code
            .at(pc)
            .diag(
                codes::E808,
                format_args!(
                    "extension unit {u} is used before unit {next_unit}: `XOPS` lists units in first-use order"
                ),
            )
            .into());
    }
    if next_unit < e.xops.count {
        return Err(here.diag(codes::E808, format_args!("extension unit {next_unit} is never used")).into());
    }
    let labels = read_labels(e.syms.bytes(frame.section(SectionKind::Syms), 8), strings, n, &here)?;
    let lines = read_lines(e.lines.bytes(frame.section(SectionKind::Line), 8), n, &here)?;
    let is_bra = |pc: usize| pending.get(pc).is_some_and(|d| d.is_bra);
    let hints = read_hints(e.hints.bytes(frame.section(SectionKind::Hint), 8), is_bra, &here)?;
    Ok(SideTables { labels, lines, hints })
}

/// Step 10 for one kernel: finishes the kernel through the IR builder,
/// whose validator is the text front end's (spec R8.24).
fn stage_b(code: &KernelCode<'_, '_>, strings: &Strings<'_>, index: usize, side: SideTables<'_>) -> Result<Kernel> {
    let (frame, e) = (code.frame, code.e);
    let xop_names = e.xops.bytes(frame.section(SectionKind::Xops), 4);
    let params = e.params.bytes(frame.section(SectionKind::Prms), 4);
    let meta = KernelMeta {
        regs: u8::try_from(e.regs).ok().and_then(NonZeroU8::new),
        local_bytes: e.local_bytes,
        params: (e.params.count > 0).then(|| params.chunks_exact(4).filter_map(|c| param_kind(u32_at(c, 0))).collect()),
        models: ModelSet::from_bits(u8::try_from(e.models).unwrap_or(0)),
        progress: if e.progress == 0 { Progress::Default } else { Progress::Sg },
    };
    let mut kb = Kernel::build(e.name).meta(meta);
    for c in xop_names.chunks_exact(4) {
        kb.xop_unit(strings.get(u32_at(c, 0)));
    }
    kb.reserve(code.len());
    // The instructions go in unchecked: `KernelBuilder::finish` runs the
    // validator on every one of them (instruction rules first, by pc), so
    // no unchecked instruction leaves this function and each is checked
    // once, not twice.
    for (pc, &line) in side.lines.iter().enumerate() {
        let d = code.decode(pc)?;
        let b = match d.target {
            Some(t) => with_target(&d, u32::try_from(t).unwrap_or(u32::MAX)),
            None => d.builder,
        };
        kb.push(b.peek(), line);
    }
    for &(name, pc) in &side.labels {
        kb.label(name, pc);
    }
    kb.set_sorted_hints(side.hints);
    kb.finish().map_err(|violations| {
        let here = Locus::Kernel { index, name: Some(e.name) };
        let diags = violations
            .into_iter()
            .map(|v| {
                let (at, prefix) = match v.site {
                    Site::Instr(pc) => (code.at(pc.index()), String::new()),
                    Site::Label(i) => (here, format!("label {i}: ")),
                    Site::Hint(i) => (here, format!("hint {i}: ")),
                    _ => (here, String::new()),
                };
                at.diag(v.diag.code(), format_args!("{prefix}{}", v.diag.message()))
            })
            .collect();
        Error::from_diags(diags).unwrap_or_else(|| Error::new(here.diag(codes::E808, "the kernel is invalid")))
    })
}

/// `DecodeOptions::check_canonical`: the file must be the canonical
/// encoding of the module it denotes (spec R8.32, R8.33), which is what
/// the encoder writes.
fn check_canonical(bytes: &[u8], module: &Module) -> Result<()> {
    let canonical = super::encoder::encode_module(module)?;
    if canonical == bytes {
        return Ok(());
    }
    let at = canonical.iter().zip(bytes).position(|(a, b)| a != b).unwrap_or(canonical.len().min(bytes.len()));
    Err(Diagnostic::error(
        codes::E816,
        format!(
            "byte {at}: the file is valid but not the canonical encoding of its module (spec R8.32); \
             `encode(decode(file))` writes the canonical bytes"
        ),
    )
    .into())
}
