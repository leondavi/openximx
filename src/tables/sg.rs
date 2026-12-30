// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Table entries: the sub-group collectives `sgvote`, `sgshuffle`,
//! `sgreduce`, `sgscan` and the matrix instruction `tmac` (opcodes
//! 0x58-0x5C, spec section 8.3.1). Their dynamic instances and
//! participants are spec R11.1 and R11.2, and their results R11.5 to R11.8,
//! whose pseudocode the pages repeat; `tmac`'s fragments are appendix B.

use super::contract::{case, Capability, Column, ContractClass, ModeException};
use super::docs::{modifier, op, InstrDoc, OperandDoc, SlotType as St, A, D};
use super::encoding::{CountSource, Encoding, SubLayout};
use super::pipe::{EnergyClass, PipeClass};
use super::wg::RED;
use super::{Form, Group, InstrInfo, KindSet as K, Section, TypeSuffixes as T, T32};
use crate::ir::instr::Slot;
use crate::ir::opcode::{InstrClass, Unit};
use crate::ir::types::{Ty, TySet};

const V: K = K::VALUE;
const NO: K = K::EMPTY;

const fn enc(opc: u8, sub: SubLayout) -> Encoding {
    Encoding::plain(opc, InstrClass::SgTangled, sub)
}

/// The SG collective and matrix entries, in opcode order.
pub(super) const ENTRIES: &[InstrInfo] = &[
    // The destination is a predicate for `any` and `all`, a register for
    // `ballot.b32` and a pair for `ballot.b64` (rule V-15).
    InstrInfo::binding(
        "sgvote",
        TySet::of(&[Ty::U32, Ty::B32, Ty::B64]),
        [K::P.or(K::R).or(K::V), K::P_NEG, NO, NO, NO],
    )
    .groups(&[Group::VoteMode])
    .doc(
        Section::Subgroup,
        &[Form::new(
            "sgvote",
            "sgvote.{any,all} p, [!]q; sgvote.ballot{.b32,.b64} d, [!]q",
            "Votes across the participating lanes of the SG: `any` and `all` set a predicate in every lane; \
                 `ballot` gives every lane the mask of lanes where `q` holds, in one register (`.b32`, valid while \
                 `%sgsize` is at most 32, E604) or a register pair (`.b64`, `{rN, rN+1}`).",
            "sgvote.ballot.b32 r1, p0",
            Unit::Alu,
        )],
    )
    .encoded(enc(0x58, SubLayout::Vote).count(CountSource::Pair).sub_note(
        "`any` and `all` need TY = `u32` and a predicate destination; `ballot` needs TY = `b32` with a register or \
         `b64` with a 2-register vector; stage B: E301 (V-15)",
    ))
    .described(&SGVOTE),
    InstrInfo::binding("sgshuffle", T32, [K::R, K::R, V, V.or(K::NONE), NO])
        .groups(&[Group::ShflMode])
        .doc(
            Section::Subgroup,
            &[Form::new(
                "sgshuffle",
                "sgshuffle.MODE.T d, a, b[, w]",
                "Reads register `a` of another lane: lane `b` (`idx`), `lane - b` (`up`), `lane + b` (`down`) or \
                 `lane ^ b` (`xor`), optionally within segments of `w` lanes (a power of two). `idx` wraps `b` modulo \
                 the SG (or segment) size; a source lane that is out of range or does not participate gives the lane \
                 its own value.",
                "sgshuffle.xor.b32 r1, r0, 1",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x59, SubLayout::Shfl))
        .described(&SGSHUFFLE),
    InstrInfo::binding("sgreduce", RED, [K::R, V, NO, NO, NO])
        .groups(&[Group::RedOp])
        .doc(
            Section::Subgroup,
            &[Form::new(
                "sgreduce",
                "sgreduce.OP.T d, a",
                "Reduces `a` over the participating lanes of the SG (`add min max`; `.u32 .s32 .f32`); every \
                 participant receives the result.",
                "sgreduce.add.u32 r1, r0",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x5A, SubLayout::RedOp))
        .described(&SGREDUCE),
    InstrInfo::binding("sgscan", RED, [K::R, V, NO, NO, NO])
        .groups(&[Group::RedOp, Group::ScanKind])
        .doc(
            Section::Subgroup,
            &[Form::new(
                "sgscan",
                "sgscan.OP[.excl].T d, a",
                "Prefix scan over the participating lanes in lane order, inclusive by default.",
                "sgscan.add.excl.u32 r1, r0",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x5B, SubLayout::Scan))
        .described(&SGSCAN),
    InstrInfo::binding("tmac", TySet::of(&[Ty::F32, Ty::S32]), [K::V, K::V, K::V, K::V, NO])
        .groups(&[Group::Tile])
        .suffixes(T::Two)
        .doc(
            Section::Units,
            &[Form::new(
                "tmac",
                "tmac.SHAPE.T.T2 D, A, B, C",
                "SG-wide tile multiply-accumulate on the matrix unit, `D = A x B + C`, with `SHAPE` `m8n8k8` or \
                 `m16n16k16` and types `.f32.f16`, `.f32.bf16`, `.s32.s8` or `.s32.u8`. The fragments are register \
                 vectors.",
                "tmac.m16n16k16.f32.f16 {r0..r7}, {r8..r11}, {r12..r15}, {r0..r7}",
                Unit::Matrix,
            )],
        )
        .encoded(enc(0x5C, SubLayout::Tile).count(CountSource::LitBytes).sub_note(
            "(TY, input type) must be (`f32`, `f16`), (`f32`, `bf16`), (`s32`, `s8`) or (`s32`, `u8`); stage B \
             refuses others with E301 (V-3)",
        ))
        .described(&TMAC),
];

/// The note every SG collective's page starts with: who `P` is.
macro_rules! instance_note {
    () => {
        "`P` is the participants of the dynamic instance, as [the introduction](README.md#participants-of-a-collective) \
         defines them (R11.1 `tangled-C1`, R11.2 `tangled-C0`, R11.3 `tangled-C6`)."
    };
}

const fn sg(title: &'static str, operands: &'static [OperandDoc], semantics: &'static str) -> InstrDoc {
    InstrDoc::new(title, ContractClass::SgTangled, operands, semantics)
        .ordering("none: SG collectives exchange register values only (R11.9, `tangled-no-order`)")
}

const SGVOTE: InstrDoc = sg(
    "Sub-group vote",
    &[
        op(Slot::D, "d", "`any`, `all`: a predicate; `ballot`: a register (`.b32`) or a pair (`.b64`)", St::Ty),
        op(Slot::S0, "q", "the vote, a predicate; may be negated (`!q`)", St::Pred),
    ],
    "\
any:     for each l in P:  d[l] = OR  over k in P of q[k]
all:     for each l in P:  d[l] = AND over k in P of q[k]
ballot:  m = sum over k in P with q[k] of 2^k              # bit k = lane k
         for each l in P:  d[l] = m          # b32: one register; b64: two, low word first",
)
.types_text(
    "`sgvote.any` and `sgvote.all` take no type suffix and write a predicate (the IR type is `u32`); \
     `sgvote.ballot` takes `.b32`, the default, with one destination register, or `.b64` with a vector of exactly 2 \
     registers",
)
.types_note(
    "Any other type or destination is E301 (rule V-15). `.b32` is valid only while `%sgsize` <= 32 (E604 at launch).",
)
.modifiers(&[modifier(
    Group::VoteMode,
    "`.any` `.all` `.ballot`",
    "the vote; required (E303). The predicate destination of `any` and `all` cannot be negated (rule V-12)",
)])
.note(concat!(
    instance_note!(),
    " Bits of a `.b64` ballot at and above `%sgsize` are 0 (R11.6, `tangled-C4`). The older spelling `vote` is \
     accepted (appendix D)."
))
.cases(&[
    case("app-a-ballot32", "`sgvote.ballot.b32` with `%sgsize` > 32: E604 at launch"),
    case("app-a-divergent-collective", "in divergent control flow: the result of its dynamic instance"),
])
.timing(PipeClass::SgExchange, EnergyClass::Alu)
.example(
    "\
mov.u32 r1, %lane
cmp.lt.u32 p0, r1, 5
sgvote.any p1, p0
sgvote.all p2, !p0
sgvote.ballot.b32 r2, p0
sgvote.ballot.b64 {r4, r5}, p0",
);

const SGSHUFFLE: InstrDoc = sg(
    "Sub-group shuffle",
    &[
        D,
        op(Slot::S0, "a", "the register read from the source lane", St::Ty),
        op(Slot::S1, "b", "lane number, or lane offset", St::U32),
        op(Slot::S2, "w", "segment width; absent or 0 means the whole SG", St::U32),
    ],
    "\
for each l in P:
    seg  = segment_width(w[l])          # 0, absent, or >= %sgsize: the whole SG;
                                        # otherwise rounded down to a power of two
    base = l & ~(seg - 1)
    src  = case MODE of
             idx:  base + (b[l] mod seg)
             up:   l - b[l]
             down: l + b[l]
             xor:  l ^ b[l]
    d[l] = (src in [base, base + seg) and src in P) ? a[src] : a[l]",
)
.types_note("`u32 s32 f32 b32`: the bits are moved unchanged.")
.modifiers(&[modifier(
    Group::ShflMode,
    "`.idx` `.up` `.down` `.xor`",
    "how the source lane is computed; required (E303). The older `.bfly` means `.xor`",
)])
.note(concat!(
    instance_note!(),
    " `segment_width(w)` is the whole SG when `w` is absent, 0 or at least `%sgsize`, and `w` rounded down to a \
     power of two otherwise. `b[l]` is unsigned and the arithmetic exact, so `up` past lane 0 is outside the segment. A source outside the \
     segment, outside the SG or not a participant gives the caller its own value (R11.5, `tangled-C3`). A literal \
     `w` must be a power of two from 1 to 64 (rule V-11, E206). The older spelling `shfl` is accepted (appendix D)."
))
.cases(&[
    case("app-a-shfl-nonpart", "a source that is not a participant, or outside the segment or SG: the caller's value"),
    case("app-a-shfl-seg-reg", "a register width that is not a power of two, or 0: rounded down; 0 is the whole SG"),
    case("app-a-shfl-seg-imm", "a literal width that is not a power of two up to 64: E206"),
])
.timing(PipeClass::SgExchange, EnergyClass::Alu)
.example(
    "\
mov.u32 r1, %lane
sgshuffle.xor.b32 r2, r1, 1
sgshuffle.idx.u32 r3, r1, 0
sgshuffle.down.f32 r4, r4, 4, 8",
);

const RED_OP_ROW: &str = "`.add` `.min` `.max`";
const RED_OP_MEANING: &str = "the operation; required (E303); `min` and `max` compare signed for `s32` and follow \
     R5.6 item 5 for `f32`; identities: 0 (+0.0 for `f32`) for `add`, the largest value of T (+inf) for `min`, the \
     smallest (-inf) for `max` (R11.7)";

const SGREDUCE: InstrDoc = sg(
    "Sub-group reduction",
    &[D, A],
    "\
r = fold(OP, [a[k] for k in P in ascending order])
for each l in P:  d[l] = r",
)
.modifiers(&[modifier(Group::RedOp, RED_OP_ROW, RED_OP_MEANING)])
.note(concat!(
    instance_note!(),
    " `fold` combines left to right, so `.f32` addition is sequential in ascending lane order with one rounding per \
     step and the same in every column; a different `%sgsize` MAY change it (R11.7, `tangled-C5`)."
))
.cases(&[
    case("app-a-f32-sgsize", "an `.f32` reduction at a different `%sgsize`: MAY differ"),
    case("app-a-divergent-collective", "in divergent control flow: the result of its dynamic instance"),
])
.timing(PipeClass::SgReduce, EnergyClass::Alu)
.example(
    "\
mov.u32 r1, %lane
sgreduce.add.u32 r2, r1
sgreduce.min.s32 r3, r1
cvt.f32.u32 r4, r1
sgreduce.add.f32 r5, r4",
);

const SGSCAN: InstrDoc = sg(
    "Sub-group prefix scan",
    &[D, A],
    "\
for each l in P:
    S = [a[k] for k in P in ascending order, k <= l]        # inclusive (the default)
    S = [a[k] for k in P in ascending order, k <  l]        # .excl
    d[l] = fold(OP, S)                                      # empty S: identity(OP, T)",
)
.modifiers(&[
    modifier(Group::RedOp, RED_OP_ROW, RED_OP_MEANING),
    modifier(Group::ScanKind, "`.incl` `.excl`", "inclusive (the default) or exclusive of the lane's own value"),
])
.note(concat!(instance_note!(), " The fold is left to right in lane order (R11.7, `tangled-C5`)."))
.cases(&[
    case("app-a-scan-excl-first", "the first participant of an exclusive scan: the identity"),
    case("app-a-divergent-collective", "in divergent control flow: the result of its dynamic instance"),
])
.timing(PipeClass::SgReduce, EnergyClass::Alu)
.example(
    "\
mov.u32 r1, %lane
sgscan.add.u32 r2, 1
sgscan.max.excl.s32 r3, r1",
);

const TMAC: InstrDoc = InstrDoc::new(
    "Tile multiply-accumulate",
    ContractClass::SgTangled,
    &[
        op(Slot::D, "D", "accumulator fragment written (appendix B)", St::Ty),
        op(Slot::S0, "A", "M x K input fragment", St::Ty2),
        op(Slot::S1, "B", "K x N input fragment", St::Ty2),
        op(Slot::S2, "C", "M x N accumulator fragment read", St::Ty),
    ],
    "\
require P = every live thread of the SG                 # R11.8; E909 otherwise
A, B, C = the tiles held in the fragments of P          # R-B.2 (row-major, R words per lane)
for i in 0..M-1, j in 0..N-1:                           # R-B.1
    if T = f32:   acc = f32(C[i][j])
                  for k in 0..K-1:  acc = fma(f32(A[i][k]), f32(B[k][j]), acc)
                  D[i][j] = bits32(acc)                 # canonical NaN
    else:         acc = C[i][j]
                  for k in 0..K-1:  acc = acc +w (A[i][k] *w B[k][j])
                  D[i][j] = acc
store D in the destination fragment of P                # R-B.2",
)
.types_note(
    "`T.T2` is `f32.f16`, `f32.bf16`, `s32.s8` or `s32.u8` (rule V-3, E301); `T` is the accumulator type, `T2` the \
     input type.",
)
.modifiers(&[modifier(Group::Tile, "`.m8n8k8` `.m16n16k16`", "the tile shape M x N x K; required (E303)")])
.note(
    "Each fragment is a register vector of exactly R registers per lane at the launch's `%sgsize` (R-B.3, \
     `mat-counts`: checked at launch, E909); the binary form encodes the counts in LIT (R8.20). Every element is \
     accumulated in increasing k, each `fma` rounding once (`f32(x)` and `bits32` as in chapter 0 §0.6.1), so results are exact and identical in every \
     implementation (R-B.1, `mat-accumulation`). `tmac` carries no memory ordering (R11.9).",
)
.exceptions(&[ModeException {
    column: Column::Mimd,
    text: "a launch of a kernel that contains `tmac` under MIMD, or a configuration that inherits it (SISD), is \
           refused with E603 (R2.7, `modes-exceptions`; R11.8, `tangled-tmac`)",
}])
.ordering("none: `tmac` exchanges register values only (R11.9, `tangled-no-order`)")
.cases(&[
    case("app-a-tmac-mimd", "`tmac` under MIMD or SISD: E603 at launch"),
    case("app-a-tmac-partial", "without every live lane of the SG, or with wrong fragment counts: E909"),
])
.timing(PipeClass::Matrix, EnergyClass::Matrix)
.capability(Capability::Matrix)
.example(
    "\
tmac.m8n8k8.f32.f16 {r8..r9}, {r0}, {r1}, {r8..r9}
tmac.m16n16k16.s32.s8 {r0..r7}, {r8..r9}, {r10..r11}, {r0..r7}",
);
