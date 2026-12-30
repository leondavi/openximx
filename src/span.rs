// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Source files, byte spans and the instruction-to-source map.
//!
//! Every diagnostic and every instruction points back into its source by a
//! byte [`Span`]; [`SourceFile`] turns spans into [`LineCol`] positions
//! (DESIGN.md section 3.3; spec section 7.4: "every diagnostic carries a
//! code and a byte span"). [`SourceMap`] records, per kernel and PC, the
//! span of the source line that produced the instruction, so the linter,
//! the renderer and the `analyze` report never re-parse text.
//!
//! Spans are byte offsets into the whole file, not into one line, so they
//! stay valid across lines and are cheap to store (two `u32`s).

use crate::ids::{KernelId, Pc};
use crate::ir::instr::SLOTS;
use std::ops::Range;

/// A half-open byte range `start..end` of a source file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Span {
    start: u32,
    end: u32,
}

impl Span {
    /// The span `start..end`; an `end` below `start` is raised to `start`.
    #[inline]
    #[must_use]
    pub const fn new(start: u32, end: u32) -> Span {
        Span { start, end: if end < start { start } else { end } }
    }

    /// An empty span at `at`, for errors such as "missing operand".
    #[inline]
    #[must_use]
    pub const fn point(at: u32) -> Span {
        Span { start: at, end: at }
    }

    /// The first byte.
    #[inline]
    #[must_use]
    pub const fn start(self) -> u32 {
        self.start
    }

    /// One past the last byte.
    #[inline]
    #[must_use]
    pub const fn end(self) -> u32 {
        self.end
    }

    /// The length in bytes.
    #[inline]
    #[must_use]
    pub const fn len(self) -> u32 {
        self.end - self.start
    }

    /// True for an empty span.
    #[inline]
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.end == self.start
    }

    /// The smallest span covering both.
    #[inline]
    #[must_use]
    pub fn to(self, other: Span) -> Span {
        Span { start: self.start.min(other.start), end: self.end.max(other.end) }
    }

    /// The span as a `usize` range, for slicing the source text.
    #[inline]
    #[must_use]
    pub const fn range(self) -> Range<usize> {
        self.start as usize..self.end as usize
    }
}

/// A position in a source file: 1-based line, and 1-based column counted
/// in characters (not bytes), as editors show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LineCol {
    /// The line, from 1.
    pub line: u32,
    /// The column in characters, from 1.
    pub col: u32,
}

/// The text of one source file, with its name and a line index.
///
/// The line index makes [`SourceFile::line_col`] a binary search instead of
/// a scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFile {
    name: String,
    text: String,
    /// Byte offset of the start of each line; `line_starts[0] == 0`.
    line_starts: Vec<u32>,
}

impl SourceFile {
    /// The largest source the front end accepts: spans are `u32` byte
    /// offsets, so a file must stay below 4 GiB.
    pub const MAX_LEN: usize = u32::MAX as usize;

    /// A source file named `name` (a path, or a label such as `<stdin>`)
    /// with the text `text`.
    ///
    /// Text longer than [`SourceFile::MAX_LEN`] is accepted here; the
    /// assembler reports it as an error instead of truncating spans.
    #[must_use]
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> SourceFile {
        let text = text.into();
        let mut line_starts = vec![0u32];
        line_starts.extend(
            text.bytes()
                .enumerate()
                .filter(|&(_, b)| b == b'\n')
                .map(|(i, _)| u32::try_from(i + 1).unwrap_or(u32::MAX)),
        );
        SourceFile { name: name.into(), text, line_starts }
    }

    /// The file's name, as given to [`SourceFile::new`].
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The whole text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The number of lines (a trailing newline does not start a new one).
    #[must_use]
    pub fn line_count(&self) -> usize {
        let n = self.line_starts.len();
        if n > 1 && self.line_starts[n - 1] as usize == self.text.len() {
            n - 1
        } else {
            n
        }
    }

    /// The text of line `line` (1-based) without its line terminator, or
    /// `None` past the end.
    #[must_use]
    pub fn line(&self, line: u32) -> Option<&str> {
        let i = usize::try_from(line).ok()?.checked_sub(1)?;
        if i >= self.line_count() {
            return None;
        }
        let start = self.line_starts[i] as usize;
        let end = self.line_starts.get(i + 1).map_or(self.text.len(), |&e| e as usize);
        let s = self.text.get(start..end)?;
        let s = s.strip_suffix('\n').unwrap_or(s);
        Some(s.strip_suffix('\r').unwrap_or(s))
    }

    /// The byte offset where line `line` (1-based) starts.
    #[must_use]
    pub fn line_start(&self, line: u32) -> Option<u32> {
        let i = usize::try_from(line).ok()?.checked_sub(1)?;
        self.line_starts.get(i).copied()
    }

    /// The line and column of byte offset `at`. Offsets past the end map to
    /// the end; an offset inside a multi-byte character maps to that
    /// character.
    #[must_use]
    pub fn line_col(&self, at: u32) -> LineCol {
        let at = (at as usize).min(self.text.len());
        let i = self.line_starts.partition_point(|&s| s as usize <= at).saturating_sub(1);
        let start = self.line_starts[i] as usize;
        let col =
            self.text.get(start..).map_or(0, |rest| rest.char_indices().take_while(|&(o, _)| o < at - start).count());
        LineCol { line: u32::try_from(i + 1).unwrap_or(u32::MAX), col: u32::try_from(col + 1).unwrap_or(u32::MAX) }
    }

    /// The 1-based line of byte offset `at`.
    #[must_use]
    pub fn line_of(&self, at: u32) -> u32 {
        let i = self.line_starts.partition_point(|&s| s <= at).saturating_sub(1);
        u32::try_from(i + 1).unwrap_or(u32::MAX)
    }

    /// The text a span covers, or `None` if it is out of range or splits a
    /// character.
    #[must_use]
    pub fn slice(&self, span: Span) -> Option<&str> {
        self.text.get(span.range())
    }
}

/// Where each instruction and label of a module came from.
///
/// Indexed by kernel, then by PC; built by the assembler alongside the
/// module. The linter, the diagnostics renderer and the `analyze` report
/// read it instead of re-parsing text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceMap {
    kernels: Vec<KernelSpans>,
}

/// The spans of one kernel's source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct KernelSpans {
    /// The `.kernel` line through its `.end`.
    pub(crate) whole: Span,
    /// The source statement of each instruction, by PC.
    pub(crate) instrs: Vec<Span>,
    /// The parts of each instruction's statement, by PC.
    pub(crate) parts: Vec<InstrParts>,
    /// Each label definition: its name's span and the PC it names.
    pub(crate) labels: Vec<(Span, Pc)>,
    /// The source line of each label definition, as `labels`.
    pub(crate) label_lines: Vec<u32>,
    /// For each label, as `labels`: whether a `bra` or a `.hint` names it.
    pub(crate) label_used: Vec<bool>,
    /// The PC of the `exit` the front end appended (spec section 7.4, step
    /// 7), which is in no source line of its own.
    pub(crate) implicit_exit: Option<Pc>,
    /// The older spellings the kernel's source uses, in source order.
    pub(crate) older: Vec<OlderSpelling>,
}

/// Where the parts of one instruction statement are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct InstrParts {
    /// The mnemonic with its modifiers (`ld.global.u32`).
    pub(crate) mnemonic: Span,
    /// The guard (`@!p0`), if written.
    pub(crate) guard: Option<Span>,
    /// The text of each operand, by slot D, S0-S3.
    pub(crate) operands: [Option<Span>; SLOTS],
}

/// An older spelling in the source (spec appendix D), with its primary
/// spelling: what style note N201 reports and the formatter's primary
/// option rewrites.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OlderSpelling {
    /// The older text in the source (`setp`, `%tid`, `.regs` without the
    /// dot, `cta`).
    pub(crate) span: Span,
    /// Its 1-based line.
    pub(crate) line: u32,
    /// The older spelling, as appendix D writes it.
    pub(crate) older: String,
    /// The primary spelling that replaces the span's text.
    pub(crate) primary: String,
}

impl SourceMap {
    /// Appends the spans of the next kernel.
    pub(crate) fn push_kernel(&mut self, spans: KernelSpans) {
        self.kernels.push(spans);
    }

    /// The spans of kernel `k`.
    pub(crate) fn spans(&self, k: KernelId) -> Option<&KernelSpans> {
        self.kernels.get(k.index())
    }

    /// The number of kernels covered.
    #[must_use]
    pub fn kernel_count(&self) -> usize {
        self.kernels.len()
    }

    /// The span of kernel `k` from its `.kernel` line to its `.end`.
    #[must_use]
    pub fn kernel(&self, k: KernelId) -> Option<Span> {
        self.kernels.get(k.index()).map(|s| s.whole)
    }

    /// The span of the source statement of instruction `pc` of kernel `k`.
    #[must_use]
    pub fn instr(&self, k: KernelId, pc: Pc) -> Option<Span> {
        self.kernels.get(k.index())?.instrs.get(pc.index()).copied()
    }

    /// The label definitions of kernel `k`: the span of each label's name
    /// and the PC it names, in source order.
    #[must_use]
    pub fn labels(&self, k: KernelId) -> &[(Span, Pc)] {
        self.kernels.get(k.index()).map_or(&[], |s| &s.labels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_columns() {
        let f = SourceFile::new("t.ximx", "ab\n\u{e9}x y\r\nlast");
        assert_eq!(f.line_count(), 3);
        assert_eq!(f.line(1), Some("ab"));
        assert_eq!(f.line(2), Some("\u{e9}x y"));
        assert_eq!(f.line(3), Some("last"));
        assert_eq!(f.line(4), None);
        assert_eq!(f.line(0), None);
        // 'x' follows a two-byte character: byte 5, column 2.
        assert_eq!(f.line_col(5), LineCol { line: 2, col: 2 });
        assert_eq!(f.line_col(0), LineCol { line: 1, col: 1 });
        assert_eq!(f.line_col(1000), LineCol { line: 3, col: 5 });
        assert_eq!(f.line_of(3), 2);
    }

    #[test]
    fn trailing_newline_is_not_a_line() {
        assert_eq!(SourceFile::new("t", "a\nb\n").line_count(), 2);
        assert_eq!(SourceFile::new("t", "").line_count(), 1);
    }

    #[test]
    fn spans() {
        assert!(Span::new(4, 2).is_empty());
        assert_eq!(Span::new(1, 3).to(Span::new(5, 6)), Span::new(1, 6));
        let f = SourceFile::new("t", "mov r1, 2");
        assert_eq!(f.slice(Span::new(4, 6)), Some("r1"));
    }
}
