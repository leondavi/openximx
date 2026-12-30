// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Placement hints: semantics-neutral facts about where work should run,
//! kept in a side table of the kernel keyed by PC and never inside an
//! instruction (DESIGN.md section 3.2 rule 5 and section 8.7; spec chapter
//! 15, R15.1 and R15.2; the binary form's `HINT` section, spec section
//! 8.8.6).
//!
//! A conforming implementation may ignore every hint, so no hint changes a
//! result. The text form writes the one standard hint as a modifier of a
//! guarded branch, `bra.thin` or `bra.wide`, or as a directive naming the
//! branch's label, `.hint LABEL region=thin`.

use std::fmt;

/// The kind of a hint: the binary form's `HINT` key (spec section 8.8.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum HintKey {
    /// Key 1, `region`: which side of a guarded branch is thin.
    Region,
}

impl HintKey {
    /// The key's name in `.hint` directives: `region`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            HintKey::Region => "region",
        }
    }

    /// The key named `s`.
    #[must_use]
    pub fn parse(s: &str) -> Option<HintKey> {
        (s == "region").then_some(HintKey::Region)
    }
}

/// The value of a `region` hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Region {
    /// Few lanes take the branch: a hybrid machine may run them as scalar
    /// threads (`bra.thin`).
    Thin,
    /// Many lanes take the branch: keep it in SIMT (`bra.wide`).
    Wide,
}

impl Region {
    /// The spelling: `thin` or `wide`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Region::Thin => "thin",
            Region::Wide => "wide",
        }
    }

    /// The value spelled `s`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Region> {
        match s {
            "thin" => Some(Region::Thin),
            "wide" => Some(Region::Wide),
            _ => None,
        }
    }
}

/// One placement hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Hint {
    /// A `region` hint on a guarded `bra`.
    Region(Region),
}

impl Hint {
    /// The hint's key.
    #[must_use]
    pub const fn key(self) -> HintKey {
        match self {
            Hint::Region(_) => HintKey::Region,
        }
    }
}

impl fmt::Display for Hint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Hint::Region(r) => write!(f, "{}={}", self.key().name(), r.name()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings() {
        assert_eq!(Hint::Region(Region::Thin).to_string(), "region=thin");
        assert_eq!(HintKey::parse("region"), Some(HintKey::Region));
        assert_eq!(Region::parse("wide"), Some(Region::Wide));
        assert_eq!(Region::parse("narrow"), None);
    }
}
