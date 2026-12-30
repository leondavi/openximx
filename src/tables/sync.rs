// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Table entries: `barrier.wait`, `barrier.arrive`, `grid.sync` (opcodes
//! 0x48-0x4A, spec section 8.3.1). The barrier rules B-1 to B-8 and the
//! ordering each construct implies are spec chapter 12; a barrier's scope
//! modifier makes it a fence at that scope (layout BAR, spec section
//! 8.3.2).

use super::contract::{case, Case, ContractClass};
use super::docs::{modifier, op, InstrDoc, OperandDoc, SlotType as St};
use super::encoding::{Encoding, MemClass, SubLayout};
use super::pipe::{EnergyClass, PipeClass};
use super::{Form, Group, InstrInfo, KindSet as K, Section, TypeSuffixes, NO_OPERANDS};
use crate::ir::instr::Slot;
use crate::ir::opcode::{InstrClass, Unit};
use crate::ir::types::{Ty, TySet};

/// `[id[, count]]`: two optional literals.
const BARRIER: [K; 5] = [K::EMPTY, K::L.or(K::NONE), K::L.or(K::NONE), K::EMPTY, K::EMPTY];

/// A synchronization entry: no type suffix, cannot be guarded (V-17).
const fn sync(name: &'static str, signature: [K; 5], encoding: Encoding) -> InstrInfo {
    InstrInfo {
        type_suffixes: TypeSuffixes::None,
        ..InstrInfo::binding(name, TySet::of(&[Ty::U32]), signature).encoded(encoding)
    }
}

const fn bar(opc: u8) -> Encoding {
    Encoding::plain(opc, InstrClass::Sync, SubLayout::Bar)
        .mem(MemClass::Barrier)
        .sub_note("with FENCE = 1, MEM.SCOPE must be `wg`, `dev` or `sys`; `sg` is refused in stage B with E302 (V-8)")
}

/// The synchronization entries, in opcode order.
pub(super) const ENTRIES: &[InstrInfo] = &[
    sync("barrier.wait", BARRIER, bar(0x48))
        .groups(&[Group::Scope])
        .doc(
            Section::Sync,
            &[Form::new(
                "barrier.wait",
                "barrier.wait[.S] [id[, n]]",
                "Waits at work-group barrier `id` (0 to 15, default 0) until `n` threads (default: every live thread \
                 of the WG) have arrived. With a scope `S` (`wg dev sys`) it is also a fence. Cannot be guarded.",
                "barrier.wait 0",
                Unit::Ctrl,
            )],
        )
        .described(&WAIT),
    sync("barrier.arrive", BARRIER, bar(0x49))
        .groups(&[Group::Scope])
        .doc(
            Section::Sync,
            &[Form::new(
                "barrier.arrive",
                "barrier.arrive[.S] [id[, n]]",
                "Arrives at barrier `id` without waiting (a producer signals, consumers `barrier.wait`).",
                "barrier.arrive 1, 64",
                Unit::Ctrl,
            )],
        )
        .described(&ARRIVE),
    sync("grid.sync", NO_OPERANDS, Encoding::plain(0x4A, InstrClass::Sync, SubLayout::Zero))
        .doc(
            Section::Sync,
            &[Form::new(
                "grid.sync",
                "grid.sync",
                "Barrier across the whole grid. Needs a cooperative launch, in which every WG is resident at once (E606 \
                 otherwise).",
                "grid.sync",
                Unit::Ctrl,
            )],
        )
        .described(&GRID_SYNC),
];

/// The two optional operands of a barrier.
const BARRIER_OPERANDS: &[OperandDoc] = &[
    op(Slot::S0, "id", "barrier id, a literal 0-15; default 0 (rule V-10)", St::U32),
    op(Slot::S1, "n", "thread count, a literal 1-4096; default: every live thread of the WG", St::U32),
];

const SCOPE_ROW: &str = "`.wg` `.dev` `.sys`";

const BARRIER_NOTE: &str = "`arrive(t, b, n)` records thread t's arrival at barrier object b with count n (none \
     when absent). Arrival is per thread; a thread arrives at most once per phase (B-5). A phase completes \
     when `n` threads have arrived, or, with no count, every live thread of the WG (B-6); an exited thread leaves \
     the expected set. `n` must be a multiple of `%sgsize` and at most the WG size (B-2, checked at launch, E605), \
     and every arrival of a phase gives the same `n` (B-3). Arrivals from both arms of one divergent branch are one \
     phase (B-4a); any other non-uniform arrival within an SG is undefined (B-4b). The older spellings `bar.sync`, \
     `bar` and `bar.arrive` are accepted (appendix D).";

const BARRIER_CASES: &[Case] = &[
    case("app-a-bar-count", "a count that is not a multiple of `%sgsize` or exceeds the WG: E605 at launch"),
    case("app-a-bar-mixed-count", "arrivals with different counts in one phase: run-time error E903"),
    case("app-a-bar-ifelse", "arrivals from both arms of a divergent branch: one phase"),
    case("app-a-bar-nonuniform", "any other non-uniform arrival within one SG: undefined; detected"),
    case("app-a-bar-rearrive", "a second arrival in one phase: run-time error E904"),
    case("app-a-deadlock", "a phase that can never complete: run-time error E905 with a report"),
];

const BARRIER_ORDERING: &str = "Every arrival of a phase is a release and every completed `barrier.wait` of that \
     phase an acquire: each arrival synchronizes-with each completed wait (B-7, `sync-B-7`; §13.5, \
     `mm-sw-barrier`). A bare barrier, or `.wg`, orders local memory, and global memory at scope `.wg`; `.dev` and \
     `.sys` widen the global part to that scope (R12.9, `sync-ordering-table`).";

const WAIT: InstrDoc = InstrDoc::new(
    "Arrive at a barrier and wait",
    ContractClass::Barrier,
    BARRIER_OPERANDS,
    "\
for each thread t of the issuing group:          # no guard (rule V-17)
    arrive(t, barrier[id] of t's WG, n)          # B-5: once per phase
    wait until the phase t arrived at completes  # B-6",
)
.modifiers(&[modifier(
    Group::Scope,
    SCOPE_ROW,
    "the barrier is also a fence at this scope (rule V-8, E302 for `.sg`); without it the barrier still orders \
     memory as B-7 says for a bare barrier",
)])
.note(BARRIER_NOTE)
.ordering(BARRIER_ORDERING)
.cases(BARRIER_CASES)
.timing(PipeClass::Barrier, EnergyClass::Control)
.example(
    "\
.local 256
mov.u32 r1, %lid.x
shl.b32 r2, r1, 2
st.local.u32 [r2], r1
barrier.wait
xor.b32 r3, r2, 4
ld.local.u32 r4, [r3]
barrier.wait.dev 1",
);

const ARRIVE: InstrDoc = InstrDoc::new(
    "Arrive at a barrier without waiting",
    ContractClass::Barrier,
    BARRIER_OPERANDS,
    "\
for each thread t of the issuing group:          # no guard (rule V-17)
    arrive(t, barrier[id] of t's WG, n)          # B-5: once per phase; never waits",
)
.modifiers(&[modifier(Group::Scope, SCOPE_ROW, "the arrival is also a release fence at this scope (rule V-8)")])
.note(BARRIER_NOTE)
.ordering(
    "The arrival is a release at the barrier's scope; it synchronizes-with every completed `barrier.wait` of the \
     phase (B-7, `sync-B-7`; R12.9, `sync-ordering-table`). `barrier.arrive id` followed by `barrier.wait id` in one \
     thread is erroneous whether or not the phase completed in between (B-5).",
)
.cases(BARRIER_CASES)
.timing(PipeClass::Barrier, EnergyClass::Control)
.example(
    "\
mov.u32 r1, %sgid
cmp.eq.u32 p0, r1, 0
@!p0 bra CONSUMER
barrier.arrive 1, 32
exit
CONSUMER:
barrier.wait 1, 32",
);

const GRID_SYNC: InstrDoc = InstrDoc::new(
    "Grid-wide barrier",
    ContractClass::Grid,
    &[],
    "\
for each thread t of the issuing group:          # no guard (rule V-17)
    arrive(t, the grid barrier)
    wait until every live thread of the grid has arrived",
)
.note(
    "`arrive(t, the grid barrier)` records thread t's arrival. Needs a cooperative launch, in which every WG of the grid is resident at once (R14.2, `prog-cooperative`); every \
     live thread of the grid must reach it at one static instruction (R12.8, `sync-grid-sync`).",
)
.ordering("A release and an acquire at `.dev` among all threads of the grid (R12.8; R12.9, `sync-ordering-table`).")
.cases(&[
    case("app-a-grid-sync", "`grid.sync` without a cooperative launch: refused (E606)"),
    case("app-a-coop", "a cooperative launch that cannot be made resident: refused (E606)"),
    case("app-a-deadlock", "a live thread that never reaches it: deadlock, E905"),
])
.timing(PipeClass::GridSync, EnergyClass::Control)
.example(
    "\
.params buffer
ld.arg.u32 r0, [0]
mov.u32 r1, %gid.x
atom.noret.global.add.u32 [r0], 1
grid.sync
ld.global.u32 r2, [r0]",
);
