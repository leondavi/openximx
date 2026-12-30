// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The generated specification against its source: a test fails
//! if they disagree.
//!
//! - The generator runs: no table entry lacks its types, semantics,
//!   contract class or encoding (`render::generate` refuses an incomplete
//!   entry; the crate's `tables::consistency` tests check each column).
//! - Every generated file and region is identical to the committed one,
//!   and chapter 9 holds no file the generator does not write.
//! - Chapter 8's opcode map names exactly the encodable instructions of the
//!   tables, with their opcodes.
//! - Every example of chapter 9 assembles (in the wrapper its README
//!   gives), every instruction has an entry, and appendix C lists every
//!   diagnostic code.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]

use openximx::diag::catalogue;
use openximx::tables::render::{self, Generated};
use openximx::tables::timing::{Timing, DATA_FILE};
use openximx::tables::{self};
use openximx::{assemble, AsmOptions, SourceFile};
use std::path::Path;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn read(path: &str) -> Option<String> {
    std::fs::read_to_string(Path::new(ROOT).join(path)).ok()
}

fn generated() -> Vec<Generated> {
    let timing = Timing::from_json(&read(DATA_FILE).expect("the timing data file")).expect("valid timing data");
    render::generate(&timing).unwrap_or_else(|e| panic!("the generator refuses the tables: {e}"))
}

#[test]
fn committed_files_equal_the_generator_output() {
    let stale: Vec<String> = generated()
        .iter()
        .filter(|g| {
            let current = read(&g.path);
            g.apply(current.as_deref()).ok() != current
        })
        .map(|g| g.path.clone())
        .collect();
    assert!(stale.is_empty(), "stale generated files {stale:?}: run `cargo run --bin gen-spec`");
}

#[test]
fn chapter_9_holds_only_generated_files() {
    let out = generated();
    for entry in std::fs::read_dir(Path::new(ROOT).join("spec/09-instructions")).unwrap() {
        let name = format!("spec/09-instructions/{}", entry.unwrap().file_name().to_string_lossy());
        assert!(out.iter().any(|g| g.path == name), "{name} is not generated");
    }
}

/// The text between a region's markers in a committed file.
fn region<'a>(text: &'a str, name: &str) -> &'a str {
    let begin = format!("<!-- gen:{name} begin -->\n");
    let b = text.find(&begin).expect("begin marker") + begin.len();
    let e = text.find(&format!("<!-- gen:{name} end -->")).expect("end marker");
    &text[b..e]
}

#[test]
fn the_opcode_map_of_chapter_8_names_every_encodable_instruction() {
    let ch8 = read("spec/08-binary-encoding.md").unwrap();
    let map = region(&ch8, "opcode-map");
    let mnemonics: Vec<&str> = map
        .lines()
        .filter_map(|l| l.split('|').nth(2))
        .filter_map(|c| c.trim().strip_prefix('`')?.strip_suffix('`'))
        .collect();
    let mut want: Vec<&str> = tables::entries().map(|e| e.name).filter(|n| !n.starts_with("chan.")).collect();
    let mut got = mnemonics.clone();
    want.sort_unstable();
    got.sort_unstable();
    assert_eq!(got, want, "chapter 8's opcode map and the tables");
    // Spot checks against the worked examples of chapter 8 §8.10.
    for row in ["| 0x04 | `add` |", "| 0x30 | `ld` |", "| 0x40 | `bra` |", "| 0x58 | `sgvote` |", "| 0x5C | `tmac` |"] {
        assert!(map.contains(row), "{row}");
    }
    assert!(map.contains("| 0x60-0x64 | — | reserved in container 1.0 (planned: `chan.send`"));
    let page = read("spec/09-instructions/opcode-map.md").unwrap();
    assert!(page.contains(map), "chapter 9's opcode map repeats chapter 8's");
}

/// The fenced blocks of `lang` in `text`.
fn blocks<'a>(text: &'a str, lang: &str) -> Vec<&'a str> {
    let open = format!("```{lang}\n");
    text.split(open.as_str()).skip(1).filter_map(|b| b.split("```").next()).collect()
}

#[test]
fn every_instruction_has_an_entry_and_every_example_assembles() {
    let mut entries = 0;
    let mut examples = 0;
    let mut pages = 0;
    for g in generated().iter().filter(|g| g.path.starts_with("spec/09-instructions/") && g.region.is_none()) {
        let text = read(&g.path).unwrap();
        if g.path.ends_with("README.md") || g.path.ends_with("opcode-map.md") {
            continue;
        }
        pages += 1;
        entries += text.lines().filter(|l| l.starts_with("## `")).count();
        for body in blocks(&text, "ximx") {
            let src = format!(
                ".ximx 0.1\n.program examples\n.role main kernel=example threads=32\n.channel jobs depth=16\n.end\n\
                 .kernel example\n{body}"
            );
            let r = assemble(&SourceFile::new("example.ximx", src.as_str()), &AsmOptions::default());
            assert!(r.is_ok(), "{}: an example does not assemble: {:?}\n{src}", g.path, r.err());
            examples += 1;
        }
    }
    assert_eq!((pages, entries, examples), (12, 60, 60), "pages, instruction entries, examples");
    for e in tables::entries() {
        let heading = format!("## `{}` — ", e.name);
        assert!(generated().iter().any(|g| g.text.contains(&heading)), "{} has no entry in chapter 9", e.name);
    }
}

#[test]
fn appendix_c_lists_every_code() {
    let c = read("spec/appendix-c-diagnostics.md").unwrap();
    for e in catalogue::entries() {
        assert!(c.contains(&format!("### {} — {}", e.code, e.title())), "{} is missing from appendix C", e.code);
    }
    for code in ["E801", "E814", "E817", "E507", "E604", "E905", "E910"] {
        assert!(c.contains(&format!("### {code} — ")), "{code}");
    }
    assert!(c.contains("Reference past its table"), "the corrected title of E814");
}

/// The opcodes `0xAA` or `0xAA-0xBB` of a comma-separated list.
fn opcode_ranges(list: &str) -> Vec<u8> {
    let hex = |s: &str| u8::from_str_radix(s.trim().trim_start_matches("OPC").trim().trim_start_matches("0x"), 16);
    list.split(',')
        .flat_map(|r| match r.split_once('-') {
            Some((a, b)) => (hex(a).unwrap()..=hex(b).unwrap()).collect::<Vec<u8>>(),
            None => vec![hex(r).unwrap()],
        })
        .collect()
}

/// Spec R8.40's table of free opcodes is hand-written: its OPC rows list
/// exactly the reserved rows of the generated opcode map, and each row's
/// count is the number of opcodes it lists (it once said 66 for 60 and
/// left out 0x5E-0x5F).
#[test]
fn the_reserved_opcodes_of_r8_40_are_the_reserved_rows_of_the_opcode_map() {
    let ch8 = read("spec/08-binary-encoding.md").unwrap();
    let mut reserved: Vec<u8> = region(&ch8, "opcode-map")
        .lines()
        .filter(|l| l.split('|').nth(3).is_some_and(|c| c.trim().starts_with("reserved")))
        .flat_map(|l| opcode_ranges(l.split('|').nth(1).unwrap()))
        .collect();
    let at = ch8.find("{#enc-reserved-space}").expect("R8.40");
    let mut listed = Vec::new();
    for row in ch8[at..].lines().filter(|l| l.starts_with("| OPC ")) {
        let cells: Vec<&str> = row.split('|').map(str::trim).collect();
        let opcodes = opcode_ranges(cells[1]);
        assert_eq!(cells[2], format!("{} opcodes", opcodes.len()), "the count of R8.40 row `{}`", cells[1]);
        listed.extend(opcodes);
    }
    reserved.sort_unstable();
    listed.sort_unstable();
    assert_eq!(listed, reserved, "R8.40 and the opcode map's reserved rows");
}
