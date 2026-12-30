// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! One page of spec chapter 9 per reference section, with one entry per
//! instruction in the fixed order of the template (spec README.md):
//! Syntax, Operands, Types, Modifiers, Encoding, Semantics, Modes, Memory
//! and sync, Exceptions, Unit, Energy, Since, Example.

use super::super::contract::{anchor_file, ContractClass};
use super::super::docs::InstrDoc;
use super::super::encoding::{
    kind_code, CountSource, Encoding, MemClass, OpcAssign, SubLayout, SubValues, RND_CODES, SCOPE_CODES, TY_CODES,
};
use super::super::timing::Timing;
use super::super::{InstrInfo, Kind, KindSet, Section, TypeSuffixes};
use super::{entry_anchor, section_entries, RenderError, GENERATED_NOTE};
use crate::ir::types::{Ty, TySet};
use std::fmt::Write as _;

/// The operand kinds in the order of spec section 6.2.
const KINDS: [Kind; 8] =
    [Kind::Reg, Kind::Pred, Kind::PredNeg, Kind::Sreg, Kind::Imm, Kind::Mem, Kind::Vec, Kind::Chan];

/// The page of `section`, numbered 9.`number`.
pub(super) fn section_page(number: usize, section: Section, timing: &Timing) -> Result<String, RenderError> {
    let mut out = String::from(GENERATED_NOTE);
    let _ = writeln!(out, "\n# 9.{number} {}\n", section.title());
    let names: Vec<String> =
        section_entries(section).map(|e| format!("[`{}`](#{})", e.name, entry_anchor(e))).collect();
    let _ = writeln!(
        out,
        "Instructions: {}. The notation is that of chapter 0 §0.6.3 and the helpers of [the chapter's introduction](README.md#notation).",
        names.join(", ")
    );
    for e in section_entries(section) {
        out.push('\n');
        entry(&mut out, e, timing)?;
    }
    Ok(out)
}

/// One instruction's entry.
fn entry(out: &mut String, e: &InstrInfo, timing: &Timing) -> Result<(), RenderError> {
    let incomplete = |what| RenderError::Incomplete { name: e.name, what };
    let d = e.docs.ok_or_else(|| incomplete("reference data"))?;
    let enc = e.encoding.ok_or_else(|| incomplete("encoding"))?;
    let _ = writeln!(out, "## `{}` — {}\n", e.name, d.title);
    syntax(out, e);
    operands(out, e, d);
    types(out, e, d);
    modifiers(out, d);
    encoding(out, e, d, enc);
    semantics(out, d);
    modes(out, d);
    section(out, "Memory and sync", d.ordering);
    exceptions(out, e, d)?;
    unit(out, e, d, timing)?;
    energy(out, e, d, timing)?;
    since(out, d);
    example(out, d);
    Ok(())
}

/// A section with a one-paragraph body.
fn section(out: &mut String, heading: &str, body: &str) {
    let _ = writeln!(out, "**{heading}**\n\n{}\n", sentence(body));
}

/// `text` with a capital first letter and a final full stop.
fn sentence(text: &str) -> String {
    let mut s: String = text.chars().take(1).flat_map(char::to_uppercase).chain(text.chars().skip(1)).collect();
    if !s.ends_with('.') {
        s.push('.');
    }
    s
}

fn syntax(out: &mut String, e: &InstrInfo) {
    out.push_str("**Syntax**\n\n```text\n");
    for f in e.forms {
        let _ = writeln!(out, "{}", f.syntax);
    }
    out.push_str("```\n\n");
    if e.forms.len() > 1 {
        let others: Vec<String> = e.forms[1..].iter().map(|f| format!("`{}`: {}", f.name, f.summary)).collect();
        let _ = writeln!(out, "{}\n", others.join(" "));
    }
}

/// The kinds of a slot, as letters with their binary kind codes.
fn kinds(set: KindSet) -> String {
    let mut parts: Vec<String> = KINDS
        .iter()
        .filter(|&&k| set.has(k))
        // P and P! share kind code 2; list P! alone when both are allowed.
        .filter(|&&k| !(k == Kind::Pred && set.has(Kind::PredNeg)))
        .map(|&k| match kind_code(k) {
            Some(c) => format!("{} ({c})", kind_letter(k)),
            None => format!("{} (not encodable)", kind_letter(k)),
        })
        .collect();
    if set.allows_none() {
        parts.push("none (0)".into());
    }
    parts.join(", ")
}

const fn kind_letter(k: Kind) -> &'static str {
    match k {
        Kind::Reg => "R",
        Kind::Pred => "P",
        Kind::PredNeg => "P!",
        Kind::Sreg => "S",
        Kind::Imm => "L",
        Kind::Mem => "M",
        Kind::Vec => "V",
        Kind::Chan => "C",
    }
}

const fn slot_name(index: usize) -> &'static str {
    match index {
        0 => "D",
        1 => "S0",
        2 => "S1",
        3 => "S2",
        _ => "S3",
    }
}

fn operands(out: &mut String, e: &InstrInfo, d: &InstrDoc) {
    out.push_str("**Operands**\n\n");
    if d.operands.is_empty() {
        out.push_str("None: every slot is empty (kind 0).\n\n");
        return;
    }
    out.push_str("| Slot | Operand | Role | Kinds (code) | Type |\n|---|---|---|---|---|\n");
    for o in d.operands {
        let i = o.slot.index();
        let _ = writeln!(
            out,
            "| {} | `{}` | {} | {} | {} |",
            slot_name(i),
            o.name,
            o.role,
            kinds(e.signature[i]),
            o.ty.describe()
        );
    }
    out.push('\n');
}

fn type_list(e: &InstrInfo) -> String {
    e.types.iter().map(|t| format!("`{}`", t.name())).collect::<Vec<_>>().join(" ")
}

fn types(out: &mut String, e: &InstrInfo, d: &InstrDoc) {
    let base = match e.type_suffixes {
        _ if !d.types_text.is_empty() => sentence(d.types_text),
        TypeSuffixes::None => format!("No type suffix; the IR type is `{}` (R6.2).", e.default_ty.name()),
        TypeSuffixes::One => {
            format!("`T` is one of {}; without a suffix `{}` (R6.2).", type_list(e), e.default_ty.name())
        }
        TypeSuffixes::Two => format!("Two suffixes, `T` then `T2`, both required; `T` is one of {}.", type_list(e)),
    };
    let note = if d.types_note.is_empty() { String::new() } else { format!(" {}", sentence(d.types_note)) };
    let half = TySet::of(&[Ty::F16, Ty::Bf16, Ty::F16x2, Ty::Bf16x2]);
    let uses_half = e.types.iter().any(|t| half.contains(t)) || e.name == "tmac";
    let cap = if uses_half { " The 16-bit float types need capability `f16` (R16.3, `ver-capabilities`)." } else { "" };
    let _ = writeln!(out, "**Types**\n\n{base}{note}{cap}\n");
}

fn modifiers(out: &mut String, d: &InstrDoc) {
    out.push_str("**Modifiers**\n\n");
    if d.modifiers.is_empty() {
        out.push_str("None.\n\n");
        return;
    }
    out.push_str("| Group | Values | Meaning |\n|---|---|---|\n");
    for m in d.modifiers {
        let _ = writeln!(out, "| {} | {} | {} |", m.name, m.values, m.meaning);
    }
    out.push('\n');
}

/// The values of a SUB field, as `code value` pairs.
fn sub_values(values: SubValues) -> String {
    match values {
        SubValues::Codes(codes) => {
            let list: Vec<String> = codes.iter().map(|(c, v)| format!("{c} {v}")).collect();
            format!("{}; other codes reserved (E812)", list.join(", "))
        }
        SubValues::Type => "a TY code (§8.4.1)".into(),
        SubValues::Any => "0-255".into(),
    }
}

fn sub(layout: SubLayout) -> String {
    if layout.fields().is_empty() {
        return format!("layout `{}`: SUB is 0", layout.name());
    }
    let fields: Vec<String> = layout
        .fields()
        .iter()
        .map(|f| {
            let bits = if f.hi == f.lo { format!("[{}]", f.lo) } else { format!("[{}:{}]", f.hi, f.lo) };
            format!("{bits} {}: {}", f.name, sub_values(f.values))
        })
        .collect();
    format!("layout `{}`: {}; other bits 0 (E816)", layout.name(), fields.join("; "))
}

fn ty_field(e: &InstrInfo) -> String {
    let code = |name: &str| TY_CODES.iter().find(|(_, n)| *n == name).map_or(0, |(c, _)| *c);
    match e.type_suffixes {
        TypeSuffixes::None => "0 (no type suffix, R8.8)".into(),
        TypeSuffixes::One | TypeSuffixes::Two => {
            let list: Vec<String> = e.types.iter().map(|t| format!("{} `{}`", code(t.name()), t.name())).collect();
            let what = if e.type_suffixes == TypeSuffixes::Two { "`T`: " } else { "" };
            format!("{what}{}", list.join(", "))
        }
    }
}

fn encoding(out: &mut String, e: &InstrInfo, d: &InstrDoc, enc: Encoding) {
    let opc = match enc.opc {
        OpcAssign::Fixed(o) => format!("`0x{o:02X}`"),
        OpcAssign::Held(o) => {
            let _ = writeln!(
                out,
                "**Encoding**\n\nNone in container 1.0: OPC `0x{o:02X}` is held for the instruction but reserved, so \
                 a decoder rejects it with E810 and an encoder refuses a module that contains the instruction with \
                 E817 (R8.34, `enc-no-programs`). A later container minor version assigns its fields.\n"
            );
            return;
        }
        OpcAssign::Extension => {
            "`0x80` + the unit's index in the kernel's extension-unit table (0x80-0xFF, §8.3.1)".into()
        }
    };
    let rnd = if enc.rnd {
        let list: Vec<String> = RND_CODES.iter().map(|(c, n)| format!("{c} {n}")).collect();
        format!("the direction: {}; the class decides which are allowed (R8.10)", list.join(", "))
    } else {
        "0 (R8.9)".into()
    };
    let vn = if enc.vn { "0 one register, 1 `.v2`, 2 `.v4`; 3 reserved (R8.12)" } else { "0 (R8.12)" };
    let mem = if enc.mem == MemClass::None {
        "class `none`: 0 (R8.13)".to_string()
    } else {
        let scopes: Vec<String> = SCOPE_CODES.iter().map(|(c, n)| format!("{c} `{n}`")).collect();
        format!("class `{}`: {}; SCOPE {} (R8.13, §8.4.5)", enc.mem.name(), enc.mem.fields(), scopes.join(", "))
    };
    let slots: Vec<String> = e
        .signature
        .iter()
        .enumerate()
        .filter(|(_, k)| !k.is_empty_slot())
        .map(|(i, k)| format!("K_{} ∈ {{{}}}", slot_name(i), kinds(*k)))
        .collect();
    let signature = if slots.is_empty() {
        "every slot kind 0 (E813 otherwise)".to_string()
    } else {
        format!("{}; other slots kind 0 (E813)", slots.join("; "))
    };
    out.push_str("**Encoding**\n\n| Field | Value |\n|---|---|\n");
    let _ = writeln!(out, "| OPC | {opc} |");
    let sub_note = if enc.sub_note.is_empty() { String::new() } else { format!(". {}", sentence(enc.sub_note)) };
    let _ = writeln!(out, "| SUB | {}{sub_note} |", sub(enc.sub));
    let _ = writeln!(out, "| TY | {} |", ty_field(e));
    let _ = writeln!(out, "| RND | {rnd} |");
    let _ = writeln!(out, "| VN | {vn} |");
    let _ = writeln!(out, "| MEM | {mem} |");
    let _ = writeln!(out, "| Operand signature | {signature} |");
    let lit_note = if enc.lit_note.is_empty() { String::new() } else { format!("; {}", enc.lit_note) };
    let _ = writeln!(out, "| LIT | {}{lit_note} |", e.lit_use().describe());
    if enc.count != CountSource::None {
        let _ = writeln!(out, "| Vector counts | {} (§8.5.4) |", enc.count.describe());
    }
    let guard = if matches!(d.class, ContractClass::Barrier | ContractClass::Grid) {
        "cannot be guarded: G = 1 passes stage A and is refused in stage B with E404 (V-17)"
    } else {
        "the guard is G, GN and GP (§8.4.3)"
    };
    let _ = writeln!(out, "| Guard | {guard} |");
    out.push_str("\nThe word layout is chapter 8 §8.2.2.\n\n");
}

fn semantics(out: &mut String, d: &InstrDoc) {
    let _ = writeln!(out, "**Semantics**\n\n```text\n{}\n```\n", d.semantics);
    if !d.semantics_note.is_empty() {
        let _ = writeln!(out, "{}\n", sentence(d.semantics_note));
    }
}

fn modes(out: &mut String, d: &InstrDoc) {
    let _ = write!(out, "**Modes**\n\nContract class **{}**: {}. ", d.class.name(), d.class.promise());
    if d.mode_exceptions.is_empty() {
        out.push_str("Mode exceptions: none.\n\n");
    } else {
        let list: Vec<String> = d.mode_exceptions.iter().map(|x| format!("{}: {}", x.column.name(), x.text)).collect();
        let _ = writeln!(out, "Mode exceptions: {}.\n", list.join("; "));
    }
}

fn exceptions(out: &mut String, e: &InstrInfo, d: &InstrDoc) -> Result<(), RenderError> {
    out.push_str("**Exceptions**\n\n");
    for c in d.cases {
        let file = anchor_file(c.anchor).ok_or(RenderError::UnknownAnchor { name: e.name, anchor: c.anchor })?;
        let _ = writeln!(out, "- [`{}`](../{file}#{}): {}.", c.anchor, c.anchor, c.text);
    }
    out.push_str(
        "- [`app-a-validity`](../appendix-a-undefined.md#app-a-validity): a broken validity rule, with its code.\n\n",
    );
    Ok(())
}

/// The per-preset default latency as a list item, in the file's preset
/// order, or nothing when the data give none.
fn cycles_item(timing: &Timing, cycles: &std::collections::BTreeMap<String, u32>) -> String {
    if cycles.is_empty() {
        return String::new();
    }
    let per: Vec<String> = timing.presets().iter().filter_map(|p| cycles.get(p).map(|c| format!("{p} {c}"))).collect();
    format!("- default latency in cycles: {}\n", per.join(", "))
}

/// A configuration-key list item, or nothing when there are no keys.
fn key_item(keys: &[String]) -> String {
    if keys.is_empty() {
        return String::new();
    }
    let keys: Vec<String> = keys.iter().map(|k| format!("`{k}`")).collect();
    format!("- configuration keys: {}\n", keys.join(", "))
}

fn unit(out: &mut String, e: &InstrInfo, d: &InstrDoc, timing: &Timing) -> Result<(), RenderError> {
    let p =
        timing.pipe(d.pipe).ok_or(RenderError::Incomplete { name: e.name, what: "timing for its pipeline class" })?;
    let first = e.forms.first().map(|f| f.unit);
    let others: Vec<String> = e
        .forms
        .iter()
        .skip(1)
        .filter(|f| Some(f.unit) != first)
        .map(|f| format!("`{}`: {}, with that unit's timing", f.name, f.unit.name()))
        .collect();
    let others = if others.is_empty() { String::new() } else { format!(" ({})", others.join("; ")) };
    let unit = format!("{}{others}", first.map_or("", |u| u.name()));
    let _ = writeln!(
        out,
        "**Unit** (informative)\n\n{unit}, pipeline class `{}`. Under simpipe's presets ({}):\n\n- latency: {}\n{}- \
         issue: {}\n{}",
        d.pipe.key(),
        timing.presets().join(", "),
        p.latency,
        cycles_item(timing, &p.cycles),
        p.issue,
        key_item(&p.keys)
    );
    Ok(())
}

fn energy(out: &mut String, e: &InstrInfo, d: &InstrDoc, timing: &Timing) -> Result<(), RenderError> {
    let x = timing.energy(d.energy).ok_or(RenderError::Incomplete { name: e.name, what: "energy for its class" })?;
    let _ = writeln!(
        out,
        "**Energy** (informative)\n\nEnergy class `{}`. In simpipe's energy table:\n\n- entry: `{}`\n- default: {}\n{}",
        d.energy.key(),
        x.entry,
        x.default,
        key_item(&x.keys)
    );
    Ok(())
}

fn since(out: &mut String, d: &InstrDoc) {
    let cap = d.capability.map_or_else(|| "none".to_string(), |c| format!("`{}` (R16.3)", c.name()));
    let _ = writeln!(out, "**Since**\n\nOpenXIMX {}. Capability: {cap}.\n", d.since);
}

fn example(out: &mut String, d: &InstrDoc) {
    let _ = writeln!(
        out,
        "**Example**\n\nAssembled by `tests/spec_in_sync.rs` in the wrapper of [the introduction](README.md#reading-an-entry).\n\n```ximx\n{}```",
        example_body(d.example)
    );
}

/// The example as written on the page: labels and directives at the left
/// margin, instructions indented by four spaces (the layout of chapter 7
/// §7.6), one per line, ending in a newline.
pub(crate) fn example_body(example: &str) -> String {
    let mut s = String::new();
    for line in example.lines() {
        let flush = line.ends_with(':') || line.starts_with('.');
        let _ = writeln!(s, "{}{line}", if flush { "" } else { "    " });
    }
    s
}
