// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The instruction tables: per instruction its mnemonic, modifier groups,
//! types and operand signature; the single source of truth for the front
//! end, the validator, the encoder and the per-instruction reference
//! (DESIGN.md sections 3.3 and 7; spec sections 6.4-6.6 and chapter 9).
//!
//! An entry ([`InstrInfo`]) holds three kinds of data:
//!
//! - what binding, validation and the emitter read: the modifier groups,
//!   the number of type suffixes, the allowed types and default, the
//!   operand signature and the text order of the operands;
//! - what the guide's reference shows: its [`Section`] and its written
//!   [`Form`]s, each with a syntax line, a summary, a tested example and its
//!   unit. The 60 entries have 62 forms (ported from simpipe's
//!   `ximx/tables.rs`): `ld` also has the form `ld.arg`, and
//!   `exit` the older spelling `ret`;
//! - the columns of the per-instruction template of spec chapter 9,
//!   crate-private: the encoding (`encoding.rs`, the
//!   input of the binary form's decode table), the contract class, mode
//!   exceptions and cases (`contract.rs`), the operand and modifier tables,
//!   semantics and example (`docs.rs`), and the pipeline and energy classes
//!   (`pipe.rs`) whose simpipe numbers [`timing`] reads from a data file.
//!   [`render::generate`] turns them into the generated parts of the
//!   specification.
//!
//! The entries live in one file per group of the opcode map (`alu.rs`,
//! `bits.rs`, `sfu.rs`, `memory.rs`, `control.rs`, `sync.rs`, `wg.rs`,
//! `sg.rs`, `extension.rs`, `channel.rs`, private: [`entries`], [`lookup`]
//! and [`info`] reach them); the rest of the vocabulary is in [`sreg`]
//! (special registers), [`directive`] (directives) and [`spelling`] (the
//! older spellings of appendix D), and [`reference()`] gathers everything
//! for the guide. [`lookup`] finds an entry by its fixed mnemonic, a linear
//! search over about 60 entries; [`info`] finds it by opcode in O(1)
//! through an index built at compile time (`index.rs`), since the validator
//! and the binary decoder ask once or more per instruction.

mod alu;
mod bits;
mod channel;
pub(crate) mod contract;
mod control;
pub mod directive;
pub(crate) mod docs;
pub(crate) mod encoding;
mod extension;
pub(crate) mod field_codes;
pub(crate) mod index;
mod memory;
pub(crate) mod pipe;
pub mod reference;
pub mod render;
mod sfu;
mod sg;
mod signature;
pub mod spelling;
pub mod sreg;
mod sync;
pub mod timing;
mod wg;

pub use reference::{reference, Reference};

use self::docs::InstrDoc;
use self::encoding::{CountSource, Encoding, LitUse};
use crate::ir::instr::Slot;
use crate::ir::opcode::{Opcode, Unit};
use crate::ir::types::{Ty, TySet};

pub use self::signature::{Group, Kind, KindSet, TextOrder, TypeSuffixes};

/// The section of the reference an instruction is listed in. Sections
/// follow what an instruction does, which is not always its class in the
/// opcode map: `div` issues to the SFU but is arithmetic, and `fence` is in
/// the memory class but listed with synchronization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Section {
    /// Moving values between registers, immediates, special registers and
    /// types.
    Data,
    /// Integer and floating-point arithmetic.
    Arithmetic,
    /// Bitwise logic, shifts and bit fields.
    Bits,
    /// Comparisons that write predicates.
    Compare,
    /// Reciprocal, square roots and transcendental functions.
    Special,
    /// Loads, stores and launch arguments.
    Memory,
    /// Atomic read-modify-write operations.
    Atomic,
    /// Branches and the end of a thread.
    Control,
    /// Barriers, fences and work-group collectives.
    Sync,
    /// Operations across the lanes of one sub-group.
    Subgroup,
    /// The matrix unit and extension units.
    Units,
    /// FIFOs between the roles of a program.
    Channel,
}

impl Section {
    /// Every section, in reference order.
    pub const ALL: [Section; 12] = [
        Section::Data,
        Section::Arithmetic,
        Section::Bits,
        Section::Compare,
        Section::Special,
        Section::Memory,
        Section::Atomic,
        Section::Control,
        Section::Sync,
        Section::Subgroup,
        Section::Units,
        Section::Channel,
    ];

    /// The section's heading in the reference.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Section::Data => "Moving data",
            Section::Arithmetic => "Arithmetic",
            Section::Bits => "Bits and bit fields",
            Section::Compare => "Comparison",
            Section::Special => "Special functions",
            Section::Memory => "Memory",
            Section::Atomic => "Atomics",
            Section::Control => "Control flow",
            Section::Sync => "Synchronization",
            Section::Subgroup => "Sub-group collectives",
            Section::Units => "Matrix and extension units",
            Section::Channel => "Channels",
        }
    }
}

/// One written form of an instruction: a row of the reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[non_exhaustive]
pub struct Form {
    /// The name the reference shows: `ld`, `ld.arg`, `chan.send`.
    pub name: &'static str,
    /// The syntax: `T` is a type suffix, `d` a destination register, `a`,
    /// `b`, `c` sources (register, immediate or special register unless the
    /// summary says otherwise), `p` a predicate, `[addr]` a memory operand.
    pub syntax: &'static str,
    /// What it does, in one to three sentences.
    pub summary: &'static str,
    /// One instruction that assembles (a test assembles it with a channel
    /// `jobs` and a label `DONE` in scope).
    pub example: &'static str,
    /// The functional unit it issues to (a test checks it against
    /// [`Opcode::unit`] of the assembled example).
    pub unit: Unit,
}

impl Form {
    /// A form; used by the table files.
    pub(crate) const fn new(
        name: &'static str,
        syntax: &'static str,
        summary: &'static str,
        example: &'static str,
        unit: Unit,
    ) -> Form {
        Form { name, syntax, summary, example, unit }
    }
}

/// One instruction's table entry.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct InstrInfo {
    /// The fixed mnemonic: `add`, `ld`, `atom.noret`, `barrier.wait`.
    pub name: &'static str,
    /// The modifier groups the text form accepts, at most one value each.
    pub groups: &'static [Group],
    /// How many type suffixes the text form takes.
    pub type_suffixes: TypeSuffixes,
    /// The allowed types (rule V-1); the validator refines this for the
    /// entries whose types depend on a sub-field (spec section 6.6).
    pub types: TySet,
    /// The type when the text has no type suffix (R6.2).
    pub default_ty: Ty,
    /// The kinds each slot D, S0-S3 accepts (spec section 6.5).
    pub signature: [KindSet; 5],
    /// The order of the operands in the text form.
    pub text_order: TextOrder,
    /// The reference section it is listed in.
    pub section: Section,
    /// Its written forms, the primary one first.
    pub forms: &'static [Form],
    /// Its encoding columns (spec chapter 8); `None` only while an entry
    /// is incomplete, which `tests/spec_in_sync.rs` refuses.
    pub(crate) encoding: Option<Encoding>,
    /// Its reference data (spec chapter 9); `None` only while an entry is
    /// incomplete.
    pub(crate) docs: Option<&'static InstrDoc>,
}

impl InstrInfo {
    /// The entry with its reference section and forms; the table files
    /// chain it after the helper that sets the binding data.
    pub(crate) const fn doc(self, section: Section, forms: &'static [Form]) -> InstrInfo {
        InstrInfo { section, forms, ..self }
    }

    /// The entry with its encoding columns.
    pub(crate) const fn encoded(self, encoding: Encoding) -> InstrInfo {
        InstrInfo { encoding: Some(encoding), ..self }
    }

    /// The entry with its reference data.
    pub(crate) const fn described(self, docs: &'static InstrDoc) -> InstrInfo {
        InstrInfo { docs: Some(docs), ..self }
    }

    /// An entry with its binding data, to be completed by [`Self::doc`],
    /// [`Self::encoded`] and [`Self::described`]: one type suffix, default
    /// type `u32`, no modifier groups, operands in slot order.
    pub(crate) const fn binding(name: &'static str, types: TySet, signature: [KindSet; 5]) -> InstrInfo {
        InstrInfo {
            name,
            groups: &[],
            type_suffixes: TypeSuffixes::One,
            types,
            default_ty: Ty::U32,
            signature,
            text_order: TextOrder::Slots,
            section: Section::Data,
            forms: &[],
            encoding: None,
            docs: None,
        }
    }

    /// The entry with modifier groups `groups`.
    pub(crate) const fn groups(self, groups: &'static [Group]) -> InstrInfo {
        InstrInfo { groups, ..self }
    }

    /// The entry with `n` type suffixes.
    pub(crate) const fn suffixes(self, type_suffixes: TypeSuffixes) -> InstrInfo {
        InstrInfo { type_suffixes, ..self }
    }

    /// The entry with default type `ty`.
    pub(crate) const fn default_type(self, default_ty: Ty) -> InstrInfo {
        InstrInfo { default_ty, ..self }
    }

    /// The entry with text order `text_order`.
    pub(crate) const fn order(self, text_order: TextOrder) -> InstrInfo {
        InstrInfo { text_order, ..self }
    }

    /// What the literal word LIT holds (spec section 8.6, rule 4), from
    /// the signature and the encoding: a memory offset when a slot takes a
    /// memory operand, the vector counts for `tmac` and `xop`, the branch
    /// offset for `bra`, the first literal when a slot takes one, and
    /// nothing otherwise.
    ///
    /// A `const fn`, so that the binary form's decode table, built in a
    /// const, reads the same answer.
    pub(crate) const fn lit_use(&self) -> LitUse {
        const fn any(signature: &[KindSet; 5], kind: Kind) -> bool {
            let mut s = 0;
            while s < signature.len() {
                if signature[s].has(kind) {
                    return true;
                }
                s += 1;
            }
            false
        }
        let counts = matches!(self.encoding, Some(Encoding { count: CountSource::LitBytes, .. }));
        if any(&self.signature, Kind::Mem) {
            LitUse::MemOffset
        } else if counts {
            LitUse::VectorCounts
        } else if matches!(self.name.as_bytes(), b"bra") {
            LitUse::BranchOffset
        } else if any(&self.signature, Kind::Imm) {
            LitUse::FirstLiteral
        } else {
            LitUse::Unused
        }
    }

    /// The slots the text form's operands fill, in the order it writes
    /// them: the one source of that order for the parser and the emitter.
    pub fn text_slots(&self) -> impl Iterator<Item = Slot> + '_ {
        let first = match self.text_order {
            TextOrder::S1First => Some(Slot::S1),
            TextOrder::Slots => None,
        };
        let used = move |s: &Slot| !self.signature[s.index()].is_empty_slot();
        first.into_iter().filter(used).chain(Slot::ALL.into_iter().filter(move |s| Some(*s) != first).filter(used))
    }
}

/// The 32-bit integer and float types `u32 s32 f32 b32`.
pub(crate) const T32: TySet = TySet::of(&[Ty::U32, Ty::S32, Ty::F32, Ty::B32]);
/// The 32-bit integer types `u32 s32 b32`.
pub(crate) const INT32: TySet = TySet::of(&[Ty::U32, Ty::S32, Ty::B32]);
/// The packed 16-bit float types.
pub(crate) const PACKED: TySet = TySet::of(&[Ty::F16x2, Ty::Bf16x2]);
/// The narrow types of memory accesses.
pub(crate) const NARROW: TySet = TySet::of(&[Ty::U8, Ty::S8, Ty::U16, Ty::S16, Ty::F16, Ty::Bf16]);

/// Slots D, S0-S3 all empty.
pub(crate) const NO_OPERANDS: [KindSet; 5] = [KindSet::EMPTY; 5];

/// The entry files, in opcode order (read in a const by the binary form's
/// decode table, `encoding/decode_table.rs`).
pub(crate) const GROUPS: [&[InstrInfo]; 10] = [
    alu::ENTRIES,
    bits::ENTRIES,
    sfu::ENTRIES,
    memory::ENTRIES,
    control::ENTRIES,
    sync::ENTRIES,
    wg::ENTRIES,
    sg::ENTRIES,
    extension::ENTRIES,
    channel::ENTRIES,
];

/// Every entry, in reference order.
pub fn entries() -> impl Iterator<Item = &'static InstrInfo> {
    GROUPS.iter().flat_map(|g| g.iter())
}

/// The entry with the fixed mnemonic `name` (`ld`, `atom.noret`).
#[must_use]
pub fn lookup(name: &str) -> Option<&'static InstrInfo> {
    entries().find(|e| e.name == name)
}

/// The entry of an opcode, in O(1) (an index by opcode built at compile
/// time, `index.rs`).
///
/// Every opcode has an entry: the index is checked while the crate builds
/// (every entry has a template, every template an entry), and its
/// exhaustive match makes a new `Opcode` variant a build error until it is
/// listed.
#[must_use]
pub fn info(op: Opcode) -> &'static InstrInfo {
    index::info_of(op)
}

#[cfg(test)]
mod consistency;

#[cfg(test)]
pub(crate) mod tests;
