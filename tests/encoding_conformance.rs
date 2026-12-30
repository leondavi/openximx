// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The binary-form conformance tests of `conformance/encoding/` (format:
//! `conformance/encoding/README.md`), run through the conformance runner's
//! `encoding` kind (`openximx::conform`), whose `.xbin` patcher is written
//! from spec chapter 8 alone, not through the crate's encoder.
//!
//! Beyond every case passing, this checks that the files cite only known
//! anchors and that every code of the binary form has a case.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]

use openximx::conform::{load, run, suite_dir, RunOptions, Status};
use std::collections::BTreeSet;

#[test]
fn conformance_encoding_suite() {
    let suite = load(&suite_dir()).unwrap_or_else(|e| panic!("{e}"));
    let files = suite.encoding_files();
    let report = run(&suite, None, &RunOptions::default().with_only(&["enc.*"]));
    let encoding: Vec<_> =
        report.results().iter().filter(|r| files.iter().any(|f| f.path() == r.path.as_path())).collect();
    let failed: Vec<String> =
        encoding.iter().filter(|r| r.status != Status::Pass).map(|r| format!("{}: {}", r.id, r.detail())).collect();
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert_eq!(encoding.len(), suite.encoding_cases());
    assert!(encoding.len() >= 90, "{}", encoding.len());

    let anchors = std::fs::read_to_string(suite_dir().join("../spec/anchors.txt")).unwrap();
    let known: BTreeSet<&str> = anchors.lines().filter_map(|l| l.split('\t').next()).collect();
    for f in files {
        for a in f.anchors() {
            assert!(known.contains(a), "{}: unknown anchor `{a}`", f.path().display());
        }
    }
    let codes: BTreeSet<&str> = files.iter().flat_map(openximx::conform::EncodingFile::expected_codes).collect();
    for n in 801..=817 {
        assert!(codes.contains(format!("E{n}").as_str()), "no conformance case for E{n}");
    }
    eprintln!("conformance/encoding: {} cases in {} files", encoding.len(), files.len());
}
