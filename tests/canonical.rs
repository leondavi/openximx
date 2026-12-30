// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The canonical text form (spec section 7.6, `{#text-canonical}` and
//! `{#text-canonical-mnemonic}`): exact spellings for every modifier group,
//! and the round trip of features the corpus does not use (hints,
//! programs, 64-bit ballots, 16-bit immediates, NaN payloads).

use openximx::ir::{Hint, Region};
use openximx::{assemble, to_text, AsmOptions, SourceFile};

fn canonical(src: &str) -> String {
    let m = assemble(&SourceFile::new("t.ximx", src), &AsmOptions::default())
        .unwrap_or_else(|e| panic!("{e}\n{src}"))
        .module;
    let text = to_text(&m);
    let back = assemble(&SourceFile::new("canonical", text.as_str()), &AsmOptions::default())
        .unwrap_or_else(|e| panic!("canonical text does not assemble: {e}\n{text}"))
        .module;
    assert!(m.eq_except_lines(&back), "round trip differs:\n{text}");
    assert_eq!(to_text(&back), text, "not idempotent");
    text
}

/// The instruction lines of the first kernel.
fn body(src: &str) -> Vec<String> {
    canonical(&format!(".kernel k\n{src}\n"))
        .lines()
        .filter(|l| l.starts_with("    "))
        .map(|l| l.trim().to_string())
        .collect()
}

#[test]
fn modifier_order_and_defaults() {
    let cases = [
        ("ld.global.acquire.wg.u32 r1, [r2]", "ld.global.acquire.wg.u32 r1, [r2]"),
        ("ld.u32.wg.acquire.global r1, [r2]", "ld.global.acquire.wg.u32 r1, [r2]"),
        ("ld.global.dev.u32 r1, [r2]", "ld.global.u32 r1, [r2]"),
        ("st.global.v4.f32 [r1+16], {r4..r7}", "st.global.v4.f32 [r1+16], {r4..r7}"),
        ("atom.global.cas.b32 r1, [r2], r3, r4", "atom.global.cas.b32 r1, [r2], r3, r4"),
        ("atom.global.relaxed.add r1, [r2], 1", "atom.global.add.u32 r1, [r2], 1"),
        ("red.local.max.s32 [r2-8], r3", "atom.noret.local.max.s32 [r2-8], r3"),
        ("sgscan.excl.min.s32 r1, r2", "sgscan.min.excl.s32 r1, r2"),
        ("wgscan.incl.add.u32 r1, r2", "wgscan.add.u32 r1, r2"),
        ("cvt.rni.s32.f32 r1, r2", "cvt.rni.s32.f32 r1, r2"),
        ("cvt.s32.f32 r1, r2", "cvt.rzi.s32.f32 r1, r2"),
        ("cvt.rn.s32.f32 r1, r2", "cvt.rni.s32.f32 r1, r2"),
        ("cvt.f32.u32 r1, r2", "cvt.rn.f32.u32 r1, r2"),
        ("cvt.f16.f32 r1, r2", "cvt.rn.f16.f32 r1, r2"),
        ("cvt.rz.f32.f32 r1, r2", "cvt.f32.f32 r1, r2"),
        ("cvt.f32.bf16 r1, r2", "cvt.f32.bf16 r1, r2"),
        ("tmac.m8n8k8.f32.f16 {r0..r1}, {r2}, {r3}, {r0..r1}", "tmac.m8n8k8.f32.f16 {r0..r1}, {r2}, {r3}, {r0..r1}"),
        ("barrier.wait.dev", "barrier.wait.dev"),
        ("bar.sync 1, 64", "barrier.wait 1, 64"),
        ("barrier.arrive 2, 32", "barrier.arrive 2, 32"),
        ("mul.hi.u32 r1, r2, r3", "mul.hi.u32 r1, r2, r3"),
        ("fence.acq_rel.wg", "fence.acq_rel.wg"),
        ("fence.sc", "fence"),
        ("membar.cta", "fence.wg"),
        ("sgvote.any p1, !p2", "sgvote.any p1, !p2"),
        ("sgvote.ballot r1, p2", "sgvote.ballot.b32 r1, p2"),
        ("sgvote.ballot.b64 {r4, r5}, p2", "sgvote.ballot.b64 {r4..r5}, p2"),
        ("sgshuffle.bfly.b32 r1, r2, 1, 8", "sgshuffle.xor.b32 r1, r2, 1, 8"),
        ("ld.global.cg.f32 r1, [r2]", "ld.global.cg.f32 r1, [r2]"),
        ("mov r1, %tid.x", "mov.u32 r1, %lid.x"),
        ("@!p3 add r1, r1, -1", "@!p3 add.u32 r1, r1, 4294967295"),
        ("add.s32 r1, r1, -1", "add.s32 r1, r1, -1"),
        ("mov.f32 r1, 1.5f", "mov.f32 r1, 1.5"),
        ("mov %r1, %r2", "mov.u32 r1, r2"),
        ("mov.f32 r1, 0f7fc00001", "mov.f32 r1, 0f7fc00001"),
        ("mov.f32 r1, -INF", "mov.f32 r1, -inf"),
        ("mov.f32 r1, 3", "mov.f32 r1, 3.0"),
        ("mov.f16x2 r1, 1.5", "mov.f16x2 r1, 1.5"),
        ("mov.f16x2 r1, 0x3c004000", "mov.f16x2 r1, 0x3c004000"),
        ("st.global.f16 [r1], 0x7e01", "st.global.f16 [r1], 0x7e01"),
        ("xop.mac.3 {r0..r7}, r8", "xop.mac.3 {r0..r7}, {r8}"),
        ("xop.mac.0 r0, r8", "xop.mac {r0}, {r8}"),
        ("ld.arg r1, [3]", "ld.arg.u32 r1, [3]"),
        ("ld.global.u32 r1, [0xfffffffc]", "ld.global.u32 r1, [-4]"),
    ];
    for (src, want) in cases {
        let got = body(src);
        assert_eq!(got.first().map(String::as_str), Some(want), "{src}");
    }
}

#[test]
fn directives_are_canonical() {
    let src = ".ximx 0.1\n.kernel k\n    .progress sg\n    .model mimd, simt\n    .local 64\n    .reg 9\n    .params buffer, float\n    ld.arg r1, [1]\n.end\n";
    assert_eq!(
        canonical(src),
        ".ximx 0.1\n\n.kernel k\n    .params buffer, float\n    .reg 9\n    .local 64\n    .model simt, mimd\n    .progress sg\n    ld.arg.u32 r1, [1]\n    exit\n"
    );
    // `.model any` and `.params N` declare nothing.
    assert_eq!(canonical(".kernel k\n.model any\n.params 4\nexit\n"), ".ximx 0.1\n\n.kernel k\n    exit\n");
}

#[test]
fn hints_round_trip_in_both_spellings() {
    let a = ".kernel k\n    @p0 bra.thin L\n    nop\nL:  exit\n";
    let b = ".kernel k\n    .hint B region=thin\nB:  @p0 bra L\n    nop\nL:  exit\n";
    let ta = canonical(a);
    assert!(ta.contains("@p0 bra.thin L"), "{ta}");
    let mb = assemble(&SourceFile::new("b", b), &AsmOptions::default()).unwrap().module;
    assert_eq!(mb.kernels()[0].hints(), &[(openximx::ids::Pc(0), Hint::Region(Region::Thin))]);
    assert!(canonical(b).contains("@p0 bra.thin L"));
    let w = canonical(".kernel k\n    bra.wide L\nL: exit\n");
    assert!(w.contains("bra.wide L"), "{w}");
    // An unknown hint key is a warning, and the hint is dropped.
    let asm =
        assemble(&SourceFile::new("c", ".kernel k\n.hint L merge=early\nL: bra L\n"), &AsmOptions::default()).unwrap();
    assert_eq!(asm.warnings.len(), 1);
    assert_eq!(asm.warnings[0].code().as_str(), "W108");
    assert!(asm.module.kernels()[0].hints().is_empty());
    let err = assemble(&SourceFile::new("d", ".kernel k\n.hint L region=thin\nL: nop\n"), &AsmOptions::default());
    assert_eq!(err.err().map(|e| e.first().code().as_str()), Some("E105"));
}

#[test]
fn programs_and_channels_round_trip() {
    let src = ".program p\n    .role prod kernel=a threads=32\n    .role cons kernel=b threads=32\n    .channel q depth=64\n    .local 128\n.end\n\
               .kernel a\n    chan.send q, r1\n    chan.trysend p1, q, 7\n.end\n\
               .kernel b\n    chan.recv r2, q\n    chan.tryrecv p2, r3, q\n    chan.count r4, q\n    mov r5, %rlid\n.end\n";
    let text = canonical(src);
    assert!(text.contains(".program p\n    .role prod kernel=a threads=32\n"), "{text}");
    assert!(text.contains("    chan.tryrecv p2, r3, q\n"), "{text}");
    let undeclared = assemble(&SourceFile::new("e", ".kernel a\n    chan.send q, r1\n"), &AsmOptions::default());
    assert_eq!(undeclared.err().map(|e| e.first().code().as_str()), Some("E702"));
}

#[test]
fn spec_7_lexical_forms() {
    // Lines before the first `.kernel` form a kernel named `kernel` (R7.1).
    let text = canonical("mov r1, 2 # a hash comment\n.kernel k2\nexit\n");
    assert!(text.starts_with(".ximx 0.1\n\n.kernel kernel\n    mov.u32 r1, 2\n    exit\n\n.kernel k2\n"), "{text}");
    // Labels may start with a digit, contain `.` and `$`, and look like a
    // register; `bra` reads them as labels (spec 7.3, `label`).
    let text = canonical(".kernel k\n1: @p0 bra r0\nL.$2: bra 1\nr0: exit\n");
    assert!(text.contains("1:\n    @p0 bra r0\nL.$2:\n    bra 1\nr0:\n    exit\n"), "{text}");
    // A trailing comma is ignored with W105.
    let asm = assemble(&SourceFile::new("w", ".kernel k\nadd.u32 r1, r1, 1,\n"), &AsmOptions::default()).unwrap();
    assert_eq!(asm.warnings.iter().map(|w| w.code().as_str()).collect::<Vec<_>>(), ["W105"]);
}

#[test]
fn labels_keep_source_order_and_multiple_labels_per_pc() {
    let text = canonical(".kernel k\nB: A: nop\nC:\n    @p1 bra A\n    bra C\n");
    assert!(text.contains("B:\nA:\n    nop\nC:\n    @p1 bra B\n    bra C\n"), "{text}");
}

#[test]
fn uniformity_assertions_are_recorded_but_not_canonical() {
    use openximx::ids::Pc;
    let src = ".kernel k\n    @p0 bra.uni L\n    add.uni.u32 r1, r1, 1\n    bra.uni L\nL:  exit\n";
    let asm = assemble(&SourceFile::new("u", src), &AsmOptions::default()).unwrap();
    let k = &asm.module.kernels()[0];
    // Only `bra` records the assertion; elsewhere `.uni` is simply dropped.
    assert_eq!(k.uniform_assertions(), &[Pc(0), Pc(2)]);
    let text = to_text(&asm.module);
    assert!(!text.contains(".uni"), "{text}");
    let back = assemble(&SourceFile::new("c", text.as_str()), &AsmOptions::default()).unwrap().module;
    assert!(back.kernels()[0].uniform_assertions().is_empty());
    assert!(asm.module.eq_except_lines(&back));
}
