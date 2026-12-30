// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The conformance runner against a scripted target: statuses, cross-mode
//! comparison, `xfail`, skips, refusals, progress, litmus sets, sweeps,
//! parameter binding, determinism, report formats and load errors (spec
//! chapter 17).

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]

mod support;

use openximx::conform::{
    load, run, Column, Declaration, Job, LoadError, NoProgressKind, Outcome, Param, Point, ProgressClass, Report,
    RunOptions, Stage, Status, Target,
};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A suite in a fresh temporary directory, from (stem, toml, ximx) triples.
struct TempSuite(PathBuf);

impl TempSuite {
    fn new(name: &str, files: &[(&str, &str, &str)]) -> TempSuite {
        let dir = std::env::temp_dir().join(format!("openximx-conform-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (stem, toml, ximx) in files {
            std::fs::write(dir.join(format!("{stem}.toml")), toml).unwrap();
            if !ximx.is_empty() {
                std::fs::write(dir.join(format!("{stem}.ximx")), ximx).unwrap();
            }
        }
        TempSuite(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempSuite {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const KERNEL: &str = ".ximx 0.1\n.kernel k\n    .params buffer\n    ld.arg r0, [0]\n    st.global.u32 [r0], 1\n";

/// The header of a test with one 2-word buffer `out`.
fn header(id: &str, extra: &str) -> String {
    format!(
        "format = 1\nid = \"{id}\"\ntitle = \"t\"\nspec = [\"modes-identical\"]\n{extra}\n[launch]\ngrid = [1, 1, 1]\nblock = [32, 1, 1]\n[[buffer]]\nname = \"out\"\ntype = \"u32\"\ncount = 2\ninit = \"zero\"\n"
    )
}

/// A target whose outcome is a function of the job; records every job.
struct Scripted<F: Fn(&Job<'_>) -> Outcome + Sync> {
    decl: Declaration,
    script: F,
    seen: Mutex<Vec<String>>,
}

impl<F: Fn(&Job<'_>) -> Outcome + Sync> Scripted<F> {
    fn new(script: F) -> Self {
        let decl = Declaration::new(
            "sim",
            vec![
                Point::new("simt", Column::Simt),
                Point::new("its", Column::Its),
                Point::new("mimd", Column::Mimd),
                Point::new("sisd", Column::Mimd).with_progress(ProgressClass::WeaklyParallel),
            ],
        )
        .with_capabilities(&["matrix"])
        .with_sgsizes(&[8, 32]);
        Scripted { decl, script, seen: Mutex::new(Vec::new()) }
    }
}

impl<F: Fn(&Job<'_>) -> Outcome + Sync> Target for Scripted<F> {
    fn describe(&self) -> String {
        "scripted 1".into()
    }

    fn declaration(&self) -> &Declaration {
        &self.decl
    }

    fn run(&self, job: &Job<'_>) -> Outcome {
        self.seen.lock().unwrap().push(format!("{} {} {:?} {:?}", job.test, job.point.name(), job.sgsize, job.params));
        (self.script)(job)
    }
}

fn words(w: &[u32]) -> Outcome {
    Outcome::Done { buffers: vec![w.iter().flat_map(|x| x.to_le_bytes()).collect()], detected: Vec::new() }
}

fn status(report: &Report, id: &str, point: &str) -> Status {
    report
        .results()
        .iter()
        .find(|r| r.id == id && r.point == point)
        .unwrap_or_else(|| panic!("no {id} at {point}"))
        .status
}

fn detail(report: &Report, id: &str, point: &str) -> String {
    report.results().iter().find(|r| r.id == id && r.point == point).unwrap().detail()
}

#[test]
fn a_planted_wrong_reduction_under_its_is_a_cross_mode_failure() {
    // No expected buffer: the columns must agree with each other.
    let t = header("c.cross", "") + "[expect]\nkind = \"identical\"\n";
    let suite = TempSuite::new("cross", &[("cross", &t, KERNEL)]);
    let target = Scripted::new(|j| if j.point.name() == "its" { words(&[496, 7]) } else { words(&[496, 6]) });
    let report = run(&load(suite.path()).unwrap(), Some(&target), &RunOptions::default());
    assert_eq!(status(&report, "c.cross", "simt"), Status::Pass);
    assert_eq!(status(&report, "c.cross", "its"), Status::Fail);
    let d = detail(&report, "c.cross", "its");
    assert!(d.starts_with("cross-mode: {simt, its} disagree at out[1]"), "{d}");
    assert_eq!(status(&report, "c.cross", "mimd"), Status::Pass);
    assert!(!report.passed());
}

/// Spec R17.4 and R17.4a (`conf-xfail-points`), R17.6a (`conf-release`).
#[test]
fn xfail_turns_a_failure_into_xfail_and_a_pass_into_a_loud_xpass() {
    let st = "[status]\ntoday = \"fail\"\nchecked = 2026-12-28\nwaits_on = [\"BUG-1\"]\n";
    let a = header("x.fails", &format!("xfail = {{ its = \"BUG-1\" }}\n{st}"))
        + "[expect]\nkind = \"identical\"\nout = [1, 2]\n";
    let b = header("x.passes", &format!("xfail = {{ sisd = \"BUG-1\" }}\n{st}"))
        + "[expect]\nkind = \"identical\"\nout = [1, 2]\n";
    let c = header("x.exempt", &format!("xfail = {{ mimd = \"BUG-1\", sisd = \"\" }}\n{st}"))
        + "[expect]\nkind = \"identical\"\nout = [1, 2]\n";
    let suite = TempSuite::new("xfail", &[("a", &a, KERNEL), ("b", &b, KERNEL), ("c", &c, KERNEL)]);
    let target = Scripted::new(|j| match (j.test, j.point.name()) {
        ("x.fails", "its") | ("x.exempt", "mimd") => words(&[1, 3]),
        _ => words(&[1, 2]),
    });
    let s = load(suite.path()).unwrap();
    let report = run(&s, Some(&target), &RunOptions::default());
    assert_eq!(status(&report, "x.fails", "its"), Status::Xfail);
    assert!(detail(&report, "x.fails", "its").starts_with("[BUG-1] expect-mismatch: out[1] = 0x3, expected 0x2"));
    assert_eq!(status(&report, "x.passes", "sisd"), Status::Xpass, "a point-name key wins over the column");
    assert_eq!(status(&report, "x.passes", "mimd"), Status::Pass);
    assert_eq!(status(&report, "x.exempt", "mimd"), Status::Xfail);
    assert_eq!(status(&report, "x.exempt", "sisd"), Status::Pass, "an empty id exempts the point");
    assert!(!report.passed(), "an XPASS fails the run");
    assert!(report.to_human().contains("waits on BUG-1"));

    let only_xfail = run(&s, Some(&target), &RunOptions::default().with_only(&["x.fails"]));
    assert!(only_xfail.passed());
    assert!(!run(&s, Some(&target), &RunOptions::default().with_only(&["x.fails"]).with_release(true)).passed());
}

#[test]
fn capabilities_named_points_and_modes_select_what_runs() {
    let a = header("s.cap", "requires = [\"channels\"]") + "[expect]\nkind = \"identical\"\nout = [1, 2]\n";
    let b = header("s.points", "points = [\"df-split\", \"its\"]") + "[expect]\nkind = \"identical\"\nout = [1, 2]\n";
    let c = header("s.modes", "modes = [\"simt\"]") + "[expect]\nkind = \"identical\"\nout = [1, 2]\n";
    let suite = TempSuite::new("select", &[("a", &a, KERNEL), ("b", &b, KERNEL), ("c", &c, KERNEL)]);
    let target = Scripted::new(|_| words(&[1, 2]));
    let report = run(&load(suite.path()).unwrap(), Some(&target), &RunOptions::default());
    assert_eq!(status(&report, "s.cap", "simt"), Status::Skip);
    assert!(detail(&report, "s.cap", "its").contains("requires capability `channels`"));
    assert_eq!(status(&report, "s.points", "its"), Status::Pass);
    assert_eq!(status(&report, "s.points", "df-split"), Status::Skip);
    assert_eq!(report.results().iter().filter(|r| r.id == "s.points").count(), 2);
    assert_eq!(report.results().iter().filter(|r| r.id == "s.modes").count(), 1);
    assert!(report.passed());
    let seen = target.seen.lock().unwrap();
    assert!(!seen.iter().any(|s| s.starts_with("s.cap")), "a skipped test never reaches the target");
}

#[test]
fn refusals_compare_stage_and_code() {
    let a = header("r.launch", "") + "[expect]\nkind = \"refused\"\nstage = \"launch\"\ncode = \"E603\"\n";
    let b = header("r.deadlock", "") + "[expect]\nkind = \"refused\"\nstage = \"run\"\ncode = \"E905\"\n";
    let c = header("r.override", "") + "[expect]\nkind = \"identical\"\nout = [1, 2]\n[expect.mimd]\nkind = \"refused\"\nstage = \"launch\"\ncode = \"E603\"\n";
    let suite = TempSuite::new("refused", &[("a", &a, KERNEL), ("b", &b, KERNEL), ("c", &c, KERNEL)]);
    let target = Scripted::new(|j| match (j.test, j.point.name()) {
        ("r.launch", "simt") => {
            Outcome::Refused { stage: Stage::Launch, code: Some("E603".into()), message: "no".into() }
        }
        ("r.launch", "its") => Outcome::Refused { stage: Stage::Launch, code: None, message: "no".into() },
        ("r.launch", _) => Outcome::Refused { stage: Stage::Run, code: Some("E603".into()), message: "no".into() },
        ("r.deadlock", _) => Outcome::NoProgress {
            kind: NoProgressKind::Deadlock,
            code: Some("E905".into()),
            at_line: None,
            message: "stuck".into(),
        },
        ("r.override", "mimd" | "sisd") => {
            Outcome::Refused { stage: Stage::Launch, code: Some("E603".into()), message: String::new() }
        }
        _ => words(&[1, 2]),
    });
    let report = run(&load(suite.path()).unwrap(), Some(&target), &RunOptions::default());
    assert_eq!(status(&report, "r.launch", "simt"), Status::Pass);
    assert_eq!(status(&report, "r.launch", "its"), Status::Fail);
    assert!(detail(&report, "r.launch", "its").contains("refused at launch (no code)"));
    assert_eq!(status(&report, "r.launch", "mimd"), Status::Fail);
    assert_eq!(status(&report, "r.deadlock", "its"), Status::Pass);
    for p in ["simt", "its", "mimd", "sisd"] {
        assert_eq!(status(&report, "r.override", p), Status::Pass, "{p}");
    }
}

#[test]
fn progress_kinds_and_the_weakly_parallel_class() {
    let t = header("p.spin", "")
        + "[expect]\nkind = \"progress\"\nprogress = \"terminates\"\nout = [1, 2]\n[expect.simt]\nprogress = \"may-hang\"\n\
           [expect.progress_class.weakly-parallel]\nprogress = \"no-progress\"\ncode = \"E906\"\n";
    let suite = TempSuite::new("progress", &[("p", &t, KERNEL)]);
    let target = Scripted::new(|j| match j.point.name() {
        "simt" | "mimd" => Outcome::Cap { cycles: 10 },
        "its" => words(&[1, 2]),
        _ => Outcome::NoProgress {
            kind: NoProgressKind::Livelock,
            code: Some("E906".into()),
            at_line: Some(9),
            message: String::new(),
        },
    });
    let report = run(&load(suite.path()).unwrap(), Some(&target), &RunOptions::default());
    assert_eq!(status(&report, "p.spin", "simt"), Status::Pass, "may-hang accepts the cap");
    assert_eq!(status(&report, "p.spin", "its"), Status::Pass);
    assert_eq!(status(&report, "p.spin", "mimd"), Status::Fail);
    assert!(detail(&report, "p.spin", "mimd").starts_with("cap:"));
    assert_eq!(status(&report, "p.spin", "sisd"), Status::Pass, "the class table applies at sisd only");
}

/// `never-completes` accepts the cycle cap and a right report, and nothing
/// else.
#[test]
fn a_kernel_that_never_completes_needs_no_report() {
    let t = header("p.dead", "")
        + "[expect]\nkind = \"progress\"\nprogress = \"never-completes\"\nat_line = 9\ncode = \"E906\"\n";
    let suite = TempSuite::new("never", &[("p", &t, KERNEL)]);
    let report = |line| Outcome::NoProgress {
        kind: NoProgressKind::Livelock,
        code: Some("E906".into()),
        at_line: Some(line),
        message: String::new(),
    };
    let target = Scripted::new(move |j| match j.point.name() {
        "simt" => Outcome::Cap { cycles: 10 },
        "its" => report(9),
        "mimd" => report(8),
        _ => words(&[1, 2]),
    });
    let report = run(&load(suite.path()).unwrap(), Some(&target), &RunOptions::default());
    assert_eq!(status(&report, "p.dead", "simt"), Status::Pass, "the report is optional");
    assert_eq!(status(&report, "p.dead", "its"), Status::Pass);
    assert_eq!(status(&report, "p.dead", "mimd"), Status::Fail, "a report names the right line");
    assert_eq!(status(&report, "p.dead", "sisd"), Status::Fail, "a completion fails");
}

#[test]
fn litmus_outcomes_over_instances_and_sweeps() {
    let t = "format = 1\nid = \"m.mp\"\nspec = [\"mm-A5\"]\n[launch]\ngrid = [1, 1, 1]\n\
             [[buffer]]\nname = \"out\"\ntype = \"u32\"\ncount = 4\n[[scalar]]\nname = \"step\"\nvalue = 0\n\
             [sweep]\n\"scalar.step\" = [0, 1, 2]\n[impl.sim.sweep]\nmodel = [\"a\", \"b\"]\n\
             [expect]\nkind = \"allowed\"\noutcome = [\"out[0]\", \"out[1]\"]\ninstances = { count = 2, stride = { out = 2 } }\n\
             allowed = [[0, 0], [1, 1], [0, 1]]\nforbidden = [[1, 0]]\ninteresting = [[0, 1]]\n";
    let k = ".ximx 0.1\n.kernel k\n    .params buffer, scalar\n    exit\n";
    let suite = TempSuite::new("litmus", &[("m", t, k)]);
    let target = Scripted::new(|j| {
        let step = match j.params[1] {
            Param::Word(w) => w,
            Param::Buffer(_) => 99,
            _ => 98,
        };
        let model = j.settings.iter().find(|s| s.key == "model").map(|s| s.value.to_string()).unwrap_or_default();
        match (j.point.name(), step, model.as_str()) {
            ("its", 2, "b") => words(&[0, 0, 1, 0]),
            ("simt", 1, _) => words(&[0, 1, 1, 1]),
            _ => words(&[0, 0, 1, 1]),
        }
    });
    let report = run(&load(suite.path()).unwrap(), Some(&target), &RunOptions::default());
    let its = report.results().iter().find(|r| r.id == "m.mp" && r.point == "its").unwrap();
    // Six sweep runs and the write probe.
    assert_eq!((its.status, its.runs), (Status::Fail, 7));
    assert_eq!(its.sweep, "scalar.step=2 model=b");
    assert!(its.detail().contains("instance 1 observed the forbidden outcome [1, 0]"), "{}", its.detail());
    let simt = report.results().iter().find(|r| r.id == "m.mp" && r.point == "simt").unwrap();
    assert_eq!((simt.status, simt.interesting.clone()), (Status::Pass, vec![vec![0, 1]]));
    assert_eq!(target.seen.lock().unwrap().len(), 4 * 7);
}

/// A litmus test that names an outcome word its kernel never writes fails
/// the write probe (`unwritten-outcome`), although every tuple of its sweep
/// runs is allowed: such a test would pass vacuously.
#[test]
fn a_litmus_outcome_word_the_kernel_never_writes_fails_the_write_probe() {
    let t = "format = 1\nid = \"m.vacuous\"\nspec = [\"mm-A5\"]\n[launch]\ngrid = [1, 1, 1]\n\
             [[buffer]]\nname = \"out\"\ntype = \"u32\"\ncount = 4\n\
             [expect]\nkind = \"allowed\"\noutcome = [\"out[0]\", \"out[1]\"]\ninstances = { count = 2, stride = { out = 2 } }\n\
             allowed = [[0, 0], [1, 0], [1, 1]]\nforbidden = [[0, 1]]\n";
    let k = ".ximx 0.1\n.kernel k\n    .params buffer\n    exit\n";
    let suite = TempSuite::new("vacuous", &[("m", t, k)]);
    // The kernel writes word 0 of each instance and leaves word 1 as given.
    let target = Scripted::new(|j| {
        let mut out = j.buffers[0].init.clone();
        for k in 0..2 {
            out[8 * k..8 * k + 4].copy_from_slice(&1u32.to_le_bytes());
        }
        Outcome::Done { buffers: vec![out], detected: Vec::new() }
    });
    let report = run(&load(suite.path()).unwrap(), Some(&target), &RunOptions::default());
    let r = report.results().iter().find(|r| r.id == "m.vacuous" && r.point == "simt").unwrap();
    assert_eq!((r.status, r.runs), (Status::Fail, 2));
    assert!(r.detail().starts_with("unwritten-outcome: instance 0 never wrote outcome word out[1]"), "{}", r.detail());
}

#[test]
fn sgsize_sweeps_resolve_their_overrides_and_skip_missing_values() {
    let t = "format = 1\nid = \"b.ballot\"\nspec = [\"tangled-C1\"]\n[launch]\ngrid = [1, 1, 1]\n\
             [[buffer]]\nname = \"out\"\ntype = \"u32\"\ncount = 2\n[params]\nsgsize = [8, 32, 64]\n\
             [expect]\nkind = \"identical\"\n[expect.\"sgsize=8\"]\nout = [\"8*2\"]\n[expect.\"sgsize=32\"]\nout = [32, 32]\n\
             [expect.\"sgsize=64\"]\nout = [64, 64]\n";
    let suite = TempSuite::new("sgsize", &[("b", t, KERNEL)]);
    let target = Scripted::new(|j| {
        let n = j.sgsize.unwrap();
        words(&[n, n])
    });
    let report = run(&load(suite.path()).unwrap(), Some(&target), &RunOptions::default());
    let r = report.results().iter().find(|r| r.id == "b.ballot" && r.point == "simt").unwrap();
    assert_eq!((r.status, r.runs, r.skipped_runs), (Status::Pass, 3, 1));
    assert!(r.detail().contains("1 of 3 sweep values skipped"));
}

#[test]
fn parameters_bind_by_kind_and_a_mismatch_reaches_the_target() {
    let t = "format = 1\nid = \"d.params\"\nspec = [\"prog-model-binding\"]\n[launch]\n\
             [[buffer]]\nname = \"out\"\ntype = \"u32\"\ncount = 2\n[[scalar]]\nname = \"s\"\nvalue = 7\n\
             [[scalar]]\nname = \"f\"\nvalue = 2\n[expect]\nkind = \"identical\"\nout = [1, 2]\n";
    let k = ".ximx 0.1\n.kernel k\n    .params scalar, buffer, float\n    exit\n";
    let short = "format = 1\nid = \"d.short\"\nspec = [\"app-a-args\"]\n[launch]\n[[buffer]]\nname = \"out\"\ntype = \"u32\"\ncount = 2\n\
                 [expect]\nkind = \"refused\"\nstage = \"launch\"\ncode = \"E506\"\n";
    let ks = ".ximx 0.1\n.kernel k\n    .params buffer, scalar\n    exit\n";
    let suite = TempSuite::new("params", &[("d", t, k), ("e", short, ks)]);
    let target = Scripted::new(|j| {
        if j.params.len() == 3 {
            assert_eq!(j.params, [Param::Word(7), Param::Buffer(0), Param::Word(2.0f32.to_bits())]);
            words(&[1, 2])
        } else {
            assert_eq!(j.params, [Param::Buffer(0)]);
            Outcome::Refused { stage: Stage::Launch, code: Some("E506".into()), message: String::new() }
        }
    });
    let report = run(&load(suite.path()).unwrap(), Some(&target), &RunOptions::default().with_columns(&[Column::Simt]));
    assert!(report.passed(), "{}", report.to_human());
    assert_eq!(report.results().len(), 2);
}

#[test]
fn reports_are_deterministic_and_well_formed() {
    let mut files = Vec::new();
    for i in 0..12 {
        let body = header(&format!("d.t{i:02}"), "") + "[expect]\nkind = \"identical\"\nout = [1, 2]\n";
        files.push((format!("t{i:02}"), body));
    }
    let refs: Vec<(&str, &str, &str)> = files.iter().map(|(s, b)| (s.as_str(), b.as_str(), KERNEL)).collect();
    let suite = TempSuite::new("determinism", &refs);
    let s = load(suite.path()).unwrap();
    let target = Scripted::new(|j| if j.test.ends_with('7') { words(&[1, 9]) } else { words(&[1, 2]) });
    let one = run(&s, Some(&target), &RunOptions::default());
    let four = run(&s, Some(&target), &RunOptions::default().with_jobs(4));
    assert_eq!(one.to_json(), four.to_json());
    assert_eq!(one.to_human(), four.to_human());
    let json: serde_json::Value = serde_json::from_str(&one.to_json()).unwrap();
    assert_eq!(json["format"], 1);
    assert_eq!(json["counts"]["its"]["fail"], 1);
    assert_eq!(json["results"].as_array().unwrap().len(), 12 * 4);
    let junit = one.to_junit();
    assert_eq!(junit.matches("<testsuite ").count(), 4);
    assert_eq!(junit.matches("<failure ").count(), 4);
}

#[test]
fn a_panicking_target_is_an_error() {
    let t = header("e.panic", "") + "[expect]\nkind = \"identical\"\nout = [1, 2]\n";
    let suite = TempSuite::new("panic", &[("e", &t, KERNEL)]);
    let target = Scripted::new(|j| if j.point.name() == "its" { panic!("boom") } else { words(&[1, 2]) });
    let report = run(&load(suite.path()).unwrap(), Some(&target), &RunOptions::default());
    assert_eq!(status(&report, "e.panic", "its"), Status::Error);
    assert!(detail(&report, "e.panic", "its").contains("boom"));
}

fn load_error(name: &str, toml: &str, ximx: &str) -> String {
    let suite = TempSuite::new(name, &[("t", toml, ximx)]);
    match load(suite.path()) {
        Err(e) => e.to_string(),
        Ok(_) => panic!("{name} loaded"),
    }
}

#[test]
fn malformed_tests_are_load_errors() {
    let base = header("l.bad", "");
    let e =
        load_error("unknown", &(base.clone() + "[expect]\nkind = \"identical\"\nout = [1, 2]\nouts = [1]\n"), KERNEL);
    assert!(e.contains("`expect.outs`: unknown key"), "{e}");
    let e = load_error("length", &(base.clone() + "[expect]\nkind = \"identical\"\nout = [1]\n"), KERNEL);
    assert!(e.contains("`expect.out`: the list has 1 elements; the buffer has 2"), "{e}");
    let e = load_error("kind", &(base.clone() + "[expect]\nkind = \"same\"\n"), KERNEL);
    assert!(e.contains("unknown kind `same`"), "{e}");
    let st = "xfail = { its = \"A\" }\n[status]\ntoday = \"fail\"\nchecked = 2026-12-28\nwaits_on = [\"B\"]\n";
    let e = load_error("waits", &(header("l.w", st) + "[expect]\nkind = \"identical\"\n"), KERNEL);
    assert!(e.contains("`xfail.its`: `A` is not in status.waits_on"), "{e}");
    let sweep =
        "[[scalar]]\nname = \"s\"\nvalue = 0\n[sweep]\n\"scalar.s\" = [0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16]\n\
                 [impl.x.sweep]\nm = [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16]\n[expect]\nkind = \"identical\"\n";
    let e = load_error("cap", &(base.clone() + sweep), KERNEL);
    assert!(e.contains("the sweep has 272 points; at most 256"), "{e}");
    let e = load_error(
        "anchor",
        "format = 1\nid = \"l.a\"\nspec = []\n[expect]\nkind = \"static\"\nroundtrip = \"identity\"\n",
        KERNEL,
    );
    assert!(e.contains("at least one anchor"), "{e}");
    let e = load_error(
        "override",
        &(base.clone() + "[expect]\nkind = \"identical\"\n[expect.its]\nkind = \"refused\"\n"),
        KERNEL,
    );
    assert!(e.contains("expected assemble, check, launch or run (resolved for its"), "{e}");
    let e = load_error("unpaired", &base, "");
    assert!(e.contains("the other file is missing"), "{e}");
    let suite = TempSuite::new(
        "dup",
        &[
            ("a", &(header("l.d", "") + "[expect]\nkind = \"ub\"\n"), KERNEL),
            ("b", &(header("l.d", "") + "[expect]\nkind = \"ub\"\n"), KERNEL),
        ],
    );
    assert!(matches!(load(suite.path()), Err(LoadError::DuplicateId { .. })));
}

#[test]
fn toolchain_kinds_run_without_a_target() {
    let s = "format = 1\nid = \"t.static\"\nspec = [\"cf-R10.2\"]\n[expect]\nkind = \"static\"\nreconv = [{ branch_line = 5, at_line = 8 }]\n\
             uniform = [{ line = 3, value = false }]\ndivergent = [{ branch_line = 5, value = true }]\nroundtrip = \"identity\"\n";
    let k = ".ximx 0.1\n.kernel k\n    mov r1, %lane\n    cmp.lt.u32 p0, r1, 4\n    @p0 bra J\n    add r2, r1, 1\nJ:\n    add r3, r1, 2\n    exit\n";
    let wrong = "format = 1\nid = \"t.wrong\"\nspec = [\"cf-R10.2\"]\n[expect]\nkind = \"static\"\nreconv = [{ branch_line = 5, at = \"none\" }]\n";
    let r = "format = 1\nid = \"t.refused\"\nspec = [\"text-lexical\"]\n[expect]\nkind = \"refused\"\nstage = \"assemble\"\ncode = \"E103\"\nline = 3\n";
    let bad = ".ximx 0.1\n.kernel k\n    mvo r0, 1\n";
    let suite = TempSuite::new("toolchain", &[("s", s, k), ("w", wrong, k), ("r", r, bad)]);
    let report = run(&load(suite.path()).unwrap(), None, &RunOptions::default());
    assert_eq!(status(&report, "t.static", "toolchain"), Status::Pass, "{}", report.to_human());
    assert_eq!(status(&report, "t.refused", "toolchain"), Status::Pass, "{}", report.to_human());
    assert_eq!(status(&report, "t.wrong", "toolchain"), Status::Fail);
    assert!(detail(&report, "t.wrong", "toolchain").contains("reconverges at line 8, expected none"));
}

/// Spec R17.6b (`conf-empty-run`).
#[test]
fn runs_that_run_nothing_fail() {
    let st = "format = 1\nid = \"n.static\"\nspec = [\"text-version\"]\n[expect]\nkind = \"static\"\nroundtrip = \"identity\"\n";
    let suite = TempSuite::new("empty", &[("s", st, KERNEL)]);
    let s = load(suite.path()).unwrap();
    let target = Scripted::new(|_| words(&[1, 2]));
    // Only toolchain results although a target was given.
    let r = run(&s, Some(&target), &RunOptions::default());
    assert!(!r.passed() && r.problems() == ["no test ran on the implementation"], "{:?}", r.problems());
    // The same suite without a target passes.
    assert!(run(&s, None, &RunOptions::default()).passed());
    // A selection that matches nothing.
    let r = run(&s, None, &RunOptions::default().with_only(&["no.such.*"]));
    assert!(!r.passed());
    assert_eq!(r.problems(), ["the selection no.such.* matches no test"]);
    assert!(r.to_human().contains("error: the selection no.such.* matches no test"));
    // An implementation that declares no points.
    let t = header("n.run", "") + "[expect]\nkind = \"identical\"\nout = [1, 2]\n";
    let suite = TempSuite::new("nopoints", &[("t", &t, KERNEL)]);
    let mut empty = Scripted::new(|_| words(&[1, 2]));
    empty.decl = Declaration::new("sim", Vec::new());
    let r = run(&load(suite.path()).unwrap(), Some(&empty), &RunOptions::default());
    assert!(!r.passed());
    assert!(r.problems().contains(&"the implementation `sim` declares no points".to_string()), "{:?}", r.problems());
}

/// Spec R17.4a (`conf-xfail-points`).
#[test]
fn xfail_keys_must_name_a_column_or_point() {
    let st = "[status]\ntoday = \"fail\"\nchecked = 2026-12-28\nwaits_on = [\"BUG-1\"]\n";
    let t = header("k.typo", &format!("xfail = {{ itss = \"BUG-1\" }}\n{st}"))
        + "[expect]\nkind = \"identical\"\nout = [1, 2]\n";
    let suite = TempSuite::new("keys", &[("t", &t, KERNEL)]);
    let target = Scripted::new(|_| words(&[1, 2]));
    let r = run(&load(suite.path()).unwrap(), Some(&target), &RunOptions::default());
    assert!(!r.passed());
    assert_eq!(r.problems(), ["k.typo: xfail key `itss` names no column or point of `sim`"]);
}

#[test]
fn unchecked_fields_and_unlisted_marks_are_load_errors() {
    let e =
        load_error("nostatus", &(header("m.a", "xfail = { its = \"BUG-1\" }") + "[expect]\nkind = \"ub\"\n"), KERNEL);
    assert!(e.contains("`xfail.its`: a test with an xfail id has a [status]"), "{e}");
    let e = load_error("badkey", &(header("m.b", "xfail = { \"a b\" = \"\" }") + "[expect]\nkind = \"ub\"\n"), KERNEL);
    assert!(e.contains("a key is a column, `toolchain` or a point name"), "{e}");
    let launch_line =
        header("m.c", "") + "[expect]\nkind = \"refused\"\nstage = \"launch\"\ncode = \"E603\"\nline = 4\n";
    let e = load_error("line", &launch_line, KERNEL);
    assert!(e.contains("`line` is checked only for an assemble or check refusal"), "{e}");
    let col = "format = 1\nid = \"m.d\"\nspec = [\"text-lexical\"]\n[expect]\nkind = \"refused\"\nstage = \"assemble\"\ncode = \"E103\"\ncol = 5\n";
    let e = load_error("col", col, KERNEL);
    assert!(e.contains("`expect.col`: unknown key"), "{e}");
    let big = "format = 1\nid = \"m.e\"\nspec = [\"x\"]\n[launch]\n[[buffer]]\nname = \"out\"\ntype = \"u32\"\ncount = 4294967295\n[expect]\nkind = \"ub\"\n";
    let e = load_error("big", big, KERNEL);
    assert!(e.contains("a buffer holds at most"), "{e}");
}

#[test]
fn the_json_report_matches_its_schema() {
    let schema: serde_json::Value = serde_json::from_str(include_str!("../conformance/schema/conform-1.json")).unwrap();
    let st = "[status]\ntoday = \"fail\"\nchecked = 2026-12-28\nwaits_on = [\"BUG-1\"]\n";
    let a = header("j.fail", &format!("xfail = {{ its = \"BUG-1\" }}\n{st}"))
        + "[expect]\nkind = \"identical\"\nout = [1, 2]\n";
    let b = header("j.skip", "requires = [\"channels\"]") + "[expect]\nkind = \"identical\"\nout = [1, 2]\n";
    let c = "format = 1\nid = \"j.static\"\nspec = [\"text-version\"]\n[expect]\nkind = \"static\"\nroundtrip = \"identity\"\n";
    let suite = TempSuite::new("schema", &[("a", &a, KERNEL), ("b", &b, KERNEL), ("c", c, KERNEL)]);
    let s = load(suite.path()).unwrap();
    let target = Scripted::new(|j| match j.point.name() {
        "its" | "mimd" => words(&[1, 3]),
        "sisd" => panic!("an error result"),
        _ => words(&[1, 2]),
    });
    let report = run(&s, Some(&target), &RunOptions::default());
    for r in [report, run(&s, None, &RunOptions::default().with_only(&["none"]))] {
        let json: serde_json::Value = serde_json::from_str(&r.to_json()).unwrap();
        support::schema::validate(&schema, &schema, &json, "$");
    }
}

/// A point that skips every run also skips a litmus test's write probe: the
/// result is SKIP, not a FAIL of the probe (regression: simpipe's `simd`
/// point before its engine support).
#[test]
fn a_skipped_point_skips_the_write_probe_too() {
    let t = "format = 1\nid = \"w.mp\"\nspec = [\"mm-A5\"]\n[launch]\ngrid = [1, 1, 1]\n\
             [[buffer]]\nname = \"out\"\ntype = \"u32\"\ncount = 2\n\
             [expect]\nkind = \"allowed\"\noutcome = [\"out[0]\", \"out[1]\"]\nallowed = [[0, 0], [1, 1]]\n";
    let suite = TempSuite::new("probe-skip", &[("w", t, KERNEL)]);
    let target =
        Scripted::new(|j| if j.point.name() == "sisd" { Outcome::Skip("no sisd".into()) } else { words(&[1, 1]) });
    let report = run(&load(suite.path()).unwrap(), Some(&target), &RunOptions::default());
    assert_eq!(status(&report, "w.mp", "sisd"), Status::Skip, "{}", report.to_human());
    assert_eq!(status(&report, "w.mp", "simt"), Status::Pass);
    assert!(report.passed(), "{}", report.to_human());
}
