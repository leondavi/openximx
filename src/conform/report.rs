// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Conformance reports (spec §17.4, R17.6; FORMAT.md §6): a human-readable
//! matrix, JSON format 1 and JUnit XML.
//!
//! A run passes when no result is FAIL, XPASS or ERROR, and, in a release
//! run, none is XFAIL (spec R17.6a). SKIP never fails a run but is
//! counted and printed with its reason. Every rendering is deterministic:
//! results are in suite order and points in declaration order, with no
//! timing or host data, so two runs of the same build give the same bytes.

use super::kinds::{Failure, Verdict};
use super::points::Column;
use super::Test;
use serde_json::{json, Value};
use std::fmt::Write as _;
use std::path::PathBuf;

/// The JSON report format this module writes.
pub const REPORT_FORMAT: u32 = 1;

/// The status of one test at one point (spec §17.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Status {
    /// Every run met the expectation.
    Pass,
    /// A run did not.
    Fail,
    /// A run failed where `xfail` names a known bug.
    Xfail,
    /// Every run passed although `xfail` names a bug: remove the mark.
    Xpass,
    /// The point cannot run the test (capability, limit or absent point).
    Skip,
    /// The runner or the target failed.
    Error,
}

impl Status {
    /// Every status, in report order.
    pub const ALL: [Status; 6] =
        [Status::Pass, Status::Fail, Status::Xfail, Status::Xpass, Status::Skip, Status::Error];

    /// The status as reports print it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Status::Pass => "PASS",
            Status::Fail => "FAIL",
            Status::Xfail => "XFAIL",
            Status::Xpass => "XPASS",
            Status::Skip => "SKIP",
            Status::Error => "ERROR",
        }
    }

    /// Whether this status fails a run (`release`: also XFAIL).
    #[must_use]
    pub const fn fails(self, release: bool) -> bool {
        matches!(self, Status::Fail | Status::Xpass | Status::Error) || (release && matches!(self, Status::Xfail))
    }
}

/// The result of one test (or binary-form case) at one point.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TestResult {
    /// The test or case id.
    pub id: String,
    /// Its file.
    pub path: PathBuf,
    /// The point name (`toolchain` for results the crate judges itself).
    pub point: String,
    /// The column the point inherits.
    pub column: Option<Column>,
    /// The status.
    pub status: Status,
    /// Why it failed (FAIL, XFAIL; for XPASS none).
    pub failure: Option<Failure>,
    /// The SKIP or ERROR reason, or the `xfail` id for XFAIL and XPASS.
    pub reason: String,
    /// The sweep value of the reported failure, error or skip.
    pub sweep: String,
    /// Runs (sweep values) at this point.
    pub runs: usize,
    /// Runs that were skipped (a `%sgsize` the point lacks).
    pub skipped_runs: usize,
    /// The test's `status.waits_on`.
    pub waits_on: Vec<String>,
    /// `interesting` litmus outcomes that were observed.
    pub interesting: Vec<Vec<u64>>,
}

impl TestResult {
    pub(crate) fn new(id: String, path: PathBuf, point: String, column: Option<Column>) -> TestResult {
        TestResult {
            id,
            path,
            point,
            column,
            status: Status::Pass,
            failure: None,
            reason: String::new(),
            sweep: String::new(),
            runs: 0,
            skipped_runs: 0,
            waits_on: Vec::new(),
            interesting: Vec::new(),
        }
    }

    pub(crate) fn for_test(test: &Test, point: &str, column: Option<Column>) -> TestResult {
        let mut r = TestResult::new(test.id().to_string(), test.path().to_path_buf(), point.to_string(), column);
        r.waits_on = test.status().map(|s| s.waits_on.clone()).unwrap_or_default();
        r
    }

    pub(crate) fn apply(&mut self, v: Verdict) {
        match v {
            Verdict::Pass => self.status = Status::Pass,
            Verdict::Fail(f) => {
                self.status = Status::Fail;
                self.failure = Some(f);
            }
            Verdict::Skip(m) => {
                self.status = Status::Skip;
                self.reason = m;
            }
            Verdict::Error(m) => {
                self.status = Status::Error;
                self.reason = m;
            }
        }
    }

    pub(crate) fn apply_xfail(&mut self, xfail: Option<String>) {
        let Some(id) = xfail else { return };
        match self.status {
            Status::Fail => self.status = Status::Xfail,
            Status::Pass => self.status = Status::Xpass,
            _ => return,
        }
        self.reason = id;
    }

    /// One line describing the result beyond its status.
    #[must_use]
    pub fn detail(&self) -> String {
        let mut s = match (self.status, &self.failure) {
            (Status::Xpass, _) => format!("passes although xfail names {}: remove the mark", self.reason),
            (Status::Xfail, Some(f)) => format!("[{}] {f}", self.reason),
            (_, Some(f)) => f.to_string(),
            _ => self.reason.clone(),
        };
        if !self.sweep.is_empty() && matches!(self.status, Status::Fail | Status::Xfail | Status::Error) {
            let _ = write!(s, " (at {})", self.sweep);
        }
        if self.skipped_runs > 0 && self.status != Status::Skip {
            let _ = write!(s, " ({} of {} sweep values skipped)", self.skipped_runs, self.runs);
        }
        s
    }
}

/// The counts of each status.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Counts {
    /// PASS results.
    pub pass: usize,
    /// FAIL results.
    pub fail: usize,
    /// XFAIL results.
    pub xfail: usize,
    /// XPASS results.
    pub xpass: usize,
    /// SKIP results.
    pub skip: usize,
    /// ERROR results.
    pub error: usize,
}

impl Counts {
    fn add(&mut self, s: Status) {
        *match s {
            Status::Pass => &mut self.pass,
            Status::Fail => &mut self.fail,
            Status::Xfail => &mut self.xfail,
            Status::Xpass => &mut self.xpass,
            Status::Skip => &mut self.skip,
            Status::Error => &mut self.error,
        } += 1;
    }

    /// The count of status `s`.
    #[must_use]
    pub const fn of(&self, s: Status) -> usize {
        match s {
            Status::Pass => self.pass,
            Status::Fail => self.fail,
            Status::Xfail => self.xfail,
            Status::Xpass => self.xpass,
            Status::Skip => self.skip,
            Status::Error => self.error,
        }
    }

    /// The number of results.
    #[must_use]
    pub const fn total(&self) -> usize {
        self.pass + self.fail + self.xfail + self.xpass + self.skip + self.error
    }
}

/// The report of one run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    implementation: String,
    points: Vec<String>,
    results: Vec<TestResult>,
    release: bool,
    not_run: usize,
    problems: Vec<String>,
}

impl Report {
    pub(crate) fn new(
        implementation: String,
        points: Vec<String>,
        results: Vec<TestResult>,
        release: bool,
        not_run: usize,
        problems: Vec<String>,
    ) -> Report {
        Report { implementation, points, results, release, not_run, problems }
    }

    /// Why the run failed as a whole, beyond its results: it ran nothing
    /// (an empty suite or selection), or nothing on the implementation, or
    /// the implementation declares no points.
    #[must_use]
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// The implementation that ran (`simpipe 0.2.0`).
    #[must_use]
    pub fn implementation(&self) -> &str {
        &self.implementation
    }

    /// Every result, in suite order.
    #[must_use]
    pub fn results(&self) -> &[TestResult] {
        &self.results
    }

    /// Tests that need an implementation, not run because none was given.
    #[must_use]
    pub const fn not_run(&self) -> usize {
        self.not_run
    }

    /// Whether the run passes (R17.6).
    #[must_use]
    pub fn passed(&self) -> bool {
        self.problems.is_empty() && !self.results.iter().any(|r| r.status.fails(self.release))
    }

    /// The points that have results, in report order: `toolchain` first,
    /// then the target's points in declaration order, then any absent named
    /// point.
    #[must_use]
    pub fn points(&self) -> Vec<String> {
        let has = |p: &str| self.results.iter().any(|r| r.point == p);
        let mut out: Vec<String> = Vec::new();
        if has(super::options::TOOLCHAIN_POINT) {
            out.push(super::options::TOOLCHAIN_POINT.to_string());
        }
        out.extend(self.points.iter().filter(|p| has(p)).cloned());
        for r in &self.results {
            if !out.contains(&r.point) {
                out.push(r.point.clone());
            }
        }
        out
    }

    /// The counts per point, in [`Report::points`] order.
    #[must_use]
    pub fn counts(&self) -> Vec<(String, Counts)> {
        self.points()
            .into_iter()
            .map(|p| {
                let mut c = Counts::default();
                self.results.iter().filter(|r| r.point == p).for_each(|r| c.add(r.status));
                (p, c)
            })
            .collect()
    }

    /// The counts over every result.
    #[must_use]
    pub fn totals(&self) -> Counts {
        let mut c = Counts::default();
        self.results.iter().for_each(|r| c.add(r.status));
        c
    }

    /// The human-readable report: every result that is not PASS (with its
    /// detail and the ids it waits on), the counts per point, and the
    /// verdict.
    #[must_use]
    pub fn to_human(&self) -> String {
        let mut out = format!("OpenXIMX conformance: {}\n", self.implementation);
        let width = self.results.iter().map(|r| r.id.len()).max().unwrap_or(0);
        let pw = self.results.iter().map(|r| r.point.len()).max().unwrap_or(0).max("point".len());
        for r in self.results.iter().filter(|r| r.status != Status::Pass) {
            let waits = if r.waits_on.is_empty() || !matches!(r.status, Status::Fail | Status::Xfail) {
                String::new()
            } else {
                format!(" [waits on {}]", r.waits_on.join(", "))
            };
            let _ = writeln!(out, "{:<5} {:<width$}  {:<pw$} {}{waits}", r.status.name(), r.id, r.point, r.detail());
        }
        out.push('\n');
        let _ = writeln!(
            out,
            "{:<pw$} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5}",
            "point", "pass", "fail", "xfail", "xpass", "skip", "error"
        );
        for (p, c) in self.counts() {
            let _ = writeln!(
                out,
                "{:<pw$} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5}",
                p, c.pass, c.fail, c.xfail, c.xpass, c.skip, c.error
            );
        }
        if self.not_run > 0 {
            let _ = writeln!(out, "{} tests need an implementation and were not run", self.not_run);
        }
        for p in &self.problems {
            let _ = writeln!(out, "error: {p}");
        }
        let t = self.totals();
        let verdict = if self.passed() { "PASSED" } else { "FAILED" };
        let release = if self.release { " (release: XFAIL fails)" } else { "" };
        let _ = writeln!(
            out,
            "{verdict}{release}: {} results, {} pass, {} fail, {} xfail, {} xpass, {} skip, {} error",
            t.total(),
            t.pass,
            t.fail,
            t.xfail,
            t.xpass,
            t.skip,
            t.error
        );
        out
    }

    /// The JSON report, format 1 (FORMAT.md §7; schema
    /// `conformance/schema/conform-1.json`): `{ "format", "impl", "release",
    /// "passed", "not_run", "problems", "counts", "results": [ { "id", "point", "column",
    /// "status", "sweep", "runs", "detail": { "tag", "text" } | null,
    /// "reason", "waits_on", "interesting" } ] }`.
    #[must_use]
    pub fn to_json(&self) -> String {
        let counts: serde_json::Map<String, Value> = self
            .counts()
            .into_iter()
            .map(|(p, c)| {
                (
                    p,
                    json!(Status::ALL
                        .iter()
                        .map(|s| (s.name().to_lowercase(), json!(c.of(*s))))
                        .collect::<serde_json::Map<_, _>>()),
                )
            })
            .collect();
        let results: Vec<Value> = self
            .results
            .iter()
            .map(|r| {
                json!({
                    "id": r.id,
                    "point": r.point,
                    "column": r.column.map(Column::name),
                    "status": r.status.name(),
                    "sweep": r.sweep,
                    "runs": r.runs,
                    "skipped_runs": r.skipped_runs,
                    "detail": r.failure.as_ref().map(|f| json!({ "tag": f.tag(), "text": f.text() })),
                    "reason": r.reason,
                    "waits_on": r.waits_on,
                    "interesting": r.interesting,
                })
            })
            .collect();
        let doc = json!({
            "format": REPORT_FORMAT,
            "impl": self.implementation,
            "release": self.release,
            "passed": self.passed(),
            "not_run": self.not_run,
            "problems": self.problems,
            "counts": counts,
            "results": results,
        });
        let mut s = serde_json::to_string_pretty(&doc).unwrap_or_default();
        s.push('\n');
        s
    }

    /// The JUnit XML report: one `testsuite` per point, one `testcase` per
    /// result (XFAIL and SKIP as `skipped`, FAIL and XPASS as `failure`,
    /// ERROR as `error`).
    #[must_use]
    pub fn to_junit(&self) -> String {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        let t = self.totals();
        let _ = writeln!(
            out,
            "<testsuites name=\"{}\" tests=\"{}\" failures=\"{}\" errors=\"{}\" skipped=\"{}\">",
            xml(&self.implementation),
            t.total(),
            t.fail + t.xpass,
            t.error,
            t.skip + t.xfail
        );
        for (p, c) in self.counts() {
            let _ = writeln!(
                out,
                "  <testsuite name=\"{}\" tests=\"{}\" failures=\"{}\" errors=\"{}\" skipped=\"{}\">",
                xml(&p),
                c.total(),
                c.fail + c.xpass,
                c.error,
                c.skip + c.xfail
            );
            for r in self.results.iter().filter(|r| r.point == p) {
                let _ = write!(out, "    <testcase classname=\"{}\" name=\"{}\"", xml(&p), xml(&r.id));
                let body = match r.status {
                    Status::Pass => None,
                    Status::Fail | Status::Xpass => Some(format!("<failure message=\"{}\"/>", xml(&r.detail()))),
                    Status::Error => Some(format!("<error message=\"{}\"/>", xml(&r.detail()))),
                    Status::Skip | Status::Xfail => Some(format!("<skipped message=\"{}\"/>", xml(&r.detail()))),
                };
                match body {
                    None => out.push_str("/>\n"),
                    Some(b) => {
                        let _ = writeln!(out, ">{b}</testcase>");
                    }
                }
            }
            out.push_str("  </testsuite>\n");
        }
        out.push_str("</testsuites>\n");
        out
    }
}

/// `s` escaped for an XML attribute.
fn xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}
