// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Catalogue entries of the warnings and notes: input that is accepted but
//! probably not what was meant (W1xx) and style (N2xx). W105, W106 and
//! W108 come from the front end, which sees the text; the others from the
//! linter, [`crate::lint`].

use super::{CodeInfo, Example, Stage};
use crate::diag::codes::{Code, N201, N202, W101, W102, W103, W104, W105, W106, W108, W109};

/// An entry with a source example.
const fn entry(
    code: Code,
    stage: Stage,
    explanation: &'static str,
    help: &'static str,
    bad: &'static str,
    good: &'static str,
) -> CodeInfo {
    CodeInfo { code, stage, explanation, help, example: Some(Example::Source { bad, good, when: None }) }
}

/// The entries, in code order.
pub(super) const ENTRIES: &[CodeInfo] = &[
    entry(
        W101,
        Stage::Lint,
        "No path from the kernel's entry reaches these instructions: they follow an unconditional `bra` or \
         `exit`, and no branch leads to them.",
        "remove them, or add the label or branch that should reach them",
        ".kernel k\n    exit\n    mov r0, 1\n    mov r1, 2\n",
        ".kernel k\n    mov r0, 1\n    mov r1, 2\n    exit\n",
    ),
    entry(
        W102,
        Stage::Lint,
        "On at least one path the register is read before any instruction writes it. A register's value at \
         thread start is undefined (spec R4.2): the read gives some 32-bit value, which differs between \
         implementations. A write under a guard (`@p0 mov r1, 5`) counts only for later reads under the same \
         guard while `p0` is unchanged, because lanes with `p0` false skip it; writes under `@p0` and `@!p0` \
         together count for every lane.",
        "write the register first (`mov rN, 0`)",
        ".kernel k\n    add r1, r1, 1\n",
        ".kernel k\n    mov r1, 0\n    add r1, r1, 1\n",
    ),
    entry(
        W103,
        Stage::Lint,
        "On at least one path the predicate is read, as a guard or an operand, before any instruction writes \
         it. Predicates are false at thread start (spec R4.4), so the read is well defined, but it usually means \
         a missing `cmp`.",
        "set the predicate with `cmp` first",
        ".kernel k\n    @p0 mov r1, 1\n",
        ".kernel k\n    mov r1, 0\n    cmp.eq.u32 p0, r1, 0\n    @p0 mov r1, 1\n",
    ),
    entry(
        W104,
        Stage::Lint,
        "The kernel accesses local memory but reserves none, so every local access is out of bounds and stops \
         the launch (E902).",
        "reserve local memory with `.local BYTES`",
        ".kernel k\n    mov r0, 0\n    st.local.u32 [r0], r0\n",
        ".kernel k\n    .local 256\n    mov r0, 0\n    st.local.u32 [r0], r0\n",
    ),
    entry(
        W105,
        Stage::Assemble,
        "The operand list ends with a comma. The front end ignores it (spec section 7.4), so files written for \
         earlier releases keep assembling, but it usually means an operand is missing.",
        "remove the comma or add the missing operand",
        ".kernel k\n    mov r0, 1,\n",
        ".kernel k\n    mov r0, 1\n",
    ),
    entry(
        W106,
        Stage::Assemble,
        "`#` starts a comment anywhere on a line, also in the middle of an operand, so the rest of the line is \
         ignored (spec section 7.4): `0x10#20` is `0x10`. Comments that follow code are clearer with `//` after \
         a space.",
        "put a space before the comment, or use `//`",
        ".kernel k\n    mov r0, 0x10#20\n",
        ".kernel k\n    mov r0, 0x10  // 20\n",
    ),
    entry(
        W108,
        Stage::Assemble,
        "`.hint LABEL key=value` attaches a placement hint to the `bra` that `LABEL` labels. OpenXIMX 0.1 knows \
         one key, `region` (`thin` or `wide`, the same as writing `bra.thin` or `bra.wide`). Any other key is \
         dropped with this warning, as a binary decoder ignores an unknown hint key (spec R7.7, R8.31), so a \
         file written for a later version still assembles. Hints never change results.",
        "use `region=thin` or `region=wide`, or remove the hint",
        ".kernel k\n    .hint L split=eager\n    mov r0, %lane\n    cmp.lt.u32 p0, r0, 4\nL:\n    @p0 bra DONE\n\
         DONE:\n    exit\n",
        ".kernel k\n    .hint L region=thin\n    mov r0, %lane\n    cmp.lt.u32 p0, r0, 4\nL:\n    @p0 bra DONE\n\
         DONE:\n    exit\n",
    ),
    entry(
        W109,
        Stage::Lint,
        "A placement hint (`bra.thin`, `bra.wide`, `.hint L region=...`) only means something on a branch whose \
         lanes can disagree: a hybrid configuration uses it where it splits a sub-group. On an unguarded `bra`, or \
         on one whose guard the divergence analysis proves the same in every lane, the hint is accepted, kept and \
         has no effect (spec R15.3). Hints never change results.",
        "move the hint to the branch that diverges, or remove it",
        ".kernel k\n    mov r0, 1\n    cmp.eq.u32 p0, r0, 0\n    @p0 bra.thin DONE\n    nop\nDONE:\n    exit\n",
        ".kernel k\n    mov r0, %lane\n    cmp.eq.u32 p0, r0, 0\n    @p0 bra.thin DONE\n    nop\nDONE:\n    exit\n",
    ),
    entry(
        N201,
        Stage::Lint,
        "An instruction or special register uses a name of an earlier release (`setp`, `bar.sync`, `%tid.x`; \
         spec appendix D). It keeps working and assembles to exactly the same instruction; listings and the \
         canonical text show the primary name. Reported by strict linting; the formatter's primary option \
         rewrites it.",
        "use the primary spelling, or let the formatter rewrite it",
        ".kernel k\n    mov r0, 1\n    setp.eq.u32 p0, r0, 0\n",
        ".kernel k\n    mov r0, 1\n    cmp.eq.u32 p0, r0, 0\n",
    ),
    entry(
        N202,
        Stage::Lint,
        "No branch and no `.hint` names this label. It may be left over from an edit, or a branch meant to use \
         it names another label. Reported by strict linting only, because code generated from OpenCL C labels \
         every basic block.",
        "remove the label, or branch to it",
        ".kernel k\n    mov r0, 1\nUNUSED:\n    exit\n",
        ".kernel k\n    mov r0, 1\n    exit\n",
    ),
];
