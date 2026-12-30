// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The formatter on the whole corpus of `tests/corpus/`: it keeps every
//! module (the formatter checks that itself, so formatting must succeed),
//! it is idempotent, and so is its primary-spelling rewrite; and the
//! linter runs on every file without panicking.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]

use openximx::fmt::{format, FormatOptions};
use openximx::lint::{check, LintOptions};
use openximx::SourceFile;
use std::path::{Path, PathBuf};

fn corpus_files() -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| e == "simt" || e == "ximx") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus"), &mut out);
    out
}

#[test]
fn formatting_the_corpus_is_idempotent_and_keeps_every_module() {
    let files = corpus_files();
    assert_eq!(files.len(), 65);
    for path in &files {
        let name = path.display().to_string();
        let src = std::fs::read_to_string(path).unwrap();
        for options in [FormatOptions::default(), FormatOptions::default().primary(true)] {
            let once = format(&SourceFile::new(name.as_str(), src.as_str()), &options)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            let twice = format(&SourceFile::new(name.as_str(), once.as_str()), &options).unwrap();
            assert_eq!(once, twice, "{name}: formatting is not idempotent ({options:?})");
            assert!(once.ends_with('\n') && !once.contains("\n\n\n"), "{name}");
        }
    }
}

#[test]
fn linting_the_corpus() {
    let options = LintOptions::default().strict(true).portability(true);
    let mut findings = 0;
    for path in corpus_files() {
        let name = path.display().to_string();
        let src = std::fs::read_to_string(&path).unwrap();
        let found = check(&SourceFile::new(name.as_str(), src.as_str()), &options).unwrap();
        assert!(found.iter().all(|d| d.span().is_some() && d.line().is_some()), "{name}: {found:?}");
        // Source order.
        assert!(found.windows(2).all(|w| w[0].span() <= w[1].span()), "{name}");
        findings += found.len();
    }
    // Generated code labels every basic block, so strict linting finds a
    // good many unused labels.
    assert!(findings > 0);
}
