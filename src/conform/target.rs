// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The interface between the runner and an implementation: [`Target`],
//! the [`Job`] it is asked to run and the [`Outcome`] it reports (spec
//! §17.4, R17.5; `conformance/FORMAT.md` §6).
//!
//! The crate owns everything that is the same for every implementation:
//! loading, expanding sweeps, resolving expectations, binding parameters,
//! judging outcomes and reporting. A target only *executes*: it builds its
//! configuration from a point's settings, launches the kernel with the
//! given buffers and parameters, and says how the launch ended. It never
//! sees an expectation, so it cannot bend a result toward one.

use super::points::{Declaration, Point};
use super::values::ElemType;
use crate::ir;
use std::fmt;

/// An implementation the suite can run on (spec §17.4).
///
/// `run` is called from several runner threads at once (see
/// [`super::RunOptions::jobs`]), so a target is `Sync`; each call is one
/// independent launch on a fresh device.
pub trait Target: Sync {
    /// The implementation and its version, for reports (`simpipe 0.2.0`).
    fn describe(&self) -> String;

    /// What the implementation declares (spec R16.4, R17.5): its name (the
    /// key of `[impl.<name>]` tables), capabilities, `%sgsize` values and
    /// points.
    fn declaration(&self) -> &Declaration;

    /// Runs one launch and reports how it ended. Never panics on purpose; a
    /// panic is caught by the runner and reported as ERROR.
    fn run(&self, job: &Job<'_>) -> Outcome;
}

/// The stage at which a module or launch was refused (FORMAT.md §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Stage {
    /// The text or binary front end.
    Assemble,
    /// The module checks after assembly (spec §6.6).
    Check,
    /// The launch checks (spec §17.5, E5xx/E6xx at launch).
    Launch,
    /// During execution (E9xx).
    Run,
}

impl Stage {
    /// Every stage, in pipeline order.
    pub const ALL: [Stage; 4] = [Stage::Assemble, Stage::Check, Stage::Launch, Stage::Run];

    /// The stage's name in a test file.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Stage::Assemble => "assemble",
            Stage::Check => "check",
            Stage::Launch => "launch",
            Stage::Run => "run",
        }
    }

    /// The stage named `name`, if any.
    #[must_use]
    pub fn parse(name: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|s| s.name() == name)
    }
}

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// How a launch that stopped without completing was diagnosed (spec R12.13,
/// R14.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NoProgressKind {
    /// No thread can ever proceed (B-8, E905).
    Deadlock,
    /// Threads run but none can complete (R14.9, E906).
    Livelock,
}

impl fmt::Display for NoProgressKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NoProgressKind::Deadlock => "deadlock",
            NoProgressKind::Livelock => "livelock",
        })
    }
}

/// How one launch ended, as the target observed it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// The launch completed. `buffers` are the final contents of the
    /// job's buffers, in [`Job::buffers`] order; `detected` names the
    /// detectors that fired (`"D-B2"`), for `ub` tests run with
    /// [`super::RunOptions::check_detectors`].
    Done {
        /// Final buffer contents, little-endian, one per job buffer.
        buffers: Vec<Vec<u8>>,
        /// Detectors that reported something during the launch.
        detected: Vec<String>,
    },
    /// The module or launch was refused, or the run stopped with an error.
    Refused {
        /// Where it stopped.
        stage: Stage,
        /// The diagnostic code (`E603`), if the implementation reports one.
        code: Option<String>,
        /// The implementation's message (never compared, only shown).
        message: String,
    },
    /// The run stopped with a deadlock or livelock report.
    NoProgress {
        /// Which report.
        kind: NoProgressKind,
        /// The diagnostic code, if reported (E905, E906).
        code: Option<String>,
        /// The source line the report names, if any.
        at_line: Option<u32>,
        /// The implementation's message.
        message: String,
    },
    /// The run reached the job's cycle cap ([`Job::cycle_cap`] or a test's
    /// own setting) without finishing or diagnosing a lack of progress.
    Cap {
        /// The cycles simulated.
        cycles: u64,
    },
    /// The target could not set the launch up as the test asks (for
    /// example an implementation setting it does not know). Judged FAIL,
    /// so a test whose setting is not implemented yet can be `xfail`.
    Unsupported(String),
    /// The point cannot run this job (a capability or limit it lacks).
    Skip(String),
    /// The target failed (a panic or an internal error); always ERROR.
    Crash(String),
}

/// A setting value: what a points file's `set` table and an `[impl]`
/// table hold.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Value {
    /// An integer.
    Int(i64),
    /// A float.
    Float(f64),
    /// A boolean.
    Bool(bool),
    /// A string.
    Str(String),
}

impl fmt::Display for Value {
    /// The value as a `KEY=VALUE` command-line override writes it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Int(i) => write!(f, "{i}"),
            Value::Float(x) => write!(f, "{x}"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Str(s) => f.write_str(s),
        }
    }
}

/// One implementation setting, `key = value` (a dotted path).
#[derive(Clone, Debug, PartialEq)]
pub struct Setting {
    /// The dotted key (`memory_model`, `xbar.latency`).
    pub key: String,
    /// Its value.
    pub value: Value,
}

impl fmt::Display for Setting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}={}", self.key, self.value)
    }
}

/// The geometry of a launch (`[launch]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Launch {
    /// Work-groups per dimension.
    pub grid: [u32; 3],
    /// Threads per work-group per dimension.
    pub block: [u32; 3],
    /// A cooperative launch (`grid.sync` allowed; every WG resident).
    pub cooperative: bool,
}

/// One buffer of a job, with its initial contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Buffer {
    /// The buffer's name in the test.
    pub name: String,
    /// Its element type.
    pub ty: ElemType,
    /// Its element count.
    pub count: usize,
    /// Its initial contents, little-endian, `count * ty.size()` bytes.
    pub init: Vec<u8>,
}

/// One kernel parameter, bound in `.params` order (FORMAT.md §2: buffers
/// bind to `buffer` slots in order, scalars to the other slots in order,
/// each converted to its slot's kind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Param {
    /// The device address of job buffer `index`.
    Buffer(usize),
    /// A 32-bit value.
    Word(u32),
}

/// One launch the runner asks a target to perform.
#[derive(Debug)]
#[non_exhaustive]
pub struct Job<'a> {
    /// The test's id.
    pub test: &'a str,
    /// The assembled module.
    pub module: &'a ir::Module,
    /// The kernel or program to launch.
    pub entry: &'a str,
    /// The point (configuration) to run at.
    pub point: &'a Point,
    /// The launch geometry, after sweeps.
    pub launch: Launch,
    /// The buffers, in test order.
    pub buffers: &'a [Buffer],
    /// The kernel parameters, in `.params` order.
    pub params: &'a [Param],
    /// The `%sgsize` the test needs, if it names one.
    pub sgsize: Option<u32>,
    /// The test's settings for this implementation (`[impl.<name>] set`,
    /// then this job's implementation sweep values), applied after the
    /// point's own settings.
    pub settings: &'a [Setting],
    /// The cycle cap to apply unless `settings` sets the implementation's
    /// own cap (FORMAT.md §6: default 10^7).
    pub cycle_cap: u64,
}
