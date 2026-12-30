// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The crate's error type: the diagnostics that stopped an operation.
//!
//! [`Error`] holds one or more [`Diagnostic`]s, first the one that stopped
//! the operation. Its `Display` is `line N: message` of the first, which is
//! the text simpipe has always printed for assembly errors, so
//! `SimError::from(openximx::Error)` keeps every existing message
//! (DESIGN.md section 3.3).

use crate::diag::Diagnostic;
use std::fmt;

/// The result type of the crate's fallible operations.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The diagnostics that made an operation fail; never empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    diags: Vec<Diagnostic>,
}

impl Error {
    /// An error with one diagnostic.
    #[must_use]
    pub fn new(diag: Diagnostic) -> Error {
        Error { diags: vec![diag] }
    }

    /// An error with these diagnostics, or `None` if there are none.
    #[must_use]
    pub fn from_diags(diags: Vec<Diagnostic>) -> Option<Error> {
        (!diags.is_empty()).then_some(Error { diags })
    }

    /// The diagnostic that stopped the operation.
    #[must_use]
    pub fn first(&self) -> &Diagnostic {
        // `diags` is never empty: both constructors guarantee it.
        &self.diags[0]
    }

    /// Every diagnostic, the first one first.
    #[must_use]
    pub fn diags(&self) -> &[Diagnostic] {
        &self.diags
    }

    /// Consumes the error, returning its diagnostics.
    #[must_use]
    pub fn into_diags(self) -> Vec<Diagnostic> {
        self.diags
    }
}

impl From<Diagnostic> for Error {
    fn from(diag: Diagnostic) -> Error {
        Error::new(diag)
    }
}

/// `line N: message` of the first diagnostic.
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.first(), f)
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::codes;
    use crate::span::Span;

    #[test]
    fn display_is_the_first_diagnostic() {
        let e = Error::from_diags(vec![
            Diagnostic::error(codes::E103, "unknown instruction `mvo`").at(Span::new(0, 3), 4),
            Diagnostic::error(codes::E204, "bad immediate `x`").at(Span::new(9, 10), 5),
        ]);
        assert_eq!(e.map(|e| e.to_string()), Some("line 4: unknown instruction `mvo`".to_string()));
        assert!(Error::from_diags(Vec::new()).is_none());
    }
}
