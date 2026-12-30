// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The `gen-spec` binary: its exit codes for `--help`, a bad argument,
//! `--check` on the committed tree and on a tree with a stale page or a
//! stray file, and a write that brings a stale tree up to date.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn gen_spec(args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_gen-spec")).args(args).output().expect("gen-spec runs");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.code().unwrap_or(-1), text)
}

/// A copy of the files the generator reads and writes, in a fresh
/// directory under the target's temporary directory.
fn copy_tree(name: &str) -> PathBuf {
    let dst = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dst);
    for dir in ["spec/data", "spec/09-instructions"] {
        fs::create_dir_all(dst.join(dir)).unwrap();
        for e in fs::read_dir(Path::new(ROOT).join(dir)).unwrap() {
            let e = e.unwrap();
            fs::copy(e.path(), dst.join(dir).join(e.file_name())).unwrap();
        }
    }
    for f in ["spec/06-instruction-formats.md", "spec/08-binary-encoding.md", "spec/appendix-c-diagnostics.md"] {
        fs::copy(Path::new(ROOT).join(f), dst.join(f)).unwrap();
    }
    dst
}

#[test]
fn help_and_bad_arguments() {
    let (code, text) = gen_spec(&["--help"]);
    assert_eq!(code, 0);
    assert!(text.starts_with("usage: gen-spec"), "{text}");
    let (code, text) = gen_spec(&["--frobnicate"]);
    assert_eq!(code, 2);
    assert!(text.contains("unknown argument `--frobnicate`"), "{text}");
}

#[test]
fn check_passes_on_the_committed_tree() {
    let (code, text) = gen_spec(&["--check", "--root", ROOT]);
    assert_eq!(code, 0, "{text}");
}

#[test]
fn check_finds_stale_and_stray_files_and_a_write_repairs_them() {
    let root = copy_tree("gen-spec-stale");
    let r = root.to_str().unwrap();
    let page = root.join("spec/09-instructions/memory.md");
    fs::write(&page, "edited by hand\n").unwrap();
    let (code, text) = gen_spec(&["--check", "--root", r]);
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("stale: spec/09-instructions/memory.md"), "{text}");
    assert_eq!(fs::read_to_string(&page).unwrap(), "edited by hand\n", "--check changes nothing");

    let (code, text) = gen_spec(&["--root", r]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("wrote spec/09-instructions/memory.md"), "{text}");
    assert_eq!(gen_spec(&["--check", "--root", r]).0, 0);

    fs::write(root.join("spec/09-instructions/notes.md"), "stray\n").unwrap();
    let (code, text) = gen_spec(&["--check", "--root", r]);
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("not generated: spec/09-instructions/notes.md"), "{text}");
}
