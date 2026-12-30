// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The reference columns of the instruction tables: what a chapter 9 page
//! shows of an instruction beyond its binding data (spec README.md, the
//! per-instruction template).
//!
//! An [`InstrDoc`] holds the operand table, the modifier table, the
//! semantics pseudocode (in the notation of spec section 0.6.3), the
//! contract class and mode exceptions, the memory and synchronization
//! effects, the cases of appendix A, the pipeline and energy classes, the
//! version and capability, and a tested example. The page renderer
//! ([`super::render`]) lays these out in the template's fixed order; the
//! tests check that every entry has one and that it agrees with the
//! binding data (one operand per used slot, in text order; one modifier row
//! per group).

use super::contract::{Capability, Case, ContractClass, ModeException};
use super::pipe::{EnergyClass, PipeClass};
use super::Group;
use crate::ir::instr::Slot;
use crate::ir::Version;

/// OpenXIMX 0.1, the version every entry of this crate's tables appeared
/// in.
pub(crate) const V0_1: Version = Version { major: 0, minor: 1 };

/// The type an operand slot reads or writes (spec R5.11 gives the slot
/// types of immediates).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SlotType {
    /// The instruction's type `T`.
    Ty,
    /// The second type `T2`: the source type of `cvt`, the input type of
    /// `dot4` and `tmac`.
    Ty2,
    /// Always `u32`, whatever the instruction's type: shift amounts, bit
    /// positions, lane numbers, ids.
    U32,
    /// A predicate (one bit per thread).
    Pred,
    /// A memory address: an optional `u32` base register plus a signed
    /// 32-bit offset, wrapping modulo 2^32 (spec R8.17).
    Address,
    /// Untyped 32-bit registers (`xop`).
    Bits,
    /// A channel.
    Channel,
}

impl SlotType {
    /// The type as an operand table shows it.
    pub(crate) const fn describe(self) -> &'static str {
        match self {
            SlotType::Ty => "`T`",
            SlotType::Ty2 => "`T2`",
            SlotType::U32 => "`u32`",
            SlotType::Pred => "predicate",
            SlotType::Address => "address",
            SlotType::Bits => "`b32` registers",
            SlotType::Channel => "channel",
        }
    }
}

/// One row of an operand table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OperandDoc {
    /// The slot it is held in.
    pub(crate) slot: Slot,
    /// Its name in the syntax line and the pseudocode: `d`, `a`, `p`.
    pub(crate) name: &'static str,
    /// What it is, in a few words.
    pub(crate) role: &'static str,
    /// The type it is read or written as.
    pub(crate) ty: SlotType,
}

/// An operand row.
pub(crate) const fn op(slot: Slot, name: &'static str, role: &'static str, ty: SlotType) -> OperandDoc {
    OperandDoc { slot, name, role, ty }
}

/// One row of a modifier table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ModifierDoc {
    /// The group, or `None` for the extension-unit modifiers of `xop`,
    /// which the parser binds outside the groups.
    pub(crate) group: Option<Group>,
    /// The group's name in spec section 6.4: `space`, `order`.
    pub(crate) name: &'static str,
    /// The values this instruction accepts, as written (`.global .local`).
    pub(crate) values: &'static str,
    /// What they mean here, and the default.
    pub(crate) meaning: &'static str,
}

/// A modifier row of group `group`.
pub(crate) const fn modifier(group: Group, values: &'static str, meaning: &'static str) -> ModifierDoc {
    ModifierDoc { group: Some(group), name: group_name(group), values, meaning }
}

/// A modifier row outside the groups (`xop`'s unit and function).
pub(crate) const fn named_modifier(name: &'static str, values: &'static str, meaning: &'static str) -> ModifierDoc {
    ModifierDoc { group: None, name, values, meaning }
}

/// A group's name in spec section 6.4.
pub(crate) const fn group_name(group: Group) -> &'static str {
    match group {
        Group::Space => "space",
        Group::AtomOp => "operation",
        Group::RedOp => "reduction",
        Group::ScanKind => "scan kind",
        Group::Cmp => "comparison",
        Group::VoteMode => "vote mode",
        Group::ShflMode => "shuffle mode",
        Group::Tile => "shape",
        Group::MulPart => "high half",
        Group::Order => "order",
        Group::Scope => "scope",
        Group::Cache => "cache",
        Group::Vector => "vector",
        Group::Rounding => "rounding",
        Group::Hint => "hint",
    }
}

/// The reference data of one table entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct InstrDoc {
    /// The heading's one-line summary: `Add`, `Load from memory`.
    pub(crate) title: &'static str,
    /// The operands, in text order.
    pub(crate) operands: &'static [OperandDoc],
    /// The Types section's first sentence, when the generated one (`T` is
    /// one of the type set, its default) would mislead; usually empty.
    pub(crate) types_text: &'static str,
    /// A note on the types beyond the type set, citing the V-rule that
    /// refines it; empty when the type set says all.
    pub(crate) types_note: &'static str,
    /// The modifier groups with their values and meaning.
    pub(crate) modifiers: &'static [ModifierDoc],
    /// The semantics, in the pseudocode of spec section 0.6.3.
    pub(crate) semantics: &'static str,
    /// Prose after the pseudocode: the numeric rules it relies on, cited
    /// by anchor; may be empty.
    pub(crate) semantics_note: &'static str,
    /// The contract class.
    pub(crate) class: ContractClass,
    /// The mode exceptions (spec R2.7); empty for every entry but `tmac`.
    pub(crate) mode_exceptions: &'static [ModeException],
    /// Memory-ordering and synchronization effects (spec chapters 12 and
    /// 13), or `none`.
    pub(crate) ordering: &'static str,
    /// The defined, implementation-defined, erroneous and undefined cases.
    pub(crate) cases: &'static [Case],
    /// The pipeline class (informative).
    pub(crate) pipe: PipeClass,
    /// The energy class (informative).
    pub(crate) energy: EnergyClass,
    /// The version that introduced the instruction.
    pub(crate) since: Version,
    /// The capability an implementation needs, if any.
    pub(crate) capability: Option<Capability>,
    /// A kernel body that a test assembles (spec chapter 9 README gives the
    /// wrapper): instructions, one per line.
    pub(crate) example: &'static str,
}

impl InstrDoc {
    /// The reference data of an instruction of contract class `class`,
    /// with no modifiers, notes, cases or capability, ALU timing and energy
    /// and no example yet; the setters below fill in the rest.
    pub(crate) const fn new(
        title: &'static str,
        class: ContractClass,
        operands: &'static [OperandDoc],
        semantics: &'static str,
    ) -> InstrDoc {
        InstrDoc {
            title,
            operands,
            types_text: "",
            types_note: "",
            modifiers: &[],
            semantics,
            semantics_note: "",
            class,
            mode_exceptions: &[],
            ordering: "none",
            cases: &[],
            pipe: PipeClass::Alu,
            energy: EnergyClass::Alu,
            since: V0_1,
            capability: None,
            example: "",
        }
    }

    /// A [`ContractClass::Lane`] instruction.
    pub(crate) const fn lane(
        title: &'static str,
        operands: &'static [OperandDoc],
        semantics: &'static str,
    ) -> InstrDoc {
        InstrDoc::new(title, ContractClass::Lane, operands, semantics)
    }

    /// With its own first sentence of the Types section.
    pub(crate) const fn types_text(self, types_text: &'static str) -> InstrDoc {
        InstrDoc { types_text, ..self }
    }

    /// With a note on the types.
    pub(crate) const fn types_note(self, types_note: &'static str) -> InstrDoc {
        InstrDoc { types_note, ..self }
    }

    /// With modifier rows.
    pub(crate) const fn modifiers(self, modifiers: &'static [ModifierDoc]) -> InstrDoc {
        InstrDoc { modifiers, ..self }
    }

    /// With prose after the pseudocode.
    pub(crate) const fn note(self, semantics_note: &'static str) -> InstrDoc {
        InstrDoc { semantics_note, ..self }
    }

    /// With mode exceptions.
    pub(crate) const fn exceptions(self, mode_exceptions: &'static [ModeException]) -> InstrDoc {
        InstrDoc { mode_exceptions, ..self }
    }

    /// With memory and synchronization effects.
    pub(crate) const fn ordering(self, ordering: &'static str) -> InstrDoc {
        InstrDoc { ordering, ..self }
    }

    /// With the cases of appendix A.
    pub(crate) const fn cases(self, cases: &'static [Case]) -> InstrDoc {
        InstrDoc { cases, ..self }
    }

    /// With pipeline class `pipe` and energy class `energy`.
    pub(crate) const fn timing(self, pipe: PipeClass, energy: EnergyClass) -> InstrDoc {
        InstrDoc { pipe, energy, ..self }
    }

    /// With a capability.
    pub(crate) const fn capability(self, capability: Capability) -> InstrDoc {
        InstrDoc { capability: Some(capability), ..self }
    }

    /// With its example, a kernel body.
    pub(crate) const fn example(self, example: &'static str) -> InstrDoc {
        InstrDoc { example, ..self }
    }
}

/// `d`: the destination register, of type `T`.
pub(crate) const D: OperandDoc = op(Slot::D, "d", "destination", SlotType::Ty);
/// `a`: the first source, of type `T`.
pub(crate) const A: OperandDoc = op(Slot::S0, "a", "first source", SlotType::Ty);
/// `b`: the second source, of type `T`.
pub(crate) const B: OperandDoc = op(Slot::S1, "b", "second source", SlotType::Ty);
/// `c`: the third source, of type `T`.
pub(crate) const C: OperandDoc = op(Slot::S2, "c", "third source", SlotType::Ty);
