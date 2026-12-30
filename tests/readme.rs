// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The front pages and the guides stay true: every `.ximx` example of
//! `README.md` and of the guides in `docs/guides/` assembles without a
//! diagnostic, lints clean, is in the formatter's layout and round-trips
//! through the binary form; the example test of the conformance guide
//! loads as a conformance test; and every relative link of those pages,
//! `CONTRIBUTING.md`, `docs/README.md` and `assets/logo/README.md` names a
//! file of the repository, with a heading for its `#fragment` where it has
//! one. The Rust examples of the README and of the crate guide run as
//! doctests (`ReadmeDoctests` and `GuideDoctests` in `lib.rs`).

use std::fs;
use std::path::{Path, PathBuf};

use openximx::conform::load;
use openximx::fmt::{format, FormatOptions};
use openximx::lint::{check, LintOptions};
use openximx::{assemble, decode, encode, AsmOptions, DecodeOptions, SourceFile};

/// The pages whose `.ximx` examples are checked, relative to the
/// repository root.
const KERNEL_PAGES: [&str; 4] =
    ["README.md", "docs/guides/writing-ximx.md", "docs/guides/using-the-crate.md", "docs/guides/conformance.md"];

/// The pages whose links are checked, relative to the repository root.
const PAGES: [&str; 8] = [
    "README.md",
    "CONTRIBUTING.md",
    "assets/logo/README.md",
    "docs/README.md",
    "docs/guides/writing-ximx.md",
    "docs/guides/using-the-crate.md",
    "docs/guides/conformance.md",
    "spec/README.md",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The bodies of the fenced code blocks of `text` whose info string is
/// `lang`, in document order.
fn code_blocks(text: &str, lang: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut current: Option<String> = None;
    for line in text.lines() {
        match current.as_mut() {
            Some(body) if line.trim_start().starts_with("```") => {
                blocks.push(std::mem::take(body));
                current = None;
            }
            Some(body) => {
                body.push_str(line);
                body.push('\n');
            }
            None if line.trim_start() == format!("```{lang}") => current = Some(String::new()),
            None => {}
        }
    }
    blocks
}

#[test]
fn page_kernels_assemble_lint_clean_and_round_trip() {
    for page in KERNEL_PAGES {
        let text = fs::read_to_string(root().join(page)).unwrap();
        let kernels = code_blocks(&text, "ximx");
        if page != "docs/guides/using-the-crate.md" {
            assert!(!kernels.is_empty(), "{page} shows no .ximx kernel");
        }
        for (i, kernel) in kernels.iter().enumerate() {
            check_kernel(&format!("{page} kernel {i}"), kernel);
        }
    }
}

/// Asserts that `text` assembles without a warning, lints clean, is in
/// the formatter's layout and round-trips through the binary form.
fn check_kernel(name: &str, text: &str) {
    let file = SourceFile::new(name, text);
    let asm = assemble(&file, &AsmOptions::default()).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert!(asm.warnings.is_empty(), "{name}: {:?}", asm.warnings);
    let notes = check(&file, &LintOptions::default()).unwrap();
    assert!(notes.is_empty(), "{name}: the linter reports {notes:?}");
    assert_eq!(format(&file, &FormatOptions::default()).unwrap(), text, "{name} is not in the formatter's layout");
    let bytes = encode(&asm.module).unwrap();
    let back = decode(&bytes, DecodeOptions::new().check_canonical(true)).unwrap();
    assert_eq!(back, asm.module);
}

/// The conformance guide's example test is a valid test: its kernel and
/// its sidecar, written as a pair, load through the runner's strict loader.
#[test]
fn conformance_guide_example_loads() {
    let page = fs::read_to_string(root().join("docs/guides/conformance.md")).unwrap();
    let kernel = code_blocks(&page, "ximx").into_iter().next().expect("the guide shows the test's kernel");
    let sidecar = code_blocks(&page, "toml")
        .into_iter()
        .find(|t| t.contains("[expect]"))
        .expect("the guide shows the test's sidecar");
    let dir = std::env::temp_dir().join(format!("openximx-guide-test-{}", std::process::id()));
    let tests = dir.join("collectives");
    fs::create_dir_all(&tests).unwrap();
    fs::write(tests.join("odd_count.ximx"), kernel).unwrap();
    fs::write(tests.join("odd_count.toml"), sidecar).unwrap();
    let suite = load(&dir);
    fs::remove_dir_all(&dir).unwrap();
    let suite = suite.unwrap_or_else(|e| panic!("the guide's test does not load: {e}"));
    assert_eq!(suite.tests().len(), 1);
}

/// The text of a Markdown page outside its fenced code blocks.
fn prose(text: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
        } else if !in_code {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// The relative link targets of a Markdown page outside its code blocks:
/// `](target)` links and the `href`, `src` and `srcset` attributes of its
/// HTML.
fn link_targets(page: &str) -> Vec<String> {
    let text = prose(page);
    let text = text.as_str();
    let mut targets = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("](") {
        rest = &rest[at + 2..];
        if let Some(end) = rest.find(')') {
            targets.push(rest[..end].to_string());
        }
    }
    for attr in ["href=\"", "src=\"", "srcset=\""] {
        let mut rest = text;
        while let Some(at) = rest.find(attr) {
            rest = &rest[at + attr.len()..];
            if let Some(end) = rest.find('"') {
                targets.push(rest[..end].to_string());
            }
        }
    }
    targets.retain(|t| !t.starts_with("http://") && !t.starts_with("https://") && !t.starts_with("mailto:"));
    targets
}

/// The fragment GitHub gives a Markdown heading: lower case, punctuation
/// other than `-` and `_` dropped, spaces turned into hyphens.
fn heading_slug(heading: &str) -> String {
    heading
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

fn has_heading(page: &Path, fragment: &str) -> bool {
    let text = fs::read_to_string(page).unwrap();
    text.lines().filter(|l| l.starts_with('#')).any(|l| heading_slug(l.trim_start_matches('#')) == fragment)
}

#[test]
fn front_page_links_resolve() {
    for page in PAGES {
        let path = root().join(page);
        let dir = path.parent().unwrap();
        let text = fs::read_to_string(&path).unwrap();
        let targets = link_targets(&text);
        assert!(!targets.is_empty(), "{page} has no relative link");
        for target in targets {
            let (file, fragment) = target.split_once('#').unwrap_or((target.as_str(), ""));
            let linked = if file.is_empty() { path.clone() } else { dir.join(file) };
            assert!(linked.exists(), "{page}: the link `{target}` names no file");
            if !fragment.is_empty() {
                assert!(has_heading(&linked, fragment), "{page}: `{target}` names no heading");
            }
        }
    }
}
