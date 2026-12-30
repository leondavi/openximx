// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The `.ximx` lexer: one source line into pieces with byte spans (spec
//! section 7.4, step 1).
//!
//! The text form is line-oriented, so the lexer works on one line at a
//! time and never allocates more than the vector of pieces it returns. A
//! [`Piece`] is a slice of the line together with its byte span in the
//! whole file, so every later diagnostic points at the exact text it is
//! about. There is exactly one operand splitter, [`split_operands`], used
//! by the parser and by everything that reports on operands, so the two
//! can never disagree on where an operand starts.

use crate::span::Span;

/// A slice of a source line and its byte span in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Piece<'a> {
    /// The text.
    pub(crate) text: &'a str,
    /// Where it is in the file.
    pub(crate) span: Span,
}

impl<'a> Piece<'a> {
    /// The piece for `text` starting at byte `start` of the file.
    pub(crate) fn new(text: &'a str, start: u32) -> Piece<'a> {
        let end = start.saturating_add(u32::try_from(text.len()).unwrap_or(u32::MAX));
        Piece { text, span: Span::new(start, end) }
    }

    /// The sub-piece `text[from..to]`.
    fn sub(self, from: usize, to: usize) -> Piece<'a> {
        let text = self.text.get(from..to).unwrap_or("");
        Piece::new(text, self.span.start().saturating_add(u32::try_from(from).unwrap_or(u32::MAX)))
    }

    /// The piece without leading and trailing whitespace.
    pub(crate) fn trim(self) -> Piece<'a> {
        let start = self.text.len() - self.text.trim_start().len();
        let end = self.text.trim_end().len().max(start);
        self.sub(start, end)
    }

    /// True if the piece has no text.
    pub(crate) fn is_empty(self) -> bool {
        self.text.is_empty()
    }

    /// The first whitespace-separated word and the trimmed rest.
    pub(crate) fn split_word(self) -> (Piece<'a>, Piece<'a>) {
        let t = self.trim();
        match t.text.find(char::is_whitespace) {
            Some(i) => (t.sub(0, i), t.sub(i, t.text.len()).trim()),
            None => (t, t.sub(t.text.len(), t.text.len())),
        }
    }
}

/// The line without its comment, which runs from `//` or `#` to the end
/// of the line (spec section 7.2, R7.3 item 1).
pub(crate) fn strip_comment(line: Piece<'_>) -> Piece<'_> {
    let slashes = line.text.find("//");
    let hash = line.text.find('#');
    match (slashes, hash) {
        (Some(a), Some(b)) => line.sub(0, a.min(b)),
        (Some(i), None) | (None, Some(i)) => line.sub(0, i),
        (None, None) => line,
    }
}

/// Splits an operand list on the commas that are not inside `[...]` or
/// `{...}`. Each operand is trimmed; an empty operand (`a,,b`, a trailing
/// comma) is kept as an empty piece so that the caller can report it. An
/// empty or blank list gives no operands.
pub(crate) fn split_operands(list: Piece<'_>) -> Vec<Piece<'_>> {
    let list = list.trim();
    if list.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut depth = 0u32;
    let mut start = 0;
    for (i, b) in list.text.bytes().enumerate() {
        match b {
            b'[' | b'{' => depth += 1,
            b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                out.push(list.sub(start, i).trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(list.sub(start, list.text.len()).trim());
    out
}

/// Splits the arguments of a directive on whitespace and commas.
pub(crate) fn words(args: Piece<'_>) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in args.text.char_indices() {
        let sep = c.is_whitespace() || c == ',';
        match (sep, start) {
            (true, Some(s)) => {
                out.push(args.sub(s, i));
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(args.sub(s, args.text.len()));
    }
    out
}

/// A label definition at the start of a line: `NAME:` followed by the rest
/// of the line. Returns the label's text (which the caller checks is an
/// identifier) and the rest, or `None` if the line does not start with a
/// label. A label is a run of identifier characters, `.` or `$` (so that
/// malformed labels such as `L.1:` are reported as labels), then optional
/// spaces and a colon.
pub(crate) fn take_label(line: Piece<'_>) -> Option<(Piece<'_>, Piece<'_>)> {
    let t = line.trim();
    let end = t.text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '$'))?;
    if end == 0 {
        return None;
    }
    let after = &t.text[end..];
    let colon = after.len() - after.trim_start().len();
    after.trim_start().starts_with(':').then(|| (t.sub(0, end), t.sub(end + colon + 1, t.text.len()).trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts<'a>(v: &[Piece<'a>]) -> Vec<&'a str> {
        v.iter().map(|p| p.text).collect()
    }

    #[test]
    fn operands_split_outside_brackets_and_braces() {
        let p = Piece::new("r1, [r2 + 4], {r4, r5}, 7", 10);
        let ops = split_operands(p);
        assert_eq!(texts(&ops), ["r1", "[r2 + 4]", "{r4, r5}", "7"]);
        assert_eq!(ops[1].span, Span::new(14, 22));
        // Commas inside brackets never split, however malformed.
        assert_eq!(texts(&split_operands(Piece::new("r1, [r0,,4]", 0))), ["r1", "[r0,,4]"]);
        assert_eq!(texts(&split_operands(Piece::new("{ , }", 0))), ["{ , }"]);
        assert_eq!(texts(&split_operands(Piece::new("a,,b,", 0))), ["a", "", "b", ""]);
        assert!(split_operands(Piece::new("   ", 0)).is_empty());
        // An unmatched closer does not underflow.
        assert_eq!(texts(&split_operands(Piece::new("], a", 0))), ["]", "a"]);
    }

    #[test]
    fn words_and_labels() {
        let w = words(Piece::new(" buffer,int  float ", 100));
        assert_eq!(texts(&w), ["buffer", "int", "float"]);
        assert_eq!(w[1].span, Span::new(108, 111));
        let (l, rest) = take_label(Piece::new("  LOOP : add r1, r1, 1", 0)).unwrap();
        assert_eq!((l.text, rest.text), ("LOOP", "add r1, r1, 1"));
        assert_eq!(l.span, Span::new(2, 6));
        assert_eq!(take_label(Piece::new("L.1: nop", 0)).map(|(l, _)| l.text), Some("L.1"));
        assert!(take_label(Piece::new("@p0 bra L", 0)).is_none());
        assert!(take_label(Piece::new("ld.global.u32 r1, [r2]", 0)).is_none());
        assert!(take_label(Piece::new("exit", 0)).is_none());
        let (w, rest) = Piece::new("  add.u32   r1, 2 ", 0).split_word();
        assert_eq!((w.text, rest.text), ("add.u32", "r1, 2"));
        assert_eq!(strip_comment(Piece::new("nop // x", 0)).text, "nop ");
        assert_eq!(strip_comment(Piece::new("mov r0, 0x10#20 // y", 0)).text, "mov r0, 0x10");
    }
}
