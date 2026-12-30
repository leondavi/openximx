// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The `analyze-1` report: its content on hand kernels, and its shape
//! against the committed schema `conformance/schema/analyze-1.json`.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]

mod support;

use openximx::analysis::{Analysis, Report};
use openximx::ir::Version;
use openximx::lint::portability::{portability, PortabilityContext};
use serde_json::Value;
use support::asm::kernel;
use support::schema::validate;

const IF_ELSE: &str = "
    .kernel if_else
    .model simt, its
    mov r0, %lane
    and r1, r0, 1
    cmp.eq.u32 p0, r1, 0
    @p0 bra EVEN
    add r2, r0, 100
    bra JOIN
EVEN:
    add r2, r0, 200
    sgreduce.add.u32 r4, r2
JOIN:
    mov r3, r2
    exit
";

const SPIN: &str = "
    .kernel spin
    ld.arg r0, [0]
LOCK:
    atom.global.cas.b32 r2, [r0], 0, 1
    cmp.ne.u32 p0, r2, 0
    @p0 bra LOCK
    atom.global.exch.b32 r4, [r0], 0
    exit
";

fn report(srcs: &[&str]) -> Value {
    let mut report = Report::new("hand.ximx", Version { major: 0, minor: 1 });
    for src in srcs {
        let k = kernel(src);
        let a = Analysis::new(&k);
        let notes = portability(&k, &a, &PortabilityContext::for_kernel(&k));
        report.add_kernel(&k, &a, &notes);
    }
    serde_json::from_str(&report.to_json()).expect("the report is JSON")
}

#[test]
fn report_content() {
    let r = report(&[IF_ELSE, SPIN]);
    assert_eq!(r["format"], 1);
    assert_eq!(r["isa"], "0.1");
    let k = &r["kernels"][0];
    assert_eq!(k["name"], "if_else");
    assert_eq!(k["models"], serde_json::json!(["simt", "its"]));
    assert_eq!(k["instrs"], 10);
    assert_eq!(k["regs"], 5);
    let b = &k["branches"][0];
    assert_eq!(b["pc"], 3);
    assert_eq!(b["line"], 7);
    assert_eq!(b["target"], "EVEN");
    assert_eq!(b["target_pc"], 6);
    assert_eq!(b["reconv_pc"], 8);
    assert_eq!(b["reconv_label"], "JOIN");
    assert_eq!(b["reconv_line"], 14);
    assert_eq!(b["uniform"], false);
    assert_eq!(b["back_edge"], false);
    assert_eq!(b["loop_depth"], 0);
    assert_eq!(b["path_len"], serde_json::json!([2, 2]));
    assert_eq!(b["contains"]["collective"], true);
    assert_eq!(b["contains"]["barrier"], false);
    assert_eq!(b["spin_loop"], false);
    assert_eq!(k["uniform"][8], false, "r2 is varying at the join");
    assert_eq!(k["divergent_region"][7], true);
    assert_eq!(k["findings"], serde_json::json!(["X301@12"]));
    let s = &r["kernels"][1];
    assert_eq!(s["models"], serde_json::json!([]));
    let b = &s["branches"][0];
    assert_eq!(
        (b["back_edge"].clone(), b["loop_depth"].clone(), b["spin_loop"].clone()),
        (true.into(), 1.into(), true.into())
    );
    assert_eq!(s["findings"], serde_json::json!(["X302@7"]));
}

#[test]
fn report_matches_the_schema() {
    let schema: Value = serde_json::from_str(include_str!("../conformance/schema/analyze-1.json")).unwrap();
    let r = report(&[IF_ELSE, SPIN]);
    validate(&schema, &schema, &r, "$");
    let empty = report(&[]);
    validate(&schema, &schema, &empty, "$");
}
