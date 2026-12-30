// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The `.ximx` formatter: the layout of a source file, never its meaning
//! (DESIGN.md section 3.3). It keeps every comment and lays the file out
//! in the style of the canonical text (spec section 7.5):
//!
//! - `.ximx`, `.kernel`, `.program` and `.end` start at column 0; the other
//!   directives and every instruction are indented by four spaces;
//! - a label stands on its own line at column 0;
//! - an instruction is `guard mnemonic op, op, ...`: one space after the
//!   guard and the mnemonic, `", "` between operands, no spaces inside
//!   `[r1+4]`, `{r4..r7}` or around the commas of `{r4, r5}`, the mnemonic
//!   in lower case, and a trailing comma (W105) dropped;
//! - the trailing comments of consecutive lines line up, at column
//!   column 32 or two spaces after the longest code of the group;
//! - a comment line takes the indentation of the code that follows it;
//! - runs of blank lines shrink to one, and the file ends with one newline.
//!
//! With [`FormatOptions::primary`] it also rewrites the older spellings of
//! appendix D (`setp`, `%tid.x`, `.regs`) to their primary spellings, from
//! the records the front end left in the source map.
//!
//! Safety net: the formatter assembles its input and its output and returns
//! an error instead of text whose module differs from the input's (apart
//! from line numbers), so a formatter bug can never change a kernel. It is
//! idempotent; `tests/format.rs` checks both on the whole corpus.
//!
//! The formatter lays out lines with the front end's lexer
//! (`syntax::lexer`), so it splits comments, labels and operands exactly
//! as the assembler does. Complexity: O(size of the file).

use crate::diag::{codes, Diagnostic};
use crate::emit::INDENT;
use crate::error::Result;
use crate::span::{SourceFile, Span};
use crate::syntax::lexer::{split_operands, strip_comment, take_label, Piece};
use crate::syntax::{assemble, AsmOptions};
use std::fmt::Write as _;

/// The column (0-based) where trailing comments start, unless the code of
/// their group is longer.
pub(crate) const COMMENT_COLUMN: usize = 32;

/// Spaces between code and its trailing comment when the code reaches past
/// [`COMMENT_COLUMN`].
const COMMENT_GAP: usize = 2;

/// Directives that start at column 0.
const TOP_DIRECTIVES: [&str; 4] = ["ximx", "kernel", "program", "end"];

/// Directives whose arguments are a list, written `a, b, c`.
const LIST_DIRECTIVES: [&str; 3] = ["params", "param", "model"];

/// What [`format()`] changes besides layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct FormatOptions {
    /// Rewrite older spellings to the primary ones.
    pub primary: bool,
}

impl FormatOptions {
    /// The options with the rewrite of older spellings on or off.
    #[must_use]
    pub const fn primary(mut self, on: bool) -> FormatOptions {
        self.primary = on;
        self
    }
}

/// Formats `file` (see the module documentation).
///
/// # Errors
///
/// The assembly error if `file` does not assemble; E000 if the formatted
/// text would assemble to a different module (a formatter bug).
///
/// # Examples
///
/// ```
/// use openximx::fmt::{format, FormatOptions};
/// use openximx::SourceFile;
///
/// let f = SourceFile::new("k.ximx", ".kernel k\nL:  ADD.u32 r1 ,r2,3 // inc\n  setp.eq.u32 p0,r1,0\n");
/// let out = format(&f, &FormatOptions::default().primary(true))?;
/// assert_eq!(out, ".kernel k\nL:\n    add.u32 r1, r2, 3           // inc\n    cmp.eq.u32 p0, r1, 0\n");
/// # Ok::<(), openximx::Error>(())
/// ```
pub fn format(file: &SourceFile, options: &FormatOptions) -> Result<String> {
    let before = assemble(file, &AsmOptions::default())?;
    let text = if options.primary { primary_text(file, &before.source_map) } else { file.text().to_string() };
    let out = layout(&text);
    let after = assemble(&SourceFile::new(file.name(), out.as_str()), &AsmOptions::default())?;
    if !before.module.eq_except_lines(&after.module) {
        let msg = "the formatter would change the module (a bug in the formatter; please report it with the file)";
        return Err(Diagnostic::error(codes::E000, msg).into());
    }
    Ok(out)
}

/// The text of `file` with every recorded older spelling replaced by its
/// primary spelling.
fn primary_text(file: &SourceFile, map: &crate::span::SourceMap) -> String {
    let mut edits: Vec<(Span, &str)> = (0..map.kernel_count())
        .filter_map(|k| map.spans(crate::ids::KernelId(u32::try_from(k).unwrap_or(u32::MAX))))
        .flat_map(|s| s.older.iter().map(|o| (o.span, o.primary.as_str())))
        .collect();
    edits.sort_by_key(|(span, _)| span.start());
    let text = file.text();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (span, primary) in edits {
        let r = span.range();
        if r.start < at || text.get(at..r.start).is_none() {
            continue;
        }
        out.push_str(&text[at..r.start]);
        out.push_str(primary);
        at = r.end;
    }
    out.push_str(text.get(at..).unwrap_or(""));
    out
}

/// One output line before comment alignment.
struct Line {
    /// Indentation plus code (may be empty).
    code: String,
    /// The comment, from its `//` or `#`, or empty.
    comment: String,
}

impl Line {
    fn is_blank(&self) -> bool {
        self.code.trim().is_empty() && self.comment.is_empty()
    }

    fn has_trailing_comment(&self) -> bool {
        !self.code.trim().is_empty() && !self.comment.is_empty()
    }
}

/// Lays out `text` line by line, then aligns the comments.
fn layout(text: &str) -> String {
    let raw: Vec<&str> = text.lines().collect();
    // The indentation of each line of code, for the comment lines.
    let indents: Vec<Option<usize>> = raw.iter().map(|l| code_indent(strip_comment(Piece::new(l, 0)).trim())).collect();
    let mut lines: Vec<Line> = Vec::new();
    for (i, &l) in raw.iter().enumerate() {
        let code = strip_comment(Piece::new(l, 0));
        let comment = l[code.text.len()..].trim_end().to_string();
        let body = code.trim();
        if body.is_empty() {
            let indent = if comment.is_empty() {
                0
            } else {
                // Like the next line of code, or the previous one at the end.
                let next = indents[i + 1..].iter().flatten().next();
                next.or_else(|| indents[..i].iter().rev().flatten().next()).copied().unwrap_or(0)
            };
            lines.push(Line { code: " ".repeat(indent), comment });
            continue;
        }
        let mut rest = body;
        while let Some((label, after)) = take_label(rest) {
            lines.push(Line { code: format!("{}:", label.text), comment: String::new() });
            rest = after;
        }
        if rest.is_empty() {
            // The comment of a label-only line stays with its last label.
            if let Some(last) = lines.last_mut() {
                last.comment = comment;
            }
            continue;
        }
        let code = if rest.text.starts_with('.') { directive(rest) } else { format!("{INDENT}{}", instruction(rest)) };
        lines.push(Line { code, comment });
    }
    join(lines)
}

/// The indentation the formatter gives a line of code, or `None` for a
/// line without code.
fn code_indent(body: Piece<'_>) -> Option<usize> {
    if body.is_empty() {
        return None;
    }
    // A line with a label starts with the label, on a line of its own.
    if take_label(body).is_some() {
        return Some(0);
    }
    if let Some(d) = body.text.strip_prefix('.') {
        let name = d.split_whitespace().next().unwrap_or("");
        return Some(if TOP_DIRECTIVES.contains(&name) { 0 } else { INDENT.len() });
    }
    Some(INDENT.len())
}

/// A directive line: the name, one space, and its arguments with blanks
/// collapsed (lists written `a, b`).
fn directive(body: Piece<'_>) -> String {
    let (name, args) = body.split_word();
    let bare = &name.text[1..];
    let indent = if TOP_DIRECTIVES.contains(&bare) { "" } else { INDENT };
    let args: Vec<&str> = if LIST_DIRECTIVES.contains(&bare) {
        args.text.split(|c: char| c == ',' || c.is_whitespace()).filter(|w| !w.is_empty()).collect()
    } else {
        args.text.split_whitespace().collect()
    };
    let sep = if LIST_DIRECTIVES.contains(&bare) { ", " } else { " " };
    if args.is_empty() {
        format!("{indent}{}", name.text)
    } else {
        format!("{indent}{} {}", name.text, args.join(sep))
    }
}

/// An instruction line: the guard, the mnemonic in lower case and the
/// operands with canonical spacing.
fn instruction(body: Piece<'_>) -> String {
    let mut out = String::new();
    let mut rest = body;
    if rest.text.starts_with('@') {
        let (guard, after) = rest.split_word();
        out.push_str(guard.text);
        out.push(' ');
        rest = after;
    }
    let (mn, ops) = rest.split_word();
    out.push_str(&mn.text.to_ascii_lowercase());
    let mut parts: Vec<String> = split_operands(ops).iter().map(|o| operand(o.text)).collect();
    if parts.len() > 1 && parts.last().is_some_and(String::is_empty) {
        parts.pop();
    }
    if !parts.is_empty() {
        out.push(' ');
        out.push_str(&parts.join(", "));
    }
    out
}

/// One operand with canonical spacing.
fn operand(o: &str) -> String {
    let squeeze = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    if o.starts_with('[') {
        return squeeze(o);
    }
    if let Some(inner) = o.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
        let inner = squeeze(inner);
        return if inner.contains("..") { format!("{{{inner}}}") } else { format!("{{{}}}", inner.replace(',', ", ")) };
    }
    o.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Joins the lines: drops blank runs and blanks at both ends, and aligns
/// the trailing comments of each group of consecutive lines.
fn join(lines: Vec<Line>) -> String {
    let mut kept: Vec<Line> = Vec::with_capacity(lines.len());
    for l in lines {
        if l.is_blank() && kept.last().is_none_or(Line::is_blank) {
            continue;
        }
        kept.push(l);
    }
    while kept.last().is_some_and(Line::is_blank) {
        kept.pop();
    }
    let mut out = String::new();
    let mut i = 0;
    while i < kept.len() {
        if !kept[i].has_trailing_comment() {
            out.push_str(format!("{}{}", kept[i].code, kept[i].comment).trim_end());
            out.push('\n');
            i += 1;
            continue;
        }
        let mut j = i;
        while j < kept.len() && kept[j].has_trailing_comment() {
            j += 1;
        }
        let width = kept[i..j].iter().map(|l| l.code.chars().count()).max().unwrap_or(0);
        let column = COMMENT_COLUMN.max(width + COMMENT_GAP);
        for l in &kept[i..j] {
            let pad = column - l.code.chars().count();
            let _ = writeln!(out, "{}{}{}", l.code, " ".repeat(pad), l.comment);
        }
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(text: &str) -> String {
        format(&SourceFile::new("t.ximx", text), &FormatOptions::default()).unwrap()
    }

    #[test]
    fn layout_rules() {
        let src = concat!(
            "\n\n.kernel k\n  .params buffer int\n// c\nL: M:  @!p0  BRA L\n\n\n",
            "   ld.global.v2.u32 { r4 , r5 },[ r0 + 4 ] ,\n  mov r1,1#x\n\n",
        );
        let want = concat!(
            ".kernel k\n    .params buffer, int\n// c\nL:\nM:\n    @!p0 bra L\n\n",
            "    ld.global.v2.u32 {r4, r5}, [r0+4]\n    mov r1, 1                   #x\n",
        );
        assert_eq!(fmt(src), want);
        assert_eq!(fmt(want), want);
    }

    #[test]
    fn primary_spellings() {
        let f = SourceFile::new("t", ".kernel k\n.regs 8\nmov r0, %tid.x\nbar.sync 0\nshfl.bfly.b32 r1, %r0, 1\n");
        let out = format(&f, &FormatOptions::default().primary(true)).unwrap();
        let want = ".kernel k\n    .reg 8\n    mov r0, %lid.x\n    barrier.wait 0\n    sgshuffle.xor.b32 r1, r0, 1\n";
        assert_eq!(out, want);
    }

    #[test]
    fn refuses_what_does_not_assemble() {
        let e = format(&SourceFile::new("t", ".kernel k\nmvo r0, 1\n"), &FormatOptions::default()).unwrap_err();
        assert_eq!(e.first().code(), codes::E103);
    }
}
