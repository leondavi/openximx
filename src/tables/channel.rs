// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Table entries: `chan.*`, the channel operations of MIMD programs
//! (planned; capability `channels`; opcodes 0x60-0x64 held, not encodable in
//! container 1.0, spec section 8.8.8). `chan.tryrecv` writes two
//! destinations: the register in D and the predicate in S1, though its text
//! form writes the predicate first. Their ordering is spec R12.10; the full
//! semantics are not specified yet.

use super::contract::{case, Capability, Case, ContractClass};
use super::docs::{op, InstrDoc, OperandDoc, SlotType as St};
use super::encoding::{Encoding, OpcAssign, SubLayout};
use super::pipe::{EnergyClass, PipeClass};
use super::{Form, InstrInfo, KindSet as K, Section, TextOrder, TypeSuffixes};
use crate::ir::instr::Slot;
use crate::ir::opcode::{InstrClass, Unit};
use crate::ir::types::{Ty, TySet};

const NO: K = K::EMPTY;

/// A channel entry, held at major opcode `opc`.
const fn chan(name: &'static str, opc: u8, signature: [K; 5]) -> InstrInfo {
    InstrInfo {
        type_suffixes: TypeSuffixes::None,
        ..InstrInfo::binding(name, TySet::of(&[Ty::U32]), signature).encoded(Encoding {
            opc: OpcAssign::Held(opc),
            ..Encoding::plain(opc, InstrClass::Channel, SubLayout::Zero)
        })
    }
}

/// The channel entries, in opcode order.
pub(super) const ENTRIES: &[InstrInfo] = &[
    chan("chan.send", 0x60, [NO, K::C, K::VALUE, NO, NO])
        .doc(
            Section::Channel,
            &[Form::new(
                "chan.send",
                "chan.send c, a",
                "Appends the value `a` of every active lane to channel `c`, in lane order. Waits until there is room \
                 for all of them; never sends part.",
                "chan.send jobs, r1",
                Unit::Ldst,
            )],
        )
        .described(&SEND),
    chan("chan.recv", 0x61, [K::R, K::C, NO, NO, NO])
        .doc(
            Section::Channel,
            &[Form::new(
                "chan.recv",
                "chan.recv d, c",
                "Removes one word of channel `c` per active lane, in lane order. Waits until enough words are present.",
                "chan.recv r1, jobs",
                Unit::Ldst,
            )],
        )
        .described(&RECV),
    chan("chan.trysend", 0x62, [K::P, K::C, K::VALUE, NO, NO])
        .doc(
            Section::Channel,
            &[Form::new(
                "chan.trysend",
                "chan.trysend p, c, a",
                "Like `chan.send` but never waits: sends for every active lane and sets `p`, or sends nothing and \
                 clears `p`.",
                "chan.trysend p1, jobs, r1",
                Unit::Ldst,
            )],
        )
        .described(&TRYSEND),
    // Written `chan.tryrecv p, d, c`: the predicate destination (S1) first.
    chan("chan.tryrecv", 0x63, [K::R, K::C, K::P, NO, NO])
        .order(TextOrder::S1First)
        .doc(
            Section::Channel,
            &[Form::new(
                "chan.tryrecv",
                "chan.tryrecv p, d, c",
                "Like `chan.recv` but never waits; `p` tells whether it received.",
                "chan.tryrecv p1, r1, jobs",
                Unit::Ldst,
            )],
        )
        .described(&TRYRECV),
    chan("chan.count", 0x64, [K::R, K::C, NO, NO, NO])
        .doc(
            Section::Channel,
            &[Form::new(
                "chan.count",
                "chan.count d, c",
                "The number of words in channel `c` right now (a snapshot that may be stale by the next instruction).",
                "chan.count r1, jobs",
                Unit::Ldst,
            )],
        )
        .described(&COUNT),
];

const C: OperandDoc = op(Slot::S0, "c", "a channel of the kernel's program", St::Channel);

const CHANNEL_NOTE: &str =
    "Planned (capability `channels`): the `.program`, `.role` and `.channel` directives declare \
     the channel. No OpenXIMX 0.1 implementation runs channel operations (simpipe reports E703), and container 1.0 \
     cannot encode them (R8.34, `enc-no-programs`: the encoder refuses with E817); their opcodes are held. A blocked \
     send or receive is a sync point, and delays an SG collective that its thread can still join (R12.10, R11.3).";

const CASES: &[Case] = &[case("app-a-unencodable", "encoding a module with channels: E817")];

const fn channel(title: &'static str, operands: &'static [OperandDoc], semantics: &'static str) -> InstrDoc {
    InstrDoc::new(title, ContractClass::Channel, operands, semantics)
        .note(CHANNEL_NOTE)
        .cases(CASES)
        .timing(PipeClass::Channel, EnergyClass::Channel)
        .capability(Capability::Channels)
}

const SEND: InstrDoc = channel(
    "Send to a channel",
    &[C, op(Slot::S1, "a", "the word each lane sends", St::U32)],
    "\
wait until channel c has room for |P| words
for each l in P, in ascending lane order:  append a[l] to c",
)
.ordering("The send of a word synchronizes-with the receive that takes it, at `.wg` (R12.10, `sync-channel-order`).")
.example("chan.send jobs, r1");

const RECV: InstrDoc = channel(
    "Receive from a channel",
    &[op(Slot::D, "d", "the word received", St::U32), C],
    "\
wait until channel c holds at least |P| words
for each l in P, in ascending lane order:  d[l] = remove the oldest word of c",
)
.ordering("The receive of a word is an acquire of its send, at `.wg` (R12.10, `sync-channel-order`).")
.example("chan.recv r1, jobs");

const TRYSEND: InstrDoc = channel(
    "Try to send to a channel",
    &[op(Slot::D, "p", "set if sent", St::Pred), C, op(Slot::S1, "a", "the word each lane sends", St::U32)],
    "\
if channel c has room for |P| words:
    for each l in P, in ascending lane order:  append a[l] to c
    for each l in P:  p[l] = true
else:
    for each l in P:  p[l] = false",
)
.ordering("As `chan.send` when it sends; a failed try orders nothing (R12.10, `sync-channel-order`).")
.example("chan.trysend p1, jobs, r1");

const TRYRECV: InstrDoc = channel(
    "Try to receive from a channel",
    &[op(Slot::S1, "p", "set if received", St::Pred), op(Slot::D, "d", "the word received", St::U32), C],
    "\
if channel c holds at least |P| words:
    for each l in P, in ascending lane order:  d[l] = remove the oldest word of c
    for each l in P:  p[l] = true
else:
    for each l in P:  p[l] = false",
)
.ordering("As `chan.recv` when it receives; a failed try orders nothing (R12.10, `sync-channel-order`).")
.example("chan.tryrecv p1, r1, jobs");

const COUNT: InstrDoc = channel(
    "Count the words in a channel",
    &[op(Slot::D, "d", "the number of words", St::U32), C],
    "\
n = the number of words in channel c now
for each l in P:  d[l] = n",
)
.ordering("A relaxed read (R12.10, `sync-channel-order`).")
.example("chan.count r1, jobs");
