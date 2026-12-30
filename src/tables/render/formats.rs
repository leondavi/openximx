// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The two tables of spec chapter 6 that summarise the instruction tables:
//! the format classes of §6.5 (instructions grouped by operand signature
//! and literal-word use) and the type sets of §6.6 (instructions grouped
//! by allowed types and default, with the V-rules that refine them).

use super::super::encoding::{LitUse, OpcAssign};
use super::super::{entries, Kind, KindSet, TypeSuffixes};
use crate::ir::types::{Ty, TySet};
use std::fmt::Write as _;

/// A slot's kinds in the short form of §6.5: `value` for {R, S, L}, then
/// the other kinds, joined by "or", with "or none" when the slot may be
/// empty; `—` for an empty slot.
fn slot(set: KindSet) -> String {
    if set.is_empty_slot() {
        return "—".into();
    }
    let value = set.has(Kind::Reg) && set.has(Kind::Sreg) && set.has(Kind::Imm);
    let mut parts: Vec<&str> = Vec::new();
    if value {
        parts.push("value");
    }
    for (k, letter) in [
        (Kind::Reg, "R"),
        (Kind::Sreg, "S"),
        (Kind::Imm, "L"),
        (Kind::Pred, "P"),
        (Kind::PredNeg, "P!"),
        (Kind::Mem, "M"),
        (Kind::Vec, "V"),
        (Kind::Chan, "C"),
    ] {
        let in_value = value && matches!(k, Kind::Reg | Kind::Sreg | Kind::Imm);
        let shadowed = k == Kind::Pred && set.has(Kind::PredNeg);
        if set.has(k) && !in_value && !shadowed {
            parts.push(letter);
        }
    }
    if set.allows_none() {
        parts.push("none");
    }
    parts.join(" or ")
}

const fn lit_short(lit: LitUse) -> &'static str {
    match lit {
        LitUse::Unused => "unused",
        LitUse::FirstLiteral => "first literal",
        LitUse::MemOffset => "memory offset",
        LitUse::BranchOffset => "branch offset",
        LitUse::VectorCounts => "vector counts",
    }
}

/// The format-class table of §6.5, ending in a newline.
pub(super) fn format_classes() -> String {
    // Rows in order of first appearance, keyed by the rendered columns.
    let mut rows: Vec<(String, Vec<&str>)> = Vec::new();
    for e in entries() {
        let held = e.encoding.is_some_and(|enc| matches!(enc.opc, OpcAssign::Held(_)));
        let lit = if held { "not encodable in container 1.0" } else { lit_short(e.lit_use()) };
        let cols: Vec<String> = e.signature.iter().map(|&k| slot(k)).collect();
        let key = format!("{} | {lit}", cols.join(" | "));
        match rows.iter_mut().find(|(k, _)| *k == key) {
            Some((_, names)) => names.push(e.name),
            None => rows.push((key, vec![e.name])),
        }
    }
    let mut out = String::from(
        "| Instructions | D | S0 | S1 | S2 | S3 | Literal word (chapter 8) |\n|---|---|---|---|---|---|---|\n",
    );
    for (key, names) in rows {
        let names: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
        let _ = writeln!(out, "| {} | {key} |", names.join(", "));
    }
    out
}

/// A type set in words: the 32-bit types first, then the packed and narrow
/// groups by name when they are complete.
fn type_set(types: TySet) -> String {
    let packed = [Ty::F16x2, Ty::Bf16x2];
    let narrow = [Ty::U8, Ty::S8, Ty::U16, Ty::S16, Ty::F16, Ty::Bf16];
    let has_all = |g: &[Ty]| g.iter().all(|&t| types.contains(t));
    let mut parts: Vec<String> = types
        .iter()
        .filter(|t| {
            let in_packed = has_all(&packed) && packed.contains(t);
            let in_narrow = has_all(&narrow) && narrow.contains(t);
            !in_packed && !in_narrow
        })
        .map(|t| format!("`{}`", t.name()))
        .collect();
    if has_all(&packed) {
        parts.push("16-bit packed".into());
    }
    if has_all(&narrow) {
        parts.push("narrow".into());
    }
    parts.join(" ")
}

/// The rules a types note cites (`rule V-2`), in order of first mention.
fn refinements(note: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (i, _) in note.match_indices("V-") {
        let digits: String = note[i + 2..].chars().take_while(char::is_ascii_digit).collect();
        let rule = format!("V-{digits}");
        if !digits.is_empty() && !out.contains(&rule) {
            out.push(rule);
        }
    }
    out
}

/// The type-set table of §6.6, ending in a newline.
pub(super) fn type_sets() -> String {
    let mut rows: Vec<(String, Vec<&str>, Vec<String>)> = Vec::new();
    for e in entries() {
        let default = match e.type_suffixes {
            TypeSuffixes::None => format!("none: no type suffix; the IR type is `{}`", e.default_ty.name()),
            TypeSuffixes::One => format!("`{}`", e.default_ty.name()),
            TypeSuffixes::Two => "none: two types are required".into(),
        };
        let key = format!("{} | {default}", type_set(e.types));
        let rules = e.docs.map(|d| refinements(d.types_note)).unwrap_or_default();
        match rows.iter_mut().find(|(k, _, _)| *k == key) {
            Some((_, names, all)) => {
                names.push(e.name);
                all.extend(rules.into_iter().filter(|r| !all.contains(r)).collect::<Vec<_>>());
            }
            None => rows.push((key, vec![e.name], rules)),
        }
    }
    let mut out = String::from("| Instructions | Allowed types | Default | Refined by |\n|---|---|---|---|\n");
    for (key, names, rules) in rows {
        let names: Vec<String> = names.iter().map(|n| format!("`{n}`")).collect();
        let rules = if rules.is_empty() { "—".to_string() } else { rules.join(", ") };
        let _ = writeln!(out, "| {} | {key} | {rules} |", names.join(", "));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_kind_forms() {
        assert_eq!(slot(KindSet::VALUE), "value");
        assert_eq!(slot(KindSet::VALUE.or(KindSet::NONE)), "value or none");
        assert_eq!(slot(KindSet::R.or(KindSet::V)), "R or V");
        assert_eq!(slot(KindSet::P_NEG), "P!");
        assert_eq!(slot(KindSet::EMPTY), "—");
        assert_eq!(refinements("pairs (rule V-2, E301); V-13 and V-2 again"), ["V-2", "V-13"]);
    }
}
