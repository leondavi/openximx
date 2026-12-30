// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The test × point × sweep matrix (spec §17.4, R17.5, R17.6; FORMAT.md
//! §4-§6).
//!
//! For each selected test the runner assembles the source once, then:
//!
//! 1. a toolchain-only test (`static`, `diagnostic`, a refusal at the
//!    assemble or check stage) and every binary-form case is judged inside
//!    the crate, as point `toolchain`;
//! 2. any other test runs at every point of the target whose column the
//!    test covers (`modes`; `points` narrows it to named points, and a named
//!    point the target lacks is a SKIP), for every value of its sweep:
//!    `[params] sgsize`, then `[sweep]`, then the target's
//!    `[impl.<name>.sweep]` (the `[nightly.*]` tables replace them in the
//!    nightly profile). Each run is one [`Job`] for the target, judged
//!    alone against the expectation resolved for its column, progress
//!    class, point and `%sgsize` (`super::expect`).
//! 3. Buffers that an `identical` test does not give are then compared
//!    across the points of each sweep value: a disagreement is FAIL
//!    `cross-mode` at the later point.
//! 4. An `allowed` (litmus) test also runs once per point as a **write
//!    probe**: at its first sweep value, with every outcome word of every
//!    instance filled with [`kinds::UNWRITTEN`]. The probe FAILs
//!    `unwritten-outcome` if a word still holds the fill, so a test that
//!    names words its kernel never writes cannot pass vacuously.
//! 5. The runs of one test at one point fold into one result: ERROR if any
//!    run errs, else FAIL if any fails, else SKIP if every run skips, else
//!    PASS. `xfail` (by point name, else by column) turns FAIL into XFAIL and
//!    PASS into XPASS, which fails the run so that the stale mark is
//!    removed (R17.4).
//!
//! Jobs run on [`RunOptions::jobs`] threads; results are placed by index,
//! so the report is identical for any thread count. A target panic is
//! caught and reported as ERROR. Cost: one target run per job, plus
//! O(buffer size) to judge it; nothing is kept of a run but its verdict and
//! the buffers an `identical` test leaves to the cross-point comparison.

use super::encoding::CaseResult;
use super::expect::{Check, Kind, Litmus, Resolved};
use super::format::{Axis, AxisValue, SweepAxis, Test};
use super::kinds::{self, Failure, Judged, Verdict};
use super::load::Suite;
use super::options::{glob, Profile, RunOptions, TOOLCHAIN_POINT};
use super::points::{Column, Point};
use super::report::{Report, TestResult};
use super::sweep::{bind, expand, Coord};
use super::target::{Buffer, Job, Outcome, Setting, Stage, Target, Value};
use super::toolchain;
use super::values::first_difference;
use crate::{assemble, AsmOptions, Assembly, SourceFile};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// A test prepared for its jobs.
struct Prepared<'a> {
    test: &'a Test,
    asm: Result<Assembly, crate::Error>,
    entry: String,
    axes: Vec<&'a SweepAxis>,
    coords: Vec<Coord>,
    /// Indices into the target's points, in declaration order.
    points: Vec<usize>,
    /// Named points (`points = [...]`) the target lacks.
    absent: Vec<String>,
    /// Why every run is skipped (a capability or version), if so.
    skip: Option<String>,
}

/// One job: a test, a point and a sweep value; `probe` marks the write
/// probe of a litmus test (see the module docs).
#[derive(Clone, Copy)]
struct Plan {
    test: usize,
    point: usize,
    coord: usize,
    probe: bool,
}

/// Runs the suite on `target` (or only its toolchain part, without one).
///
/// # Example
///
/// ```
/// use openximx::conform::{load, run, suite_dir, RunOptions};
///
/// let suite = load(&suite_dir())?;
/// let report = run(&suite, None, &RunOptions::default().with_only(&["control.cfg.*"]));
/// assert!(report.passed(), "{}", report.to_human());
/// # Ok::<(), openximx::conform::LoadError>(())
/// ```
#[must_use]
pub fn run(suite: &Suite, target: Option<&dyn Target>, options: &RunOptions) -> Report {
    let selected: Vec<&Test> = suite.tests().iter().filter(|t| options.selects(t)).collect();
    let mut results: Vec<Vec<TestResult>> = vec![Vec::new(); selected.len()];
    let mut prepared: Vec<Option<Prepared<'_>>> = Vec::with_capacity(selected.len());
    let mut not_run = 0usize;
    for (i, &test) in selected.iter().enumerate() {
        let source = SourceFile::new(test.path().with_extension("ximx").display().to_string(), test.source());
        let asm = assemble(&source, &AsmOptions::default());
        if test.expect.is_toolchain() {
            results[i].push(toolchain_result(test, &source, &asm));
            prepared.push(None);
        } else if let Some(t) = target {
            prepared.push(Some(prepare(test, asm, t, options)));
        } else {
            not_run += 1;
            prepared.push(None);
        }
    }
    if let Some(t) = target {
        let plans: Vec<Plan> = prepared
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.as_ref().map(|p| (i, p)))
            .filter(|(_, p)| p.skip.is_none())
            .flat_map(|(test, p)| {
                let probe = p.test.expect.base_kind() == Kind::Allowed && !p.coords.is_empty();
                p.points.iter().flat_map(move |&point| {
                    (0..p.coords.len())
                        .map(move |coord| Plan { test, point, coord, probe: false })
                        .chain(probe.then_some(Plan { test, point, coord: 0, probe: true }))
                })
            })
            .collect();
        let judged = execute(&plans, &prepared, t, options);
        for (i, p) in prepared.iter().enumerate() {
            if let Some(p) = p {
                results[i] = fold(p, t, &plans, &judged, i);
            }
        }
    }
    let mut flat: Vec<TestResult> = results.into_iter().flatten().collect();
    for file in suite.encoding_files() {
        let wanted =
            |id: &str| options.only.is_empty() || options.only.iter().any(|p| glob(p, id) || glob(p, file.id()));
        if file.case_ids().any(wanted) {
            for (id, r) in file.run().into_iter().filter(|(id, _)| wanted(id)) {
                let mut tr = TestResult::new(id, file.path().to_path_buf(), TOOLCHAIN_POINT.into(), None);
                tr.apply(match r {
                    CaseResult::Pass => Verdict::Pass,
                    CaseResult::Fail(m) => Verdict::Fail(Failure::new("encoding", m)),
                    CaseResult::Crash(m) => Verdict::Error(m),
                });
                tr.runs = 1;
                flat.push(tr);
            }
        }
    }
    let implementation =
        target.map_or_else(|| format!("openximx {} (toolchain only)", env!("CARGO_PKG_VERSION")), Target::describe);
    let points: Vec<String> =
        target.map(|t| t.declaration().points().iter().map(|p| p.name().to_string()).collect()).unwrap_or_default();
    let mut problems = empty_run_problems(&flat, target, options);
    if let Some(t) = target {
        problems.extend(selected.iter().flat_map(|test| xfail_key_problems(test, t)));
    }
    Report::new(implementation, points, flat, options.release, not_run, problems)
}

/// The `xfail` keys of `test` that name neither a column, `toolchain`, nor a
/// point of the target (a misspelt key would otherwise be ignored).
fn xfail_key_problems(test: &Test, target: &dyn Target) -> Vec<String> {
    let points = target.declaration().points();
    test.xfail()
        .keys()
        .filter(|k| {
            Column::parse(k).is_none()
                && k.as_str() != TOOLCHAIN_POINT
                && !points.iter().any(|p| p.name() == k.as_str())
        })
        .map(|k| {
            format!(
                "{}: xfail key `{k}` names no column or point of `{}`",
                test.id(),
                target.declaration().implementation()
            )
        })
        .collect()
}

/// Why a run that ran nothing it should have must fail (R17.1, R17.6): a
/// release check must never pass on an empty run.
fn empty_run_problems(results: &[TestResult], target: Option<&dyn Target>, options: &RunOptions) -> Vec<String> {
    let mut out = Vec::new();
    if results.is_empty() {
        out.push(if options.only.is_empty() {
            "the suite has no tests".to_string()
        } else {
            format!("the selection {} matches no test", options.only.join(", "))
        });
    }
    if let Some(t) = target {
        if t.declaration().points().is_empty() {
            out.push(format!("the implementation `{}` declares no points", t.declaration().implementation()));
        } else if !results.is_empty() && results.iter().all(|r| r.point == TOOLCHAIN_POINT) {
            out.push("no test ran on the implementation".to_string());
        }
    }
    out
}

fn toolchain_result(test: &Test, source: &SourceFile, asm: &Result<Assembly, crate::Error>) -> TestResult {
    let mut r = TestResult::for_test(test, TOOLCHAIN_POINT, None);
    r.runs = 1;
    match test.expect.resolve(None, None, None, None) {
        Ok(Resolved { check, .. }) => r.apply(toolchain::judge(&check, source, asm)),
        Err((field, m)) => r.apply(Verdict::Error(format!("{field}: {m}"))),
    }
    r.apply_xfail(test.xfail().get(TOOLCHAIN_POINT).filter(|id| !id.is_empty()).cloned());
    r
}

fn prepare<'a>(
    test: &'a Test,
    asm: Result<Assembly, crate::Error>,
    target: &dyn Target,
    options: &RunOptions,
) -> Prepared<'a> {
    let decl = target.declaration();
    let nightly = options.profile == Profile::Nightly;
    let contract = if nightly { test.nightly_sweep.as_ref().unwrap_or(&test.sweep) } else { &test.sweep };
    let mut axes: Vec<&SweepAxis> = contract.iter().collect();
    if let Some(it) = test.impls.get(decl.implementation()) {
        let own = if nightly { it.nightly_sweep.as_ref().unwrap_or(&it.sweep) } else { &it.sweep };
        axes.extend(own.iter());
    }
    let coords = expand(&test.sgsizes, &axes);
    let points: Vec<usize> = decl
        .points()
        .iter()
        .enumerate()
        .filter(|(_, p)| test.modes.contains(&p.column()))
        .filter(|(_, p)| options.columns.is_empty() || options.columns.contains(&p.column()))
        .filter(|(_, p)| test.only_points.is_empty() || test.only_points.iter().any(|n| n == p.name()))
        .map(|(i, _)| i)
        .collect();
    let absent =
        test.only_points.iter().filter(|n| !decl.points().iter().any(|p| p.name() == n.as_str())).cloned().collect();
    let skip = if let Some(cap) = test.requires.iter().find(|c| !decl.has_capability(c)) {
        Some(format!("requires capability `{cap}`"))
    } else if test.since > crate::ISA_VERSION {
        Some(format!("needs ISA {}", test.since))
    } else {
        None
    };
    let entry = test.entry.clone().unwrap_or_else(|| match &asm {
        Ok(a) => a.module.kernels().first().map(|k| k.name().to_string()).unwrap_or_default(),
        Err(_) => String::new(),
    });
    Prepared { test, asm, entry, axes, coords, points, absent, skip }
}

/// What the runner needs of one job's result.
struct Done {
    judged: Judged,
    identical: bool,
}

fn execute(plans: &[Plan], prepared: &[Option<Prepared<'_>>], target: &dyn Target, options: &RunOptions) -> Vec<Done> {
    let next = AtomicUsize::new(0);
    let slots: Mutex<Vec<Option<Done>>> = Mutex::new((0..plans.len()).map(|_| None).collect());
    let worker = || loop {
        let i = next.fetch_add(1, Ordering::Relaxed);
        let Some(plan) = plans.get(i) else { break };
        let Some(p) = prepared[plan.test].as_ref() else { continue };
        let done = run_one(p, plan, target, options);
        slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner)[i] = Some(done);
    };
    std::thread::scope(|s| {
        for _ in 1..options.jobs.max(1).min(plans.len().max(1)) {
            s.spawn(worker);
        }
        worker();
    });
    slots
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .into_iter()
        .map(|d| {
            d.unwrap_or_else(|| Done {
                judged: Judged {
                    verdict: Some(Verdict::Error("the job produced no result".into())),
                    ..Judged::default()
                },
                identical: false,
            })
        })
        .collect()
}

fn run_one(p: &Prepared<'_>, plan: &Plan, target: &dyn Target, options: &RunOptions) -> Done {
    let test = p.test;
    let point = &target.declaration().points()[plan.point];
    let coord = &p.coords[plan.coord];
    let resolved = match test.expect.resolve(Some(point.column()), Some(point.name()), point.progress(), coord.sgsize) {
        Ok(r) => r,
        Err((f, m)) => {
            return Done {
                judged: Judged { verdict: Some(Verdict::Error(format!("{f}: {m}"))), ..Judged::default() },
                identical: false,
            }
        }
    };
    let identical = resolved.kind == Kind::Identical;
    if let Some(n) = coord.sgsize {
        let sizes = target.declaration().sgsizes();
        if !sizes.is_empty() && !sizes.contains(&n) {
            let judged =
                Judged { verdict: Some(Verdict::Skip(format!("%sgsize = {n} is not provided"))), ..Judged::default() };
            return Done { judged, identical };
        }
    }
    let probe = match (&resolved.check, plan.probe) {
        (Check::Allowed(l), true) => Some(l),
        (_, true) => {
            let judged = Judged { verdict: Some(Verdict::Skip("no write probe".into())), ..Judged::default() };
            return Done { judged, identical: false };
        }
        _ => None,
    };
    let outcome = match &p.asm {
        Err(e) => Outcome::Refused {
            stage: Stage::Assemble,
            code: Some(e.first().code().to_string()),
            message: e.to_string(),
        },
        Ok(a) => launch(p, a, point, coord, target, options, probe),
    };
    let judged = match probe {
        Some(l) => kinds::written(l, &outcome, &test.buffers),
        None => kinds::judge(&resolved.check, identical, &outcome, &test.buffers, options.check_detectors),
    };
    Done { judged, identical: identical && probe.is_none() }
}

fn launch(
    p: &Prepared<'_>,
    a: &Assembly,
    point: &Point,
    coord: &Coord,
    target: &dyn Target,
    options: &RunOptions,
    probe: Option<&Litmus>,
) -> Outcome {
    let test = p.test;
    let Some(mut launch) = test.launch else {
        return Outcome::Crash("the test has no [launch] table".into());
    };
    let mut scalars: Vec<Value> = test.scalars.iter().map(|s| s.value.clone()).collect();
    let mut settings: Vec<Setting> =
        test.impls.get(target.declaration().implementation()).map(|it| it.set.clone()).unwrap_or_default();
    for (axis, v) in &coord.values {
        match (&p.axes[*axis].axis, v) {
            (Axis::Scalar(i), AxisValue::Scalar(x)) => scalars[*i] = x.clone(),
            (Axis::Grid, AxisValue::Dims(d)) => launch.grid = *d,
            (Axis::Block, AxisValue::Dims(d)) => launch.block = *d,
            (Axis::Setting(k), AxisValue::Scalar(x)) => settings.push(Setting { key: k.clone(), value: x.clone() }),
            _ => return Outcome::Crash("a sweep value does not match its axis".into()),
        }
    }
    let buffers: Result<Vec<Buffer>, String> = test
        .buffers
        .iter()
        .map(|b| Ok(Buffer { name: b.name.clone(), ty: b.ty, count: b.count, init: b.init.bytes(b.ty, b.count)? }))
        .collect();
    let mut buffers = match buffers {
        Ok(b) => b,
        Err(m) => return Outcome::Crash(m),
    };
    if let Some(l) = probe {
        for k in 0..l.instances {
            for &(b, i) in &l.outcome {
                let size = test.buffers[b].ty.size();
                let at = (i + k * l.strides[b]) * size;
                if let Some(w) = buffers[b].init.get_mut(at..at + size) {
                    w.fill(kinds::UNWRITTEN);
                }
            }
        }
    }
    let params = bind(&a.module, &p.entry, buffers.len(), &scalars);
    let job = Job {
        test: test.id(),
        module: &a.module,
        entry: &p.entry,
        point,
        launch,
        buffers: &buffers,
        params: &params,
        sgsize: coord.sgsize,
        settings: &settings,
        cycle_cap: options.cycle_cap,
    };
    catch_unwind(AssertUnwindSafe(|| target.run(&job))).unwrap_or_else(|e| {
        let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_string()));
        Outcome::Crash(format!("the target panicked: {}", msg.unwrap_or_else(|| "(no message)".into())))
    })
}

/// Compares the buffers an `identical` test leaves unexpected across the
/// points of each sweep value; returns the cross-mode failures by plan.
fn cross_mode(
    plans: &[(usize, &Plan)],
    judged: &[Done],
    points: &[Point],
    coords: usize,
    test: &Test,
) -> Vec<(usize, Failure)> {
    let mut out = Vec::new();
    for coord in 0..coords {
        let mut reference: Option<(usize, &Plan)> = None;
        for &(i, plan) in plans.iter().filter(|(_, p)| p.coord == coord) {
            let d = &judged[i];
            if !d.identical || d.judged.verdict() != &Verdict::Pass || d.judged.unexpected.is_empty() {
                continue;
            }
            let Some((r, rplan)) = reference else {
                reference = Some((i, plan));
                continue;
            };
            for ((b, got), (_, want)) in d.judged.unexpected.iter().zip(&judged[r].judged.unexpected) {
                let spec = &test.buffers[*b];
                if let Some(diff) = first_difference(got, want, spec.ty, super::values::Compare::Exact) {
                    let (a, z) = (points[rplan.point].name(), points[plan.point].name());
                    let show = |x: Option<u64>| x.map_or("nothing".to_string(), |x| format!("0x{x:x}"));
                    out.push((
                        i,
                        Failure::new(
                            "cross-mode",
                            format!(
                                "{{{a}, {z}}} disagree at {}[{}]: {} at {a}, {} at {z}",
                                spec.name,
                                diff.index,
                                show(diff.want),
                                show(diff.got)
                            ),
                        ),
                    ));
                    break;
                }
            }
        }
    }
    out
}

fn fold(p: &Prepared<'_>, target: &dyn Target, plans: &[Plan], judged: &[Done], test_index: usize) -> Vec<TestResult> {
    let test = p.test;
    let points = target.declaration().points();
    let mine: Vec<(usize, &Plan)> = plans.iter().enumerate().filter(|(_, pl)| pl.test == test_index).collect();
    let cross = cross_mode(&mine, judged, points, p.coords.len(), test);
    let mut out = Vec::new();
    for &pi in &p.points {
        let point = &points[pi];
        let mut r = TestResult::for_test(test, point.name(), Some(point.column()));
        if let Some(reason) = &p.skip {
            r.apply(Verdict::Skip(reason.clone()));
            out.push(r);
            continue;
        }
        let mut worst: Option<(Verdict, String)> = None;
        let mut skipped = 0usize;
        let mut interesting: Vec<Vec<u64>> = Vec::new();
        for &(i, plan) in mine.iter().filter(|(_, pl)| pl.point == pi) {
            r.runs += 1;
            let v = cross
                .iter()
                .find(|(c, _)| *c == i)
                .map_or_else(|| judged[i].judged.verdict().clone(), |(_, f)| Verdict::Fail(f.clone()));
            for t in &judged[i].judged.interesting {
                if !interesting.contains(t) {
                    interesting.push(t.clone());
                }
            }
            if matches!(v, Verdict::Skip(_)) {
                skipped += 1;
            }
            let rank = |v: &Verdict| match v {
                Verdict::Error(_) => 3,
                Verdict::Fail(_) => 2,
                Verdict::Skip(_) => 1,
                Verdict::Pass => 0,
            };
            if worst.as_ref().is_none_or(|(w, _)| rank(&v) > rank(w)) {
                worst = Some((v, p.coords[plan.coord].label.clone()));
            }
        }
        r.skipped_runs = skipped;
        interesting.sort();
        r.interesting = interesting;
        match worst {
            Some((Verdict::Skip(_), _)) if skipped < r.runs => r.apply(Verdict::Pass),
            Some((v, sweep)) => {
                r.sweep = sweep;
                r.apply(v);
            }
            None => r.apply(Verdict::Skip("no sweep value".into())),
        }
        // A point's own key wins over its column's; an empty id says the
        // point is expected to pass although its column is marked.
        let xfail = test
            .xfail()
            .get(point.name())
            .or_else(|| test.xfail().get(point.column().name()))
            .filter(|id| !id.is_empty())
            .cloned();
        r.apply_xfail(xfail);
        out.push(r);
    }
    for name in &p.absent {
        let mut r = TestResult::for_test(test, name, None);
        r.apply(Verdict::Skip(format!("the implementation has no point `{name}`")));
        out.push(r);
    }
    out
}
