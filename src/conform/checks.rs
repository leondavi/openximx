// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! What a resolved expectation checks, kind by kind ([`Check`]), and the
//! parsers of its fields that need no buffer (FORMAT.md §3).
//!
//! `super::expect` merges the override layers into one table and builds a
//! [`Check`] from it; `super::kinds` and `super::toolchain` judge outcomes
//! against it.

use super::fields::{to_u32, FieldError};
use super::target::Stage;
use super::values::Compare;
use toml::{Table, Value as Toml};

/// What a `refused` test expects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub(crate) stage: Stage,
    pub(crate) code: Option<String>,
    pub(crate) message_contains: Option<String>,
    pub(crate) line: Option<u32>,
}

/// A branch named by a `static` assertion: its source line or its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Line(u32),
    Label(String),
}

/// One reconvergence assertion: the branch, and its reconvergence point
/// (`None`: no reconvergence point, R10.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reconv {
    pub(crate) branch: Place,
    pub(crate) at: Option<Place>,
}

/// What a `static` test asserts about the toolchain's analysis.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct StaticCheck {
    pub(crate) reconv: Vec<Reconv>,
    /// `uniform = [{ line, value }]`: the instruction's result is uniform.
    pub(crate) uniform: Vec<(u32, bool)>,
    /// `divergent = [{ branch, value }]`: the branch is divergent.
    pub(crate) divergent: Vec<(Place, bool)>,
    /// `roundtrip = "identity"` (R7.4).
    pub(crate) roundtrip: bool,
}

/// One word of a litmus outcome: buffer index and element index.
pub(crate) type WordRef = (usize, usize);

/// What an `allowed` (litmus) test expects (FORMAT.md §3; README
/// `instances`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Litmus {
    pub(crate) outcome: Vec<WordRef>,
    pub(crate) allowed: Vec<Vec<u64>>,
    pub(crate) forbidden: Vec<Vec<u64>>,
    pub(crate) interesting: Vec<Vec<u64>>,
    /// Independent instances per launch.
    pub(crate) instances: usize,
    /// Per buffer, the element stride between instances.
    pub(crate) strides: Vec<usize>,
}

/// What a `progress` test expects of a column (FORMAT.md §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProgressWant {
    Terminates,
    NoProgress,
    NeverCompletes,
    MayHang,
}

/// Expected buffer contents (`None`: not compared) and comparison modes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Values {
    pub(crate) buffers: Vec<Option<Vec<u8>>>,
    pub(crate) compare: Vec<Compare>,
}

/// One expectation, resolved for a column, point and sweep value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Check {
    Values(Values),
    Refused(Refusal),
    Diagnostic { codes: Vec<String>, lines: Vec<u32>, strict: bool },
    Static(StaticCheck),
    Allowed(Litmus),
    Progress { want: ProgressWant, at_line: Option<u32>, code: Option<String>, values: Values },
    Ub { detect: Option<String> },
}

pub(crate) fn opt_u32(t: &Table, key: &str) -> Result<Option<u32>, FieldError> {
    t.get(key)
        .map(|v| to_u32(v).ok_or_else(|| (key.to_string(), "expected a non-negative integer".to_string())))
        .transpose()
}

pub(crate) fn opt_code(t: &Table, key: &str) -> Result<Option<String>, FieldError> {
    match t.get(key) {
        None => Ok(None),
        Some(Toml::String(s)) if is_code(s) => Ok(Some(s.clone())),
        Some(_) => Err((key.to_string(), "expected a diagnostic code such as \"E603\"".into())),
    }
}

/// A diagnostic code: a letter (E, W, N, X) and three digits.
fn is_code(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 4 && b"EWNX".contains(&b[0]) && b[1..].iter().all(u8::is_ascii_digit)
}

pub(crate) fn strings(t: &Table, key: &str) -> Result<Vec<String>, FieldError> {
    match t.get(key) {
        None => Ok(Vec::new()),
        Some(v) => v
            .as_array()
            .and_then(|a| a.iter().map(|x| x.as_str().map(str::to_string)).collect::<Option<Vec<_>>>())
            .ok_or_else(|| (key.to_string(), "expected a list of strings".to_string())),
    }
}

pub(crate) fn u32s(t: &Table, key: &str) -> Result<Vec<u32>, FieldError> {
    match t.get(key) {
        None => Ok(Vec::new()),
        Some(v) => v
            .as_array()
            .and_then(|a| a.iter().map(to_u32).collect::<Option<Vec<_>>>())
            .ok_or_else(|| (key.to_string(), "expected a list of line numbers".to_string())),
    }
}

pub(crate) fn refusal(t: &mut Table) -> Result<Refusal, FieldError> {
    let stage_name = t.get("stage").and_then(Toml::as_str).unwrap_or_default();
    let stage = Stage::parse(stage_name)
        .ok_or_else(|| ("stage".to_string(), "expected assemble, check, launch or run".to_string()))?;
    let code = opt_code(t, "code")?;
    let message_contains = match t.get("message_contains") {
        None => None,
        Some(v) => {
            Some(v.as_str().ok_or(("message_contains".to_string(), "expected a string".to_string()))?.to_string())
        }
    };
    let line = opt_u32(t, "line")?;
    Ok(Refusal { stage, code, message_contains, line })
}

fn place(v: Option<&Toml>, line: Option<&Toml>, what: &str) -> Result<Option<Place>, FieldError> {
    match (v, line) {
        (Some(Toml::String(s)), None) => Ok(Some(Place::Label(s.clone()))),
        (None, Some(l)) => to_u32(l)
            .map(|n| Some(Place::Line(n)))
            .ok_or_else(|| (format!("{what}_line"), "expected a line number".to_string())),
        (None, None) => Ok(None),
        _ => Err((what.to_string(), format!("give either `{what}` (a label) or `{what}_line`"))),
    }
}

pub(crate) fn static_check(t: &Table) -> Result<StaticCheck, FieldError> {
    let mut s = StaticCheck::default();
    let list = |key: &str| -> Result<Vec<Table>, FieldError> {
        match t.get(key) {
            None => Ok(Vec::new()),
            Some(v) => v
                .as_array()
                .and_then(|a| a.iter().map(|x| x.as_table().cloned()).collect::<Option<Vec<_>>>())
                .ok_or_else(|| (key.to_string(), "expected a list of tables".to_string())),
        }
    };
    for r in list("reconv")? {
        let branch = place(r.get("branch"), r.get("branch_line"), "branch")?
            .ok_or(("reconv.branch".to_string(), "missing".to_string()))?;
        let at = match r.get("at") {
            Some(Toml::String(s)) if s == "none" => None,
            at => Some(place(at, r.get("at_line"), "at")?.ok_or(("reconv.at".to_string(), "missing".to_string()))?),
        };
        s.reconv.push(Reconv { branch, at });
    }
    for u in list("uniform")? {
        let line = u.get("line").and_then(to_u32).ok_or(("uniform.line".to_string(), "missing".to_string()))?;
        let value = u
            .get("value")
            .and_then(Toml::as_bool)
            .ok_or(("uniform.value".to_string(), "expected a boolean".to_string()))?;
        s.uniform.push((line, value));
    }
    for d in list("divergent")? {
        let branch = place(d.get("branch"), d.get("branch_line"), "branch")?
            .ok_or(("divergent.branch".to_string(), "missing".to_string()))?;
        let value = d
            .get("value")
            .and_then(Toml::as_bool)
            .ok_or(("divergent.value".to_string(), "expected a boolean".to_string()))?;
        s.divergent.push((branch, value));
    }
    s.roundtrip = match t.get("roundtrip") {
        None => false,
        Some(Toml::String(r)) if r == "identity" => true,
        Some(_) => return Err(("roundtrip".into(), "the only round trip is \"identity\"".into())),
    };
    if s.reconv.is_empty() && s.uniform.is_empty() && s.divergent.is_empty() && !s.roundtrip {
        return Err(("kind".into(), "a static test asserts reconv, uniform, divergent or roundtrip".into()));
    }
    Ok(s)
}
