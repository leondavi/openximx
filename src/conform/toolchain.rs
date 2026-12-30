// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The kinds that need only the toolchain, run inside the crate (spec
//! §17.4, R17.1 last paragraph): `static`, `diagnostic` and `refused` at
//! the assemble or check stage.
//!
//! - `static` asserts facts of the normative analyses
//!   ([`crate::analysis`], spec chapter 10): the reconvergence point of a
//!   branch (R10.2: none when the branch is not post-dominated), the
//!   uniformity of an instruction's result, whether a branch is divergent,
//!   and the canonical round trip `assemble(emit(assemble(t))) ==
//!   assemble(t)` up to source lines (R7.4).
//! - `diagnostic` compares the exact multiset of codes, in line order,
//!   that `lint::check` reports (front-end warnings, W1xx, N2xx with
//!   `strict`, and the X3xx portability notes) with the listed codes and
//!   lines.
//! - `refused` at assemble or check compares the front end's first
//!   diagnostic with the expected code, and line when given.

use super::expect::{Check, Place, Refusal, StaticCheck};
use super::kinds::{Failure, Verdict};
use super::target::Stage;
use crate::analysis::{Analysis, CfgView};
use crate::ids::Pc;
use crate::ir::Kernel;
use crate::lint::{check as lint_check, LintOptions};
use crate::{assemble, to_text, AsmOptions, Assembly, SourceFile};

fn fail(tag: &'static str, text: impl Into<String>) -> Verdict {
    Verdict::Fail(Failure::new(tag, text))
}

/// Judges a toolchain-only expectation on `source` (already assembled as
/// `asm`).
pub(crate) fn judge(check: &Check, source: &SourceFile, asm: &Result<Assembly, crate::Error>) -> Verdict {
    match (check, asm) {
        (Check::Refused(r), Err(e)) => refused(r, e),
        (Check::Refused(r), Ok(_)) => fail(
            "wrong-refusal",
            format!("the module assembled, expected a refusal at {} {}", r.stage, r.code.as_deref().unwrap_or("")),
        ),
        (_, Err(e)) => fail("unexpected-outcome", format!("the module does not assemble: {e} ({})", e.first().code())),
        (Check::Static(s), Ok(a)) => static_check(s, a),
        (Check::Diagnostic { codes, lines, strict }, Ok(_)) => diagnostic(codes, lines, *strict, source),
        _ => Verdict::Error("not a toolchain expectation".into()),
    }
}

fn refused(r: &Refusal, e: &crate::Error) -> Verdict {
    let d = e.first();
    let got = format!("refused at assemble ({}, line {}): {e}", d.code(), d.line().unwrap_or(0));
    let stage_ok = matches!(r.stage, Stage::Assemble | Stage::Check);
    let code_ok = r.code.as_deref().is_none_or(|c| c == d.code().as_str());
    let line_ok = r.line.is_none_or(|l| Some(l) == d.line());
    let text_ok = r.message_contains.as_deref().is_none_or(|m| d.message().contains(m));
    if stage_ok && code_ok && line_ok && text_ok {
        Verdict::Pass
    } else {
        let want = format!(
            "{} {}{}",
            r.stage,
            r.code.as_deref().unwrap_or("(any code)"),
            r.line.map(|l| format!(" at line {l}")).unwrap_or_default()
        );
        fail("wrong-refusal", format!("{got}; expected {want}"))
    }
}

/// The PCs of `k` that `place` names, among those `filter` accepts.
fn pcs_at(k: &Kernel, place: &Place, filter: impl Fn(Pc) -> bool) -> Vec<Pc> {
    (0..k.len())
        .map(Pc::from_index)
        .filter(|&pc| match place {
            Place::Line(l) => k.line(pc) == Some(*l),
            Place::Label(name) => k.label_at(pc) == Some(name.as_str()),
        })
        .filter(|&pc| filter(pc))
        .collect()
}

fn show(place: &Place) -> String {
    match place {
        Place::Line(l) => format!("line {l}"),
        Place::Label(n) => format!("label {n}"),
    }
}

fn static_check(s: &StaticCheck, a: &Assembly) -> Verdict {
    let kernels = a.module.kernels();
    let analyses: Vec<Analysis> = kernels.iter().map(Analysis::new).collect();
    // The (kernel, pc) pairs a place names, over every kernel.
    let find = |place: &Place, branch_only: bool| -> Vec<(usize, Pc)> {
        kernels
            .iter()
            .enumerate()
            .flat_map(|(i, k)| {
                pcs_at(k, place, |pc| !branch_only || k.is_cond_branch(pc)).into_iter().map(move |pc| (i, pc))
            })
            .collect()
    };
    for r in &s.reconv {
        let found = find(&r.branch, true);
        let [(k, pc)] = found[..] else {
            return fail(
                "analysis",
                format!("{} holds {} conditional branches; a reconv assertion names one", show(&r.branch), found.len()),
            );
        };
        let got = analyses[k].reconv().reconvergence(pc);
        let kernel = &kernels[k];
        let ok = match (&r.at, got) {
            (None, None) => true,
            (Some(Place::Line(l)), Some(at)) => kernel.line(at) == Some(*l),
            (Some(Place::Label(n)), Some(at)) => kernel.label_at(at) == Some(n.as_str()),
            _ => false,
        };
        if !ok {
            let got_text = got.map_or("none".to_string(), |at| {
                kernel.line(at).map_or_else(|| format!("pc {at} (no source line)"), |l| format!("line {l}"))
            });
            let want = r.at.as_ref().map_or("none".to_string(), show);
            return fail(
                "analysis",
                format!("the branch at {} reconverges at {got_text}, expected {want}", show(&r.branch)),
            );
        }
    }
    for &(line, value) in &s.uniform {
        let found = find(&Place::Line(line), false);
        if found.is_empty() {
            return fail("analysis", format!("no instruction at line {line}"));
        }
        if let Some(&(_, pc)) = found.iter().find(|&&(k, pc)| analyses[k].divergence().is_uniform(pc) != value) {
            return fail(
                "analysis",
                format!("the instruction at line {line} (pc {pc}) is {}uniform", if value { "not " } else { "" }),
            );
        }
    }
    for (place, value) in &s.divergent {
        let found = find(place, true);
        let [(k, pc)] = found[..] else {
            return fail("analysis", format!("{} holds {} conditional branches", show(place), found.len()));
        };
        if analyses[k].divergence().is_divergent_branch(pc) != *value {
            return fail(
                "analysis",
                format!("the branch at {} is {}divergent", show(place), if *value { "not " } else { "" }),
            );
        }
    }
    if s.roundtrip {
        let text = to_text(&a.module);
        match assemble(&SourceFile::new("canonical.ximx", text.as_str()), &AsmOptions::default()) {
            Ok(back) if back.module.eq_except_lines(&a.module) => {}
            Ok(_) => return fail("analysis", "assemble(emit(assemble(t))) differs from assemble(t) (R7.4)"),
            Err(e) => return fail("analysis", format!("the canonical text does not assemble: {e}")),
        }
    }
    Verdict::Pass
}

fn diagnostic(codes: &[String], lines: &[u32], strict: bool, source: &SourceFile) -> Verdict {
    let found = match lint_check(source, &LintOptions::default().strict(strict).portability(true)) {
        Ok(f) => f,
        Err(e) => return fail("unexpected-outcome", format!("the module does not assemble: {e}")),
    };
    let got: Vec<(String, u32)> =
        found.iter().map(|d| (d.code().as_str().to_string(), d.line().unwrap_or(0))).collect();
    let want: Vec<(String, u32)> = codes.iter().cloned().zip(lines.iter().copied()).collect();
    if got == want {
        Verdict::Pass
    } else {
        let list = |v: &[(String, u32)]| v.iter().map(|(c, l)| format!("{c}@{l}")).collect::<Vec<_>>().join(", ");
        fail("expect-mismatch", format!("diagnostics [{}], expected [{}]", list(&got), list(&want)))
    }
}
