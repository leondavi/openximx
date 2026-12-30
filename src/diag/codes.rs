// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The diagnostic codes and their titles (spec appendix C).
//!
//! A [`Code`] is stable across releases: tools and users match on it. The
//! blocks are E0xx internal, E1xx file structure and lexical, E2xx operands
//! and immediates, E3xx modifiers, E4xx labels and control flow, E5xx
//! kernel resources, E6xx versions, models and launch checks, E7xx
//! programs and channels, E8xx the binary form, E9xx run-time errors, W1xx
//! certain problems, X3xx portability, N2xx style. The letter gives the
//! severity ([`Code::severity`]).
//!
//! The codes of simpipe's OpenXIMX catalogue (`ximx/diag.rs` and
//! `ximx/lint.rs`) keep their numbers and titles, with two
//! exceptions that the specification made: W107 (a newer minor version) is
//! retired, because such a file is now refused with E601 (spec R16.2), and
//! W108 now means an unknown `.hint` key (spec R7.7); a kernel name defined
//! twice, the old W108, is an error, E105, as is a kernel directive given
//! twice (R7.5). W105, a trailing comma, moved from the linter to
//! the front end (spec R7.3 item 9). New in the crate: E507, past the
//! architectural size limits (spec section 8.8.9); E508, a kernel that does
//! not end with an unguarded `exit` or `bra` (rule V-22); E604-E607 and
//! E901-E910, the launch and run-time codes of spec section 17.5 (R17.7);
//! E801-E817, the codes of the binary form (spec section 8.7, R8.22, and
//! R8.36-R8.38).
//!
//! The explanation, example and fix of every code are in the catalogue,
//! [`super::catalogue`]; [`Code::info`] finds a code's entry.

use super::catalogue::{self, CodeInfo};
use super::Severity;
use std::fmt;

/// A stable diagnostic code such as `E204`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Code(&'static str);

impl Code {
    /// The code as text, `E204`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }

    /// The severity the code's letter gives: `E` an error, `W` a warning,
    /// `N` and `X` a note.
    #[must_use]
    pub const fn severity(self) -> Severity {
        match self.0.as_bytes() {
            [b'W', ..] => Severity::Warning,
            [b'N' | b'X', ..] => Severity::Note,
            _ => Severity::Error,
        }
    }

    /// The catalogue title, `Bad immediate`, or `None` for a code this
    /// catalogue does not list.
    #[must_use]
    pub fn title(self) -> Option<&'static str> {
        TITLES.iter().find(|(c, _)| *c == self).map(|(_, t)| *t)
    }

    /// The catalogue entry: explanation, example and fix.
    #[must_use]
    pub fn info(self) -> Option<&'static CodeInfo> {
        catalogue::find(self)
    }

    /// The code written `text`, in any letter case (`e204`), if the
    /// catalogue lists it.
    #[must_use]
    pub fn parse(text: &str) -> Option<Code> {
        TITLES.iter().map(|(c, _)| *c).find(|c| c.0.eq_ignore_ascii_case(text))
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl serde::Serialize for Code {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.0)
    }
}

/// Codes that an earlier catalogue used and this one no longer issues,
/// with what replaced them, so that a tool meeting an old code in a log
/// can say why it is gone.
pub const RETIRED: &[(&str, &str)] = &[(
    "W107",
    "retired in OpenXIMX 0.1: a file of another minor `.ximx` version is now refused with E601 (spec R16.2a) instead of \
     being read with a warning",
)];

macro_rules! codes {
    ($($name:ident $title:literal;)*) => {
        $(
            #[doc = concat!("`", stringify!($name), "`: ", $title, ".")]
            pub const $name: Code = Code(stringify!($name));
        )*
        /// Every code with its title, in code order.
        pub const TITLES: &[(Code, &str)] = &[$(($name, $title)),*];
    };
}

codes! {
    E000 "Internal error";
    E101 "Unknown directive";
    E102 "Directive or statement in the wrong place";
    E103 "Unknown instruction";
    E104 "Wrong number of operands";
    E105 "Bad directive argument";
    E201 "Bad register";
    E202 "Bad predicate";
    E203 "Unknown special register";
    E204 "Bad immediate";
    E205 "Bad memory operand";
    E206 "Constant out of range";
    E301 "Type not supported here";
    E302 "Unknown or conflicting modifier";
    E303 "Missing modifier";
    E401 "Undefined label";
    E402 "Duplicate label";
    E403 "Bad branch target";
    E404 "Guarded barrier";
    E501 "Too few registers reserved";
    E502 "Parameter not declared";
    E503 "Name or limit of a unit or channel";
    E504 "No instructions";
    E505 "Kernel not found";
    E506 "Arguments do not match the parameters";
    E507 "Too many instructions or kernels";
    E508 "Kernel does not end with exit or bra";
    E601 "Unsupported OpenXIMX version";
    E602 "Bad `.model` list";
    E603 "Kernel not runnable in this configuration";
    E604 "32-bit ballot with more than 32 lanes";
    E605 "Barrier thread count not valid for the launch";
    E606 "Cooperative launch needed or not possible";
    E607 "Kernel resources beyond the implementation's limits";
    E701 "Malformed `.program`";
    E702 "Channel not declared";
    E703 "Program cannot be linked";
    E801 "Not an `.xbin` file";
    E802 "Unsupported container version";
    E803 "Unsupported OpenXIMX version in a binary";
    E804 "Bad file size";
    E805 "Checksum mismatch";
    E806 "Bad header or section table";
    E807 "Unknown required section";
    E808 "Bad kernel table or kernel content";
    E809 "Bad string";
    E810 "Illegal opcode";
    E811 "Reserved bits set";
    E812 "Reserved field value";
    E813 "Operand kind not allowed";
    E814 "Reference past its table";
    E815 "Branch target outside the kernel";
    E816 "Non-canonical encoding";
    E817 "Not encodable in container 1.0";
    E901 "Misaligned access";
    E902 "Out-of-bounds access";
    E903 "Barrier arrivals with different counts";
    E904 "Second arrival in one barrier phase";
    E905 "Deadlock";
    E906 "Livelock";
    E907 "Work-group collective at different instructions";
    E908 "`wgbcast` from a thread that does not contribute";
    E909 "`tmac` without the whole sub-group";
    E910 "Divergent barrier stopped by strict checking";
    W101 "Unreachable instructions";
    W102 "Register read before it is written";
    W103 "Predicate read before it is written";
    W104 "Local memory without `.local`";
    W105 "Trailing comma";
    W106 "`#` inside an operand";
    W108 "Unknown hint dropped";
    W109 "Placement hint on a branch that cannot diverge";
    N201 "Older spelling";
    N202 "Unused label";
    X301 "Collective in a divergent region";
    X302 "Spin loop with a varying exit needs `.progress sg`";
    X303 "Lanes of a sub-group may arrive at a barrier non-uniformly";
    X304 "Lane immediate not below the smallest SG width";
    X305 "`.uni` branch not proven uniform";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_sorted_unique_and_well_formed() {
        for letter in ["E", "W", "N", "X"] {
            let block: Vec<Code> = TITLES.iter().map(|(c, _)| *c).filter(|c| c.as_str().starts_with(letter)).collect();
            assert!(block.windows(2).all(|w| w[0] < w[1]), "{letter} block out of order");
        }
        let well_formed = |c: &str| c.len() == 4 && c[1..].bytes().all(|b| b.is_ascii_digit());
        assert!(TITLES.iter().all(|(c, _)| well_formed(c.as_str())));
        assert_eq!(E204.title(), Some("Bad immediate"));
        assert_eq!(E204.to_string(), "E204");
        assert_eq!(Code::parse("w102"), Some(W102));
        assert_eq!(Code::parse("W107"), None);
        assert!(RETIRED.iter().all(|(c, _)| Code::parse(c).is_none()));
    }

    #[test]
    fn severity_follows_the_letter() {
        assert_eq!(E104.severity(), Severity::Error);
        assert_eq!(W108.severity(), Severity::Warning);
        assert_eq!(N202.severity(), Severity::Note);
    }
}
