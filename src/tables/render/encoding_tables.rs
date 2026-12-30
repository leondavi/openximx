// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The code tables of spec chapter 8, generated from the tables the encoder
//! and decoder read: the SUB layouts (§8.3.2), TY (§8.4.1),
//! RND (§8.4.2), the MEM bits, order patterns and classes (§8.4.5), the
//! operand kinds and special-register codes (§8.5.2), the section kinds
//! (§8.8.4), the kernel-table entry (§8.8.5) and the hint keys (§8.8.6).
//!
//! Every code value, bit position, offset, entry size and REQUIRED flag
//! comes from `tables/encoding.rs`, `tables/field_codes.rs` or the
//! container's own constants (`encoding/container.rs`,
//! `encoding/kernel_table.rs`); this module adds only the prose of each row,
//! keyed by an exhaustive match, so a new value fails to build until its row
//! is written.

use super::super::encoding::{kind_code, rnd_code, MemClass, SubLayout, SubValues, RND_CODES, SCOPE_CODES, TY_CODES};
use super::super::field_codes::{
    hint_key_code, mem_order_bits, region_code, sreg_code, MEM_ACQ, MEM_L2, MEM_ORDER_CODES, MEM_REL, MEM_RESERVED,
    MEM_RLX, MEM_SC, MEM_SCOPE, SREG_CODES,
};
use super::super::{entries, Kind};
use crate::encoding::container::SectionKind;
use crate::encoding::kernel_table::at;
use crate::encoding::limits::KERNEL_ENTRY_BYTES;
use crate::ir::hint::{HintKey, Region};
use crate::ir::types::{MemOrder, Rnd, Ty};
use crate::ir::{Dim, Sreg};
use std::fmt::Write as _;

/// The regions this module fills in `spec/08-binary-encoding.md`: (region,
/// text).
pub(super) fn regions() -> Vec<(&'static str, String)> {
    vec![
        ("sub-layouts", sub_layouts()),
        ("ty-codes", ty_codes()),
        ("rnd-codes", rnd_codes()),
        ("mem-bits", mem_bits()),
        ("mem-orders", mem_orders()),
        ("mem-classes", mem_classes()),
        ("operand-kinds", operand_kinds()),
        ("sreg-codes", sreg_codes()),
        ("section-kinds", section_kinds()),
        ("kernel-entry", kernel_entry()),
        ("hint-keys", hint_keys()),
    ]
}

/// A value as a table cell: a spelling in backticks, a description (it
/// holds a space or a backtick) as written.
fn spelled(name: &str) -> String {
    if name.contains(' ') || name.contains('`') {
        name.to_string()
    } else {
        format!("`{name}`")
    }
}

/// `a-b` for a run of codes, `a` for one.
fn run(a: usize, b: usize) -> String {
    if a == b {
        a.to_string()
    } else {
        format!("{a}-{b}")
    }
}

/// The codes of `width` bits that `codes` leaves free, as runs.
fn reserved_runs(codes: &[(u8, &str)], width: u8) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = None;
    for c in 0..=(1usize << width) {
        let free = c < 1 << width && !codes.iter().any(|&(v, _)| usize::from(v) == c);
        match (free, start) {
            (true, None) => start = Some(c),
            (false, Some(s)) => {
                out.push(run(s, c - 1));
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// The prose of a SUB layout's notes column.
const fn sub_note(l: SubLayout) -> &'static str {
    match l {
        SubLayout::SrcTy => {
            "`cvt`: the source type (TY holds the destination). `dot4`: the input type (TY holds the accumulator). \
             Allowed pairs: chapter 6 §6.6 rules V-2 and V-3"
        }
        SubLayout::Cmp => "6-13 need a float TY (V-16)",
        SubLayout::Space => "`st` takes `global` and `local` only (V-6)",
        SubLayout::Atom => "`atom.noret` takes no `exch` and no `cas` (V-14)",
        SubLayout::RedOp => {
            "The codes are ATOM's, so a later version can add `and`, `or` and `xor` at 5-7 without renumbering"
        }
        SubLayout::Tile => "TY holds the accumulator type; allowed pairs: V-3",
        SubLayout::Bar => "with FENCE = 0, MEM is 0; with FENCE = 1, MEM holds only a scope (§8.4.5)",
        SubLayout::Bra => "held for a checked uniformity assertion `bra.uni` (§8.12); `.uni` is not encoded (R8.2a)",
        SubLayout::Zero | SubLayout::Hi | SubLayout::Scan | SubLayout::Vote | SubLayout::Shfl | SubLayout::Xop => "",
    }
}

/// §8.3.2: one row per SUB layout.
fn sub_layouts() -> String {
    let mut out = String::from("| Layout | SUB bits | Values | Notes |\n|---|---|---|---|\n");
    for l in SubLayout::ALL {
        let fields = l.fields();
        let bits = if fields.is_empty() {
            "—".to_string()
        } else {
            let one = |f: &super::super::encoding::SubField| {
                let at = if f.hi == f.lo { f.hi.to_string() } else { format!("{}:{}", f.hi, f.lo) };
                format!("[{at}] {}", f.name)
            };
            fields.iter().map(one).collect::<Vec<_>>().join("; ")
        };
        let values = if fields.is_empty() {
            "SUB is 0".to_string()
        } else {
            let one = |f: &super::super::encoding::SubField| {
                let v = match f.values {
                    SubValues::Codes(codes) => {
                        let mut v =
                            codes.iter().map(|&(c, n)| format!("{c} {}", spelled(n))).collect::<Vec<_>>().join(", ");
                        let free = reserved_runs(codes, f.hi - f.lo + 1);
                        if !free.is_empty() {
                            let _ = write!(v, "; {} reserved", free.join(", "));
                        }
                        v
                    }
                    SubValues::Type => "TY codes (§8.4.1)".to_string(),
                    SubValues::Any => run(0, (1usize << (f.hi - f.lo + 1)) - 1),
                };
                if fields.len() > 1 {
                    format!("{}: {v}", f.name)
                } else {
                    v
                }
            };
            fields.iter().map(one).collect::<Vec<_>>().join("; ")
        };
        let row = format!("| {} | {bits} | {values} | {} |", l.name(), sub_note(l));
        let _ = writeln!(out, "{}", row.replace("|  |", "| |"));
    }
    out
}

/// A note on a type code.
const fn ty_note(t: Ty) -> &'static str {
    match t {
        Ty::B64 => " (only `sgvote.ballot`)",
        _ => "",
    }
}

/// Two-column rows: `left[i]` and `right[i]` side by side, an absent cell
/// written empty.
fn two_columns(head: &str, left: &[String], right: &[String]) -> String {
    let mut out = format!("| {head} | {head} |\n|---|---|---|---|\n");
    for i in 0..left.len().max(right.len()) {
        let cell = |v: &[String]| v.get(i).cloned().unwrap_or_else(|| " |".to_string());
        let _ = writeln!(out, "| {} | {} |", cell(left), cell(right));
    }
    out.replace("|  |", "| |").replace("|  |", "| |")
}

/// §8.4.1: the TY codes in two columns of eight; the reserved run is one
/// cell after the last assigned code.
fn ty_codes() -> String {
    let mut cells: Vec<String> =
        TY_CODES.iter().map(|&(c, n)| format!("{c} | `{n}`{}", Ty::parse(n).map_or("", ty_note))).collect();
    cells.push(format!("{} | reserved", reserved_runs(TY_CODES, 4).join(", ")));
    let (left, right) = cells.split_at(8.min(cells.len()));
    two_columns("Code | Type", left, right)
}

/// The direction of a rounding code.
const fn rnd_direction(r: Rnd) -> &'static str {
    match r {
        Rnd::None => "none: the conversion does not round",
        Rnd::Rz => "RZ, toward zero",
        Rnd::Rn => "RN, to nearest, ties to even",
        Rnd::Rm => "RM, toward −∞",
        Rnd::Rp => "RP, toward +∞",
    }
}

/// §8.4.2: the RND codes.
fn rnd_codes() -> String {
    let mut out = String::from("| Code | Direction |\n|---|---|\n");
    for &r in Rnd::ALL {
        let _ = writeln!(out, "| {} | {} |", rnd_code(r), rnd_direction(r));
    }
    let _ = writeln!(out, "| {} | reserved |", reserved_runs(RND_CODES, 3).join(", "));
    out
}

/// The bits of a MEM mask: `5` or `4:3`.
fn bits(mask: u8) -> String {
    let lo = mask.trailing_zeros();
    let hi = mask.ilog2();
    if lo == hi {
        lo.to_string()
    } else {
        format!("{hi}:{lo}")
    }
}

/// §8.4.5: the bits of MEM.
fn mem_bits() -> String {
    let scopes: Vec<String> = SCOPE_CODES.iter().map(|&(_, n)| format!("`.{n}`")).collect();
    let scope_codes: Vec<String> = SCOPE_CODES.iter().map(|&(c, n)| format!("{c} `{n}`")).collect();
    let rows = [
        (MEM_ACQ, "ACQ", "`.acquire`".to_string(), "acquire ordering".to_string()),
        (MEM_REL, "REL", "`.release`".to_string(), "release ordering".to_string()),
        (
            MEM_L2,
            "L2",
            "`.cg`".to_string(),
            "cache at the L2 only (a hint; it never makes an access strong)".to_string(),
        ),
        (MEM_SCOPE, "SCOPE", scopes.join(" / "), scope_codes.join(", ")),
        (MEM_SC, "SC", "`.sc`".to_string(), "sequentially consistent".to_string()),
        (MEM_RESERVED, "—", "—".to_string(), "reserved, 0 (E812, R8.13)".to_string()),
        (MEM_RLX, "RLX", "`.relaxed`".to_string(), "strong, unordered (chapter 13)".to_string()),
    ];
    let mut out = String::from("| Bit | Name | Text | Meaning |\n|---|---|---|---|\n");
    for (mask, name, text, meaning) in rows {
        let _ = writeln!(out, "| {} | {name} | {text} | {meaning} |", bits(mask));
    }
    out
}

/// §8.4.5: the order bits of each IR memory order.
fn mem_orders() -> String {
    let mut out = String::from("| IR order | ACQ | REL | SC | RLX |\n|---|---|---|---|---|\n");
    for &(pattern, order) in MEM_ORDER_CODES {
        debug_assert_eq!(mem_order_bits(order), pattern);
        let name = match order {
            MemOrder::Weak => "none (a weak access; for atomics: relaxed, see R8.14)",
            o => o.name(),
        };
        let b = |m: u8| u8::from(pattern & m != 0);
        let _ = writeln!(out, "| {name} | {} | {} | {} | {} |", b(MEM_ACQ), b(MEM_REL), b(MEM_SC), b(MEM_RLX));
    }
    out
}

/// The order, SCOPE and L2 cells of a MEM class.
const fn class_cells(c: MemClass) -> [&'static str; 3] {
    const NO: &str = "— (0)";
    const SCOPE: &str = "yes; 0 = `dev`, the default";
    match c {
        MemClass::None => [NO, NO, NO],
        MemClass::Load => ["yes", SCOPE, "yes"],
        MemClass::Store | MemClass::Fence => ["yes", SCOPE, NO],
        MemClass::Atomic => ["yes; all order bits 0 means relaxed", SCOPE, NO],
        MemClass::Barrier => [NO, "yes when SUB.FENCE = 1; else — (0)", NO],
    }
}

/// R8.13: the MEM classes, with the instructions of each from the tables.
fn mem_classes() -> String {
    let mut out =
        String::from("| MEM class | Instructions | Order field | SCOPE field | L2 field |\n|---|---|---|---|---|\n");
    for c in MemClass::ALL {
        let names: Vec<String> =
            entries().filter(|e| e.encoding.is_some_and(|enc| enc.mem == c)).map(|e| format!("`{}`", e.name)).collect();
        let who = if c == MemClass::None { "every instruction not listed below".to_string() } else { names.join(", ") };
        let [o, s, l] = class_cells(c);
        let _ = writeln!(out, "| {} | {who} | {o} | {s} | {l} |", c.name());
    }
    out
}

/// The name, field and text columns of an operand kind (`None`: kind 0).
const fn kind_row(k: Option<Kind>) -> (&'static str, &'static str, &'static str) {
    match k {
        None => ("none", "0", "—"),
        Some(Kind::Reg) => ("register", "0-254: `r0`-`r254`; 255 is E812", "`r5`"),
        Some(Kind::Pred | Kind::PredNeg) => {
            ("predicate", "[2:0] index, [3] negated, [7:4] 0 (E812 otherwise)", "`p1`, `!p1`")
        }
        Some(Kind::Sreg) => ("special register", "a code from the table below; any other code is E812", "`%lane`"),
        Some(Kind::Imm) => (
            "literal",
            "0xFF: the inline literal LIT; 0x00-0xFE: entry 0-254 of the kernel's literal pool (E814 if past the pool)",
            "`42`, `1.5`, `0f7fc00001`",
        ),
        Some(Kind::Mem) => (
            "memory",
            "base register 0-254, or 0xFF for no base register; the offset is LIT (§8.5.3)",
            "`[r2+16]`, `[1024]`",
        ),
        Some(Kind::Vec) => (
            "vector",
            "first register 0-254 (255 is E812); the count comes from §8.5.4",
            "`{r4, r5, r6, r7}`, `{r4..r7}`",
        ),
        Some(Kind::Chan) => ("—", "", "—"),
    }
}

/// §8.5.2: the operand kinds, by the code `kind_code` gives each.
fn operand_kinds() -> String {
    let mut out = String::from("| Kind | Name | Field (8 bits) | Text |\n|---|---|---|---|\n");
    let kinds = [Kind::Reg, Kind::Pred, Kind::Sreg, Kind::Imm, Kind::Mem, Kind::Vec];
    let (n, f, t) = kind_row(None);
    let _ = writeln!(out, "| 0 | {n} | {f} | {t} |");
    for k in kinds {
        let (n, f, t) = kind_row(Some(k));
        let _ = writeln!(out, "| {} | {n} | {f} | {t} |", kind_code(k).unwrap_or(0));
    }
    let used: Vec<u8> = kinds.iter().filter_map(|&k| kind_code(k)).collect();
    if let Some(free) = (1..8u8).find(|c| !used.contains(c)) {
        let _ = writeln!(
            out,
            "| {free} | — | reserved for a resource index (a channel, a token barrier or another per-kernel resource, \
             defined per table entry by a later version); E812 in container 1.0 | — |"
        );
    }
    out
}

/// §8.5.2: the special-register codes, those with a dimension in the left
/// columns and the others, then the held program registers, in the right.
fn sreg_codes() -> String {
    let left: Vec<String> = SREG_CODES
        .iter()
        .filter_map(|&(c, s)| match s {
            Sreg::Lid(Dim::X) | Sreg::WgSize(Dim::X) | Sreg::WgId(Dim::X) | Sreg::Nwg(Dim::X) | Sreg::Gid(Dim::X) => {
                let name = s.to_string();
                let base = name.trim_end_matches(".x");
                Some(format!("0x{c:02X}-0x{:02X} | `{base}.x`, `.y`, `.z`", c + 2))
            }
            _ => None,
        })
        .collect();
    let mut right: Vec<String> = SREG_CODES
        .iter()
        .filter(|&&(_, s)| !matches!(s, Sreg::Lid(_) | Sreg::WgSize(_) | Sreg::WgId(_) | Sreg::Nwg(_) | Sreg::Gid(_)))
        .map(|&(c, s)| format!("0x{c:02X} | `{s}`"))
        .collect();
    let held = [Sreg::Role, Sreg::RoleLid, Sreg::RoleSize];
    debug_assert!(held.iter().all(|&s| sreg_code(s).is_none()));
    let names: Vec<String> = held.iter().map(|s| format!("`{s}`")).collect();
    right.push(format!("0x28-0x2A | reserved in container 1.0 (planned: {}; §8.8.8)", names.join(", ")));
    two_columns("Code | Register", &left, &right)
}

/// The content column of a section kind.
const fn section_content(k: SectionKind) -> &'static str {
    match k {
        SectionKind::Strs => {
            "strings, UTF-8, each terminated by one NUL; byte 0 is NUL, so offset 0 is the empty string"
        }
        SectionKind::Kern => "the kernel table (§8.8.5)",
        SectionKind::Code => "instruction words of every kernel, concatenated; 16-byte aligned",
        SectionKind::Lits => "literal pools, 32-bit values",
        SectionKind::Prms => {
            "parameter kinds: 0 buffer, 1 scalar, 2 int, 3 float; other values E808. The count form `.params N` \
             declares no kinds and has no encoding (chapter 7, table 7.4-B)"
        }
        SectionKind::Xops => "extension-unit names: string offsets into `STRS`",
        SectionKind::Syms => "labels: `{ u32 name, u32 pc }`",
        SectionKind::Line => "source lines: `{ u32 pc, u32 line }`",
        SectionKind::Hint => "placement hints: `{ u32 pc, u16 key, u16 value }` (§8.8.6)",
    }
}

/// §8.8.4: the section kinds, with their REQUIRED flags and entry sizes.
fn section_kinds() -> String {
    let mut out = String::from("| Kind | REQUIRED | Entry size | Content |\n|---|---|---|---|\n");
    for k in SectionKind::ALL {
        let required = match (k.required(), k.mandatory()) {
            (true, true) => "1",
            (true, false) => "1 if present",
            (false, _) => "0",
        };
        let size = if k == SectionKind::Strs { "—".to_string() } else { k.entry_bytes().to_string() };
        let _ = writeln!(out, "| `{}` | {required} | {size} | {} |", k.name(), section_content(k));
    }
    out
}

/// §8.8.5: the fields of a kernel-table entry, at the offsets the reader
/// uses.
fn kernel_entry() -> String {
    let range = |name: &str, first: usize, what: &str| {
        (format!("{first}, {}", first + 4), format!("`{name}_first`, `{name}_count`"), what.to_string())
    };
    let rows = [
        (
            at::NAME.to_string(),
            "`name`".to_string(),
            "offset into `STRS`; a name of chapter 7 (R7.3 item 3); unique in the file".to_string(),
        ),
        (at::FLAGS.to_string(), "`flags`".to_string(), "0 (reserved)".to_string()),
        range("code", at::CODE, "range of instruction words in `CODE` (count ≥ 1)"),
        range("lit", at::LITS, "range in `LITS` (count ≤ 255)"),
        range("sym", at::SYMS, "range in `SYMS`"),
        range("param", at::PRMS, "range in `PRMS`"),
        range("xop", at::XOPS, "range in `XOPS` (count ≤ 128)"),
        range("line", at::LINE, "range in `LINE`"),
        range("hint", at::HINT, "range in `HINT`"),
        (
            at::REGS.to_string(),
            "`regs_used`".to_string(),
            "the `.reg` value, 1-255; 0 = no `.reg` directive (the text form refuses `.reg 0`, chapter 7 §7.5)"
                .to_string(),
        ),
        (
            at::LOCAL.to_string(),
            "`local_bytes`".to_string(),
            "the `.local` value: local (shared) memory per WG, in bytes".to_string(),
        ),
        (at::MODELS.to_string(), "`models`".to_string(), {
            let bits: Vec<String> =
                crate::ir::Model::ALL.iter().enumerate().map(|(i, m)| format!("{i} `{}`", m.name())).collect();
            format!(
                "the `.model` set: bit {}; bits {}-31 reserved, 0; 0 = no `.model`",
                bits.join(", "),
                crate::ir::Model::ALL.len()
            )
        }),
        (
            at::PROGRESS.to_string(),
            "`progress`".to_string(),
            "0 none, 1 `.progress sg`; other values reserved".to_string(),
        ),
        (at::RESERVED.to_string(), "reserved".to_string(), format!("{} bytes, 0", KERNEL_ENTRY_BYTES - at::RESERVED)),
    ];
    let mut out = String::from("| Offset | Field | Meaning |\n|---|---|---|\n");
    for (o, f, m) in rows {
        let _ = writeln!(out, "| {o} | {f} | {m} |");
    }
    out
}

/// §8.8.6: the hint keys and values.
fn hint_keys() -> String {
    let region = hint_key_code(HintKey::Region);
    let mut out = String::from("| Key | Name | pc must name | Values |\n|---|---|---|---|\n");
    let _ = writeln!(out, "| 0 | — | — | reserved |");
    let _ = writeln!(
        out,
        "| {region} | `{}` | a `bra` (a hint on an unguarded `bra` has no effect but is kept, as in text) | {} `thin` \
         (`bra.thin`, `.hint L region=thin`), {} `wide` |",
        HintKey::Region.name(),
        region_code(Region::Thin),
        region_code(Region::Wide)
    );
    let _ = writeln!(out, "| {}-0x7FFF | — | — | reserved for future standard hints |", region + 1);
    let _ = writeln!(
        out,
        "| 0x8000-0xFFFF | — | — | implementation-defined hints; no text spelling in OpenXIMX 0.1 (chapter 7, R7.7) |"
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spot checks of the generated tables against values spec chapter 8
    /// fixes (the whole text is compared by `tests/spec_in_sync.rs`).
    #[test]
    fn tables_carry_the_spec_values() {
        let r: std::collections::BTreeMap<_, _> = regions().into_iter().collect();
        assert!(r["ty-codes"].contains("| 4 | `u8` | 12 | `b64` (only `sgvote.ballot`) |"));
        assert!(r["ty-codes"].contains("| 5 | `s8` | 13-15 | reserved |"));
        assert!(r["sub-layouts"].contains("| CMP | [3:0] comparison |"));
        assert!(r["sub-layouts"].contains("12 `num`, 13 `nan`; 14-15 reserved"));
        assert!(r["mem-bits"]
            .contains("| 4:3 | SCOPE | `.dev` / `.sg` / `.wg` / `.sys` | 0 `dev`, 1 `sg`, 2 `wg`, 3 `sys` |"));
        assert!(r["mem-orders"].contains("| sc | 1 | 1 | 1 | 0 |"));
        assert!(r["mem-classes"].contains("| atomic | `atom`, `atom.noret` |"));
        assert!(r["operand-kinds"].contains("| 6 | vector |"));
        assert!(r["sreg-codes"].contains("| 0x10-0x12 | `%gid.x`, `.y`, `.z` | 0x24 | `%clock` |"));
        assert!(r["section-kinds"].contains("| `LITS` | 1 if present | 4 |"));
        assert!(r["kernel-entry"].contains("| 80 | reserved | 16 bytes, 0 |"));
        assert!(r["hint-keys"].contains("| 1 | `region` |"));
    }
}
