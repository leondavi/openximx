// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Catalogue entries of the codes an implementation reports when it
//! launches a kernel (E505, E506, E603-E607, E703) or while the launch runs
//! (E901-E910). Spec section 17.5 (R17.7) assigns them, so that
//! conformance tests of kind `refused` can check the code and not only the
//! stage; the crate defines them but never emits them, since it does not
//! execute kernels. Each example's source assembles; its `when` names the
//! launch that shows the problem.

use super::{at_launch, CodeInfo, Stage};
use crate::diag::codes::{
    E505, E506, E603, E604, E605, E606, E607, E703, E901, E902, E903, E904, E905, E906, E907, E908, E909, E910,
};

/// The entries, in code order.
pub(super) const ENTRIES: &[CodeInfo] = &[
    at_launch(
        E505,
        Stage::Launch,
        "The launch names a kernel (`--kernel NAME`, or `name =` in a plan) that the file does not define. The \
         message lists the kernels it does define.",
        "pick one of the listed kernels",
        (".kernel saxpy\n    exit\n", ".kernel main\n    exit\n", "launched with `--kernel main`"),
    ),
    at_launch(
        E506,
        Stage::Launch,
        "The buffers and scalars of the launch do not match the kernel's `.params` list: their number, or a \
         value that does not fit its kind (a float for an `int` parameter must be a whole number). Buffers bind \
         to `buffer` parameters and scalars to the others, each in order.",
        "pass one buffer per buffer parameter and one scalar per other parameter, of the declared kinds",
        (
            ".kernel k\n    .params buffer, int\n    ld.arg r0, [0]\n    ld.arg r1, [1]\n    \
             st.global.u32 [r0], r1\n",
            ".kernel k\n    .params buffer\n    ld.arg r0, [0]\n    st.global.u32 [r0], 7\n",
            "launched with one buffer and no scalar",
        ),
    ),
    at_launch(
        E603,
        Stage::Launch,
        "The configuration cannot run the kernel: it runs an execution model that the kernel's `.model` list \
         does not hold, it does not give the forward progress that `.progress sg` asks for (spec R14.7), or the \
         kernel uses the one mode exception of OpenXIMX 0.1, `tmac` under MIMD or SISD (spec R2.7). A kernel \
         whose spin lock needs independent forward progress declares `.model its, mimd` or `.progress sg` \
         instead of livelocking under SIMT. The message says how to run it.",
        "run under one of the declared models or a configuration with the progress the kernel needs",
        (
            ".kernel k\n    .model its, mimd\n    exit\n",
            ".kernel k\n    .model simt, its, mimd\n    exit\n",
            "launched under SIMT (`exec_model = simt`)",
        ),
    ),
    at_launch(
        E604,
        Stage::Launch,
        "`sgvote.ballot.b32` writes one bit per lane into a 32-bit register, so it is valid only while \
         `%sgsize` is at most 32 (spec R11.6). With wider sub-groups the launch is refused, instead of silently \
         dropping lanes 32 and up. `sgvote.ballot.b64` writes a register pair and is valid at every width.",
        "use `sgvote.ballot.b64` with a register pair, or run with `%sgsize` of at most 32",
        (
            ".kernel k\n    mov r0, %lane\n    cmp.lt.u32 p0, r0, 40\n    sgvote.ballot.b32 r1, p0\n",
            ".kernel k\n    mov r0, %lane\n    cmp.lt.u32 p0, r0, 40\n    sgvote.ballot.b64 {r2, r3}, p0\n",
            "launched with `%sgsize` = 64",
        ),
    ),
    at_launch(
        E605,
        Stage::Launch,
        "A barrier's thread count `n` must be a multiple of `%sgsize` and at most the work-group size, in every \
         column, so that a kernel valid in MIMD is valid in SIMT (rule B-2). `n` is a literal and both sizes are \
         fixed at launch, so the launch is refused before any thread runs, whether or not the barrier would \
         execute; the message names the instruction, `n`, `%sgsize` and the work-group size.",
        "use a thread count that is a multiple of the sub-group size and fits the work-group",
        (
            ".kernel k\n    barrier.wait 0, 48\n",
            ".kernel k\n    barrier.wait 0, 64\n",
            "launched with `%sgsize` = 32 and 64-thread work-groups",
        ),
    ),
    at_launch(
        E606,
        Stage::Launch,
        "`grid.sync` synchronizes every thread of the grid, so it needs a cooperative launch, in which every \
         work-group of the grid is resident at once (spec R12.8, chapter 14 section 14.2). A kernel with \
         `grid.sync` launched without one, or a cooperative launch with more work-groups than the device can \
         hold at once, is refused.",
        "launch cooperatively, with no more work-groups than can be resident at once",
        (
            ".kernel k\n    grid.sync\n",
            ".kernel k\n    grid.sync\n",
            "launched without a cooperative launch, or cooperatively with more work-groups than fit on the device",
        ),
    ),
    at_launch(
        E607,
        Stage::Launch,
        "The kernel needs more registers per thread (`.reg`, or the registers it uses) or more local memory per \
         work-group (`.local`) than the implementation provides, so not even one work-group can be placed. The \
         message gives the need and the limit.",
        "reduce the kernel's registers or local memory, or configure a larger device",
        (
            ".kernel k\n    .local 1048576\n    exit\n",
            ".kernel k\n    .local 32768\n    exit\n",
            "launched on a device with 64 KiB of local memory per compute unit",
        ),
    ),
    at_launch(
        E703,
        Stage::Launch,
        "The roles of a program could not be combined into one launch image: a role names a kernel the file does \
         not define, or the implementation does not run programs (a planned feature of OpenXIMX 0.1).",
        "check the roles' kernels; programs need an implementation that runs them",
        (
            ".program p\n    .role a kernel=worker threads=32\n.end\n.kernel k\n    exit\n",
            ".program p\n    .role a kernel=k threads=32\n.end\n.kernel k\n    exit\n",
            "the program `p` is launched",
        ),
    ),
    at_launch(
        E901,
        Stage::Run,
        "Every global or local access must be aligned to its size: the element size times the vector width, so \
         a `.v4` access of `.u32` needs 16-byte alignment (spec R4.9). A misaligned access stops the launch, \
         naming the thread, the instruction and the address.",
        "align the address to the access size",
        (
            ".kernel k\n    ld.arg r0, [0]\n    ld.global.u32 r1, [r0+2]\n",
            ".kernel k\n    ld.arg r0, [0]\n    ld.global.u32 r1, [r0+4]\n",
            "launched with buffer 0 at a 4-byte-aligned address",
        ),
    ),
    at_launch(
        E902,
        Stage::Run,
        "A global access must lie entirely within a buffer of the launch, and a local access within the \
         work-group's `.local` size (spec R4.10). An access outside stops the launch, naming the thread, the \
         instruction, the space and the address; it never reads or changes other memory.",
        "guard the access with a bounds check, or allocate a large enough buffer",
        (
            ".kernel k\n    ld.arg r0, [0]\n    mov r1, %gid.x\n    shl.u32 r2, r1, 2\n    add.u32 r0, r0, r2\n    \
             st.global.u32 [r0], r1\n",
            ".kernel k\n    .params buffer, int\n    ld.arg r0, [0]\n    ld.arg r3, [1]\n    mov r1, %gid.x\n    \
             cmp.lt.u32 p0, r1, r3\n    @!p0 exit\n    shl.u32 r2, r1, 2\n    add.u32 r0, r0, r2\n    \
             st.global.u32 [r0], r1\n",
            "launched with 128 threads and a 64-word buffer",
        ),
    ),
    at_launch(
        E903,
        Stage::Run,
        "Every arrival in one phase of a barrier must give the same thread count, or every arrival none (rule \
         B-3); otherwise the phase has no well-defined expected set.",
        "give every arrival at the barrier the same thread count",
        (
            ".kernel k\n    mov r0, %sgid\n    cmp.eq.u32 p0, r0, 0\n    @p0 bra A\n    barrier.arrive 1, 64\n    \
             exit\n\
             A:\n    barrier.wait 1, 32\n",
            ".kernel k\n    mov r0, %sgid\n    cmp.eq.u32 p0, r0, 0\n    @p0 bra A\n    barrier.arrive 1, 64\n    \
             exit\n\
             A:\n    barrier.wait 1, 64\n",
            "launched with 64-thread work-groups and `%sgsize` = 32",
        ),
    ),
    at_launch(
        E904,
        Stage::Run,
        "A thread arrives at most once per phase of a barrier (rule B-5). `barrier.arrive id` followed by \
         `barrier.wait id` in one thread is erroneous whether or not the phase completed in between, so the \
         outcome never depends on timing.",
        "use a second barrier id for the second arrival",
        (
            ".kernel k\n    barrier.arrive 1\n    barrier.wait 1\n",
            ".kernel k\n    barrier.arrive 1\n    \
         barrier.wait 2\n",
            "any launch",
        ),
    ),
    at_launch(
        E905,
        Stage::Run,
        "Every live thread of a work-group waits at a synchronization point and the phase it waits for can never \
         complete (rule B-8): here a counted barrier expects threads that have exited. The report names, for \
         each work-group, the barrier id and phase, the expected and arrived counts, and every thread or SG that \
         has not arrived, with the instruction and source line where it waits (spec R12.13).",
        "make every expected thread arrive, or let the barrier count the live threads by giving no count",
        (
            ".kernel k\n    mov r0, %sgid\n    cmp.eq.u32 p0, r0, 0\n    @p0 exit\n    barrier.wait 0, 64\n",
            ".kernel k\n    mov r0, %sgid\n    cmp.eq.u32 p0, r0, 0\n    @p0 exit\n    barrier.wait 0\n",
            "launched with 64-thread work-groups and `%sgsize` = 32",
        ),
    ),
    at_launch(
        E906,
        Stage::Run,
        "For the configured number of cycles no thread made progress (no memory write that changed a value, no \
         barrier arrival, no completion, no exit) while every running thread spun (spec R14.9). The report names \
         the spinning threads, their source lines and the polled addresses, and the blocked threads with the \
         synchronization points they wait at.",
        "make sure some thread releases what the others wait for",
        (
            ".kernel k\n    ld.arg r0, [0]\nSPIN:\n    ld.global.acquire.dev.u32 r1, [r0]\n    \
             cmp.eq.u32 p0, r1, 0\n    \
             @p0 bra SPIN\n",
            ".kernel k\n    ld.arg r0, [0]\n    mov r2, %gid.x\n    cmp.eq.u32 p1, r2, 0\n    \
             @p1 st.global.release.dev.u32 [r0], 1\nSPIN:\n    ld.global.acquire.dev.u32 r1, [r0]\n    \
             cmp.eq.u32 p0, r1, 0\n    @p0 bra SPIN\n",
            "launched with buffer 0 holding 0, which no thread writes",
        ),
    ),
    at_launch(
        E907,
        Stage::Run,
        "A work-group collective (`wgreduce`, `wgscan`, `wgbcast`) must be reached by every live thread of the \
         work-group at one static instruction (spec R12.6), in every column. Two copies of the collective on the \
         two sides of a branch are two instructions.",
        "move the collective out of the branch, so that every thread reaches the same one",
        (
            ".kernel k\n    mov r0, %lid.x\n    cmp.lt.u32 p0, r0, 32\n    @p0 bra A\n    \
             wgreduce.add.u32 r1, r0\n    \
             exit\nA:\n    wgreduce.add.u32 r1, r0\n",
            ".kernel k\n    mov r0, %lid.x\n    wgreduce.add.u32 r1, r0\n",
            "launched with 64-thread work-groups",
        ),
    ),
    at_launch(
        E908,
        Stage::Run,
        "The contributors of a work-group collective are the threads that executed it with a true guard (spec \
         R12.7). A `wgbcast` whose source thread is not one of them has no value to broadcast.",
        "broadcast from a thread that executes the `wgbcast` with a true guard",
        (
            ".kernel k\n    mov r0, %lid.x\n    cmp.ne.u32 p0, r0, 0\n    @p0 wgbcast.u32 r1, r0, 0\n",
            ".kernel k\n    mov r0, %lid.x\n    wgbcast.u32 r1, r0, 0\n",
            "any launch: thread 0, the source, has a false guard",
        ),
    ),
    at_launch(
        E909,
        Stage::Run,
        "`tmac` computes over the whole sub-group: every live thread of the SG must take part in one instance, \
         with a true guard (spec R11.8), and each fragment must name exactly the registers its layout needs at \
         the launch's `%sgsize` (spec R-B.3).",
        "execute `tmac` unguarded and outside divergent code, with the fragment sizes of appendix B",
        (
            ".kernel k\n    mov r20, %lane\n    cmp.lt.u32 p0, r20, 16\n    \
             @p0 tmac.m16n16k16.f32.f16 {r0..r7}, {r8..r11}, {r12..r15}, {r0..r7}\n",
            ".kernel k\n    tmac.m16n16k16.f32.f16 {r0..r7}, {r8..r11}, {r12..r15}, {r0..r7}\n",
            "launched with `%sgsize` = 32",
        ),
    ),
    at_launch(
        E910,
        Stage::Run,
        "Under `sync_check = strict` (spec R12.12) a divergence detector found a barrier arrival that rule B-4a \
         does not define (B-4b): D-B1, an SG counted at a barrier without some of its live threads; D-B2, one phase \
         receiving arrivals from two static instructions; or D-B3, lanes of one SG waiting at one barrier id from \
         two PCs, or from one PC in different iterations of a loop. The message names the detector. With `count` the detectors only count. \
         With any setting the launch stops with this code when the threads of one SG wait at two or more barriers \
         and none of those can complete without the others.",
        "make the barrier uniform: the same trip count and the same instruction for every thread of an SG",
        (
            ".kernel k\n    mov r0, %lane\n    and.u32 r0, r0, 3\n    add.u32 r0, r0, 1\nLOOP:\n    \
             barrier.wait 0\n    \
             sub.u32 r0, r0, 1\n    cmp.ne.u32 p0, r0, 0\n    @p0 bra LOOP\n",
            ".kernel k\n    mov r0, 4\nLOOP:\n    barrier.wait 0\n    sub.u32 r0, r0, 1\n    \
             cmp.ne.u32 p0, r0, 0\n    \
             @p0 bra LOOP\n",
            "launched with `sync_check = strict`; the trip count differs between lanes (D-B2, D-B3)",
        ),
    ),
];
