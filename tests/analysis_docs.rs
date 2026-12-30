// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The analysis reference page stays in step with the code: its X3xx
//! catalogue section is the rendering of the X3xx entries of the diagnostic
//! catalogue
//! (whose examples `analysis_portability.rs` runs), and its example
//! kernels are read and analysed as the page says. `OPENXIMX_BLESS=1`
//! rewrites the generated section.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]

mod support;

use openximx::analysis::Analysis;
use openximx::diag::{catalogue, Example};
use openximx::ids::Pc;
use std::fmt::Write as _;

const PAGE: &str = include_str!("../docs/reference/analysis.md");
const BEGIN: &str = "<!-- gen:x3xx begin -->\n";
const END: &str = "<!-- gen:x3xx end -->";

/// The catalogue section as the page must hold it.
fn render() -> String {
    let mut out = String::new();
    for d in catalogue::entries().filter(|e| e.code.as_str().starts_with('X')) {
        let Some(Example::Source { bad, good, .. }) = d.example else { panic!("{} has no source example", d.code) };
        writeln!(
            out,
            "\n#### {}: {}\n\n{}\n\nExample:\n\n```ximx\n{bad}```\n\nFix: {}.\n\n```ximx\n{good}```",
            d.code,
            d.title(),
            d.explanation,
            d.help
        )
        .unwrap();
    }
    out.push('\n');
    out
}

#[test]
fn catalogue_section_is_generated_from_the_code() {
    let start = PAGE.find(BEGIN).expect("the page has the gen:x3xx markers") + BEGIN.len();
    let end = PAGE.find(END).expect("the page has the gen:x3xx end marker");
    let want = render();
    if std::env::var_os("OPENXIMX_BLESS").is_some() {
        let page = format!("{}{want}{}", &PAGE[..start], &PAGE[end..]);
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/reference/analysis.md"), page).unwrap();
        return;
    }
    assert!(PAGE[start..end] == want, "docs/reference/analysis.md is stale; rerun with OPENXIMX_BLESS=1");
}

/// The worked example of the page: the reconvergence point and the
/// uniformity facts it states.
#[test]
fn worked_example_holds() {
    let start = PAGE.find("```ximx\n.kernel worked").expect("the page has the worked example") + "```ximx\n".len();
    let len = PAGE[start..].find("```").unwrap();
    let k = support::asm::kernel(&PAGE[start..start + len]);
    let a = Analysis::new(&k);
    let d = a.divergence();
    assert_eq!(a.reconv().reconvergence(Pc(4)), Some(Pc(8)));
    assert!(d.is_divergent_branch(Pc(4)));
    assert!(d.is_uniform(Pc(5)) && d.in_divergent_region(Pc(5)));
    assert!(!d.is_uniform(Pc(8)));
    assert!(d.is_uniform(Pc(9)) && !d.in_divergent_region(Pc(9)));
    assert_eq!(a.liveness().live_reg_count(Pc(4)), 1, "only r0 is live across the branch");
}
