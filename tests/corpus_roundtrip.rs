// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The round-trip guarantee of spec R7.10 on the corpus of `tests/corpus/`
//! (simpipe's bundled kernels and the text of 36 OpenCL kernels; origins in
//! `tests/corpus/README.md`):
//!
//! - every file assembles;
//! - `assemble(to_text(m))` equals `m` except for source lines;
//! - `to_text` is idempotent: the canonical text is a fixed point;
//! - every instruction's canonical text, assembled on its own, gives the
//!   same instruction back (so a listing line re-assembles).

use openximx::ir::{Instr, Opcode, Operand};
use openximx::{assemble, instr_texts, to_text, AsmOptions, SourceFile};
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

fn asm(name: &str, text: &str) -> openximx::Assembly {
    assemble(&SourceFile::new(name, text), &AsmOptions::default())
        .unwrap_or_else(|e| panic!("{name} does not assemble: {e}\n{text}"))
}

#[test]
fn corpus_round_trips_and_is_canonical() {
    let files = corpus_files();
    assert_eq!(files.len(), 65, "the corpus is 29 simpipe files and 36 OpenCL kernels");
    let mut kernels = 0;
    for path in &files {
        let name = path.display().to_string();
        let src = std::fs::read_to_string(path).unwrap();
        let m = asm(&name, &src).module;
        let text = to_text(&m);
        let back = asm(&format!("{name} (canonical)"), &text).module;
        assert!(m.eq_except_lines(&back), "{name}: assemble(to_text(m)) differs from m\n{text}");
        assert_eq!(to_text(&back), text, "{name}: to_text is not idempotent");
        kernels += m.kernels().len();
    }
    // 35 kernels in the simpipe files, 36 OpenCL kernels.
    assert_eq!(kernels, 71);
}

/// Assembles one instruction's text on its own, with a landing label for
/// a branch, and returns the instruction.
fn reassemble_one(text: &str, branch: bool) -> Instr {
    let landing = if branch { format!("{}:\n    exit\n", text.rsplit(' ').next().unwrap()) } else { String::new() };
    let src = format!(".kernel t\n    {text}\n{landing}");
    asm("one instruction", &src).module.kernels()[0].instrs()[0]
}

#[test]
fn every_listed_instruction_reassembles_alone() {
    let mut checked = 0;
    for path in corpus_files() {
        let src = std::fs::read_to_string(&path).unwrap();
        for k in asm(&path.display().to_string(), &src).module.kernels() {
            let texts = instr_texts(k);
            for (ins, text) in k.instrs().iter().zip(&texts) {
                // Extension units and channels are per-kernel tables, so
                // their indices only mean something inside their kernel.
                let local = matches!(ins.opcode(), Opcode::Xop { .. })
                    || ins.slots().iter().flatten().any(|o| matches!(o, Operand::Chan(_)));
                if local {
                    continue;
                }
                let again = reassemble_one(text, ins.target().is_some());
                // A branch's target is relative to its kernel: compare the
                // other fields.
                let same = match ins.target() {
                    Some(_) => again.opcode() == ins.opcode() && again.guard() == ins.guard(),
                    None => again == *ins,
                };
                assert!(same, "{}: `{text}` does not reassemble to the same instruction", path.display());
                checked += 1;
            }
        }
    }
    assert!(checked > 2000, "only {checked} instructions checked");
}
