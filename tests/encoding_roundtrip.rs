// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The round trips of spec chapter 8 on every kernel of the repository:
//!
//! - the corpus of `tests/corpus/` (simpipe's bundled kernels, among them
//!   the third-party suites, and the text of the 36 OpenCL kernels);
//! - every `.ximx` file of the conformance suite;
//! - the example kernels of `examples/spec/`;
//! - the example of every instruction of chapter 9 (its README promises
//!   this test).
//!
//! For each module `m` assembled from text: `encode(m)` succeeds, the file
//! decodes with the canonical check on, `decode(encode(m))` equals `m`
//! (R8.1; labels, lines and hints included, `.uni` assertions excepted:
//! no section carries them), the canonical text of the decoded module is
//! the original's (text -> IR -> binary -> IR -> text), and re-encoding
//! gives the same bytes (`encode(decode(b)) = b`, R8.33). Modules with
//! programs or channels are refused with E817 (R8.34).

use openximx::diag::codes;
use openximx::ir::Module;
use openximx::{assemble, decode, encode, to_text, AsmOptions, DecodeOptions, SourceFile};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Every file under `dir` with one of the extensions, sorted.
fn files(dir: &Path, exts: &[&str]) -> Vec<PathBuf> {
    fn walk(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(&p, exts, out);
            } else if p.extension().is_some_and(|e| exts.iter().any(|x| e == *x)) {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, exts, &mut out);
    out
}

/// True if two modules are equal as R8.1 compares them: everything except
/// the `.uni` assertions, which the binary form does not carry.
fn same_module(a: &Module, b: &Module) -> bool {
    a.eq_except_lines(b) && a.kernels().iter().zip(b.kernels()).all(|(x, y)| x.lines() == y.lines())
}

/// What happened to one module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    /// It round-tripped.
    RoundTrip { kernels: usize, instrs: usize },
    /// The encoder refused it with E817 (programs or channels).
    Refused,
}

/// Runs every round trip on `m`, panicking with `name` on a failure.
fn check(name: &str, m: &Module) -> Outcome {
    let bytes = match encode(m) {
        Ok(b) => b,
        Err(e) if e.first().code() == codes::E817 => {
            assert!(
                !m.programs().is_empty() || m.kernels().iter().any(|k| !k.channels().is_empty()),
                "{name}: E817 on a module without programs or channels: {e}"
            );
            return Outcome::Refused;
        }
        Err(e) => panic!("{name}: encode failed: {e}"),
    };
    let back = decode(&bytes, DecodeOptions::new().check_canonical(true))
        .unwrap_or_else(|e| panic!("{name}: decode failed: {e}"));
    assert!(same_module(m, &back), "{name}: decode(encode(m)) differs from m");
    assert_eq!(to_text(&back), to_text(m), "{name}: the canonical text changed through the binary form");
    assert_eq!(encode(&back).unwrap(), bytes, "{name}: encode(decode(b)) differs from b");
    Outcome::RoundTrip { kernels: m.kernels().len(), instrs: m.kernels().iter().map(|k| k.instrs().len()).sum() }
}

fn assemble_file(path: &Path) -> Result<Module, openximx::Error> {
    let text = std::fs::read_to_string(path).unwrap();
    assemble(&SourceFile::new(path.display().to_string(), text), &AsmOptions::default()).map(|a| a.module)
}

/// Totals over a set of modules.
#[derive(Debug, Default, PartialEq, Eq)]
struct Totals {
    files: usize,
    kernels: usize,
    instrs: usize,
    refused: usize,
}

impl Totals {
    fn add(&mut self, o: Outcome) {
        self.files += 1;
        match o {
            Outcome::RoundTrip { kernels, instrs } => {
                self.kernels += kernels;
                self.instrs += instrs;
            }
            Outcome::Refused => self.refused += 1,
        }
    }
}

#[test]
fn corpus_round_trips_through_the_binary_form() {
    let mut t = Totals::default();
    let mut third_party = 0;
    for path in files(&root().join("tests/corpus"), &["simt", "ximx"]) {
        let m = assemble_file(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        third_party += usize::from(path.to_string_lossy().contains("thirdparty"));
        t.add(check(&path.display().to_string(), &m));
    }
    // The 29 simpipe files and 36 OpenCL kernels of corpus_roundtrip.rs.
    assert_eq!((t.files, t.kernels, t.refused), (65, 71, 0), "{t:?}");
    assert!(third_party >= 20, "{third_party} third-party files");
    eprintln!("corpus: {t:?}, {third_party} third-party files");
}

#[test]
fn conformance_suite_round_trips_through_the_binary_form() {
    let mut t = Totals::default();
    let mut refused_by_text = 0;
    for path in files(&root().join("conformance"), &["ximx"]) {
        // Some conformance tests are refusals of the text front end.
        let Ok(m) = assemble_file(&path) else {
            refused_by_text += 1;
            continue;
        };
        t.add(check(&path.display().to_string(), &m));
    }
    assert!(t.files > 150, "{t:?}");
    eprintln!("conformance: {t:?}, {refused_by_text} refused by the text front end");
}

#[test]
fn spec_examples_round_trip_through_the_binary_form() {
    let mut t = Totals::default();
    for path in files(&root().join("examples"), &["ximx"]) {
        let m = assemble_file(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        t.add(check(&path.display().to_string(), &m));
    }
    assert_eq!((t.files, t.refused), (23, 0), "{t:?}");
}

/// The `ximx` code blocks of a markdown text.
fn blocks(text: &str) -> Vec<&str> {
    text.split("```ximx\n").skip(1).filter_map(|b| b.split("```").next()).collect()
}

#[test]
fn every_chapter_9_example_round_trips_through_the_binary_form() {
    let mut t = Totals::default();
    for page in files(&root().join("spec/09-instructions"), &["md"]) {
        let name = page.file_name().unwrap().to_string_lossy().into_owned();
        if name == "README.md" || name == "opcode-map.md" {
            continue;
        }
        let text = std::fs::read_to_string(&page).unwrap();
        for body in blocks(&text) {
            // The channel examples need the README's program block, which
            // container 1.0 cannot hold; every other example stands alone.
            let program = if body.contains("chan.") {
                ".program examples\n.role main kernel=example threads=32\n.channel jobs depth=16\n.end\n"
            } else {
                ""
            };
            let src = format!(".ximx 0.1\n{program}.kernel example\n{body}");
            let m = assemble(&SourceFile::new("example.ximx", src.as_str()), &AsmOptions::default())
                .unwrap_or_else(|e| panic!("{name}: {e}\n{src}"))
                .module;
            t.add(check(&format!("{name}: {body}"), &m));
        }
    }
    // 60 examples, of which the 5 channel instructions are refused.
    assert_eq!((t.files, t.refused), (60, 5), "{t:?}");
}

/// Spec R7.2: after a final unguarded `exit` or `bra` no `exit` is
/// appended, so a label written after it names `code_count`; the kernel
/// round-trips through text and binary unchanged, and a `bra` to that label
/// is E403.
#[test]
fn a_label_after_the_final_exit_round_trips_and_names_no_instruction() {
    let src = ".ximx 0.1\n.kernel k\n    nop\n    exit\nEND:\n";
    let m = assemble(&SourceFile::new("k.ximx", src), &AsmOptions::default()).unwrap().module;
    let k = &m.kernels()[0];
    assert_eq!((k.instrs().len(), k.label_pc("END")), (2, Some(openximx::ids::Pc(2))));
    assert!(matches!(check("end label", &m), Outcome::RoundTrip { .. }));
    let again = assemble(&SourceFile::new("canonical", to_text(&m)), &AsmOptions::default()).unwrap().module;
    assert!(m.eq_except_lines(&again), "{}", to_text(&m));
    let bra = ".ximx 0.1\n.kernel k\n    @p0 bra END\n    exit\nEND:\n";
    let e = assemble(&SourceFile::new("k.ximx", bra), &AsmOptions::default()).unwrap_err();
    assert_eq!(e.first().code(), codes::E403, "{e}");
}

/// Spec R8.2a: `.uni` assertions are linter input, not encoded and not part
/// of module equality, so the round trip holds with `==`.
#[test]
fn uniformity_assertions_are_outside_equality() {
    let src = ".ximx 0.1\n.kernel k\nL:\n    @p0 bra.uni L\n    exit\n";
    let m = assemble(&SourceFile::new("k.ximx", src), &AsmOptions::default()).unwrap().module;
    assert_eq!(m.kernels()[0].uniform_assertions().len(), 1);
    let back = decode(&encode(&m).unwrap(), DecodeOptions::new()).unwrap();
    assert!(back.kernels()[0].uniform_assertions().is_empty());
    assert_eq!(back, m);
}
