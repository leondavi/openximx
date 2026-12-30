// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The toolchain part of the conformance suite, run with no implementation
//! (spec R17.1, §17.4): every `static`, `diagnostic` and `encoding` test and
//! every refusal at the assemble stage passes, and the whole suite loads.
//! The `static` tests pin the reconvergence points of spec chapter 10
//! (R10.2, R10.2a, R10.3) against the crate's normative analysis, so the
//! hand-derived expectations and the analysis cannot drift apart.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]

use openximx::conform::{load, run, suite_dir, RunOptions, TOOLCHAIN_POINT};

#[test]
fn the_toolchain_part_of_the_suite_passes() {
    let suite = load(&suite_dir()).unwrap_or_else(|e| panic!("{e}"));
    let report = run(&suite, None, &RunOptions::default());
    print!("{}", report.to_human());
    assert!(report.passed(), "{}", report.to_human());
    assert!(report.results().iter().all(|r| r.point == TOOLCHAIN_POINT));
    let statics: Vec<&str> =
        suite.tests().iter().filter(|t| t.kind() == "static").map(openximx::conform::Test::id).collect();
    assert!(statics.len() >= 12, "{statics:?}");
    for id in statics {
        assert!(report.results().iter().any(|r| r.id == id), "static test {id} did not run");
    }
}
