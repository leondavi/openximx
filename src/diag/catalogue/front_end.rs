// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Catalogue entries of the front end's lexical, operand, modifier and
//! label codes, E0xx to E4xx (spec chapter 7, section 7.4).

use super::{assemble, CodeInfo, Stage};
use crate::diag::codes::{
    E000, E101, E102, E103, E104, E105, E201, E202, E203, E204, E205, E206, E301, E302, E303, E401, E402, E403, E404,
};

/// The E0xx-E4xx entries, in code order.
pub(super) const ENTRIES: &[CodeInfo] = &[
    CodeInfo {
        code: E000,
        stage: Stage::Assemble,
        explanation: "An internal inconsistency of the toolchain, never a problem of the input: a check that \
                      cannot fail by construction failed. The message says which.",
        help: "report it, with the file, to the OpenXIMX issue tracker",
        example: None,
    },
    assemble(
        E101,
        "A line that starts with a dot is a directive, and this one is not part of OpenXIMX. The directives are \
         `.ximx`, `.kernel`, `.end`, and inside a kernel `.params`, `.reg`, `.local`, `.model`, `.progress` and \
         `.hint`; a `.program` block holds `.role`, `.channel` and `.local` (spec section 7.5). Directive names \
         are whole words: `.kernelfoo` is an unknown directive, not a kernel named `foo`.",
        "check the spelling; the directives are listed in the ISA reference",
        ".kernel k\n    .locals 64\n    exit\n",
        ".kernel k\n    .local 64\n    exit\n",
    ),
    assemble(
        E102,
        "Some statements belong to one place. The version header `.ximx` is the first statement of the file and \
         appears at most once (spec R7.1); `.role` and `.channel` stand only inside `.program ... .end`; `.end` \
         closes an open `.kernel` or `.program`; kernel directives stand inside a kernel; instructions stand \
         inside a kernel; and a directive cannot follow a label on the same line.",
        "move the statement where it belongs",
        ".kernel k\n.ximx 0.1\n    exit\n",
        ".ximx 0.1\n.kernel k\n    exit\n",
    ),
    assemble(
        E103,
        "The first word of an instruction line (after any labels and guard) must be an instruction. Instruction \
         names are case-insensitive, and the older spellings of appendix D (`setp`, `bar.sync`, `ret`) are still \
         accepted. The names reserved for later versions (`mbar.*`, `sgsync`) are unknown in OpenXIMX 0.1.",
        "check the spelling; every instruction is listed in the ISA reference",
        ".kernel k\n    mvo r0, 1\n",
        ".kernel k\n    mov r0, 1\n",
    ),
    assemble(
        E104,
        "Each instruction takes a fixed list of operands, separated by commas, and each operand has text: two \
         commas in a row (`add r0, , r1`) leave an operand empty. A single trailing comma after the last operand \
         is ignored with warning W105. A semicolon does not separate instructions: write one instruction per \
         line.",
        "compare the operands with the instruction's syntax in the ISA reference",
        ".kernel k\n    add r0, , r1\n",
        ".kernel k\n    add r0, r0, r1\n",
    ),
    assemble(
        E105,
        "The directive needs an argument of a particular form: a name for `.kernel` and `.program`, a byte count \
         for `.local`, a register count from 1 to 255 for `.reg`, a count or a list of kinds for `.params`, a \
         version such as `0.1` for `.ximx`, `sg` for `.progress`, and a label of a `bra` with `region=thin` or \
         `region=wide` for `.hint`. Each directive takes exactly its arguments; extra words are refused, not \
         dropped. `.local`, `.reg`, `.params`, `.model` and `.progress` each declare one property of the kernel, \
         so each appears at most once per kernel (spec R7.5): earlier front ends silently kept the last value. A \
         kernel name defined twice in one file is refused too.",
        "give the directive the argument its syntax asks for",
        ".kernel k\n    .local lots\n    exit\n",
        ".kernel k\n    .local 256\n    exit\n",
    ),
    assemble(
        E201,
        "General registers are `r0` to `r254`, written in lower case (`r255` does not exist in OpenXIMX 0.1: the \
         binary form reserves its number). A register vector names consecutive registers, `{r4, r5, r6, r7}` or \
         `{r4..r7}`, and stays within `r254`.",
        "write a register as `r` and a number from 0 to 254, in lower case",
        ".kernel k\n    mov R0, 1\n",
        ".kernel k\n    mov r0, 1\n",
    ),
    assemble(
        E202,
        "Predicates are `p0` to `p7`. A guard is `@p0` or `@!p0` in front of an instruction; a predicate that is \
         read (a guard, the selector of `sel`, the source of `sgvote`) may be negated, a predicate destination \
         (of `cmp`, `sgvote.any`) may not.",
        "use `p0` to `p7`, and `!` only where a predicate is read",
        ".kernel k\n    cmp.eq.u32 p9, r0, 0\n",
        ".kernel k\n    cmp.eq.u32 p1, r0, 0\n",
    ),
    assemble(
        E203,
        "Special registers start with `%`: `%lid`, `%wgsize`, `%wgid`, `%nwg` and `%gid` with a dimension `.x`, \
         `.y` or `.z`, and `%lane`, `%sgid`, `%sgsize`, `%cuid`, `%clock`, `%role`, `%rlid`, `%rsize` without one \
         (spec section 4.3).",
        "check the spelling and the dimension suffix",
        ".kernel k\n    mov r0, %lidx\n",
        ".kernel k\n    mov r0, %lid.x\n",
    ),
    assemble(
        E204,
        "An immediate is a decimal, `0x` hexadecimal or `0b` binary integer, or, for a float type, a number such \
         as `1.5`, `-2e3`, `inf` or the bit pattern `0f3fc00000` (spec section 7.2). It must fit the type of its \
         operand slot, and a float needs a float type: `add.u32 r0, r0, 1.5` is refused instead of silently \
         truncated.",
        "write the number in a form the instruction's type accepts",
        ".kernel k\n    add.u32 r0, r0, 1.5\n",
        ".kernel k\n    add.f32 r0, r0, 1.5\n",
    ),
    assemble(
        E205,
        "A memory operand is `[rN]`, `[rN+imm]`, `[rN-imm]` or `[imm]`, with an offset that fits in 32 bits. \
         `ld.arg` takes a constant parameter index: `ld.arg r1, [0]`.",
        "write the address as `[register+offset]`",
        ".kernel k\n    ld.global.u32 r1, r0\n",
        ".kernel k\n    ld.global.u32 r1, [r0]\n",
    ),
    assemble(
        E206,
        "Some operands are small constants with a fixed range: barrier ids 0 to 15, barrier thread counts 1 to \
         4096, shuffle segment widths that are powers of two up to 64, and `xop` functions 0 to 255.",
        "use a value inside the range the message gives",
        ".kernel k\n    barrier.wait 16\n",
        ".kernel k\n    barrier.wait 1\n",
    ),
    assemble(
        E301,
        "Registers are 32 bits wide. Arithmetic uses `.u32 .s32 .f32 .b32` and the packed 16-bit floats \
         `.f16x2 .bf16x2`; the narrow types (`.u8 .s8 .u16 .s16 .f16 .bf16`) are for memory accesses and `cvt`, \
         and `.b64` is the register pair of `sgvote.ballot.b64`. Each instruction lists the types it supports in \
         the ISA reference; `cvt`, `dot4` and `tmac` take two.",
        "pick one of the types the message lists",
        ".kernel k\n    sqrt.u32 r1, r0\n",
        ".kernel k\n    sqrt.f32 r1, r0\n",
    ),
    assemble(
        E302,
        "Modifiers are the dot-separated words after the instruction name (`ld.global.acquire.dev.u32`). Each \
         instruction accepts its own groups, at most one modifier from each. The modifiers of spec table 7.4-B \
         (`.rn` outside `cvt`, `.approx`, `.nc`, `.ca`, `.lo`, `.pred`, `.uni`) are accepted everywhere and \
         dropped on purpose.",
        "remove the modifier, or use one the message lists",
        ".kernel k\n    add.u32.sat r0, r0, 1\n",
        ".kernel k\n    add.u32 r0, r0, 1\n",
    ),
    assemble(
        E303,
        "Some instructions need a modifier that says what they do: a state space for `ld`, `st` and `atom`, an \
         operation for `atom` and the collectives, a comparison for `cmp`, a mode for `sgvote` and `sgshuffle`, \
         a shape for `tmac`, an operation for `chan`, and a unit name for `xop`.",
        "add the modifier the message names",
        ".kernel k\n    ld.u32 r1, [r0]\n",
        ".kernel k\n    ld.global.u32 r1, [r0]\n",
    ),
    assemble(
        E401,
        "A branch or a `.hint` names a label that the kernel does not define. Labels are local to their kernel \
         and case-sensitive; a label is letters, digits and `_`.",
        "define the label (`NAME:`) or fix the branch",
        ".kernel k\n    bra DONE\nDONEE:\n    exit\n",
        ".kernel k\n    bra DONE\nDONE:\n    exit\n",
    ),
    assemble(
        E402,
        "Each label names one place in its kernel, so it may be defined once per kernel.",
        "rename one of the labels",
        ".kernel k\nL: nop\nL: exit\n",
        ".kernel k\nL1: nop\nL2: exit\n",
    ),
    assemble(
        E403,
        "`bra` takes exactly one operand, a label.",
        "give `bra` a single label name",
        ".kernel k\n    bra DONE LATER\nDONE:\n    exit\n",
        ".kernel k\n    bra DONE\nDONE:\n    exit\n",
    ),
    assemble(
        E404,
        "Every SG that reaches a barrier or `grid.sync` takes part in it, whatever its predicate, so a guard on \
         one would be misleading (spec chapter 12). Branch around the barrier instead, uniformly for the whole \
         work-group.",
        "remove the guard and branch around the barrier",
        ".kernel k\n    @p0 barrier.wait\n",
        ".kernel k\n    barrier.wait\n",
    ),
];
