// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Table entry: `xop`, the operation of an implementation-defined extension
//! unit (the major opcodes 0x80-0xFF, spec section 8.3.1: `OPC - 0x80` is
//! the unit's index in the kernel's extension-unit names, SUB its
//! function). The vector counts of its operands are encoded in LIT (spec
//! R8.20).

use super::contract::{case, ContractClass};
use super::docs::{named_modifier, op, InstrDoc, SlotType as St};
use super::encoding::{CountSource, Encoding, OpcAssign, SubLayout};
use super::pipe::{EnergyClass, PipeClass};
use super::{Form, InstrInfo, KindSet as K, Section, TypeSuffixes};
use crate::ir::instr::Slot;
use crate::ir::opcode::{InstrClass, Unit};
use crate::ir::types::{Ty, TySet};

/// The extension entry.
pub(super) const ENTRIES: &[InstrInfo] = &[InstrInfo {
    type_suffixes: TypeSuffixes::None,
    ..InstrInfo::binding("xop", TySet::of(&[Ty::U32]), [K::V, K::V, K::V.or(K::NONE), K::V.or(K::NONE), K::EMPTY])
}
.doc(
    Section::Units,
    &[Form::new(
        "xop",
        "xop.UNIT[.FUNC] D, A[, B[, C]]",
        "An SG-wide operation on the extension unit `UNIT`, which the implementation configures (simpipe: \
         `custom_units` in the GPU configuration); `FUNC` (0 to 255) selects its operation.",
        "xop.mac.1 {r0..r3}, r4, r5",
        Unit::Custom,
    )],
)
.encoded(Encoding {
    opc: OpcAssign::Extension,
    ..Encoding::plain(0, InstrClass::Extension, SubLayout::Xop).count(CountSource::LitBytes)
})
.described(&XOP)];

const XOP: InstrDoc = InstrDoc::new(
    "Extension-unit operation",
    ContractClass::Extension,
    &[
        op(Slot::D, "D", "destination vector, 1-64 registers", St::Bits),
        op(Slot::S0, "A", "source vector, 1-64 registers", St::Bits),
        op(Slot::S1, "B", "optional source vector", St::Bits),
        op(Slot::S2, "C", "optional source vector; only with `B` (rule V-13)", St::Bits),
    ],
    "\
f = function FUNC of extension unit UNIT            # implementation-defined
X = the words of A, B, C of the threads in P, lane-major, R words per lane
Y = f(X, the current words of D of P)
the words of D of the threads in P = Y              # threads not in P keep D",
)
.types_note("No type suffix: the operands are untyped 32-bit registers (the IR type is `u32`).")
.modifiers(&[
    named_modifier(
        "extension unit",
        "`.UNIT`",
        "the unit's name: 1-16 lower-case letters, digits and `_`, starting with a letter; at most 128 per kernel \
         (rule V-19, E503); required",
    ),
    named_modifier("function", "`.FUNC`", "the unit's operation, 0-255; default 0 (E206 above 255)"),
])
.note(
    "`f` is the unit's function. The words are gathered in the fragment layout of R-B.2: word `lane * R + r` is register `r` of the operand in \
     that lane. What a unit computes, its timing and its energy are the implementation's configuration (simpipe: \
     `custom_units` in the GPU configuration); a launch that names a unit the implementation lacks is refused. The \
     unit index `OPC - 0x80` names an entry of the kernel's extension-unit table (E814 past it).",
)
.ordering("none")
.cases(&[
    case("fmt-V-19", "a bad unit name, or more than 128 units in a kernel: E503"),
    case("fmt-V-13", "`C` without `B`: E104"),
])
.timing(PipeClass::Custom, EnergyClass::Custom)
.example(
    "\
mov.u32 r4, %lane
mov.u32 r5, 3
xop.mac.1 {r0..r3}, r4, r5
xop.mac {r0..r3}, {r4..r5}",
);
