// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Catalogue entries of the codes about whole kernels and files that the
//! front end reports: resources and limits (E501-E504, E507, E508), versions and
//! models (E601, E602), and programs and channels (E701, E702).

use super::{assemble, CodeInfo, Example, Stage};
use crate::diag::codes::{E501, E502, E503, E504, E507, E508, E601, E602, E701, E702};

/// The entries, in code order.
pub(super) const ENTRIES: &[CodeInfo] = &[
    assemble(
        E501,
        "`.reg N` reserves N registers per thread, for occupancy studies; it cannot be smaller than the number \
         of registers the kernel uses, which is its highest register number plus one (rule V-18).",
        "raise `.reg` or remove it",
        ".kernel k\n    .reg 2\n    mov r4, 1\n",
        ".kernel k\n    .reg 8\n    mov r4, 1\n",
    ),
    assemble(
        E502,
        "The kernel reads a launch argument (`ld.arg r, [i]`) beyond the parameters its `.params` list declares \
         (rule V-9, spec R4.11).",
        "add the parameter to `.params`",
        ".kernel k\n    .params buffer\n    ld.arg r1, [1]\n",
        ".kernel k\n    .params buffer, int\n    ld.arg r1, [1]\n",
    ),
    assemble(
        E503,
        "A kernel names at most 128 extension units and 256 channels. An extension-unit name is lower-case \
         letters, digits and `_`, starting with a letter, at most 16 characters (rule V-19), as \
         `custom_units[i].name` spells it in the GPU configuration.",
        "use a valid name and fewer units or channels",
        ".kernel k\n    xop.9mac r0, r1\n",
        ".kernel k\n    xop.mac r0, r1\n",
    ),
    assemble(
        E504,
        "The file holds no kernel and no program: only comments, blank lines, or nothing (rule V-20).",
        "add a kernel",
        "// no kernel yet\n",
        ".kernel k\n    exit\n",
    ),
    CodeInfo {
        code: E507,
        stage: Stage::Assemble,
        explanation: "A kernel holds at most 2^24 instructions and a file at most 65,535 kernels (rule V-20; the \
                      architectural limits of spec section 8.8.9, which keep a decoder's memory bounded and a \
                      kernel index within 16 bits). A source file must also stay below 4 GiB, because source \
                      spans are 32-bit byte offsets.",
        help: "split the kernel or the file",
        example: Some(Example::Described(
            "A generator writes 70,000 `.kernel` blocks into one file: the 65,536th is refused with \"a file \
             holds at most 65535 kernels\". Writing the kernels into two files fixes it.",
        )),
    },
    CodeInfo {
        code: E508,
        stage: Stage::Decode,
        explanation: "A kernel's last instruction must be an unguarded `exit` or an unguarded `bra`, so control \
                      never runs past the end (rule V-22, spec section 6.6). Text cannot break the rule: the \
                      front end appends an `exit` to a kernel that does not end so (R7.2). A module decoded from \
                      `.xbin` (stage B, R8.24) or built through the IR builders is checked.",
        help: "end the kernel with `exit` (or an unguarded `bra`); re-encode the module from its text",
        example: Some(Example::Described(
            "A `.xbin` kernel of two words, `mov.u32 r1, 1` and `@p0 exit`: its last instruction is guarded, so \
             decoding stops with E508 at pc 1. The same kernel with a third word, `exit`, decodes; written as \
             text, `.kernel k` / `mov.u32 r1, 1` / `@p0 exit` assembles because the front end appends the \
             `exit` itself.",
        )),
    },
    assemble(
        E601,
        "The file declares an OpenXIMX version this implementation does not read. While the \
         major version is 0, an implementation reads its own version only (spec R16.2a), because a new minor \
         version may change what a kernel means. From 1.0 on, version x.y will read files of version x.z with z \
         up to y (R16.2). Every other version is refused before reading further, so that a file never fails half \
         way at the first construct of another version, and text and binary accept the same versions.",
        "declare `.ximx 0.1` if the file is written for version 0.1, or use an implementation of the version it declares",
        ".ximx 2.0\n.kernel k\n    exit\n",
        ".ximx 0.1\n.kernel k\n    exit\n",
    ),
    assemble(
        E602,
        "`.model` lists the execution models a kernel is written for, once per kernel: any of `simt its mimd \
         dualflow simd sisd`, each at most once, or `any` alone (spec section 7.5). A launch under a model the \
         list does not hold is refused with E603.",
        "list known model names once, or write `.model any`",
        ".kernel k\n    .model simt, smit\n    exit\n",
        ".kernel k\n    .model simt, its\n    exit\n",
    ),
    assemble(
        E701,
        "A program block lists roles and channels: `.role NAME kernel=K threads=N`, `.channel NAME depth=D` (1 to \
         65,536 words) and optionally `.local BYTES`, and ends with `.end`. Names are letters, digits and `_`, \
         and each is used once (programs are a planned feature of OpenXIMX 0.1).",
        "follow the syntax of `.program`, `.role` and `.channel`",
        ".program p\n    .role a kernel=k\n.end\n.kernel k\n    exit\n",
        ".program p\n    .role a kernel=k threads=32\n.end\n.kernel k\n    exit\n",
    ),
    assemble(
        E702,
        "A `chan.*` instruction names a channel that no `.program` of the file declares. Channels belong to \
         programs: they are FIFOs between the roles of one launch.",
        "declare the channel with `.channel NAME depth=D` in a program",
        ".kernel k\n    chan.send jobs, r0\n",
        ".program p\n    .role a kernel=k threads=32\n    .channel jobs depth=16\n.end\n.kernel k\n    chan.send \
         jobs, r0\n",
    ),
];
