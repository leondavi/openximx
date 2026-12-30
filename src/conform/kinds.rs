// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Judging one launch's [`Outcome`] against a resolved expectation, kind
//! by kind (spec R17.2; FORMAT.md §3).
//!
//! | Kind | PASS when the launch |
//! |---|---|
//! | `identical`, `per-mode` | completed with every expected buffer equal (unexpected buffers are compared across points afterwards, see `super::runner`) |
//! | `refused` | was refused at the expected stage, with the expected code when one is given |
//! | `allowed` | completed, and every instance's outcome tuple is allowed and none is forbidden; in the write probe ([`written`]), every outcome word was written |
//! | `progress` | `terminates`: completed (with matching buffers); `no-progress`: stopped with a deadlock or livelock report (never the cap), naming `at_line` and the code when given; `never-completes`: such a report, or the cap; `may-hang`: anything but a crash |
//! | `ub` | did not crash (any result, refusal, report or cap); with detector checking on, the named detector fired |
//!
//! [`Outcome::Unsupported`] is a FAIL (the implementation cannot run what
//! the test asks), [`Outcome::Skip`] a SKIP and [`Outcome::Crash`] an ERROR,
//! whatever the kind. Each check is O(size of the buffers it compares).

use super::expect::{Check, Litmus, ProgressWant, Refusal, Values};
use super::format::BufferSpec;
use super::target::{Outcome, Stage};
use super::values::{element, first_difference};
use std::fmt;

/// Why a run failed: a short tag and a sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    tag: &'static str,
    text: String,
}

impl Failure {
    pub(crate) fn new(tag: &'static str, text: impl Into<String>) -> Failure {
        Failure { tag, text: text.into() }
    }

    /// The tag: `expect-mismatch`, `cross-mode`, `wrong-refusal`, `cap`,
    /// `unexpected-outcome`, `forbidden`, `not-allowed`, `setup`,
    /// `analysis` or `encoding`.
    #[must_use]
    pub fn tag(&self) -> &'static str {
        self.tag
    }

    /// What happened, in one sentence.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.tag, self.text)
    }
}

/// The verdict on one run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Pass,
    Fail(Failure),
    Skip(String),
    Error(String),
}

/// A run's verdict plus what the runner needs afterwards.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Judged {
    pub(crate) verdict: Option<Verdict>,
    /// Buffers without an expectation, by index, for the cross-point
    /// comparison of `identical` tests.
    pub(crate) unexpected: Vec<(usize, Vec<u8>)>,
    /// `interesting` outcome tuples that were observed.
    pub(crate) interesting: Vec<Vec<u64>>,
}

impl Judged {
    fn of(v: Verdict) -> Judged {
        Judged { verdict: Some(v), ..Judged::default() }
    }

    pub(crate) fn verdict(&self) -> &Verdict {
        self.verdict.as_ref().unwrap_or(&Verdict::Pass)
    }
}

fn fail(tag: &'static str, text: impl Into<String>) -> Judged {
    Judged::of(Verdict::Fail(Failure::new(tag, text)))
}

/// A short description of an outcome, for failure messages.
pub(crate) fn describe(o: &Outcome) -> String {
    let code = |c: &Option<String>| c.as_deref().map_or("no code".to_string(), str::to_string);
    match o {
        Outcome::Done { .. } => "completed".into(),
        Outcome::Refused { stage, code: c, message } => {
            format!("refused at {stage} ({}): {}", code(c), first_line(message))
        }
        Outcome::NoProgress { kind, code: c, at_line, message } => format!(
            "stopped with a {kind} report ({}{}): {}",
            code(c),
            at_line.map(|l| format!(", line {l}")).unwrap_or_default(),
            first_line(message)
        ),
        Outcome::Cap { cycles } => format!("reached the cycle cap after {cycles} cycles"),
        Outcome::Unsupported(m) => format!("could not be set up: {m}"),
        Outcome::Skip(m) => format!("skipped: {m}"),
        Outcome::Crash(m) => format!("crashed: {m}"),
    }
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or_default()
}

/// Judges `outcome` against `check`; `buffers` are the test's buffers.
pub(crate) fn judge(
    check: &Check,
    identical: bool,
    outcome: &Outcome,
    buffers: &[BufferSpec],
    detectors: bool,
) -> Judged {
    match outcome {
        Outcome::Skip(m) => return Judged::of(Verdict::Skip(m.clone())),
        Outcome::Crash(m) => return Judged::of(Verdict::Error(m.clone())),
        Outcome::Unsupported(m) => return fail("setup", m.clone()),
        _ => {}
    }
    match check {
        Check::Values(v) => match outcome {
            Outcome::Done { buffers: got, .. } => values(v, identical, got, buffers),
            o => fail("unexpected-outcome", format!("{}, expected completion", describe(o))),
        },
        Check::Refused(r) => refused(r, outcome),
        Check::Allowed(l) => match outcome {
            Outcome::Done { buffers: got, .. } => litmus(l, got, buffers),
            o => fail("unexpected-outcome", format!("{}, expected completion", describe(o))),
        },
        Check::Progress { want, at_line, code, values: v } => {
            progress(*want, *at_line, code.as_deref(), v, outcome, buffers)
        }
        Check::Ub { detect } => match (outcome, detect) {
            (Outcome::Done { detected, .. }, Some(d)) if detectors && !detected.contains(d) => {
                fail("unexpected-outcome", format!("detector {d} did not fire"))
            }
            (Outcome::Refused { .. } | Outcome::NoProgress { .. } | Outcome::Cap { .. } | Outcome::Done { .. }, _) => {
                Judged::of(Verdict::Pass)
            }
            (o, _) => fail("unexpected-outcome", describe(o)),
        },
        Check::Diagnostic { .. } | Check::Static(_) => {
            Judged::of(Verdict::Error("a toolchain expectation was sent to an implementation".into()))
        }
    }
}

/// Compares buffers with their expectations; collects the unexpected ones.
fn values(v: &Values, identical: bool, got: &[Vec<u8>], buffers: &[BufferSpec]) -> Judged {
    if got.len() != buffers.len() {
        return Judged::of(Verdict::Error(format!("the target returned {} buffers for {}", got.len(), buffers.len())));
    }
    let mut j = Judged::default();
    for (i, (b, g)) in buffers.iter().zip(got).enumerate() {
        match &v.buffers[i] {
            Some(want) => {
                if let Some(d) = first_difference(g, want, b.ty, v.compare[i]) {
                    let show = |x: Option<u64>| x.map_or("nothing".to_string(), |x| format!("0x{x:x}"));
                    return fail(
                        "expect-mismatch",
                        format!("{}[{}] = {}, expected {}", b.name, d.index, show(d.got), show(d.want)),
                    );
                }
            }
            None if identical => j.unexpected.push((i, g.clone())),
            None => {}
        }
    }
    j.verdict = Some(Verdict::Pass);
    j
}

fn refused(r: &Refusal, o: &Outcome) -> Judged {
    let want = format!("{}{}", r.stage, r.code.as_deref().map(|c| format!(" {c}")).unwrap_or_default());
    match o {
        Outcome::Refused { stage, code, message } => {
            let same_stage = *stage == r.stage || (r.stage == Stage::Check && *stage == Stage::Assemble);
            let same_code = r.code.is_none() || code.as_deref() == r.code.as_deref();
            let text_ok = r.message_contains.as_deref().is_none_or(|m| message.contains(m));
            if same_stage && same_code && text_ok {
                Judged::of(Verdict::Pass)
            } else {
                fail("wrong-refusal", format!("{}, expected {want}", describe(o)))
            }
        }
        Outcome::NoProgress { code: Some(c), message, .. }
            if r.stage == Stage::Run
                && r.code.as_deref() == Some(c.as_str())
                && r.message_contains.as_deref().is_none_or(|m| message.contains(m)) =>
        {
            Judged::of(Verdict::Pass)
        }
        o => fail("wrong-refusal", format!("{}, expected a refusal at {want}", describe(o))),
    }
}

/// The byte the runner fills a litmus test's outcome words with in its
/// write probe (`super::runner`): a word that still holds it after the
/// launch was never written by the kernel. `0xA5` repeated (0xA5A5A5A5 for
/// a 32-bit word) is no plausible litmus value.
pub(crate) const UNWRITTEN: u8 = 0xA5;

/// The outcome-word value [`UNWRITTEN`] gives an element of `size` bytes.
fn unwritten_value(size: usize) -> u64 {
    let mut b = [0u8; 8];
    b[..size].fill(UNWRITTEN);
    u64::from_le_bytes(b)
}

/// Judges the write probe of litmus test `l`: a launch whose outcome words
/// were filled with [`UNWRITTEN`]. Every outcome word of every instance
/// must have been written; a word that still holds the fill means the test
/// names a word its kernel never stores, and could never observe a
/// forbidden outcome. O(instances × outcome words).
pub(crate) fn written(l: &Litmus, outcome: &Outcome, buffers: &[BufferSpec]) -> Judged {
    let got = match outcome {
        Outcome::Done { buffers: got, .. } => got,
        // As for every other run: a point that cannot run the probe skips
        // it, a target failure is an error, an impossible setup a failure.
        Outcome::Skip(m) => return Judged::of(Verdict::Skip(m.clone())),
        Outcome::Crash(m) => return Judged::of(Verdict::Error(m.clone())),
        Outcome::Unsupported(m) => return fail("setup", m.clone()),
        o => return fail("unexpected-outcome", format!("{} in the write probe, expected completion", describe(o))),
    };
    for k in 0..l.instances {
        for &(b, i) in &l.outcome {
            let spec = &buffers[b];
            let idx = i + k * l.strides[b];
            match got.get(b).and_then(|g| element(g, idx, spec.ty.size())) {
                None => return Judged::of(Verdict::Error("the target returned buffers shorter than declared".into())),
                Some(v) if v == unwritten_value(spec.ty.size()) => {
                    return fail(
                        "unwritten-outcome",
                        format!(
                            "instance {k} never wrote outcome word {}[{idx}] (it still holds the probe fill 0x{v:x})",
                            spec.name
                        ),
                    )
                }
                Some(_) => {}
            }
        }
    }
    Judged::of(Verdict::Pass)
}

/// The outcome tuple of instance `k`.
fn tuple(l: &Litmus, got: &[Vec<u8>], buffers: &[BufferSpec], k: usize) -> Option<Vec<u64>> {
    l.outcome.iter().map(|&(b, i)| element(got.get(b)?, i + k * l.strides[b], buffers[b].ty.size())).collect()
}

fn litmus(l: &Litmus, got: &[Vec<u8>], buffers: &[BufferSpec]) -> Judged {
    let mut j = Judged::default();
    for k in 0..l.instances {
        let Some(t) = tuple(l, got, buffers, k) else {
            return Judged::of(Verdict::Error("the target returned buffers shorter than declared".into()));
        };
        if l.forbidden.contains(&t) {
            return fail("forbidden", format!("instance {k} observed the forbidden outcome {t:?}"));
        }
        if !l.allowed.contains(&t) {
            return fail("not-allowed", format!("instance {k} observed {t:?}, which is not in the allowed set"));
        }
        if l.interesting.contains(&t) && !j.interesting.contains(&t) {
            j.interesting.push(t);
        }
    }
    j.verdict = Some(Verdict::Pass);
    j
}

fn progress(
    want: ProgressWant,
    at_line: Option<u32>,
    code: Option<&str>,
    v: &Values,
    o: &Outcome,
    buffers: &[BufferSpec],
) -> Judged {
    match (want, o) {
        (ProgressWant::MayHang, _) | (ProgressWant::NeverCompletes, Outcome::Cap { .. }) => Judged::of(Verdict::Pass),
        (ProgressWant::Terminates, Outcome::Done { buffers: got, .. }) => values(v, false, got, buffers),
        (ProgressWant::Terminates, Outcome::Cap { .. }) => {
            fail("cap", format!("{}, expected termination", describe(o)))
        }
        (ProgressWant::Terminates, o) => fail("unexpected-outcome", format!("{}, expected termination", describe(o))),
        (ProgressWant::NoProgress | ProgressWant::NeverCompletes, Outcome::NoProgress { code: c, at_line: l, .. }) => {
            if code.is_some() && c.as_deref() != code {
                fail("wrong-refusal", format!("{}, expected code {}", describe(o), code.unwrap_or_default()))
            } else if at_line.is_some() && *l != at_line {
                fail(
                    "wrong-refusal",
                    format!("{}, expected a report naming line {}", describe(o), at_line.unwrap_or(0)),
                )
            } else {
                Judged::of(Verdict::Pass)
            }
        }
        (ProgressWant::NoProgress, Outcome::Cap { .. }) => {
            fail("cap", format!("{}; a lack of progress must be reported, never stopped by the cap", describe(o)))
        }
        (ProgressWant::NoProgress, o) => {
            fail("unexpected-outcome", format!("{}, expected a deadlock or livelock report", describe(o)))
        }
        (ProgressWant::NeverCompletes, o) => {
            fail("unexpected-outcome", format!("{}, but no execution of this kernel ends", describe(o)))
        }
    }
}
