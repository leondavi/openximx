// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Catalogue entries of the mode-portability notes X301-X305, which
//! [`crate::lint::portability()`] reports from the analyses (DESIGN.md
//! section 4.3). Each example is analysed by
//! `tests/analysis_portability.rs`: the first source gives exactly its
//! note and the fixed one none.

use super::{CodeInfo, Example, Stage};
use crate::diag::codes::{Code, X301, X302, X303, X304, X305};

/// An entry for a portability note.
const fn note(
    code: Code,
    explanation: &'static str,
    help: &'static str,
    bad: &'static str,
    good: &'static str,
) -> CodeInfo {
    CodeInfo { code, stage: Stage::Lint, explanation, help, example: Some(Example::Source { bad, good, when: None }) }
}

/// The X3xx entries, in code order.
pub(super) const ENTRIES: &[CodeInfo] = &[
    note(
        X301,
        "An SG or WG collective runs where only part of the SG may be active. OpenXIMX defines the result in \
         every mode (rule C1: the participants are the instance's guard-true threads), but SPIR-V, OpenCL and \
         CUDA require uniform control flow for these functions, so the kernel does not port to them as it is. A \
         WG collective in divergent code is also erroneous unless every live thread of the WG reaches it at this \
         one instruction (R11.8).",
        "move the collective out of the branch, and give the lanes that should not contribute an identity value \
         (0 for add) or a false guard",
        ".kernel k\nmov r0, %lane\ncmp.lt.u32 p0, r0, 4\n@p0 bra SKIP\nsgreduce.add.u32 r1, r0\nSKIP:\nnop\nexit\n",
        ".kernel k\nmov r0, %lane\ncmp.lt.u32 p0, r0, 4\nsel.u32 r2, 0, r0, p0\nsgreduce.add.u32 r1, r2\nexit\n",
    ),
    note(
        X302,
        "A loop polls memory and its exit differs between lanes, as in a spin lock. Under SIMT (and SIMD, SISD, \
         or DualFlow with splitting off) a lane inside an SG gets no forward progress, so the lanes that hold the \
         lock may never run while their siblings spin: the launch livelocks (E906). The kernel declares neither \
         `.progress sg` nor only models that guarantee progress. Restructuring the loop so that the lanes that \
         succeed leave it while the others keep polling (one lane per SG takes the lock) also removes the note.",
        "declare `.progress sg`, so that configurations without progress inside an SG refuse the kernel (E603)",
        ".kernel k\nld.arg r0, [0]\nLOCK:\natom.global.cas.b32 r1, [r0], 0, 1\ncmp.ne.u32 p0, r1, 0\n@p0 bra LOCK\n\
         atom.global.exch.b32 r2, [r0], 0\nexit\n",
        ".kernel k\n.progress sg\nld.arg r0, [0]\nLOCK:\natom.global.cas.b32 r1, [r0], 0, 1\ncmp.ne.u32 p0, r1, 0\n\
         @p0 bra LOCK\natom.global.exch.b32 r2, [r0], 0\nexit\n",
    ),
    note(
        X303,
        "A barrier is in a divergent region, and two lanes of one SG may arrive in one phase over paths of which one \
         leads through both arrivals, or in different iterations of a loop, or one lane may arrive while the other \
         waits at another sync point or, with a thread count, does not arrive. Such arrivals are non-uniform (rules \
         B-4b and B-4c): undefined, counted by `sync_check = count` and refused by `strict` (E910). The analysis \
         does not know which paths are taken, so a kernel with this note can still be defined. No note is given \
         where rule B-4a defines the arrivals: a barrier on both sides of an `if`/`else`, or on one side when the \
         other lanes exit without another barrier.",
        "move the barrier out of the branch, or put a barrier with the same id on every path from the branch to \
         the point where the paths join (the if/else form of B-4a)",
        ".kernel k\nmov r0, %lane\ncmp.lt.u32 p0, r0, 4\n@p0 bra SKIP\nbarrier.wait 0\nSKIP:\nbarrier.wait 0\nexit\n",
        ".kernel k\nmov r0, %lane\ncmp.lt.u32 p0, r0, 4\nbarrier.wait 0\n@p0 bra SKIP\nnop\nSKIP:\n\
         barrier.wait 0\nexit\n",
    ),
    note(
        X304,
        "An `sgshuffle` names a lane, delta or mask at or above the smallest SG width the kernel targets. At that \
         width the source lane does not exist, so the caller receives its own value (R11.4) and the result \
         depends on the configuration.",
        "compute the lane from `%sgsize`, or keep immediates below the smallest SG width the kernel targets",
        ".kernel k\nmov r0, %lane\nsgshuffle.idx.u32 r1, r0, 40\nexit\n",
        ".kernel k\nmov r0, %lane\nsgshuffle.idx.u32 r1, r0, 3\nexit\n",
    ),
    note(
        X305,
        "`bra.uni` asserts that every lane takes the branch the same way, but the analysis cannot prove its guard \
         uniform. `.uni` never changes the semantics; the note says the assertion may be false. Kernels decoded \
         from `.xbin` carry no `.uni` (the UNI bit is reserved in container 1.0), so they never get this note.",
        "remove `.uni`, or compute the guard from uniform values only (immediates, `ld.arg`, `%wgid`, `%sgsize`)",
        ".kernel k\nmov r0, %lane\ncmp.lt.u32 p0, r0, 4\n@p0 bra.uni DONE\nnop\nDONE:\nexit\n",
        ".kernel k\nmov r0, %lane\ncmp.lt.u32 p0, r0, 4\n@p0 bra DONE\nnop\nDONE:\nexit\n",
    ),
];
