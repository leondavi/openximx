// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The major opcode map (spec chapter 8 §8.3.1), generated from the
//! encoding columns of the tables: one row per assigned opcode, one per run
//! of reserved opcodes (with the note of what a run is held for), and the
//! extension range.

use super::super::encoding::{OpcAssign, RESERVED_NOTES, XOP_BASE};
use super::super::{entries, InstrInfo};
use super::{entry_anchor, page_file, RenderError, GENERATED_NOTE};
use crate::ir::opcode::InstrClass;
use std::fmt::Write as _;

/// The number of standard major opcodes, 0x00 to 0x7F.
const STANDARD: usize = XOP_BASE as usize;

/// The class's name in the opcode map.
const fn class_name(class: InstrClass) -> &'static str {
    match class {
        InstrClass::Alu => "ALU",
        InstrClass::Sfu => "SFU",
        InstrClass::Memory => "memory",
        InstrClass::Control => "control",
        InstrClass::Sync => "sync",
        InstrClass::WgTangled => "WG tangled",
        InstrClass::SgTangled => "SG tangled",
        InstrClass::Channel => "channel",
        InstrClass::Extension => "extension unit",
    }
}

/// An opcode or a range of opcodes, as the map writes it.
fn opc_range(first: usize, last: usize) -> String {
    if first == last {
        format!("0x{first:02X}")
    } else {
        format!("0x{first:02X}-0x{last:02X}")
    }
}

/// The row of an entry that has an opcode of its own.
fn row(out: &mut String, opc: &str, e: &InstrInfo, class: InstrClass, sub: &str) {
    let unit = e.forms.first().map_or(String::new(), |f| f.unit.name().to_lowercase());
    let _ = writeln!(out, "| {opc} | `{}` | {} | {unit} | {sub} |", e.name, class_name(class));
}

/// The map as a Markdown table, ending in a newline.
pub(super) fn table() -> Result<String, RenderError> {
    let mut fixed: [Option<&'static InstrInfo>; STANDARD] = [None; STANDARD];
    let mut held: [Option<&'static InstrInfo>; STANDARD] = [None; STANDARD];
    let mut extension = None;
    for e in entries() {
        let enc = e.encoding.ok_or(RenderError::Incomplete { name: e.name, what: "encoding" })?;
        match enc.opc {
            OpcAssign::Fixed(o) => fixed[usize::from(o) % STANDARD] = Some(e),
            OpcAssign::Held(o) => held[usize::from(o) % STANDARD] = Some(e),
            OpcAssign::Extension => extension = Some((e, enc)),
        }
    }
    let mut out =
        String::from("| OPC | Mnemonic | Class | Unit (informative) | SUB layout (§8.3.2) |\n|---|---|---|---|---|\n");
    out.push_str("| 0x00 | — | illegal | — | — |\n");
    let mut i = 1;
    while i < STANDARD {
        if let Some(e) = fixed[i] {
            let enc = e.encoding.ok_or(RenderError::Incomplete { name: e.name, what: "encoding" })?;
            row(&mut out, &opc_range(i, i), e, enc.class, enc.sub.name());
            i += 1;
        } else if held[i].is_some() {
            let first = i;
            let mut names = Vec::new();
            while let Some(e) = held.get(i).copied().flatten() {
                names.push(format!("`{}`", e.name));
                i += 1;
            }
            let _ = writeln!(
                out,
                "| {} | — | reserved in container 1.0 (planned: {}, in this order; §8.8.8) | — | — |",
                opc_range(first, i - 1),
                names.join(", ")
            );
        } else if let Some(&(lo, hi, note)) = RESERVED_NOTES.iter().find(|(lo, _, _)| usize::from(*lo) == i) {
            let _ = writeln!(out, "| {} | — | {note} | — | — |", opc_range(usize::from(lo), usize::from(hi)));
            i = usize::from(hi) + 1;
        } else {
            let first = i;
            let starts_note = |k: usize| RESERVED_NOTES.iter().any(|(lo, _, _)| usize::from(*lo) == k);
            while i < STANDARD && fixed[i].is_none() && held[i].is_none() && (i == first || !starts_note(i)) {
                i += 1;
            }
            let _ = writeln!(out, "| {} | — | reserved | — | — |", opc_range(first, i - 1));
        }
    }
    if let Some((e, enc)) = extension {
        row(&mut out, "0x80-0xFF", e, enc.class, enc.sub.name());
    }
    Ok(out)
}

/// The opcode-map page of chapter 9: the same table, with links to the
/// entries.
pub(super) fn page(table: &str) -> String {
    let mut out = String::from(GENERATED_NOTE);
    out.push_str(
        "\n# Opcode map\n\nThe major opcode (OPC, bits [7:0] of word 0) of every instruction, identical to chapter 8 \
         §8.3.1, where it is normative. The unit column is informative: it is the unit of the instruction's primary \
         form (`ld.arg`, the `arg` space of `ld`, issues to the ALU). Reserved and illegal opcodes are rejected with \
         E810 (R8.6).\n\n",
    );
    out.push_str(table);
    out.push_str("\nEntries:");
    for e in entries() {
        let file = page_file(e.section);
        let _ = write!(out, " [`{}`]({file}.md#{})", e.name, entry_anchor(e));
    }
    out.push('\n');
    out
}
