// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! What a run selects and how (spec §17.4; FORMAT.md §4 and §6):
//! [`RunOptions`], the [`Profile`], and the id patterns of `--only`.

use super::format::Test;
use super::points::Column;

/// The cycle cap a job gets unless a test sets the implementation's own
/// (FORMAT.md §6).
pub const DEFAULT_CYCLE_CAP: u64 = 10_000_000;

/// The name of the pseudo-point of toolchain-only results.
pub const TOOLCHAIN_POINT: &str = "toolchain";

/// Which sweep tables and tests a run uses (README "Memory sweeps").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Profile {
    /// Every test except those tagged only `nightly`, with the `[sweep]`
    /// tables.
    #[default]
    Ci,
    /// Every test, with `[nightly.*]` sweep tables where given.
    Nightly,
}

/// How to run the suite.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RunOptions {
    /// The profile.
    pub profile: Profile,
    /// Worker threads for target jobs (at least 1).
    pub jobs: usize,
    /// Only these columns (empty: all).
    pub columns: Vec<Column>,
    /// Only tests whose id matches one of these patterns (`*` matches any
    /// run of characters; empty: all).
    pub only: Vec<String>,
    /// A release run: XFAIL also fails the run (spec R17.6a).
    pub release: bool,
    /// Check the detectors that `ub` tests name (`detect`).
    pub check_detectors: bool,
    /// The cycle cap for jobs.
    pub cycle_cap: u64,
}

impl Default for RunOptions {
    fn default() -> RunOptions {
        RunOptions {
            profile: Profile::Ci,
            jobs: 1,
            columns: Vec::new(),
            only: Vec::new(),
            release: false,
            check_detectors: false,
            cycle_cap: DEFAULT_CYCLE_CAP,
        }
    }
}

impl RunOptions {
    /// Options with `jobs` worker threads.
    #[must_use]
    pub fn with_jobs(mut self, jobs: usize) -> RunOptions {
        self.jobs = jobs.max(1);
        self
    }

    /// Options with profile `profile`.
    #[must_use]
    pub fn with_profile(mut self, profile: Profile) -> RunOptions {
        self.profile = profile;
        self
    }

    /// Options selecting the tests that match `patterns`.
    #[must_use]
    pub fn with_only(mut self, patterns: &[&str]) -> RunOptions {
        self.only = patterns.iter().map(|p| (*p).to_string()).collect();
        self
    }

    /// Options for a release run (or not).
    #[must_use]
    pub fn with_release(mut self, release: bool) -> RunOptions {
        self.release = release;
        self
    }

    /// Options limited to `columns`.
    #[must_use]
    pub fn with_columns(mut self, columns: &[Column]) -> RunOptions {
        self.columns = columns.to_vec();
        self
    }

    pub(crate) fn selects(&self, test: &Test) -> bool {
        (self.profile == Profile::Nightly || !test.nightly_only())
            && (self.only.is_empty() || self.only.iter().any(|p| glob(p, test.id())))
    }
}

/// Whether `text` matches `pattern`, where `*` matches any run of
/// characters. Iterative with one backtrack point: O(|p| · |t|) worst case.
pub(crate) fn glob(pattern: &str, text: &str) -> bool {
    let (p, t) = (pattern.as_bytes(), text.as_bytes());
    let (mut i, mut j, mut star, mut mark) = (0, 0, None, 0);
    while j < t.len() {
        if i < p.len() && p[i] != b'*' && p[i] == t[j] {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == b'*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(s) = star {
            i = s + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|&c| c == b'*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_patterns() {
        assert!(glob("control.*", "control.cfg.if_else"));
        assert!(glob("*if_else", "control.cfg.if_else"));
        assert!(glob("c*g.*e", "control.cfg.if_else"));
        assert!(glob("*", ""));
        assert!(!glob("control", "control.cfg"));
        assert!(!glob("*.x", "a.y"));
    }
}
