// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The special registers (spec section 4.3): name, whether it takes a
//! dimension, what it holds, and whether it is uniform across an SG.
//!
//! The front end parses special registers through [`Sreg::parse`]; this
//! table documents them, and a test checks that both agree on every name
//! and older spelling.

use crate::ir::Sreg;
use serde::Serialize;

/// One special register.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct SregInfo {
    /// The name without `%`.
    pub name: &'static str,
    /// Written with a dimension: `%lid.x`, `%lid.y`, `%lid.z`.
    pub dims: bool,
    /// What it holds.
    pub summary: &'static str,
    /// The same value for every lane of an SG (what a uniformity analysis
    /// treats as uniform).
    pub uniform: bool,
}

const fn sreg(name: &'static str, dims: bool, uniform: bool, summary: &'static str) -> SregInfo {
    SregInfo { name, dims, summary, uniform }
}

/// Every special register, in the order of spec section 4.3.
pub const SREGS: &[SregInfo] = &[
    sreg("lid", true, false, "The thread's index in its work-group."),
    sreg("wgsize", true, true, "The work-group size, in threads."),
    sreg("wgid", true, true, "The work-group's index in the grid."),
    sreg("nwg", true, true, "The grid size, in work-groups."),
    sreg("gid", true, false, "The thread's global index, `%wgid * %wgsize + %lid` (wrapping at 32 bits)."),
    sreg("lane", false, false, "The thread's lane in its sub-group."),
    sreg("sgid", false, true, "The sub-group's index in its work-group."),
    sreg("sgsize", false, true, "The sub-group width, fixed at launch."),
    sreg("cuid", false, true, "The index of the compute unit running the thread (depends on placement)."),
    sreg("clock", false, false, "The current cycle, low 32 bits (informative: its value is not portable)."),
    sreg("role", false, true, "The index of the thread's role in its program (0 in a plain kernel)."),
    sreg("rlid", false, false, "The thread's index within its role (`%lid.x` in a plain kernel)."),
    sreg("rsize", false, true, "The number of threads of the thread's role (`%wgsize.x` in a plain kernel)."),
];

/// The older names of special registers (spec appendix D): (older,
/// primary), as [`Sreg::parse`] accepts them.
pub const OLDER_NAMES: &[(&str, &str)] = &Sreg::LEGACY_NAMES;

/// Every special register as it may be written, primary and older names,
/// each dimension spelt out (`%lid.x`, `%tid.x`, `%lane`): the vocabulary
/// of "did you mean" suggestions.
pub fn spellings() -> impl Iterator<Item = String> {
    let dims = |name: &str| SREGS.iter().find(|s| s.name == name).is_some_and(|s| s.dims);
    let primary = SREGS.iter().map(|s| (s.name, s.dims));
    let older = OLDER_NAMES.iter().map(move |&(old, new)| (old, dims(new)));
    primary.chain(older).flat_map(|(n, d)| {
        let written: Vec<String> =
            if d { ["x", "y", "z"].iter().map(|x| format!("%{n}.{x}")).collect() } else { vec![format!("%{n}")] };
        written
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_and_parser_agree() {
        for s in spellings() {
            assert!(Sreg::parse(&s).is_some(), "{s} does not parse");
        }
        for s in SREGS {
            let written = if s.dims { format!("%{}.x", s.name) } else { format!("%{}", s.name) };
            assert_eq!(Sreg::parse(&written).map(|r| r.to_string()), Some(written));
        }
        // 5 registers with dimensions, 8 without, 4 + 4 older names.
        assert_eq!(spellings().count(), 5 * 3 + 8 + 4 * 3 + 4);
    }
}
