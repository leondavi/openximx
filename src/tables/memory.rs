// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Table entries: `ld`, `st`, `atom`, `atom.noret`, `fence` (opcodes
//! 0x30-0x34, spec section 8.3.1). `ld.arg` is `ld` with space `arg`.
//! Rules V-4 to V-9 refine what each space and order allows; the address
//! arithmetic is spec R8.17, alignment and bounds R4.9 and R4.10, and the
//! ordering the memory model of chapter 13.

use super::contract::{case, Case, ContractClass};
use super::docs::{modifier, op, InstrDoc, OperandDoc, SlotType as St, D};
use super::encoding::{CountSource, Encoding, MemClass, SubLayout};
use super::pipe::{EnergyClass, PipeClass};
use super::{Form, Group, InstrInfo, KindSet as K, Section, TypeSuffixes as T, NARROW, NO_OPERANDS, PACKED, T32};
use crate::ir::instr::Slot;
use crate::ir::opcode::{InstrClass, Unit};
use crate::ir::types::{Ty, TySet};

const NO: K = K::EMPTY;
const MEM_TYPES: TySet = T32.union(PACKED).union(NARROW);

/// An encoding of the memory class.
const fn enc(opc: u8, sub: SubLayout, mem: MemClass) -> Encoding {
    Encoding::plain(opc, InstrClass::Memory, sub).mem(mem)
}

/// The encoding of `ld` and `st`, which have a vector width.
const fn enc_vn(opc: u8, mem: MemClass) -> Encoding {
    Encoding { vn: true, ..enc(opc, SubLayout::Space, mem).count(CountSource::VecWidth) }
}

/// The memory entries, in opcode order.
pub(super) const ENTRIES: &[InstrInfo] = &[
    InstrInfo::binding("ld", MEM_TYPES, [K::R.or(K::V), K::M, NO, NO, NO])
        .groups(&[Group::Space, Group::Vector, Group::Order, Group::Scope, Group::Cache])
        .doc(
            Section::Memory,
            &[
                Form::new(
                    "ld",
                    "ld.SPACE[.ORDER[.S]][.cg][.v2|.v4].T d, [addr]",
                    "Loads from `.global` or `.local` memory. `[addr]` is `[rN]`, `[rN+imm]` or `[imm]`; `.v2` and \
                     `.v4` load consecutive words into `{r4, r5}` or `{r4..r7}`; `ld.global.acquire.S` orders later \
                     accesses after it at scope `S`.",
                    "ld.global.f32 r1, [r0+4]",
                    Unit::Ldst,
                ),
                Form::new(
                    "ld.arg",
                    "ld.arg.T d, [i]",
                    "Reads launch argument `i` (a 32-bit word: a buffer address or a scalar). Arguments are the same \
                     for every thread.",
                    "ld.arg.u32 r0, [0]",
                    Unit::Alu,
                ),
            ],
        )
        .encoded(
            enc_vn(0x30, MemClass::Load)
                .sub_note(
                    "all three spaces; with code 2 (`arg`) VN, MEM and the base register must be 0, and stage B \
                     refuses them with E302 or E205 (V-5, V-7, V-9)",
                )
                .lit_note("with SPACE = `arg` (`ld.arg`), the parameter index (V-9)"),
        )
        .described(&LD),
    InstrInfo::binding("st", MEM_TYPES, [NO, K::M, K::VALUE.or(K::V), NO, NO])
        .groups(&[Group::Space, Group::Vector, Group::Order, Group::Scope])
        .doc(
            Section::Memory,
            &[Form::new(
                "st",
                "st.SPACE[.ORDER[.S]][.v2|.v4].T [addr], a",
                "Stores `a` to `.global` or `.local` memory; `st.global.release.S` makes earlier accesses visible \
                 before it at scope `S`.",
                "st.global.u32 [r0], r1",
                Unit::Ldst,
            )],
        )
        .encoded(enc_vn(0x31, MemClass::Store).sub_note(
            "`st` allows codes 0 and 1 only: code 2 (`arg`) passes stage A and is refused in stage B with E302 (V-6)",
        ))
        .described(&ST),
    InstrInfo::binding("atom", T32, [K::R, K::M, K::VALUE, K::VALUE.or(K::NONE), NO])
        .groups(&[Group::Space, Group::AtomOp, Group::Order, Group::Scope])
        .doc(
            Section::Atomic,
            &[Form::new(
                "atom",
                "atom.SPACE.OP[.ORDER][.S].T d, [addr], b[, c]",
                "Atomic read-modify-write that returns the old value. `OP` is `add min max exch cas and or xor` (`cas` \
                 compares with `b` and stores `c`); `.f32` supports `add` and `exch`. `ORDER` is `relaxed` (default), \
                 `acquire`, `release`, `acq_rel` or `sc`.",
                "atom.global.add.u32 r2, [r0], 1",
                Unit::Ldst,
            )],
        )
        .encoded(enc(0x32, SubLayout::Atom, MemClass::Atomic).sub_note(
            "with TY = `f32` only the operations 0 (`add`) and 3 (`exch`); stage B refuses others with E301 (V-4)",
        ))
        .described(&ATOM),
    InstrInfo::binding("atom.noret", T32, [NO, K::M, K::VALUE, NO, NO])
        .groups(&[Group::Space, Group::AtomOp, Group::Order, Group::Scope])
        .doc(
            Section::Atomic,
            &[Form::new(
                "atom.noret",
                "atom.noret.SPACE.OP[.ORDER][.S].T [addr], b",
                "An atomic without a result (`add min max and or xor`): the SG does not wait for it to complete.",
                "atom.noret.global.add.u32 [r0], 1",
                Unit::Ldst,
            )],
        )
        .encoded(enc(0x33, SubLayout::Atom, MemClass::Atomic).sub_note(
            "operations 3 (`exch`) and 4 (`cas`) pass stage A and are refused in stage B with E302 (V-14); with TY = \
             `f32` only 0 (`add`), E301 otherwise (V-4)",
        ))
        .described(&ATOM_NORET),
    InstrInfo { type_suffixes: T::None, ..InstrInfo::binding("fence", TySet::of(&[Ty::U32]), NO_OPERANDS) }
        .groups(&[Group::Order, Group::Scope])
        .doc(
            Section::Sync,
            &[Form::new(
                "fence",
                "fence[.ORDER][.S]",
                "Orders this thread's memory accesses at scope `S` (`sg wg dev sys`; default `dev`); without an order \
                 it is sequentially consistent.",
                "fence.acq_rel.dev",
                Unit::Ctrl,
            )],
        )
        .encoded(enc(0x34, SubLayout::Zero, MemClass::Fence))
        .described(&FENCE),
];

/// The memory operand `[addr]` in slot S0.
const ADDR: OperandDoc = op(Slot::S0, "addr", "memory operand `[base+offset]`", St::Address);

/// How every global or local access computes and checks its address (four
/// lines of pseudocode at the indentation of a loop body).
macro_rules! address {
    ($size:literal) => {
        concat!(
            "    addr = w32(base(l) + sext32(off))       # base(l) = 0 without a base register (R8.17)\n",
            "    require addr mod ",
            $size,
            " = 0      # R4.9; E901 otherwise\n",
            "    require [addr, addr + ",
            $size,
            ") inside the space's memory     # R4.10; E902 otherwise",
        )
    };
}

/// The read-modify-write of an atomic, inside `atomically:` (eight
/// spaces), with the operations of `atom` or, without `exch` and `cas`, of
/// `atom.noret`.
macro_rules! rmw {
    ($($extra:literal),*) => {
        concat!(
            "        old = mem_T[addr]\n",
            "        new = case OP of\n",
            "            add:  (T = f32) ? R(F(old) + F(b[l])) : old +w b[l]\n",
            "            min:  (int(old) <= int(b[l])) ? old : b[l]\n",
            "            max:  (int(old) >= int(b[l])) ? old : b[l]\n",
            $($extra,)*
            "            and:  old and b[l];   or: old or b[l];   xor: old xor b[l]\n",
            "        mem_T[addr] = new",
        )
    };
}

/// The cases of every global or local access.
const ACCESS_CASES: &[Case] = &[
    case("app-a-misaligned", "a misaligned access: run-time error E901"),
    case("app-a-oob", "an access outside the buffers or the WG's local memory: run-time error E902"),
    case("app-a-race", "a data race or scope race: bounded undefined values"),
];

const fn memory(title: &'static str, operands: &'static [OperandDoc], semantics: &'static str) -> InstrDoc {
    InstrDoc::new(title, ContractClass::Memory, operands, semantics)
        .timing(PipeClass::LoadStore, EnergyClass::LoadStore)
}

const SPACE_ROW: &str = "`.global` `.local` `.arg`";

const LD: InstrDoc = memory(
    "Load",
    &[op(Slot::D, "d", "destination register, or a vector of n = 1, 2 or 4 registers", St::Ty), ADDR],
    concat!(
        "\
for each l in P:
    if SPACE = arg:
        d[l] = arg[off]                     # launch argument `off`, a 32-bit word (R3.4)
        continue
",
        address!("size(T) * n"),
        "
    for i in 0..n-1:
        d[l][i] = ext_T(mem_T[addr + size(T) * i])          # R5.8; n = the vector width",
    ),
)
.types_note(
    "With space `.global` or `.local`: the 32-bit, packed and narrow types; a vector width of 2 or 4 needs a 4-byte \
     type (rule V-5, E301). `ld.arg` takes `u32 s32 f32 b32`.",
)
.modifiers(&[
    modifier(
        Group::Space,
        SPACE_ROW,
        "global memory, the WG's local memory, or the launch arguments (`ld.arg`); required (E303). Older spellings \
         `.shared`, `.param`",
    ),
    modifier(
        Group::Vector,
        "`.v2` `.v4`",
        "load n = 2 or 4 consecutive elements into a vector of n registers; `.global` and `.local` only (rule V-5, \
         E302)",
    ),
    modifier(
        Group::Order,
        "`.relaxed` `.acquire`",
        "a strong load, relaxed or acquire, with space `.global` only (rule V-7, E302); without an order the load is \
         weak",
    ),
    modifier(
        Group::Scope,
        "`.sg` `.wg` `.dev` `.sys`",
        "the scope of an ordered load; default `.dev`; only with an order (V-7)",
    ),
    modifier(Group::Cache, "`.cg`", "cache at the L2 only: a hint, `.global` only, never makes the load strong"),
])
.note(
    "`d[l][i]` is register i of the destination vector (a scalar destination when n = 1); `ext_T` zero- or \
     sign-extends a narrow value by `T` (R5.8, `num-narrow-reg`). For `ld.arg` the memory operand has no base \
     register and its offset is the parameter index (rule V-9).",
)
.ordering(
    "Without an order the load is weak (R13.6, `mm-weak`). `.relaxed` and `.acquire` make it strong at scope `S` \
     (R13.7, `mm-strong`); an acquire load is an acquire pattern: accesses after it in program order are ordered \
     after it for threads it synchronizes with (§13.5, `mm-sw-release-acquire`). `.cg` never makes a load strong. \
     `ld.arg` reads the read-only argument space and cannot race.",
)
.cases(&[
    case("app-a-misaligned", "a misaligned access: run-time error E901"),
    case("app-a-oob", "an access outside the buffers or the WG's local memory: run-time error E902"),
    case("app-a-arg-index", "an argument index beyond `.params`: E502"),
    case("app-a-race", "a data race or scope race: bounded undefined values"),
])
.example(
    "\
.params buffer
.local 64
ld.arg.u32 r0, [0]
ld.global.u32 r1, [r0]
ld.global.acquire.wg.u32 r2, [r0+4]
ld.global.v4.f32 {r4..r7}, [r0+16]
ld.local.u16 r3, [8]",
);

const ST: InstrDoc = memory(
    "Store",
    &[ADDR, op(Slot::S1, "a", "the value, or a vector of n = 1, 2 or 4 registers", St::Ty)],
    concat!(
        "\
for each l in P:
",
        address!("size(T) * n"),
        "
    for i in 0..n-1:
        mem_T[addr + size(T) * i] = low_T(a[l][i])          # R5.8; n = the vector width",
    ),
)
.types_note(
    "The 32-bit, packed and narrow types; a vector width of 2 or 4 needs a 4-byte type (rule V-5, E301). A literal \
     source must fit a narrow `T` (rule V-21, E204).",
)
.modifiers(&[
    modifier(Group::Space, "`.global` `.local`", "the space; required (E303); `.arg` is read-only (rule V-6, E302)"),
    modifier(
        Group::Vector,
        "`.v2` `.v4`",
        "store n = 2 or 4 consecutive elements from a vector of n registers (rule V-5)",
    ),
    modifier(
        Group::Order,
        "`.relaxed` `.release`",
        "a strong store, relaxed or release, with space `.global` only (rule V-7, E302); without an order the store \
         is weak",
    ),
    modifier(
        Group::Scope,
        "`.sg` `.wg` `.dev` `.sys`",
        "the scope of an ordered store; default `.dev`; only with an order (V-7)",
    ),
])
.note("`low_T` is the low 1, 2 or 4 bytes of the register (R5.8, `num-narrow-reg`).")
.ordering(
    "Without an order the store is weak (R13.6, `mm-weak`). `.relaxed` and `.release` make it strong at scope `S` \
     (R13.7, `mm-strong`); a release store is a release pattern: accesses before it in program order are visible to \
     a thread whose acquire reads it (§13.5, `mm-sw-release-acquire`).",
)
.cases(ACCESS_CASES)
.example(
    "\
.params buffer
ld.arg.u32 r0, [0]
mov.u32 r1, %gid.x
st.global.u32 [r0], r1
st.global.release.dev.u32 [r0+4], 1
st.global.v2.b32 [r0+8], {r2, r3}
st.global.u8 [r0+16], 255",
);

/// The ordering paragraph of both atomics: everything but the orders.
macro_rules! atom_ordering {
    ($orders:literal) => {
        concat!(
            "Always strong; the default order is relaxed and the default scope `.dev` (R13.5, `mm-default-scope`; \
             R13.7, `mm-strong`). ",
            $orders,
            " Read-modify-writes of one location by different threads (and lanes) are atomic and totally ordered by \
             coherence (A2, `mm-A2`); which order occurs is not specified. A scope that does not include both \
             threads makes the pair a scope race (R13.12, `mm-race`)."
        )
    };
}

const ATOM: InstrDoc = memory(
    "Atomic read-modify-write",
    &[
        D,
        ADDR,
        op(Slot::S1, "b", "operand (for `cas`: the compare value)", St::Ty),
        op(Slot::S2, "c", "the new value of `cas` (present exactly for `cas`)", St::Ty),
    ],
    concat!(
        "for each l in P, one read-modify-write at a time:       # atomic (A2)\n",
        address!("size(T)"),
        "\n    atomically:\n",
        rmw!("            exch: b[l]\n", "            cas:  (old = b[l]) ? c[l] : old\n"),
        "\n    d[l] = old",
    ),
)
.types_note("`u32 s32 f32 b32`; `.f32` takes only `add` and `exch` (rule V-4, E301).")
.modifiers(&[
    modifier(Group::Space, "`.global` `.local`", "the space; required (E303)"),
    modifier(
        Group::AtomOp,
        "`.add` `.min` `.max` `.exch` `.cas` `.and` `.or` `.xor`",
        "the operation; required (E303). `min` and `max` compare signed for `s32`; `cas` compares bit patterns",
    ),
    modifier(
        Group::Order,
        "`.relaxed` `.acquire` `.release` `.acq_rel` `.sc`",
        "the order; default relaxed (rule V-7)",
    ),
    modifier(Group::Scope, "`.sg` `.wg` `.dev` `.sys`", "the scope; default `.dev` (R13.5)"),
])
.note("`F(x)` and `R(v)` are binary32 (`add.f32` rounds to nearest even); integer `add` wraps.")
.ordering(atom_ordering!(
    "`.acquire`, `.release` and `.acq_rel` make it an acquire or a release pattern or both, and `.sc` puts it in the \
     Fence-SC order S (§13.5, `mm-sw-fence-sc`)."
))
.cases(ACCESS_CASES)
.timing(PipeClass::Atomic, EnergyClass::LoadStore)
.example(
    "\
.params buffer
.local 64
ld.arg.u32 r0, [0]
atom.global.add.u32 r1, [r0], 1
atom.global.cas.b32 r2, [r0+4], 0, 1
atom.global.exch.f32 r3, [r0+8], 2.5
atom.local.max.acq_rel.wg.s32 r4, [16], r1",
);

const ATOM_NORET: InstrDoc = memory(
    "Atomic without a result (reduction to memory)",
    &[ADDR, op(Slot::S1, "b", "operand", St::Ty)],
    concat!(
        "for each l in P, one read-modify-write at a time:       # atomic (A2)\n",
        address!("size(T)"),
        "\n    atomically:\n",
        rmw!(),
    ),
)
.types_note("`u32 s32 f32 b32`; `.f32` takes only `add` (rule V-4, E301).")
.modifiers(&[
    modifier(Group::Space, "`.global` `.local`", "the space; required (E303)"),
    modifier(
        Group::AtomOp,
        "`.add` `.min` `.max` `.and` `.or` `.xor`",
        "the operation; required (E303); `exch` and `cas` are not allowed (rule V-14, E302)",
    ),
    modifier(
        Group::Order,
        "`.relaxed` `.release`",
        "the order; default relaxed; reductions form no acquire pattern (V-7)",
    ),
    modifier(Group::Scope, "`.sg` `.wg` `.dev` `.sys`", "the scope; default `.dev` (R13.5)"),
])
.note("The older spelling `red` is accepted (appendix D). The issuing thread does not wait for the result.")
.ordering(atom_ordering!(
    "`.release` makes it a release pattern (§13.5, `mm-sw-release-acquire`); a reduction is never an acquire \
     pattern, as in PTX (rule V-7)."
))
.cases(ACCESS_CASES)
.timing(PipeClass::Atomic, EnergyClass::LoadStore)
.example(
    "\
.params buffer
ld.arg.u32 r0, [0]
atom.noret.global.add.u32 [r0], 1
atom.noret.global.max.release.s32 [r0+4], -3",
);

const FENCE: InstrDoc = InstrDoc::new(
    "Memory fence",
    ContractClass::Memory,
    &[],
    "\
for each l in P:
    fence(ORDER, S)          # an event in thread l's program order; no value changes",
)
.modifiers(&[
    modifier(Group::Order, "`.acquire` `.release` `.acq_rel` `.sc`", "the order; default `.sc` (rule V-7)"),
    modifier(Group::Scope, "`.sg` `.wg` `.dev` `.sys`", "the scope; default `.dev` (R13.5)"),
])
.note(
    "`fence(ORDER, S)` is the fence event of chapter 13 with the instruction's order and scope. The older spelling \
     `membar` is accepted (appendix D). A bare `fence` is `fence.sc.dev`.",
)
.ordering(
    "A fence orders this thread's memory accesses to every space (R13.4, `mm-fence-all-spaces`) at scope `S`. A \
     release fence followed by a strong write is a release pattern; a strong read followed by an acquire fence is an \
     acquire pattern; fences order only strong accesses of other threads (R13.17, `mm-litmus-fences`). `fence.sc` \
     takes part in the Fence-SC order S (§13.5, `mm-sw-fence-sc`; A4, `mm-A4`).",
)
.cases(&[case("mm-litmus-fences", "a fence orders only strong accesses of other threads")])
.timing(PipeClass::Fence, EnergyClass::Control)
.example(
    "\
.params buffer
ld.arg.u32 r0, [0]
st.global.u32 [r0], 1
fence.release.dev
st.global.relaxed.dev.u32 [r0+4], 1
fence",
);
