// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Table entries: the work-group collectives `wgreduce`, `wgscan` and
//! `wgbcast` (opcodes 0x50-0x52, spec section 8.3.1). Who takes part is
//! spec R12.6 and R12.7; how values combine is R11.11, the two-level fold
//! with the identities of R11.7.

use super::contract::{case, Case, ContractClass};
use super::docs::{modifier, op, InstrDoc, SlotType as St, A, D};
use super::encoding::{Encoding, SubLayout};
use super::pipe::{EnergyClass, PipeClass};
use super::{Form, Group, InstrInfo, KindSet as K, Section, T32};
use crate::ir::instr::Slot;
use crate::ir::opcode::{InstrClass, Unit};
use crate::ir::types::{Ty, TySet};

const V: K = K::VALUE;
const NO: K = K::EMPTY;
/// The types of reductions and scans.
pub(super) const RED: TySet = TySet::of(&[Ty::U32, Ty::S32, Ty::F32]);

const fn enc(opc: u8, sub: SubLayout) -> Encoding {
    Encoding::plain(opc, InstrClass::WgTangled, sub)
}

/// The WG collective entries, in opcode order.
pub(super) const ENTRIES: &[InstrInfo] = &[
    InstrInfo::binding("wgreduce", RED, [K::R, V, NO, NO, NO])
        .groups(&[Group::RedOp])
        .doc(
            Section::Sync,
            &[Form::new(
                "wgreduce",
                "wgreduce.OP.T d, a",
                "Reduces `a` over the work-group (`add min max`); every contributing lane receives the result. Waits \
                 for the whole WG like `barrier.wait`.",
                "wgreduce.add.u32 r1, r0",
                Unit::Ctrl,
            )],
        )
        .encoded(enc(0x50, SubLayout::RedOp))
        .described(&WGREDUCE),
    InstrInfo::binding("wgscan", RED, [K::R, V, NO, NO, NO])
        .groups(&[Group::RedOp, Group::ScanKind])
        .doc(
            Section::Sync,
            &[Form::new(
                "wgscan",
                "wgscan.OP[.excl].T d, a",
                "Prefix scan over the work-group in work-item order, inclusive by default.",
                "wgscan.add.excl.u32 r1, r0",
                Unit::Ctrl,
            )],
        )
        .encoded(enc(0x51, SubLayout::Scan))
        .described(&WGSCAN),
    InstrInfo::binding("wgbcast", T32, [K::R, V, V, NO, NO])
        .doc(
            Section::Sync,
            &[Form::new(
                "wgbcast",
                "wgbcast.T d, a, id",
                "Gives every contributing lane the value `a` of the work-item with linear local id `id`.",
                "wgbcast.b32 r1, r0, 0",
                Unit::Ctrl,
            )],
        )
        .encoded(enc(0x52, SubLayout::Zero))
        .described(&WGBCAST),
];

/// Who takes part in a WG collective, in the notation of the pages.
macro_rules! contributors {
    () => {
        "\
wait until every live thread of the WG has arrived      # R12.6, one static instruction
C = the threads that executed it with a true guard      # R12.7; exited threads do not count
"
    };
}

/// The two-level reduction of R11.11.
macro_rules! partials {
    () => {
        "\
for each logical SG s with threads in C, in ascending order:
    part[s] = fold(OP, [a[t] for t in C of SG s, in ascending lane order])
"
    };
}

const RED_OP_ROW: &str = "`.add` `.min` `.max`";
const RED_OP_MEANING: &str = "the operation; required (E303); `min` and `max` compare signed for `s32` and follow \
     R5.6 item 5 for `f32`; identities: 0 (`add`), the largest value of T (`min`), the smallest (`max`)";

const WG_NOTE: &str = "The fold combines left to right, one rounding per step for `f32` (R11.7, `tangled-C5`), first \
     within each logical SG in lane order, then over the SG partials in SG order, so `f32` results are the same in \
     every column (R11.11, `tangled-wg`).";

const WG_ORDERING: &str = "Like a bare `barrier.wait`: every arrival is a release and the completed collective an \
     acquire, ordering local memory and global memory at `.wg` (R12.7; R12.9, `sync-ordering-table`).";

const WG_CASES: &[Case] = &[
    case("app-a-wg-collective", "reached at different static instructions: run-time error E907"),
    case("app-a-deadlock", "a live thread that never reaches it: deadlock, E905"),
];

const fn wg(title: &'static str, operands: &'static [super::docs::OperandDoc], semantics: &'static str) -> InstrDoc {
    InstrDoc::new(title, ContractClass::WgTangled, operands, semantics)
        .ordering(WG_ORDERING)
        .timing(PipeClass::WgCollective, EnergyClass::Control)
}

const WGREDUCE: InstrDoc = wg(
    "Work-group reduction",
    &[D, A],
    concat!(
        contributors!(),
        partials!(),
        "\
r = fold(OP, [part[s] for s in ascending order])
for each t in C:  d[t] = r",
    ),
)
.modifiers(&[modifier(Group::RedOp, RED_OP_ROW, RED_OP_MEANING)])
.note(WG_NOTE)
.cases(WG_CASES)
.example(
    "\
mov.u32 r1, %lid.x
wgreduce.add.u32 r2, r1
wgreduce.max.f32 r3, 1.5",
);

const WGSCAN: InstrDoc = wg(
    "Work-group prefix scan",
    &[D, A],
    concat!(
        contributors!(),
        partials!(),
        "\
for each t in C, in SG s at lane l:
    pre = [part[s'] for s' < s, in ascending order]
    q   = [a[k] for k in C of SG s, k <= l, ascending]      # .excl: k < l
    x   = (pre empty) ? [] : [fold(OP, pre)]
    y   = (q empty)   ? [] : [fold(OP, q)]
    d[t] = fold(OP, x ++ y)                                 # both empty: identity(OP, T)",
    ),
)
.modifiers(&[
    modifier(Group::RedOp, RED_OP_ROW, RED_OP_MEANING),
    modifier(Group::ScanKind, "`.incl` `.excl`", "inclusive (the default) or exclusive of the thread's own value"),
])
.note(WG_NOTE)
.cases(&[
    case("app-a-scan-excl-first", "the first contributor of an exclusive scan: the identity"),
    case("app-a-wg-collective", "reached at different static instructions: run-time error E907"),
])
.example(
    "\
mov.u32 r1, %lid.x
wgscan.add.u32 r2, 1
wgscan.min.excl.s32 r3, r1",
);

const WGBCAST: InstrDoc = wg(
    "Work-group broadcast",
    &[D, A, op(Slot::S1, "id", "linear local id of the source thread", St::U32)],
    concat!(
        contributors!(),
        "\
for each t in C:
    require id[t] < WG size and the thread with linear id id[t] is in C     # R12.7; E908
    d[t] = a[thread with linear id id[t]]",
    ),
)
.note("Each thread may name its own source; the value is copied unchanged.")
.cases(&[
    case("app-a-wgbcast", "a source thread that did not contribute: run-time error E908"),
    case("app-a-wg-collective", "reached at different static instructions: run-time error E907"),
])
.example(
    "\
mov.u32 r1, %lid.x
mul.u32 r2, r1, 3
wgbcast.b32 r3, r2, 0",
);
