// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Table entries: `bra`, `exit`, `nop` (opcodes 0x40-0x42, spec section
//! 8.3.1). `bra` has no operand slots: its target is a field of its own,
//! encoded as a word offset in LIT (spec R8.18). The control-flow graph,
//! the two exit rules and reconvergence are spec chapter 10.

use super::contract::case;
use super::docs::{modifier, InstrDoc};
use super::encoding::{Encoding, SubLayout};
use super::pipe::{EnergyClass, PipeClass};
use super::{Form, Group, InstrInfo, Section, TypeSuffixes, NO_OPERANDS};
use crate::ir::opcode::{InstrClass, Unit};
use crate::ir::types::{Ty, TySet};

/// A control entry: no type suffix and no operand slots.
const fn control(name: &'static str, opc: u8, sub: SubLayout) -> InstrInfo {
    InstrInfo {
        type_suffixes: TypeSuffixes::None,
        ..InstrInfo::binding(name, TySet::of(&[Ty::U32]), NO_OPERANDS).encoded(Encoding::plain(
            opc,
            InstrClass::Control,
            sub,
        ))
    }
}

/// The control entries, in opcode order.
pub(super) const ENTRIES: &[InstrInfo] = &[
    control("bra", 0x40, SubLayout::Bra)
        .groups(&[Group::Hint])
        .doc(
            Section::Control,
            &[Form::new(
                "bra",
                "[@[!]p] bra[.thin|.wide] label",
                "Branches to `label`. Guarded by a predicate, lanes that disagree diverge and meet again at the \
                 branch's reconvergence point, its immediate post-dominator (spec chapter 10); `.thin` and `.wide` \
                 are placement hints that never change results.",
                "@p0 bra DONE",
                Unit::Ctrl,
            )],
        )
        .described(&BRA),
    control("exit", 0x41, SubLayout::Zero)
        .doc(
            Section::Control,
            &[
                Form::new(
                    "exit",
                    "exit",
                    "Ends the executing lanes. Every kernel ends with an implicit `exit`.",
                    "@p1 exit",
                    Unit::Ctrl,
                ),
                Form::new("ret", "ret", "An older spelling of `exit` (spec appendix D).", "ret", Unit::Ctrl),
            ],
        )
        .described(&EXIT),
    control("nop", 0x42, SubLayout::Zero)
        .doc(Section::Control, &[Form::new("nop", "nop", "Does nothing for one issue slot.", "nop", Unit::Ctrl)])
        .described(&NOP),
];

const BRA: InstrDoc = InstrDoc::lane(
    "Branch",
    &[],
    "\
for each thread l of the issuing group:
    next_pc[l] = (l in P) ? target : pc + 1         # P: the guard-true threads",
)
.modifiers(&[modifier(
    Group::Hint,
    "`.thin` `.wide`",
    "a placement hint for the region the branch opens: semantics-neutral, may be ignored (R15.1, \
     `mig-hints-neutral`); kept in the kernel's hint table, not in the instruction (R15.2)",
)])
.note(
    "`label` is not an operand slot: the target is an instruction index of the same kernel, encoded as \
     `pc + sext32(LIT)` (R8.18, `enc-branch`). A guarded `bra` is a conditional branch; its reconvergence point is \
     its immediate post-dominator in the CFG of R10.1, computed by every implementation and never encoded (R10.2, \
     `cf-R10.2`; R10.3). A guarded `bra` to an unguarded `exit` has one successor, `pc + 1` (rule E1, `cf-E1`). \
     Divergence changes no value (R10.4); SIMT runs the paths one after another in an implementation-defined order, \
     ITS waits at the reconvergence point subject to the yield rule, and MIMD ignores it (R10.5, timing and \
     progress only).",
)
.cases(&[
    case(
        "app-a-simt-order",
        "the order in which SIMT runs the two paths: implementation-defined, never affects values",
    ),
    case("app-a-hints", "hints honoured, ignored or stripped: the same results"),
])
.timing(PipeClass::Control, EnergyClass::Control)
.example(
    "\
mov.u32 r1, %lane
mov.u32 r2, 0
cmp.lt.u32 p0, r1, 8
@!p0 bra ELSE
add.u32 r2, r2, 1
bra.thin JOIN
ELSE:
add.u32 r2, r2, 2
JOIN:
exit",
);

const EXIT: InstrDoc = InstrDoc::lane(
    "End the thread",
    &[],
    "\
for each l in P:
    thread l ends: it is no longer live",
)
.note(
    "An exited thread leaves the expected set of every barrier phase it has not arrived at (chapter 12 §12.2) and \
     never delays a collective instance (R11.3, `tangled-C6`). A guarded `exit` has the single successor `pc + 1` \
     in the CFG (rule E2, `cf-E2`). The front end appends an unguarded `exit` to a kernel that does not end in one \
     (R7.2, `text-implicit-exit`). The older spelling `ret` is accepted (appendix D).",
)
.timing(PipeClass::Control, EnergyClass::Control)
.example(
    "\
mov.u32 r1, %gid.x
cmp.ge.u32 p0, r1, 1000
@p0 exit
add.u32 r2, r1, 1
exit",
);

const NOP: InstrDoc = InstrDoc::lane(
    "No operation",
    &[],
    "\
for each l in P:
    nothing                                 # no register, predicate or memory changes",
)
.timing(PipeClass::Control, EnergyClass::Control)
.example(
    "\
nop
@p0 nop",
);
