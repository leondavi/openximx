// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Renderings of diagnostics: a human one with the source line and a caret
//! under the offending text, a one-line form for editors' problem
//! matchers, and JSON for tools.
//!
//! The human layout follows the convention of the Rust compiler's
//! diagnostics (rustc, <https://github.com/rust-lang/rust>; the idea only,
//! no code is used):
//!
//! ```text
//! error[E103]: unknown instruction `mvo`
//!  --> k.ximx:2:5
//!   |
//! 2 |     mvo r0, 1
//!   |     ^^^ did you mean `mov`?
//!   = help: check the spelling; every instruction is listed in the ISA reference
//! ```
//!
//! Colour is the caller's choice ([`Style::Human`]): a command-line tool
//! enables it for a terminal unless the `NO_COLOR` environment variable is
//! set (<https://no-color.org>). The library never reads the environment.
//!
//! Every rendering reads positions from the diagnostic's byte span through
//! the [`SourceFile`]'s line index; nothing is searched in the text.

use super::{Code, Diagnostic, Severity};
use crate::span::{LineCol, SourceFile, Span};
use serde::Serialize;
use std::fmt::Write as _;

/// How [`render`] prints a diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Style {
    /// A heading, the source line with a caret under the offending text and
    /// its label, then the help line.
    Human {
        /// ANSI colours.
        color: bool,
    },
    /// `file:line:col: severity[CODE]: message (label)`, one line.
    Short,
}

/// Columns a tab advances to when a source line is shown.
const TAB_WIDTH: usize = 4;

/// ANSI style of the location arrows, bars and line numbers (bold blue).
const ANSI_FRAME: &str = "1;34";
/// ANSI style of the message (bold).
const ANSI_BOLD: &str = "1";

/// The ANSI style of a severity: bold red, yellow or cyan.
const fn severity_color(s: Severity) -> &'static str {
    match s {
        Severity::Error => "1;31",
        Severity::Warning => "1;33",
        Severity::Note => "1;36",
    }
}

/// Renders `d`, a diagnostic about `file`, in `style`. Every line ends with
/// a newline.
///
/// # Examples
///
/// ```
/// use openximx::{assemble, AsmOptions, SourceFile};
/// use openximx::diag::{render, Style};
///
/// let f = SourceFile::new("k.ximx", ".kernel k\n    mvo r0, 1\n");
/// let e = assemble(&f, &AsmOptions::default()).unwrap_err();
/// let short = render(e.first(), &f, Style::Short);
/// assert_eq!(short, "k.ximx:2:5: error[E103]: unknown instruction `mvo` (did you mean `mov`?)\n");
/// ```
#[must_use]
pub fn render(d: &Diagnostic, file: &SourceFile, style: Style) -> String {
    match style {
        Style::Short => {
            let at = match d.span() {
                Some(s) => {
                    let LineCol { line, col } = file.line_col(s.start());
                    format!("{}:{line}:{col}", file.name())
                }
                None => file.name().to_string(),
            };
            let label = d.label().map(|l| format!(" ({l})")).unwrap_or_default();
            format!("{at}: {}[{}]: {}{label}\n", d.severity().name(), d.code(), d.message())
        }
        Style::Human { color } => {
            let sev = format!("{}[{}]", d.severity().name(), d.code());
            let mut out = format!(
                "{}{}\n",
                paint(color, severity_color(d.severity()), &sev),
                paint(color, ANSI_BOLD, &format!(": {}", d.message()))
            );
            out.push_str(&render_context(d, file, color));
            out
        }
    }
}

/// The part of the human rendering below the heading: the location, the
/// source line with carets and the label, and the help. A tool that prints
/// its own one-line error message (simpipe's `gpu` command) prints this
/// under it.
#[must_use]
pub fn render_context(d: &Diagnostic, file: &SourceFile, color: bool) -> String {
    let frame = |s: &str| paint(color, ANSI_FRAME, s);
    let mut out = String::new();
    let located = d.span().and_then(|s| {
        let line = file.line_of(s.start());
        file.line(line).map(|text| (s, line, text))
    });
    let Some((span, line, text)) = located else {
        let _ = writeln!(out, " {} {}", frame("-->"), file.name());
        if let Some(h) = d.help() {
            let _ = writeln!(out, " {} help: {h}", frame("="));
        }
        return out;
    };
    let col = file.line_col(span.start()).col;
    let num = line.to_string();
    let pad = " ".repeat(num.len());
    let _ = writeln!(out, "{pad}{} {}:{line}:{col}", frame("-->"), file.name());
    let _ = writeln!(out, "{pad} {}", frame("|"));
    let _ = writeln!(out, "{} {} {}", frame(&num), frame("|"), text.replace('\t', &" ".repeat(TAB_WIDTH)).trim_end());
    // Display columns: a tab before the span counts TAB_WIDTH.
    let lead: usize = text.chars().take(col as usize - 1).map(|c| if c == '\t' { TAB_WIDTH } else { 1 }).sum();
    // The carets cover the span, cut at the end of its first line.
    let line_end =
        file.line_start(line).map_or(span.end(), |s| s.saturating_add(u32::try_from(text.len()).unwrap_or(u32::MAX)));
    let covered = file.slice(Span::new(span.start(), span.end().min(line_end))).unwrap_or("");
    let carets = "^".repeat(covered.chars().count().max(1));
    let label = d.label().map(|l| format!(" {l}")).unwrap_or_default();
    let marks = paint(color, severity_color(d.severity()), &format!("{carets}{label}"));
    let _ = writeln!(out, "{pad} {} {}{marks}", frame("|"), " ".repeat(lead));
    if let Some(h) = d.help() {
        let _ = writeln!(out, "{pad} {} help: {h}", frame("="));
    }
    out
}

fn paint(color: bool, ansi: &str, s: &str) -> String {
    if color {
        format!("\x1b[{ansi}m{s}\x1b[0m")
    } else {
        s.to_string()
    }
}

/// One diagnostic in the JSON rendering.
#[derive(Serialize)]
struct JsonDiag<'a> {
    file: &'a str,
    code: Code,
    severity: &'static str,
    message: &'a str,
    line: Option<u32>,
    col: Option<u32>,
    start: Option<u32>,
    end: Option<u32>,
    label: Option<&'a str>,
    help: Option<&'a str>,
}

/// The diagnostics about `file` as a JSON array: one object per diagnostic
/// with `file`, `code`, `severity`, `message`, `line` and `col` (1-based,
/// columns in characters), `start` and `end` (byte offsets of the span),
/// `label` and `help`; absent values are `null`.
///
/// # Examples
///
/// ```
/// use openximx::{assemble, AsmOptions, SourceFile};
///
/// let f = SourceFile::new("k.ximx", ".kernel k\n    mvo r0, 1\n");
/// let e = assemble(&f, &AsmOptions::default()).unwrap_err();
/// let json = openximx::diag::render_json(e.diags(), &f);
/// assert!(json.starts_with(r#"[{"file":"k.ximx","code":"E103","severity":"error""#));
/// ```
#[must_use]
pub fn render_json(diags: &[Diagnostic], file: &SourceFile) -> String {
    let rows: Vec<JsonDiag<'_>> = diags
        .iter()
        .map(|d| {
            let at = d.span().map(|s| file.line_col(s.start()));
            JsonDiag {
                file: file.name(),
                code: d.code(),
                severity: d.severity().name(),
                message: d.message(),
                line: at.map(|p| p.line),
                col: at.map(|p| p.col),
                start: d.span().map(Span::start),
                end: d.span().map(Span::end),
                label: d.label(),
                help: d.help(),
            }
        })
        .collect();
    // Serializing strings and integers into a String cannot fail.
    serde_json::to_string(&rows).unwrap_or_else(|_| "[]".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::codes;

    fn file() -> SourceFile {
        SourceFile::new("t.ximx", ".kernel k\n\tmvo r0, 1\n")
    }

    #[test]
    fn human_rendering_with_tabs_and_label() {
        let d = Diagnostic::error(codes::E103, "unknown instruction `mvo`")
            .at(Span::new(11, 14), 2)
            .with_label("did you mean `mov`?");
        let r = render(&d, &file(), Style::Human { color: false });
        let want = "error[E103]: unknown instruction `mvo`\n \
                    --> t.ximx:2:2\n  \
                    |\n\
                    2 |     mvo r0, 1\n  \
                    |     ^^^ did you mean `mov`?\n  \
                    = help: check the spelling; every instruction is listed in the ISA reference\n";
        assert_eq!(r, want);
        assert!(render(&d, &file(), Style::Human { color: true }).contains("\x1b[1;31merror[E103]\x1b[0m"));
    }

    #[test]
    fn empty_span_gets_one_caret_and_no_span_no_snippet() {
        let d = Diagnostic::error(codes::E104, "m").at(Span::point(14), 2);
        assert!(render(&d, &file(), Style::Human { color: false }).contains("|        ^\n"));
        let d = Diagnostic::error(codes::E504, "no instructions found");
        assert_eq!(render(&d, &file(), Style::Short), "t.ximx: error[E504]: no instructions found\n");
        assert!(render(&d, &file(), Style::Human { color: false }).contains(" --> t.ximx\n"));
    }

    #[test]
    fn json_rendering() {
        let d = Diagnostic::warning(codes::W105, "trailing comma").at(Span::new(20, 21), 2);
        let v: serde_json::Value = serde_json::from_str(&render_json(&[d], &file())).unwrap();
        assert_eq!(v[0]["code"], "W105");
        assert_eq!(v[0]["severity"], "warning");
        assert_eq!(v[0]["line"], 2);
        assert_eq!(v[0]["col"], 11);
        assert_eq!(v[0]["start"], 20);
    }
}
