// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Diagnostics: a stable code, a severity, a byte span at the error site, a
//! message and an optional fix.
//!
//! The front end builds a [`Diagnostic`] where it detects the problem, so
//! the code and the span are exact (DESIGN.md section 3.3; spec section
//! 7.4 and appendix C). This replaces simpipe's classification of error
//! messages by substring.
//!
//! | Module | Contents |
//! |---|---|
//! | [`codes`] | the stable codes and their titles |
//! | [`catalogue`] | per code: explanation, example, fix; [`explain`] |
//! | [`mod@render`] | rustc-style snippets, one-line and JSON renderings |
//! | `suggest` | "did you mean" suggestions by edit distance |

pub mod catalogue;
pub mod codes;
pub mod render;
pub(crate) mod suggest;

pub use catalogue::{explain, CodeInfo, Example, Stage};
pub use codes::Code;
pub use render::{render, render_json, Style};

use crate::span::Span;
use std::fmt;

/// The most bytes of a name a message quotes: a binary file can carry a
/// name of megabytes.
const QUOTE_MAX: usize = 64;

/// `name` for quoting in a message: whole up to 64 bytes, else its first 64
/// bytes (cut at a character boundary) followed by `...`.
pub(crate) fn short(name: &str) -> std::borrow::Cow<'_, str> {
    if name.len() <= QUOTE_MAX {
        return std::borrow::Cow::Borrowed(name);
    }
    let mut end = QUOTE_MAX;
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    std::borrow::Cow::Owned(format!("{}...", &name[..end]))
}

/// How serious a diagnostic is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Severity {
    /// The input is refused.
    Error,
    /// The input is accepted but probably does not do what was meant.
    Warning,
    /// A remark about style or portability.
    Note,
}

impl Severity {
    /// The word renderings use: `error`, `warning` or `note`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Note => "note",
        }
    }
}

/// One finding about an input: a source file or a binary module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    code: Code,
    severity: Severity,
    message: String,
    span: Option<Span>,
    line: Option<u32>,
    label: Option<String>,
    help: Option<String>,
}

impl Diagnostic {
    /// An error with `code` and `message`, at no location yet.
    #[must_use]
    pub fn error(code: Code, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            code,
            severity: Severity::Error,
            message: message.into(),
            span: None,
            line: None,
            label: None,
            help: None,
        }
    }

    /// A warning with `code` and `message`, at no location yet.
    #[must_use]
    pub fn warning(code: Code, message: impl Into<String>) -> Diagnostic {
        Diagnostic { severity: Severity::Warning, ..Diagnostic::error(code, message) }
    }

    /// A note with `code` and `message`, at no location yet: a remark that
    /// is not a problem in the input (N2xx style, X3xx portability).
    #[must_use]
    pub fn note(code: Code, message: impl Into<String>) -> Diagnostic {
        Diagnostic { severity: Severity::Note, ..Diagnostic::error(code, message) }
    }

    /// A diagnostic with `code` and `message` whose severity is the one the
    /// code's letter gives ([`Code::severity`]).
    #[must_use]
    pub fn new(code: Code, message: impl Into<String>) -> Diagnostic {
        Diagnostic { severity: code.severity(), ..Diagnostic::error(code, message) }
    }

    /// The same diagnostic located at `span` on source line `line`
    /// (1-based).
    #[must_use]
    pub fn at(mut self, span: Span, line: u32) -> Diagnostic {
        self.span = Some(span);
        self.line = Some(line);
        self
    }

    /// The same diagnostic with a short label under the caret, such as
    /// "did you mean `mov`?".
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Diagnostic {
        self.label = Some(label.into());
        self
    }

    /// The same diagnostic with a suggested fix.
    #[must_use]
    pub fn with_help(mut self, help: impl Into<String>) -> Diagnostic {
        self.help = Some(help.into());
        self
    }

    /// The catalogue code (`E204`).
    #[must_use]
    pub const fn code(&self) -> Code {
        self.code
    }

    /// How serious it is.
    #[must_use]
    pub const fn severity(&self) -> Severity {
        self.severity
    }

    /// The message, without a `line N:` prefix.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The bytes of the source the diagnostic points at, if it has a
    /// source location.
    #[must_use]
    pub const fn span(&self) -> Option<Span> {
        self.span
    }

    /// The 1-based source line, if it has a source location.
    #[must_use]
    pub const fn line(&self) -> Option<u32> {
        self.line
    }

    /// The label under the caret, if there is one.
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// A suggested fix: the one given with [`Diagnostic::with_help`], else
    /// the catalogue's help line for the code.
    #[must_use]
    pub fn help(&self) -> Option<&str> {
        self.help.as_deref().or_else(|| self.code.info().map(|i| i.help))
    }
}

/// `line N: message`, or the message alone when there is no line: the form
/// simpipe prints for assembly errors.
impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_names_are_cut_for_messages() {
        assert_eq!(short("abc"), "abc");
        let long = "é".repeat(40);
        let s = short(&long);
        assert!(s.ends_with("...") && s.len() <= QUOTE_MAX + 3, "{s}");
    }

    #[test]
    fn display_has_the_line_prefix() {
        let d = Diagnostic::error(codes::E204, "bad immediate `x`").at(Span::new(3, 4), 7);
        assert_eq!(d.to_string(), "line 7: bad immediate `x`");
        assert_eq!(Diagnostic::error(codes::E204, "m").to_string(), "m");
        assert_eq!(d.code().as_str(), "E204");
        assert_eq!(d.severity(), Severity::Error);
    }
}
