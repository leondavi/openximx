// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The diagnostic catalogue against the front end and the linter.
//!
//! - Every assemble-time and lint example of the catalogue gives its own
//!   code, with the message of simpipe's OpenXIMX catalogue on
//!   that example where the specification left the text unchanged, and its
//!   fixed form does not give the code.
//! - The examples of the launch and run-time codes assemble (their problem
//!   shows only in a launch).
//! - The codes the specification renumbered or retired behave as the
//!   catalogue says, and E507 fires past 65,535 kernels.
//! - N202 is right on `bra.uni L` and `M: bra L`.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]

use openximx::diag::{catalogue, codes, Code, CodeInfo, Diagnostic, Example, Stage};
use openximx::lint::{check, LintOptions};
use openximx::{assemble, AsmOptions, SourceFile};
use std::fmt::Write as _;

/// The message each catalogue example gives. Where the text differs from
/// simpipe's, the comment says which spec rule changed it.
const MESSAGES: &[(&str, &str)] = &[
    ("E101", "unknown directive `.locals`"),
    ("E102", "`.ximx` must come first in the file, before any kernel or program"),
    ("E103", "unknown instruction `mvo`"),
    ("E104", "operand 2 of `add` is empty (remove the extra comma)"),
    ("E105", "`.local` needs a non-negative number"),
    // `r255` is no longer a register (spec R7.3 item 8): r0..r254.
    ("E201", "expected a register r0..r254, found `R0`"),
    ("E202", "expected a predicate p0..p7, found `p9`"),
    ("E203", "unknown special register `%lidx`"),
    ("E204", "float immediate `1.5` used with integer type .u32"),
    ("E205", "expected memory operand `[rN+imm]`, found `r0`"),
    ("E206", "barrier id 16 out of range 0..15"),
    ("E301", "`sqrt` only supports .f32"),
    (
        "E302",
        "unsupported modifier `.sat` in `add.u32.sat`: `add` accepts no modifiers besides its type (ignored on \
         purpose: .rn .approx .nc .ca .cg)",
    ),
    ("E303", "ld needs a state space: .global .local .arg"),
    ("E401", "undefined label `DONE`"),
    ("E402", "duplicate label `L`"),
    ("E403", "bad branch target `DONE LATER`"),
    (
        "E404",
        "`barrier.wait` cannot be guarded: every SG that reaches a barrier takes part in it whatever its \
         predicate; branch around the barrier instead",
    ),
    ("E501", "kernel `k`: `.reg 2` is smaller than the 5 registers used"),
    ("E502", "kernel `k` reads parameter [1] but `.params` declares 1"),
    (
        "E503",
        "`xop.9mac`: bad custom unit name `9mac` (lowercase letters, digits and `_`, starting with a letter, at \
         most 16)",
    ),
    ("E504", "no instructions found"),
    // Implementation-neutral, and a newer minor version is refused too
    // (spec R16.2).
    ("E601", "OpenXIMX 2.0 is not supported: this implementation reads OpenXIMX 0.1"),
    // The models in the canonical order of spec section 7.5.
    ("E602", "unknown model `smit` in `.model` (simt, its, mimd, dualflow, simd, sisd or any)"),
    ("E701", "`.role a` needs threads=N"),
    ("E702", "channel `jobs` is declared by no `.program` in this file"),
    ("W101", "2 instructions from here on can never run (no path from the kernel's entry reaches them)"),
    // Registers are undefined at thread start (spec R4.2), no longer 0.
    ("W102", "`r1` is read before it is written (its value is undefined)"),
    ("W103", "`p0` is read before it is written (it reads false)"),
    ("W104", "kernel `k` accesses local memory but reserves none (`.local 0`)"),
    ("W105", "trailing comma after the last operand"),
    ("W106", "`#` starts a comment here, so `#20` is ignored"),
    ("W108", "unknown hint key `split`; the hint is dropped"),
    ("W109", "placement hint `thin` on a branch that cannot diverge: the divergence analysis proves its guard uniform"),
    ("N201", "`setp` is the older spelling of `cmp`"),
    ("N202", "label `UNUSED` is never branched to"),
];

/// Everything the front end and the strict linter say about `src`, or the
/// assembly errors.
fn diagnose(src: &str) -> Vec<Diagnostic> {
    let f = SourceFile::new("example.ximx", src);
    match check(&f, &LintOptions::default().strict(true)) {
        Ok(d) => d,
        Err(e) => e.into_diags(),
    }
}

fn source(e: &CodeInfo) -> (&'static str, &'static str) {
    match e.example {
        Some(Example::Source { bad, good, .. }) => (bad, good),
        other => panic!("{}: expected a source example, found {other:?}", e.code),
    }
}

fn checked_here(e: &CodeInfo) -> bool {
    matches!(e.stage, Stage::Assemble | Stage::Lint) && !e.code.as_str().starts_with('X')
}

#[test]
fn every_example_gives_its_code_and_message() {
    let mut seen = 0;
    for e in catalogue::entries().filter(|e| checked_here(e) && e.example.is_some()) {
        if matches!(e.example, Some(Example::Described(_))) {
            continue;
        }
        let (bad, good) = source(e);
        let got = diagnose(bad);
        let mine: Vec<&Diagnostic> = got.iter().filter(|d| d.code() == e.code).collect();
        assert!(!mine.is_empty(), "{}: the example gives {:?}\n{bad}", e.code, got);
        assert_eq!(mine[0].severity(), e.code.severity(), "{}", e.code);
        let want = MESSAGES.iter().find(|(c, _)| *c == e.code.as_str()).map(|(_, m)| *m);
        assert_eq!(Some(mine[0].message()), want, "{}: message on the catalogue example", e.code);
        // E504 is about the whole file, which has no instruction to point at.
        assert_eq!(mine[0].span().is_some(), e.code != codes::E504, "{}: the diagnostic's span", e.code);
        let fixed = diagnose(good);
        assert!(fixed.iter().all(|d| d.code() != e.code), "{}: the fixed example still gives it: {fixed:?}", e.code);
        seen += 1;
    }
    assert_eq!(seen, MESSAGES.len());
}

#[test]
fn launch_and_run_time_examples_assemble() {
    let at_launch = catalogue::entries().filter(|e| matches!(e.stage, Stage::Launch | Stage::Run));
    let mut n = 0;
    for e in at_launch {
        let (bad, good) = source(e);
        for (what, src) in [("example", bad), ("fix", good)] {
            let r = assemble(&SourceFile::new("e.ximx", src), &AsmOptions::default());
            assert!(r.is_ok(), "{} {what} does not assemble: {:?}\n{src}", e.code, r.err());
        }
        n += 1;
    }
    // E505, E506, E603-E607, E703 and E901-E910.
    assert_eq!(n, 2 + 5 + 1 + 10);
}

#[test]
fn renumbered_and_retired_codes() {
    // The old W107 (a newer minor version) is now E601.
    let d = diagnose(".ximx 1.9\n.kernel k\n    exit\n");
    assert_eq!(d[0].code(), codes::E601);
    assert!(Code::parse("W107").is_none() && codes::RETIRED.iter().any(|(c, _)| *c == "W107"));
    // The old W108 (a kernel name defined twice) is now E105.
    let d = diagnose(".kernel k\n    exit\n.kernel k\n    exit\n");
    assert_eq!((d[0].code(), d[0].message()), (codes::E105, "kernel `k` is defined twice"));
    // A repeated kernel directive is E105 too (R7.5).
    let d = diagnose(".kernel k\n    .local 64\n    .local 128\n    exit\n");
    assert_eq!((d[0].code(), d[0].message()), (codes::E105, "`.local` is given twice"));
    // A repeated version header is E102 with its own message.
    let d = diagnose(".ximx 0.1\n.ximx 0.1\n.kernel k\n    exit\n");
    assert_eq!(d[0].code(), codes::E102);
    assert!(d[0].message().contains("given twice"), "{}", d[0].message());
}

#[test]
fn e507_past_the_kernel_limit() {
    let mut src = String::new();
    for i in 0..=65_535 {
        let _ = write!(src, ".kernel k{i}\n    exit\n");
    }
    let d = diagnose(&src);
    assert_eq!((d[0].code(), d[0].message()), (codes::E507, "a file holds at most 65535 kernels"));
    assert_eq!(d[0].line(), Some(2 * 65_535 + 1));
}

#[test]
fn suggestions_and_spans() {
    let label = |src: &str| diagnose(src).first().and_then(|d| d.label().map(str::to_string));
    assert_eq!(label(".kernel k\n    mvo r0, 1\n").as_deref(), Some("did you mean `mov`?"));
    assert_eq!(label(".kernel k\n    .locals 64\n").as_deref(), Some("did you mean `.local`?"));
    assert_eq!(label(".kernel k\n    mov r0, %lidx\n").as_deref(), Some("did you mean `%lid.x`?"));
    assert_eq!(label(".kernel k\n    bra DONE\nDONEE:\n    exit\n").as_deref(), Some("did you mean `DONEE`?"));
    assert_eq!(label(".kernel k\n    .model simt, smit\n").as_deref(), Some("did you mean `simt`?"));
    assert_eq!(label(".kernel k\n    mov R0, 1\n").as_deref(), Some("did you mean `r0`? (registers are lower case)"));
    // The empty operand and the trailing comma point at the comma.
    let f = SourceFile::new("t", ".kernel k\n    add r0, , r1\n");
    let d = &diagnose(f.text())[0];
    assert_eq!(f.slice(d.span().unwrap()), Some(","));
    assert_eq!(f.line_col(d.span().unwrap().start()).col, 13);
}

#[test]
fn n202_reads_the_labels_the_front_end_resolved() {
    let n202 = |src: &str| -> Vec<String> {
        diagnose(src).iter().filter(|d| d.code() == codes::N202).map(|d| d.message().to_string()).collect()
    };
    // `bra.uni L` uses L.
    let uni = ".kernel k\n    mov r0, 1\n    cmp.eq.u32 p0, r0, 1\n    @p0 bra.uni L\n    nop\nL:\n    exit\n";
    assert_eq!(n202(uni), Vec::<String>::new());
    // `M: bra L`, with and without a space: L is used, M is not.
    for line in ["M: bra L", "M:bra L"] {
        let src = format!(".kernel k\n    {line}\n    nop\nL:\n    exit\n");
        assert_eq!(n202(&src), ["label `M` is never branched to"], "{line}");
    }
    // A label named by a `.hint` is used.
    let hinted = ".kernel k\n    .hint B region=thin\n    cmp.eq.u32 p0, r0, 1\nB:\n    @p0 bra E\nE:\n    exit\n";
    assert_eq!(n202(hinted), Vec::<String>::new());
}
