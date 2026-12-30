// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Tests that every table entry is complete and that its reference and
//! encoding columns agree with its binding data and with the
//! specification: the checks that need the
//! crate-private columns (`tests/spec_in_sync.rs` checks the generated
//! files through the public API).

use super::contract::{anchor_file, ContractClass};
use super::docs::group_name;
use super::encoding::{CountSource, MemClass, OpcAssign, SubLayout};
use super::render::page::example_body;
use super::{entries, Group, InstrInfo, Kind};
use crate::ir::opcode::InstrClass as I;
use crate::{assemble, AsmOptions, SourceFile};
use std::collections::BTreeMap;

/// The anchors of `spec/anchors.txt`, with the file that defines each.
fn anchors() -> BTreeMap<String, String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/spec/anchors.txt")).unwrap();
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .filter_map(|l| l.split_once('\t'))
        .map(|(a, f)| (a.to_string(), f.to_string()))
        .collect()
}

/// Every word of `text` between backticks that looks like an anchor: a
/// known prefix followed by more characters.
fn cited_anchors(text: &str) -> Vec<&str> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .filter(|w| anchor_file(w).is_some() && !w.contains(' ') && w.contains('-'))
        .collect()
}

#[test]
fn every_entry_is_complete() {
    for e in entries() {
        let d = e.docs.unwrap_or_else(|| panic!("{}: no reference data", e.name));
        assert!(e.encoding.is_some(), "{}: no encoding", e.name);
        assert!(!e.types.is_empty(), "{}: no types", e.name);
        assert!(!d.title.is_empty() && !d.semantics.is_empty() && !d.example.is_empty(), "{}", e.name);
        assert!(!d.ordering.is_empty(), "{}: memory and sync effects", e.name);
        assert!(d.semantics.lines().all(|l| l.len() <= 100), "{}: pseudocode lines fit a page", e.name);
    }
}

#[test]
fn operands_match_the_signature_in_text_order() {
    for e in entries() {
        let d = e.docs.unwrap();
        let documented: Vec<_> = d.operands.iter().map(|o| o.slot).collect();
        let used: Vec<_> = e.text_slots().collect();
        assert_eq!(documented, used, "{}: one operand row per used slot, in text order", e.name);
    }
}

#[test]
fn modifiers_match_the_groups() {
    for e in entries() {
        let d = e.docs.unwrap();
        for g in e.groups {
            assert!(d.modifiers.iter().any(|m| m.group == Some(*g)), "{}: no row for group {}", e.name, group_name(*g));
        }
        for m in d.modifiers {
            assert!(m.group.map_or(e.name == "xop", |g| e.groups.contains(&g)), "{}: row {}", e.name, m.name);
        }
    }
}

#[test]
fn encoding_columns_agree_with_the_binding_data() {
    let mut seen = [false; 256];
    for e in entries() {
        let enc = e.encoding.unwrap();
        let has = |g: Group| e.groups.contains(&g);
        assert_eq!(enc.rnd, has(Group::Rounding), "{}: RND", e.name);
        assert_eq!(enc.vn, has(Group::Vector), "{}: VN", e.name);
        assert_eq!(enc.count == CountSource::VecWidth, enc.vn, "{}: VN counts", e.name);
        let vectors = e.signature.iter().any(|k| k.has(Kind::Vec));
        assert_eq!(vectors, enc.count != CountSource::None, "{}: a vector slot needs a count source", e.name);
        let mem = match e.name {
            "ld" => MemClass::Load,
            "st" => MemClass::Store,
            "atom" | "atom.noret" => MemClass::Atomic,
            "fence" => MemClass::Fence,
            "barrier.wait" | "barrier.arrive" => MemClass::Barrier,
            _ => MemClass::None,
        };
        assert_eq!(enc.mem, mem, "{}: MEM class (R8.13)", e.name);
        assert_eq!(has(Group::Scope), enc.mem != MemClass::None, "{}: a scope needs a MEM class", e.name);
        assert_eq!(enc.sub == SubLayout::SrcTy || e.name == "tmac", e.type_suffixes == super::TypeSuffixes::Two);
        match enc.opc {
            OpcAssign::Fixed(o) | OpcAssign::Held(o) => {
                assert!(o > 0 && o < 0x80, "{}: OPC", e.name);
                assert!(!seen[usize::from(o)], "{}: OPC 0x{o:02X} twice", e.name);
                seen[usize::from(o)] = true;
                assert_eq!(matches!(enc.opc, OpcAssign::Held(_)), e.name.starts_with("chan."), "{}", e.name);
            }
            OpcAssign::Extension => assert_eq!(e.name, "xop"),
        }
    }
}

#[test]
fn contract_classes_and_mode_exceptions() {
    for e in entries() {
        let d = e.docs.unwrap();
        let tangled = matches!(d.class, ContractClass::SgTangled | ContractClass::WgTangled | ContractClass::Extension);
        let class = e.encoding.unwrap().class;
        assert_eq!(tangled, matches!(class, I::SgTangled | I::WgTangled | I::Extension), "{}", e.name);
        assert_eq!(d.mode_exceptions.is_empty(), e.name != "tmac", "{}: spec R2.7 lists only tmac", e.name);
    }
}

#[test]
fn every_cited_anchor_exists() {
    let known = anchors();
    for e in entries() {
        let d = e.docs.unwrap();
        let mut cited: Vec<&str> = d.cases.iter().map(|c| c.anchor).collect();
        for text in [d.semantics_note, d.types_note, d.ordering, d.class.promise()] {
            cited.extend(cited_anchors(text));
        }
        cited.extend(d.mode_exceptions.iter().flat_map(|x| cited_anchors(x.text)));
        for a in cited {
            let file = known.get(a).unwrap_or_else(|| panic!("{}: anchor `{a}` is not in spec/anchors.txt", e.name));
            assert_eq!(anchor_file(a), Some(file.as_str()), "{}: `{a}` lives in {file}", e.name);
        }
    }
}

/// `body` assembled as chapter 9's README says.
fn assemble_example(body: &str) -> Result<crate::ir::Module, String> {
    let src = format!(
        ".ximx 0.1\n.program examples\n.role main kernel=example threads=32\n.channel jobs depth=16\n.end\n.kernel \
         example\n{}",
        example_body(body)
    );
    assemble(&SourceFile::new("example.ximx", src.as_str()), &AsmOptions::default())
        .map(|a| a.module)
        .map_err(|e| format!("{e}\n{src}"))
}

#[test]
fn every_example_assembles_and_uses_its_instruction() {
    let mut n = 0;
    for e in entries() {
        let d = e.docs.unwrap();
        let m = assemble_example(d.example).unwrap_or_else(|err| panic!("{}: the example is refused: {err}", e.name));
        let uses = |i: &&InstrInfo| m.kernels()[0].instrs().iter().any(|x| x.opcode().mnemonic() == i.name);
        assert!(uses(&e), "{}: the example does not use the instruction", e.name);
        n += 1;
    }
    assert_eq!(n, 60);
}

/// The helper functions every page may use: chapter 0 §0.6 and the
/// notation table of chapter 9's introduction (`render::index`).
const GLOBAL_HELPERS: &[&str] = &[
    "int", "F", "R", "w32", "ext_T", "sext32", "zext32", "sext", "zext", "bits32", "f32", "fold", "identity", "trunc",
    "isnan", "size", "base", "min", "max", "floor", "sqrt",
];

/// The code of a pseudocode line, without its `#` comment.
fn code_of(line: &str) -> &str {
    line.split(" #").next().unwrap_or(line).trim_end()
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The pseudocode's lint: a line ending in `:` opens a block, so the next
/// non-empty line is indented deeper (this catches a string continuation
/// that ate the indentation); brackets balance, where `[a, b)` is a
/// half-open interval; and every function called is a global helper,
/// assigned in the pseudocode, or named in backticks in the entry's note.
fn lint_pseudocode(name: &str, semantics: &str, note: &str) {
    let lines: Vec<&str> = semantics.lines().filter(|l| !l.trim().is_empty()).collect();
    for pair in lines.windows(2) {
        if code_of(pair[0]).ends_with(':') {
            assert!(indent(pair[1]) > indent(pair[0]), "{name}: the line after `{}` is not indented deeper", pair[0]);
        }
    }
    let mut stack = Vec::new();
    for c in lines.iter().flat_map(|l| code_of(l).chars()) {
        match c {
            '(' | '[' | '{' => stack.push(c),
            ')' => assert!(matches!(stack.pop(), Some('(' | '[')), "{name}: unbalanced `)`"),
            ']' => assert_eq!(stack.pop(), Some('['), "{name}: unbalanced `]`"),
            '}' => assert_eq!(stack.pop(), Some('{'), "{name}: unbalanced `}}`"),
            _ => {}
        }
    }
    assert!(stack.is_empty(), "{name}: unclosed brackets {stack:?}");
    let code: String = lines.iter().map(|l| code_of(l)).collect::<Vec<_>>().join("\n");
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    for (i, _) in code.match_indices('(') {
        let start = code[..i].rfind(|c: char| !is_ident(c)).map_or(0, |p| p + 1);
        let f = &code[start..i];
        if f.is_empty() || f.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            continue;
        }
        let assigned = code.contains(&format!("{f} = "));
        let explained = note.contains(&format!("`{f}`")) || note.contains(&format!("`{f}("));
        assert!(
            GLOBAL_HELPERS.contains(&f) || assigned || explained,
            "{name}: `{f}(` is neither a helper of chapter 9's introduction nor explained in the note"
        );
    }
}

#[test]
fn every_semantics_is_well_formed() {
    for e in entries() {
        let d = e.docs.unwrap();
        lint_pseudocode(e.name, d.semantics, d.semantics_note);
    }
}

#[test]
fn the_pseudocode_lint_catches_a_lost_indentation() {
    let lost = "for each l in P:\n    atomically:\nold = mem_T[addr]";
    assert!(std::panic::catch_unwind(|| lint_pseudocode("x", lost, "")).is_err());
    assert!(std::panic::catch_unwind(|| lint_pseudocode("x", "d = g(a)", "")).is_err());
    lint_pseudocode("x", "for each l in P:\n    d[l] = (src in [0, n) and g(a))", "`g` is ...");
}
