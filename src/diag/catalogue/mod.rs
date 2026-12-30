// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The catalogue: for every diagnostic code, what it means, when it is
//! reported, an example that produces it and the fix (spec appendix C,
//! which `gen-spec` generates from this data: "every
//! diagnostic code has a docs entry with an example and a fix").
//!
//! The entries are split by the stage that reports them, one file per
//! block: `front_end.rs` (E0xx-E4xx), `kernel.rs` (E5xx, E601-E602,
//! E7xx), `launch.rs` (E505, E506, E603-E607, E703 and the run-time E9xx),
//! `binary.rs` (E8xx, the binary form), `lint.rs` (W1xx, N2xx) and
//! `portability.rs` (X3xx).
//!
//! The tests in `tests/diagnostics.rs` assemble or lint every example: a
//! [`Stage::Assemble`] or [`Stage::Lint`] example must produce its own
//! code (with the message the catalogue's users know), its fixed form must
//! not, and the examples of the launch and run-time codes must assemble,
//! since their problem shows only when the kernel runs.

mod binary;
mod front_end;
mod kernel;
mod launch;
mod lint;
mod portability;

use super::codes::Code;
use serde::ser::{Serialize, SerializeStruct, Serializer};

/// When a code is reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Stage {
    /// By the text front end ([`crate::assemble`]), errors and warnings.
    Assemble,
    /// By the linter ([`crate::lint::lint`]).
    Lint,
    /// By an implementation, before any thread of a launch runs.
    Launch,
    /// By an implementation, while a launch runs; the launch stops.
    Run,
    /// By the decoder of the binary form (spec section 8.9).
    Decode,
    /// By the encoder of the binary form (spec R8.38).
    Encode,
}

impl Stage {
    /// The stage's name in renderings and JSON: `assemble`, `lint`,
    /// `launch` or `run`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Stage::Assemble => "assemble",
            Stage::Lint => "lint",
            Stage::Launch => "launch",
            Stage::Run => "run",
            Stage::Decode => "decode",
            Stage::Encode => "encode",
        }
    }
}

/// An example of a code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Example {
    /// A source that shows the problem and the same source fixed. For the
    /// launch and run-time codes both assemble, and `when` gives the launch
    /// under which the first one fails.
    Source {
        /// The source with the problem.
        bad: &'static str,
        /// The source fixed.
        good: &'static str,
        /// The launch that shows the problem, for launch and run-time codes.
        when: Option<&'static str>,
    },
    /// A situation too large to write out or not written as text,
    /// described in words (E507: a file with more than 65,535 kernels; the
    /// bytes of a binary file for the E8xx codes).
    Described(&'static str),
}

/// One entry of the catalogue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CodeInfo {
    /// The code; its title is [`Code::title`].
    pub code: Code,
    /// When it is reported.
    pub stage: Stage,
    /// What it means and why the language works this way.
    pub explanation: &'static str,
    /// How to fix it, in one clause: the help line under a rendered
    /// diagnostic.
    pub help: &'static str,
    /// An example, or `None` for E000 (an internal error has none).
    pub example: Option<Example>,
}

impl CodeInfo {
    /// The title of the entry's code.
    #[must_use]
    pub fn title(&self) -> &'static str {
        self.code.title().unwrap_or("")
    }
}

/// The JSON form the guide renders: `code`, `severity`, `stage`, `title`,
/// `explanation`, `help`, and the example as `bad`, `good`, `when` or
/// `described` (absent fields are omitted).
impl Serialize for CodeInfo {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut st = s.serialize_struct("CodeInfo", 9)?;
        st.serialize_field("code", &self.code)?;
        st.serialize_field("severity", self.code.severity().name())?;
        st.serialize_field("stage", self.stage.name())?;
        st.serialize_field("title", self.title())?;
        st.serialize_field("explanation", self.explanation)?;
        st.serialize_field("help", self.help)?;
        match self.example {
            Some(Example::Source { bad, good, when }) => {
                st.serialize_field("bad", bad)?;
                st.serialize_field("good", good)?;
                match when {
                    Some(w) => st.serialize_field("when", w)?,
                    None => st.skip_field("when")?,
                }
                st.skip_field("described")?;
            }
            Some(Example::Described(text)) => {
                st.skip_field("bad")?;
                st.skip_field("good")?;
                st.skip_field("when")?;
                st.serialize_field("described", text)?;
            }
            None => {
                for f in ["bad", "good", "when", "described"] {
                    st.skip_field(f)?;
                }
            }
        }
        st.end()
    }
}

/// An entry for an assemble-time code with a source example.
const fn assemble(
    code: Code,
    explanation: &'static str,
    help: &'static str,
    bad: &'static str,
    good: &'static str,
) -> CodeInfo {
    CodeInfo {
        code,
        stage: Stage::Assemble,
        explanation,
        help,
        example: Some(Example::Source { bad, good, when: None }),
    }
}

/// An entry for a launch-time or run-time code: `source` shows the problem
/// under the launch `when`, and `good` is the fix.
const fn at_launch(
    code: Code,
    stage: Stage,
    explanation: &'static str,
    help: &'static str,
    (bad, good, when): (&'static str, &'static str, &'static str),
) -> CodeInfo {
    CodeInfo { code, stage, explanation, help, example: Some(Example::Source { bad, good, when: Some(when) }) }
}

/// The blocks of the catalogue, in code order.
const BLOCKS: [&[CodeInfo]; 6] =
    [front_end::ENTRIES, kernel::ENTRIES, launch::ENTRIES, binary::ENTRIES, lint::ENTRIES, portability::ENTRIES];

/// The entry of `code`, without allocating.
pub(crate) fn find(code: Code) -> Option<&'static CodeInfo> {
    BLOCKS.iter().flat_map(|b| b.iter()).find(|e| e.code == code)
}

/// Every entry, errors in code order, then warnings, then notes. Sorting
/// the few dozen entries is cheap and keeps each block file in the order that
/// reads best.
pub fn entries() -> impl Iterator<Item = &'static CodeInfo> {
    let rank = |e: &&CodeInfo| e.code.severity();
    let mut all: Vec<&'static CodeInfo> = BLOCKS.iter().flat_map(|b| b.iter()).collect();
    all.sort_by_key(|e| (rank(e), e.code));
    all.into_iter()
}

/// The entry of the code written `code`, in any letter case (`e103`).
///
/// # Examples
///
/// ```
/// let e = openximx::diag::explain("e103").unwrap();
/// assert_eq!(e.title(), "Unknown instruction");
/// assert!(openximx::diag::explain("Z999").is_none());
/// ```
#[must_use]
pub fn explain(code: &str) -> Option<&'static CodeInfo> {
    Code::parse(code).and_then(Code::info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::codes::{self, TITLES};

    #[test]
    fn every_code_has_exactly_one_entry() {
        for (code, _) in TITLES {
            let n = BLOCKS.iter().flat_map(|b| b.iter()).filter(|e| e.code == *code).count();
            assert_eq!(n, 1, "{code} has {n} catalogue entries");
        }
        assert_eq!(BLOCKS.iter().map(|b| b.len()).sum::<usize>(), TITLES.len());
    }

    #[test]
    fn entries_are_complete() {
        for e in entries() {
            assert!(e.explanation.len() > 40, "{}: explanation too short", e.code);
            assert!(!e.help.is_empty() && !e.help.ends_with('.'), "{}: help is one clause", e.code);
            let launch = matches!(e.stage, Stage::Launch | Stage::Run);
            match e.example {
                Some(Example::Source { when, .. }) => assert_eq!(when.is_some(), launch, "{}", e.code),
                Some(Example::Described(_)) => {
                    assert!(e.code == codes::E507 || matches!(e.stage, Stage::Decode | Stage::Encode), "{}", e.code);
                }
                None => assert_eq!(e.code, codes::E000),
            }
        }
    }

    #[test]
    fn json_form() {
        let j = serde_json::to_value(explain("E605")).unwrap();
        assert_eq!(j["severity"], "error");
        assert_eq!(j["stage"], "launch");
        assert!(j["when"].is_string() && j.get("described").is_none());
        let j = serde_json::to_value(explain("E000")).unwrap();
        assert!(j.get("bad").is_none());
    }
}
