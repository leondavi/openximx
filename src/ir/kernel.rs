// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! A kernel of the IR and its builder (spec sections 3.3 and 6.1).
//!
//! A [`Kernel`] is a sequence of instructions plus its declarations, its
//! labels, its placement hints and a source line per instruction. Labels,
//! hints and lines are not part of any instruction's identity (R6.1); the
//! hints are a side table keyed by PC (DESIGN.md section 3.2 rule 5).
//!
//! **Uniformity assertions.** The text form drops the legacy `.uni`
//! modifier from the instruction (spec table 7.4-B), and the binary form
//! holds the BRA layout's UNI bit for a checked assertion of a later
//! version (spec section 8.12; in OpenXIMX 0.1 a 1 there is E812). So that
//! the linter can check what the author asserted (X305, "`.uni` on a branch
//! not proven uniform"), the front end records the PC of every `bra.uni` in
//! a side table, [`Kernel::uniform_assertions`]. Like source lines it is
//! source information: no rule reads it, the canonical text does not print
//! it (`.uni` is not a canonical modifier), container 1.0 does not encode
//! it, a decoded kernel has none, and kernel equality ignores it (spec
//! R8.2a).
//! Kernels are made by [`KernelBuilder::finish`], which checks the
//! kernel-level validity rules V-9, V-18, V-19 and V-20 and the structural
//! rules (branch targets inside the kernel, unique labels, hints on
//! branches).

use super::hint::Hint;
use super::instr::Instr;
use super::opcode::{Opcode, XopUnit};
use super::validate;
use super::KernelMeta;
use crate::diag::Diagnostic;
use crate::ids::{ChanId, Pc};

/// A directive of a kernel, as the place a kernel-level violation refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Directive {
    /// `.reg`.
    Reg,
    /// `.params`.
    Params,
}

/// The place a kernel-level violation refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Site {
    /// The kernel as a whole.
    Kernel,
    /// The instruction at this PC.
    Instr(Pc),
    /// The label with this index in [`Kernel::labels`].
    Label(usize),
    /// The hint with this index in [`Kernel::hints`].
    Hint(usize),
    /// A directive.
    Directive(Directive),
}

/// One broken rule of a kernel, with where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// Where.
    pub site: Site,
    /// What, with its code.
    pub diag: Diagnostic,
}

/// A label: a name for an instruction's PC, or for the PC just past the
/// last instruction.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Label {
    /// The label's name, an identifier.
    pub name: String,
    /// The PC it names.
    pub pc: Pc,
}

/// One kernel (spec section 3.3).
///
/// Equality compares everything but the uniformity assertions
/// ([`Kernel::uniform_assertions`]): they are linter input, not part of
/// module equality, and container 1.0 does not encode them (spec R8.2a), so
/// `decode(encode(m)) == m` holds with `==`.
#[derive(Clone, Debug)]
pub struct Kernel {
    name: String,
    instrs: Vec<Instr>,
    lines: Vec<u32>,
    labels: Vec<Label>,
    hints: Vec<(Pc, Hint)>,
    uniform: Vec<Pc>,
    meta: KernelMeta,
    xop_units: Vec<String>,
    channels: Vec<String>,
}

/// Every field but the uniformity assertions (spec R8.2a).
impl PartialEq for Kernel {
    fn eq(&self, other: &Kernel) -> bool {
        self.lines == other.lines && self.eq_except_lines(other)
    }
}

impl Eq for Kernel {}

impl Kernel {
    /// The most instructions one kernel may hold, 2^24 (spec section
    /// 8.8.9).
    pub const MAX_INSTRS: usize = 1 << 24;

    /// A builder for a kernel named `name`.
    pub fn build(name: impl Into<String>) -> KernelBuilder {
        KernelBuilder {
            kernel: Kernel {
                name: name.into(),
                instrs: Vec::new(),
                lines: Vec::new(),
                labels: Vec::new(),
                hints: Vec::new(),
                uniform: Vec::new(),
                meta: KernelMeta::default(),
                xop_units: Vec::new(),
                channels: Vec::new(),
            },
        }
    }

    /// The kernel's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The instructions; instruction `i` has PC `i`.
    #[must_use]
    pub fn instrs(&self) -> &[Instr] {
        &self.instrs
    }

    /// The instruction at `pc`.
    #[must_use]
    pub fn instr(&self, pc: Pc) -> Option<&Instr> {
        self.instrs.get(pc.index())
    }

    /// The 1-based source line of the instruction at `pc`, or `None` when
    /// unknown (0 is stored for an unknown line).
    #[must_use]
    pub fn line(&self, pc: Pc) -> Option<u32> {
        self.lines.get(pc.index()).copied().filter(|&l| l != 0)
    }

    /// The source line of every instruction, by PC (0 where unknown).
    #[must_use]
    pub fn lines(&self) -> &[u32] {
        &self.lines
    }

    /// The labels, in the order the source defines them.
    #[must_use]
    pub fn labels(&self) -> &[Label] {
        &self.labels
    }

    /// The first label naming `pc`, if any (a scan of the labels).
    #[must_use]
    pub fn label_at(&self, pc: Pc) -> Option<&str> {
        self.labels.iter().find(|l| l.pc == pc).map(|l| l.name.as_str())
    }

    /// The PC the label `name` names (a scan of the labels).
    #[must_use]
    pub fn label_pc(&self, name: &str) -> Option<Pc> {
        self.labels.iter().find(|l| l.name == name).map(|l| l.pc)
    }

    /// The placement hints, sorted by PC and key.
    #[must_use]
    pub fn hints(&self) -> &[(Pc, Hint)] {
        &self.hints
    }

    /// The hint of instruction `pc`, if it has one (a binary search: the
    /// table is sorted by PC).
    #[must_use]
    pub fn hint(&self, pc: Pc) -> Option<Hint> {
        let i = self.hints.partition_point(|(p, _)| *p < pc);
        self.hints.get(i).filter(|(p, _)| *p == pc).map(|(_, h)| *h)
    }

    /// The declarations.
    #[must_use]
    pub const fn meta(&self) -> &KernelMeta {
        &self.meta
    }

    /// The extension-unit names, indexed by [`XopUnit`].
    #[must_use]
    pub fn xop_units(&self) -> &[String] {
        &self.xop_units
    }

    /// The name of extension unit `unit`.
    #[must_use]
    pub fn xop_unit_name(&self, unit: XopUnit) -> Option<&str> {
        self.xop_units.get(usize::from(unit.0)).map(String::as_str)
    }

    /// The channel names the kernel's `chan.*` instructions use, indexed by
    /// [`ChanId`].
    #[must_use]
    pub fn channels(&self) -> &[String] {
        &self.channels
    }

    /// The name of channel `chan`.
    #[must_use]
    pub fn channel_name(&self, chan: ChanId) -> Option<&str> {
        self.channels.get(usize::from(chan.0)).map(String::as_str)
    }

    /// The registers the kernel uses: the highest register it names plus
    /// one (0 when it names none).
    #[must_use]
    pub fn regs_used(&self) -> u32 {
        self.instrs.iter().filter_map(Instr::max_reg).max().map_or(0, |r| u32::from(r.get()) + 1)
    }

    /// The registers per thread a launch reserves: `.reg N` when declared,
    /// else [`Kernel::regs_used`] and at least 1 (as simpipe computes it).
    #[must_use]
    pub fn regs_reserved(&self) -> u32 {
        self.meta.regs.map_or_else(|| self.regs_used().max(1), |n| u32::from(n.get()))
    }

    /// The number of parameters the kernel reads: the highest `ld.arg`
    /// index plus one.
    #[must_use]
    pub fn params_used(&self) -> u32 {
        self.instrs
            .iter()
            .filter(|i| i.opcode() == Opcode::Ld(super::Space::Arg))
            .filter_map(|i| match i.src(0) {
                Some(super::Operand::Mem(m)) => u32::try_from(m.offset).ok().map(|o| o.saturating_add(1)),
                _ => None,
            })
            .max()
            .unwrap_or(0)
    }

    /// True if the kernel uses `grid.sync` and so needs a cooperative launch.
    #[must_use]
    pub fn needs_cooperative(&self) -> bool {
        self.instrs.iter().any(|i| i.opcode() == Opcode::GridSync)
    }

    /// The PCs of the `bra` instructions the source marked `.uni`, in
    /// increasing order (see the module documentation); empty for a kernel
    /// decoded from `.xbin`.
    #[must_use]
    pub fn uniform_assertions(&self) -> &[Pc] {
        &self.uniform
    }

    /// True if the two kernels are equal except for source information:
    /// line numbers and uniformity assertions.
    #[must_use]
    pub fn eq_except_lines(&self, other: &Kernel) -> bool {
        self.name == other.name
            && self.instrs == other.instrs
            && self.labels == other.labels
            && self.hints == other.hints
            && self.meta == other.meta
            && self.xop_units == other.xop_units
            && self.channels == other.channels
    }
}

/// Builds a [`Kernel`], checking it on [`KernelBuilder::finish`].
#[derive(Clone, Debug)]
#[must_use]
pub struct KernelBuilder {
    kernel: Kernel,
}

impl KernelBuilder {
    /// Sets the declarations.
    pub fn meta(mut self, meta: KernelMeta) -> Self {
        self.kernel.meta = meta;
        self
    }

    /// Appends an instruction from source line `line` (0 if unknown) and
    /// returns its PC.
    pub fn push(&mut self, instr: Instr, line: u32) -> Pc {
        let pc = self.next_pc();
        self.kernel.instrs.push(instr);
        self.kernel.lines.push(line);
        pc
    }

    /// Reserves room for `additional` more instructions, so pushing them
    /// does not reallocate (the binary decoder knows the count up front).
    pub(crate) fn reserve(&mut self, additional: usize) {
        self.kernel.instrs.reserve_exact(additional);
        self.kernel.lines.reserve_exact(additional);
    }

    /// Sets every hint at once from a list sorted by PC and key with at
    /// most one hint per PC and key, as the binary decoder reads them (spec
    /// R8.30): O(n), where adding them one by one with
    /// [`KernelBuilder::hint`] is O(n) each.
    pub(crate) fn set_sorted_hints(&mut self, hints: Vec<(Pc, Hint)>) {
        debug_assert!(hints.windows(2).all(|w| (w[0].0, w[0].1.key()) < (w[1].0, w[1].1.key())));
        self.kernel.hints = hints;
    }

    /// The PC the next pushed instruction gets.
    #[must_use]
    pub fn next_pc(&self) -> Pc {
        Pc::from_index(self.kernel.instrs.len())
    }

    /// The number of instructions pushed so far.
    #[must_use]
    pub fn len(&self) -> usize {
        self.kernel.instrs.len()
    }

    /// True if no instruction has been pushed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.kernel.instrs.is_empty()
    }

    /// The instructions pushed so far.
    #[must_use]
    pub fn instrs(&self) -> &[Instr] {
        &self.kernel.instrs
    }

    /// Sets the target of the `bra` at `at` (the front end resolves labels
    /// once the whole kernel is read).
    pub fn set_target(&mut self, at: Pc, target: Pc) {
        if let Some(i) = self.kernel.instrs.get_mut(at.index()) {
            i.set_target(target);
        }
    }

    /// Defines the label `name` at `pc`. Uniqueness is checked by
    /// [`KernelBuilder::finish`].
    pub fn label(&mut self, name: impl Into<String>, pc: Pc) {
        self.kernel.labels.push(Label { name: name.into(), pc });
    }

    /// True if a label names the PC just past the last instruction.
    #[must_use]
    pub fn has_label_at_end(&self) -> bool {
        let end = self.next_pc();
        self.kernel.labels.iter().any(|l| l.pc == end)
    }

    /// The label `name`, if defined.
    #[must_use]
    pub fn label_pc(&self, name: &str) -> Option<Pc> {
        self.kernel.label_pc(name)
    }

    /// Records that the source asserted the `bra` at `pc` uniform (`.uni`).
    /// PCs are kept sorted and unique; [`KernelBuilder::finish`] checks that
    /// each names a `bra` (E302).
    pub fn assert_uniform(&mut self, pc: Pc) {
        let at = self.kernel.uniform.partition_point(|&p| p < pc);
        if self.kernel.uniform.get(at) != Some(&pc) {
            self.kernel.uniform.insert(at, pc);
        }
    }

    /// Records a placement hint for the instruction at `pc`, replacing an
    /// earlier hint with the same key.
    pub fn hint(&mut self, pc: Pc, hint: Hint) {
        let hints = &mut self.kernel.hints;
        hints.retain(|(p, h)| !(*p == pc && h.key() == hint.key()));
        let at = hints.partition_point(|(p, h)| (*p, h.key()) < (pc, hint.key()));
        hints.insert(at, (pc, hint));
    }

    /// The index of extension unit `name`, added if new. The count is
    /// checked by [`KernelBuilder::finish`] (rule V-19).
    pub fn xop_unit(&mut self, name: &str) -> XopUnit {
        let units = &mut self.kernel.xop_units;
        let i = units.iter().position(|n| n == name).unwrap_or_else(|| {
            units.push(name.to_string());
            units.len() - 1
        });
        XopUnit(u8::try_from(i).unwrap_or(u8::MAX))
    }

    /// The index of extension unit `name`, if already named.
    #[must_use]
    pub fn find_xop_unit(&self, name: &str) -> Option<XopUnit> {
        let i = self.kernel.xop_units.iter().position(|n| n == name)?;
        u8::try_from(i).ok().map(XopUnit)
    }

    /// The number of extension units named so far.
    #[must_use]
    pub fn xop_unit_count(&self) -> usize {
        self.kernel.xop_units.len()
    }

    /// The index of channel `name`, added if new, or `None` past 256
    /// channels.
    pub fn channel(&mut self, name: &str) -> Option<ChanId> {
        let chans = &mut self.kernel.channels;
        if let Some(i) = chans.iter().position(|n| n == name) {
            return u8::try_from(i).ok().map(ChanId);
        }
        let id = u8::try_from(chans.len()).ok().map(ChanId)?;
        chans.push(name.to_string());
        Some(id)
    }

    /// The kernel, after the kernel-level checks: every branch target is an
    /// instruction of the kernel and every label names a PC up to the end;
    /// labels are unique (E402); hints name `bra` instructions (E105); and
    /// rules V-9, V-18, V-19 and V-20 of spec section 6.6.
    ///
    /// # Errors
    ///
    /// The violations, each with the place it refers to: every one, up to
    /// 100 instruction violations (the first by PC) and 100 others, so that
    /// a kernel decoded from a hostile binary is reported at a bounded cost.
    pub fn finish(self) -> Result<Kernel, Vec<Violation>> {
        let v = validate::validate_kernel(&self.kernel);
        if v.is_empty() {
            Ok(self.kernel)
        } else {
            Err(v)
        }
    }
}
