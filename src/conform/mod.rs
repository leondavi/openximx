// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The implementation-neutral conformance runner (DESIGN.md §3.3 and §3.4;
//! spec chapter 17; the test format `conformance/FORMAT.md`).
//!
//! ```text
//! load(dir) ─▶ Suite ─▶ run(&suite, Some(&target), &options) ─▶ Report
//!                         │ toolchain kinds: judged in the crate
//!                         │ other kinds: Job ─▶ Target::run ─▶ Outcome ─▶ judged
//!                         ▼
//!              human matrix · JSON format 1 · JUnit
//! ```
//!
//! - [`load`] walks a suite directory, pairs `NAME.ximx` with `NAME.toml`
//!   and validates every field ([`LoadError`] for the first bad one).
//! - [`run`] expands each test over the target's points and sweeps, sends
//!   one [`Job`] per run to the [`Target`], judges each [`Outcome`] against
//!   the expectation resolved for that point, compares `identical`
//!   results across points, folds sweep values, applies `xfail`, and
//!   returns a [`Report`]. The `static`, `diagnostic` and `encoding` kinds
//!   and refusals at the assemble stage run here, with no target (R17.1:
//!   a toolchain conforms by passing those).
//! - An implementation provides a [`Target`] and declares its capabilities,
//!   `%sgsize` values and points in a points file ([`Declaration`]).
//!
//! The runner never sees implementation internals and a target never sees
//! an expectation. Every report is deterministic.
//!
//! # Example
//!
//! A target that runs nothing still gets the toolchain results:
//!
//! ```
//! use openximx::conform::{load, run, suite_dir, RunOptions};
//!
//! let suite = load(&suite_dir())?;
//! let report = run(&suite, None, &RunOptions::default().with_only(&["text.int.*"]));
//! assert!(report.passed(), "{}", report.to_human());
//! # Ok::<(), openximx::conform::LoadError>(())
//! ```

mod checks;
mod encoding;
mod error;
mod expect;
mod fields;
mod format;
mod kinds;
mod load;
mod options;
mod points;
mod report;
mod runner;
mod sweep;
mod target;
mod toolchain;
mod values;
#[doc(hidden)]
pub mod xbin;

pub use encoding::EncodingFile;
pub use error::LoadError;
pub use format::{Status as TestStatus, Test};
pub use kinds::Failure;
pub use load::{load, Suite};
pub use options::{Profile, RunOptions, DEFAULT_CYCLE_CAP, TOOLCHAIN_POINT};
pub use points::{Column, Declaration, NamedConfig, Point, ProgressClass, CAPABILITIES, POINTS_FORMAT};
pub use report::{Counts, Report, Status, TestResult, REPORT_FORMAT};
pub use runner::run;
pub use target::{Buffer, Job, Launch, NoProgressKind, Outcome, Param, Setting, Stage, Target, Value};
pub use values::ElemType;

use std::path::PathBuf;

/// The suite shipped with this crate: the crate's own `conformance/`
/// directory (DESIGN.md §3.6 item 5), present in a git checkout and in
/// Cargo's git cache alike.
#[must_use]
pub fn suite_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("conformance")
}

/// The points files shipped with this crate (`conformance/points/`).
#[must_use]
pub fn points_dir() -> PathBuf {
    suite_dir().join("points")
}
