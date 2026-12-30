// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Spec appendix C, the diagnostics catalogue, generated from
//! `diag::catalogue`: the code blocks, then one entry per code with its
//! severity, stage, explanation, fix and example, then the retired codes.

use super::GENERATED_NOTE;
use crate::diag::catalogue::{entries, Example};
use crate::diag::codes::RETIRED;
use crate::diag::CodeInfo;
use std::fmt::Write as _;

/// The code blocks: prefix, name.
const BLOCKS: &[(&str, &str)] = &[
    ("E0", "internal"),
    ("E1", "file structure and lexical errors"),
    ("E2", "operands and immediates"),
    ("E3", "modifiers"),
    ("E4", "labels and control flow"),
    ("E5", "kernel resources and directives"),
    ("E6", "versions, models and launch checks (progress, mode exceptions, ballot width, barrier counts, cooperative launches, resources)"),
    ("E7", "programs, roles, channels"),
    ("E8", "the binary form: decoding (E801-E816) and encoding (E817)"),
    ("E9", "run-time errors"),
    ("W1", "certain problems (front-end and linter warnings)"),
    ("X3", "mode-portability notes"),
    ("N2", "style notes (strict lint)"),
];

/// The appendix.
pub(super) fn appendix() -> String {
    let mut out = String::from(GENERATED_NOTE);
    out.push_str(
        "\n# Appendix C. Diagnostics\n\n**Generated** from `src/diag/codes.rs` and `src/diag/catalogue/` by `cargo \
         run --bin gen-spec`. Every code an OpenXIMX tool or implementation reports, with its severity, the stage \
         that reports it, what it means, how to fix it, and an example. A code keeps its meaning in every later \
         version (R16.5, `ver-stable-codes`); message texts are not normative. The letter gives the severity: E \
         error, W warning, X and N note.\n\n",
    );
    out.push_str("| Block | Area | Codes |\n|---|---|---|\n");
    for (prefix, area) in BLOCKS {
        let codes: Vec<String> = entries()
            .filter(|e| e.code.as_str().starts_with(prefix))
            .map(|e| format!("[{}](#{})", e.code, anchor(e)))
            .collect();
        let _ = writeln!(out, "| {prefix}xx | {area} | {} |", codes.join(" "));
    }
    let mut block = "";
    for e in entries() {
        let prefix = &e.code.as_str()[..2];
        if prefix != block {
            block = prefix;
            let area = BLOCKS.iter().find(|(p, _)| *p == prefix).map_or("", |(_, a)| *a);
            let _ = writeln!(out, "\n## {prefix}xx: {area}");
        }
        entry(&mut out, e);
    }
    out.push_str("\n## Retired codes\n\n");
    for (code, why) in RETIRED {
        let _ = writeln!(out, "- **{code}**: {why}.");
    }
    out
}

/// The heading anchor of an entry, as GitHub derives it from
/// `E204 — Bad immediate`.
fn anchor(e: &CodeInfo) -> String {
    format!("{} — {}", e.code, e.title())
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            'a'..='z' | '0'..='9' | '-' | '_' => Some(c),
            ' ' => Some('-'),
            _ => None,
        })
        .collect()
}

fn entry(out: &mut String, e: &CodeInfo) {
    let _ = writeln!(
        out,
        "\n### {} — {}\n\nSeverity: {}. Stage: {}.\n\n{}\n\n**Fix:** {}.",
        e.code,
        e.title(),
        e.code.severity().name(),
        e.stage.name(),
        e.explanation,
        e.help
    );
    match e.example {
        Some(Example::Source { bad, good, when }) => {
            let when = when.map_or(String::new(), |w| format!(" ({w})"));
            let _ = writeln!(out, "\nExample{when}:\n\n```ximx\n{bad}```\n\nFixed:\n\n```ximx\n{good}```");
        }
        Some(Example::Described(text)) => {
            let _ = writeln!(out, "\nExample: {text}.");
        }
        None => {}
    }
}
