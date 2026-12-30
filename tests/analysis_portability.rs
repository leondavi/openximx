// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The X301-X305 portability notes on real kernels: simpipe's spin lock
//! and divergent WG collectives (`gpu/exec_model_tests.rs:138` and `:779`,
//! converted to `.ximx`), every catalogue example, and converged kernels
//! that must stay silent.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]

mod support;

use openximx::analysis::Analysis;
use openximx::diag::{catalogue, Example};
use openximx::ir::Kernel;
use openximx::lint::portability::{portability, PortabilityContext};
use support::asm::kernel;

/// The codes and source lines of the notes on `src`, with the context of
/// its declarations.
fn notes(src: &str) -> Vec<(String, u32)> {
    notes_with(src, PortabilityContext::for_kernel)
}

fn notes_with(src: &str, ctx: impl Fn(&Kernel) -> PortabilityContext) -> Vec<(String, u32)> {
    let k = kernel(src);
    let a = Analysis::new(&k);
    portability(&k, &a, &ctx(&k)).iter().map(|n| (n.code().to_string(), k.line(n.pc()).unwrap_or(0))).collect()
}

/// `exec_model_tests.rs:113` (`SPIN_LOCK`, used by the test at `:138`):
/// every lane of one SG takes a global spin lock.
const SPIN_LOCK: &str = "
    .kernel spin_lock
    ld.arg r0, [0]              // lock
    ld.arg r1, [1]              // counter
    mov r5, %lane
LOCK:
    atom.global.cas.b32 r2, [r0], 0, 1
    cmp.ne.u32 p0, r2, 0
    @p0 bra LOCK
    ld.global.u32 r3, [r1]      // critical section
    add r3, r3, 1
    st.global.u32 [r1], r3
    fence
    atom.global.exch.b32 r4, [r0], 0
    exit
";

#[test]
fn x302_fires_on_the_spin_lock_and_respects_progress_declarations() {
    assert_eq!(notes(SPIN_LOCK), [("X302".to_string(), 9)]);
    // `.progress sg` makes the configurations without progress refuse it.
    let declared = SPIN_LOCK.replace(".kernel spin_lock", ".kernel spin_lock\n.progress sg");
    assert_eq!(notes(&declared), []);
    // A kernel written for ITS and MIMD only admits no such configuration.
    let its_mimd = SPIN_LOCK.replace(".kernel spin_lock", ".kernel spin_lock\n.model its, mimd");
    assert_eq!(notes(&its_mimd), []);
    let with_simt = SPIN_LOCK.replace(".kernel spin_lock", ".kernel spin_lock\n.model simt, its");
    assert_eq!(notes(&with_simt).len(), 1);
}

/// `exec_model_tests.rs:779`: a WG collective on both sides of an if/else
/// (`both`), and on one side only (`one`).
const WG_BOTH: &str = "
    .kernel k
    ld.arg r0, [0]
    mov r1, %lid.x
    and r2, r1, 1
    cmp.eq.u32 p0, r2, 0
    @p0 bra A
    wgreduce.add.u32 r5, r1
    bra J
A:
    wgreduce.add.u32 r5, r2
J:
    shl r3, r1, 2
    add r3, r3, r0
    st.global.u32 [r3], r5
    exit
";

const WG_ONE: &str = "
    .kernel k
    ld.arg r0, [0]
    mov r1, %lid.x
    mov r5, 0
    and r2, r1, 1
    cmp.eq.u32 p0, r2, 0
    @p0 bra J
    wgreduce.add.u32 r5, r1
J:
    shl r3, r1, 2
    add r3, r3, r0
    st.global.u32 [r3], r5
    exit
";

#[test]
fn x301_fires_on_the_divergent_wg_collectives() {
    assert_eq!(notes(WG_BOTH), [("X301".to_string(), 8), ("X301".to_string(), 11)]);
    assert_eq!(notes(WG_ONE), [("X301".to_string(), 9)]);
}

#[test]
fn every_catalogue_example_gives_its_code() {
    let x3xx = catalogue::entries().filter(|e| e.code.as_str().starts_with('X'));
    let mut n = 0;
    for e in x3xx {
        let Some(Example::Source { bad, good, .. }) = e.example else { panic!("{} has no source example", e.code) };
        let got = notes_with(bad, PortabilityContext::for_kernel);
        let codes: Vec<&str> = got.iter().map(|(c, _)| c.as_str()).collect();
        assert_eq!(codes, [e.code.as_str()], "example of {}:\n{bad}", e.code);
        assert_eq!(notes_with(good, PortabilityContext::for_kernel), [], "fixed example of {}:\n{good}", e.code);
        n += 1;
    }
    assert_eq!(n, 5);
}

#[test]
fn x304_follows_the_targeted_sg_width() {
    let src = ".kernel k\nmov r0, %lane\nsgshuffle.xor.u32 r1, r0, 16\nexit\n";
    assert_eq!(notes(src), []);
    let narrow = notes_with(src, |k| PortabilityContext::for_kernel(k).with_min_sg_size(8));
    assert_eq!(narrow, [("X304".to_string(), 3)]);
}

/// Converged kernels: a uniform loop with collectives, a barrier and a
/// `.uni` back edge; an if/else whose arms both reach one barrier id (rule
/// B-4a); a bounds check that returns early. (The loop counter must be
/// initialised: registers are undefined, so varying, at thread start.)
const CONVERGED: &[&str] = &[
    "
    .kernel reduce
    ld.arg r0, [0]
    mov r1, %lane
    mov r2, 0
    mov r6, 0
LOOP:
    sgreduce.add.u32 r3, r1
    add r2, r2, r3
    sgshuffle.xor.u32 r4, r2, 1
    barrier.wait 0
    add r6, r6, 1
    cmp.lt.u32 p0, r6, 4
    @p0 bra.uni LOOP
    shl r5, r1, 2
    add r5, r5, r0
    st.global.u32 [r5], r2
    exit
    ",
    "
    .kernel ifelse_barrier
    mov r0, %lane
    and r1, r0, 1
    cmp.eq.u32 p0, r1, 0
    @p0 bra EVEN
    add r2, r0, 100
    barrier.wait 1
    bra JOIN
EVEN:
    add r2, r0, 200
    barrier.wait 1
JOIN:
    mov r3, r2
    exit
    ",
    "
    .kernel early_return
    ld.arg r0, [0]
    mov r1, %gid.x
    cmp.ge.u32 p0, r1, 100
    @p0 bra DONE
    ld.global.u32 r2, [r0]
    add r2, r2, r1
    st.global.u32 [r0], r2
DONE:
    exit
    ",
];

#[test]
fn converged_kernels_get_no_note() {
    for src in CONVERGED {
        assert_eq!(notes(src), [], "{src}");
    }
}

/// `spin_loops` takes every backward `bra` as closing a loop, so compiled
/// code gets "spin loops" at jumps to shared tails; X302 also needs a WTO
/// back edge. A predicate that a load's test and the exit's test both use
/// links nothing: values are followed in order.
#[test]
fn x302_ignores_jumps_to_shared_tails_and_reused_predicates() {
    let tail = "
    .kernel tail
    ld.arg r0, [0]
    mov r1, %lane
    mov r2, 0
    cmp.lt.u32 p0, r1, 4
    @p0 bra EDGE
TAIL:
    st.global.u32 [r0], r2
    exit
EDGE:
    ld.global.u32 r2, [r0]
    cmp.eq.u32 p1, r2, 0
    @p1 bra TAIL
    add r2, r2, 1
    bra TAIL
    ";
    let k = kernel(tail);
    assert!(!Analysis::new(&k).spin().is_empty(), "simpipe's classification sees a loop");
    assert_eq!(notes(tail), []);
    let reused = "
    .kernel reused
    ld.arg r0, [0]
    mov r1, %lane
    mov r3, 0
    mov r6, 0
LOOP:
    ld.global.u32 r5, [r0]
    cmp.eq.u32 p7, r5, 0
    @p7 add r6, r6, 1
    add r3, r3, 1
    cmp.lt.u32 p7, r3, r1
    @p7 bra LOOP
    st.global.u32 [r0], r6
    exit
    ";
    let k = kernel(reused);
    let a = Analysis::new(&k);
    assert!(a.spin().is_empty(), "the exit's p7 is the counter's test, not the load's");
    assert_eq!(notes(reused), []);
}
