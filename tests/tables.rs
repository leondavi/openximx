// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The instruction tables against the front end: every form's example
//! assembles to an instruction of its entry with the form's unit, every
//! older spelling of appendix D assembles to the same instruction as its
//! primary spelling, and the reference holds the 62 rows.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]

use openximx::ir::Instr;
use openximx::tables::{self, render, spelling};
use openximx::{assemble, AsmOptions, SourceFile};

/// The first instruction of `text`, assembled with a channel `jobs` and a
/// label `DONE` in scope.
fn first(text: &str) -> Instr {
    let src = format!(
        "{}.kernel k\n    {text}\nDONE:\n    exit\n",
        ".program p\n    .role a kernel=k threads=32\n    .channel jobs depth=16\n.end\n"
    );
    let a = assemble(&SourceFile::new("t.ximx", src.as_str()), &AsmOptions::default())
        .unwrap_or_else(|e| panic!("`{text}` does not assemble: {e}"));
    a.module.kernels()[0].instrs()[0]
}

#[test]
fn every_form_example_assembles_with_its_unit() {
    let mut rows = 0;
    for e in tables::entries() {
        for f in e.forms {
            let ins = first(f.example);
            assert_eq!(ins.opcode().mnemonic(), e.name, "{}: `{}`", f.name, f.example);
            assert_eq!(ins.opcode().unit(), f.unit, "{}: unit", f.name);
            rows += 1;
        }
    }
    assert_eq!(rows, 62);
}

#[test]
fn older_spellings_assemble_like_their_primary_ones() {
    // One instruction per older mnemonic, written both ways.
    let pairs = [
        ("setp.eq.u32 p0, r1, 0", "cmp.eq.u32 p0, r1, 0"),
        ("selp.u32 r1, r2, r3, p0", "sel.u32 r1, r2, r3, p0"),
        ("mad.lo.u32 r1, r2, r3, r4", "mad.u32 r1, r2, r3, r4"),
        ("ld.param.u32 r1, [0]", "ld.arg.u32 r1, [0]"),
        ("bar.sync 1", "barrier.wait 1"),
        ("bar.arrive 1, 64", "barrier.arrive 1, 64"),
        ("bar 1", "barrier.wait 1"),
        ("membar", "fence"),
        ("red.global.add.u32 [r0], 1", "atom.noret.global.add.u32 [r0], 1"),
        ("vote.any p0, p1", "sgvote.any p0, p1"),
        ("shfl.idx.b32 r1, r2, 3", "sgshuffle.idx.b32 r1, r2, 3"),
        ("ex2.f32 r1, r2", "exp2.f32 r1, r2"),
        ("lg2.f32 r1, r2", "log2.f32 r1, r2"),
        ("popc.b32 r1, r2", "popcount.b32 r1, r2"),
        ("brev.b32 r1, r2", "bitrev.b32 r1, r2"),
        ("ret", "exit"),
    ];
    assert_eq!(pairs.len(), spelling::OLDER_MNEMONICS.len());
    for ((older, primary), (o, p)) in pairs.iter().zip(spelling::OLDER_MNEMONICS) {
        let mnemonic = older.split_whitespace().next().unwrap();
        assert_eq!(spelling::older_mnemonic(mnemonic).map(|x| x.0), Some(*o), "{older}");
        assert!(primary.starts_with(p), "{primary} starts with {p}");
        assert_eq!(first(older), first(primary), "{older}");
    }
    for (o, p) in [("ld.shared.u32 r1, [r0]", "ld.local.u32 r1, [r0]"), ("fence.cta", "fence.wg")] {
        assert_eq!(first(o), first(p), "{o}");
    }
}

#[test]
fn reference_json_has_every_part() {
    let r = tables::reference();
    let v: serde_json::Value = serde_json::from_str(&render::reference_json(&r).unwrap()).unwrap();
    let rows: usize =
        v["sections"].as_array().unwrap().iter().map(|s| s["instructions"].as_array().unwrap().len()).sum();
    assert_eq!(rows, 62);
    assert_eq!(v["directives"].as_array().unwrap().len(), 12);
    assert_eq!(v["special_registers"].as_array().unwrap().len(), 13);
    assert!(v["diagnostics"].as_array().unwrap().iter().any(|d| d["code"] == "X301"));
    assert_eq!(v["sections"][5]["instructions"][1]["name"], "ld.arg");
    assert_eq!(v["sections"][5]["instructions"][1]["unit"], "ALU");
}
