// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Records the older spellings of spec appendix D that a source uses, as
//! the front end reads them, into the source map: the style note N201 and
//! the formatter's primary option read the records, so neither re-reads
//! the text. Each record's span covers exactly the text its primary
//! spelling replaces. The spellings themselves are listed in [`crate::tables::spelling`],
//! [`crate::tables::sreg`] and [`crate::tables::directive`].

use super::lexer::Piece;
use crate::span::{OlderSpelling, Span};
use crate::tables::{directive, spelling, sreg};

fn record(out: &mut Vec<OlderSpelling>, span: Span, line: u32, older: &str, primary: &str) {
    out.push(OlderSpelling { span, line, older: older.to_string(), primary: primary.to_string() });
}

/// The span of `len` bytes from byte `from` of `piece`.
fn part(piece: Piece<'_>, from: usize, len: usize) -> Span {
    let start = piece.span.start().saturating_add(u32::try_from(from).unwrap_or(u32::MAX));
    Span::new(start, start.saturating_add(u32::try_from(len).unwrap_or(u32::MAX)))
}

/// The older spellings in a written mnemonic with its modifiers: the
/// instruction name (`setp`, `bar.sync`) and older modifiers (`.shared`,
/// `.cta`). Not for `xop`, whose modifiers name a unit.
pub(crate) fn in_mnemonic(mn: Piece<'_>, line: u32, out: &mut Vec<OlderSpelling>) {
    let name = spelling::older_mnemonic(mn.text);
    if let Some((older, primary)) = name {
        record(out, part(mn, 0, older.len()), line, older, primary);
    }
    // An older name with a modifier (`ld.param`) already covers it.
    let skip = if name.is_some_and(|(o, _)| o.contains('.')) { 2 } else { 1 };
    let mut at = 0;
    for (i, word) in mn.text.split('.').enumerate() {
        if i >= skip {
            let lower = word.to_ascii_lowercase();
            if let Some((older, primary)) = spelling::OLDER_MODIFIERS.iter().find(|(o, _)| *o == lower) {
                record(out, part(mn, at, word.len()), line, older, primary);
            }
        }
        at += word.len() + 1;
    }
}

/// The older spelling of a whole operand: a special register (`%tid.x`)
/// or a register (`%r5`).
pub(crate) fn in_operand(op: Piece<'_>, line: u32, out: &mut Vec<OlderSpelling>) {
    let Some(name) = op.text.strip_prefix('%') else { return };
    if let Some(digits) = name.strip_prefix('r') {
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            record(out, op.span, line, op.text, &op.text[1..]);
            return;
        }
    }
    let base = name.split('.').next().unwrap_or(name);
    if let Some((older, primary)) = sreg::OLDER_NAMES.iter().find(|(o, _)| *o == base) {
        record(out, part(op, 0, base.len() + 1), line, &format!("%{older}"), &format!("%{primary}"));
    }
}

/// The older name of a directive (`.regs`), given its word with the dot.
pub(crate) fn in_directive(word: Piece<'_>, line: u32, out: &mut Vec<OlderSpelling>) {
    let name = &word.text[1..];
    let primary = directive::primary_name(name);
    if primary != name {
        record(out, word.span, line, word.text, &format!(".{primary}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spellings(f: fn(Piece<'_>, u32, &mut Vec<OlderSpelling>), text: &str) -> Vec<(u32, u32, String, String)> {
        let mut out = Vec::new();
        f(Piece::new(text, 10), 1, &mut out);
        out.into_iter().map(|o| (o.span.start(), o.span.end(), o.older, o.primary)).collect()
    }

    #[test]
    fn mnemonics_and_modifiers() {
        assert_eq!(spellings(in_mnemonic, "setp.eq.u32"), [(10, 14, "setp".into(), "cmp".into())]);
        assert_eq!(spellings(in_mnemonic, "ld.param.u32"), [(10, 18, "ld.param".into(), "ld.arg".into())]);
        assert_eq!(
            spellings(in_mnemonic, "shfl.bfly.b32"),
            [(10, 14, "shfl".into(), "sgshuffle".into()), (15, 19, "bfly".into(), "xor".into())]
        );
        assert_eq!(spellings(in_mnemonic, "ld.shared.u32"), [(13, 19, "shared".into(), "local".into())]);
        assert!(spellings(in_mnemonic, "ld.global.u32").is_empty());
    }

    #[test]
    fn operands_and_directives() {
        assert_eq!(spellings(in_operand, "%tid.x"), [(10, 14, "%tid".into(), "%lid".into())]);
        assert_eq!(spellings(in_operand, "%r5"), [(10, 13, "%r5".into(), "r5".into())]);
        assert!(spellings(in_operand, "%rlid").is_empty());
        assert!(spellings(in_operand, "%lid.x").is_empty());
        assert_eq!(spellings(in_directive, ".regs"), [(10, 15, ".regs".into(), ".reg".into())]);
    }
}
