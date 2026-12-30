// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Expectations and their overrides (`[expect]`, FORMAT.md §2.1 and §3;
//! README "Fields these tests use beyond the format draft").
//!
//! `[expect]` holds the base expectation. Sub-tables override it field by
//! field, in this order, later layers winning:
//!
//! 1. `[expect.<column>]` (`simt`, `its`, `mimd`);
//! 2. `[expect.progress_class.<class>]`, at a point that declares that
//!    progress class (SISD, MIMD `serial`);
//! 3. `[expect.point.<name>]`, at that point;
//! 4. `[expect."sgsize=N"]`, then `[expect.<column>."sgsize=N"]`, for that
//!    sweep value.
//!
//! An override may change the kind (`simt` refused while the others are
//! `identical`); fields of the base that the new kind does not use are
//! ignored. Every layer is checked when the test loads, for every column,
//! point, class and `%sgsize` it names, so a bad override is a load error.

use super::checks::{opt_code, opt_u32, refusal, static_check, strings, u32s, WordRef};
pub(crate) use super::checks::{Check, Litmus, Place, ProgressWant, Refusal, StaticCheck, Values};
use super::fields::{to_u32, FieldError, Fields};
use super::format::BufferSpec;
use super::points::{Column, ProgressClass};
use super::target::Stage;
use super::values::{parse_list, Compare, Raw};
use std::collections::BTreeMap;
use toml::{Table, Value as Toml};

/// The kinds of spec R17.2.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Identical,
    PerMode,
    Refused,
    Diagnostic,
    Static,
    Allowed,
    Progress,
    Ub,
    Encoding,
}

impl Kind {
    const ALL: [Kind; 9] = [
        Kind::Identical,
        Kind::PerMode,
        Kind::Refused,
        Kind::Diagnostic,
        Kind::Static,
        Kind::Allowed,
        Kind::Progress,
        Kind::Ub,
        Kind::Encoding,
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Kind::Identical => "identical",
            Kind::PerMode => "per-mode",
            Kind::Refused => "refused",
            Kind::Diagnostic => "diagnostic",
            Kind::Static => "static",
            Kind::Allowed => "allowed",
            Kind::Progress => "progress",
            Kind::Ub => "ub",
            Kind::Encoding => "encoding",
        }
    }

    fn parse(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// Keys an expectation layer may hold besides buffer names and overrides.
const KEYS: [&str; 20] = [
    "kind",
    "stage",
    "code",
    "message_contains",
    "line",
    "codes",
    "lines",
    "strict",
    "reconv",
    "uniform",
    "divergent",
    "roundtrip",
    "outcome",
    "allowed",
    "forbidden",
    "interesting",
    "instances",
    "progress",
    "at_line",
    "detect",
];

/// The key that holds per-buffer comparison modes.
const COMPARE: &str = "compare";

/// A resolved expectation: its kind and what to check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resolved {
    pub(crate) kind: Kind,
    pub(crate) check: Check,
}

/// A test's `[expect]` with its override layers, kept as TOML until
/// resolved.
#[derive(Clone, Debug)]
pub(crate) struct Expect {
    base: Table,
    columns: BTreeMap<Column, Table>,
    classes: Vec<(ProgressClass, Table)>,
    points: BTreeMap<String, Table>,
    params: BTreeMap<String, Table>,
    column_params: BTreeMap<(Column, String), Table>,
    buffers: Vec<(String, super::values::ElemType, usize)>,
    base_kind: Kind,
}

/// Whether `key` is a sweep-value override key (`sgsize=8`).
fn is_param_key(key: &str) -> bool {
    key.contains('=')
}

impl Expect {
    /// Splits `[expect]` into its layers and checks every combination.
    pub(crate) fn parse(f: Fields, buffers: &[BufferSpec], sgsizes: &[u32]) -> Result<Expect, FieldError> {
        let prefix = f.path("");
        let mut base = f.into_table();
        let mut columns = BTreeMap::new();
        let mut classes = Vec::new();
        let mut points = BTreeMap::new();
        let mut params = BTreeMap::new();
        let mut column_params = BTreeMap::new();
        let sub = |v: Toml, at: &str| -> Result<Table, FieldError> {
            match v {
                Toml::Table(t) => Ok(t),
                _ => Err((at.to_string(), "expected a table".into())),
            }
        };
        for c in Column::ALL {
            if let Some(v) = base.remove(c.name()) {
                let at = format!("{prefix}{}", c.name());
                let mut t = sub(v, &at)?;
                let keys: Vec<String> = t.keys().filter(|k| is_param_key(k)).cloned().collect();
                for k in keys {
                    let v = t.remove(&k).unwrap_or(Toml::Boolean(false));
                    column_params.insert((c, k.clone()), sub(v, &format!("{at}.{k}"))?);
                }
                columns.insert(c, t);
            }
        }
        if let Some(v) = base.remove("progress_class") {
            let at = format!("{prefix}progress_class");
            for (k, v) in sub(v, &at)? {
                let class =
                    ProgressClass::parse(&k).ok_or_else(|| (format!("{at}.{k}"), format!("unknown class `{k}`")))?;
                classes.push((class, sub(v, &format!("{at}.{k}"))?));
            }
        }
        if let Some(v) = base.remove("point") {
            let at = format!("{prefix}point");
            for (k, v) in sub(v, &at)? {
                points.insert(k.clone(), sub(v, &format!("{at}.{k}"))?);
            }
        }
        let keys: Vec<String> = base.keys().filter(|k| is_param_key(k)).cloned().collect();
        for k in keys {
            let v = base.remove(&k).unwrap_or(Toml::Boolean(false));
            params.insert(k.clone(), sub(v, &format!("{prefix}{k}"))?);
        }
        let known: Vec<String> = sgsizes.iter().map(|n| format!("sgsize={n}")).collect();
        for k in params.keys().chain(column_params.keys().map(|(_, k)| k)) {
            if !known.contains(k) {
                return Err((format!("{prefix}{k}"), format!("`{k}` names no value of [params] sgsize")));
            }
        }
        let buffers: Vec<_> = buffers.iter().map(|b| (b.name.clone(), b.ty, b.count)).collect();
        let layers = std::iter::once((String::new(), &base))
            .chain(columns.iter().map(|(c, t)| (format!("{}.", c.name()), t)))
            .chain(classes.iter().map(|(c, t)| (format!("progress_class.{}.", c.name()), t)))
            .chain(points.iter().map(|(p, t)| (format!("point.{p}."), t)))
            .chain(params.iter().map(|(p, t)| (format!("\"{p}\"."), t)))
            .chain(column_params.iter().map(|((c, p), t)| (format!("{}.\"{p}\".", c.name()), t)));
        for (at, t) in layers {
            if let Some(k) = t
                .keys()
                .find(|k| !KEYS.contains(&k.as_str()) && k.as_str() != COMPARE && !buffers.iter().any(|b| &b.0 == *k))
            {
                return Err((
                    format!("{prefix}{at}{k}"),
                    "unknown key (neither an expectation field nor a buffer)".into(),
                ));
            }
        }
        let kind_name =
            base.get("kind").and_then(Toml::as_str).ok_or_else(|| (format!("{prefix}kind"), "missing".to_string()))?;
        let base_kind =
            Kind::parse(kind_name).ok_or_else(|| (format!("{prefix}kind"), format!("unknown kind `{kind_name}`")))?;
        let e = Expect { base, columns, classes, points, params, column_params, buffers, base_kind };
        if base_kind != Kind::Encoding {
            e.check_all(&prefix, sgsizes)?;
        }
        Ok(e)
    }

    fn check_all(&self, prefix: &str, sgsizes: &[u32]) -> Result<(), FieldError> {
        let sizes: Vec<Option<u32>> =
            if sgsizes.is_empty() { vec![None] } else { sgsizes.iter().map(|&n| Some(n)).collect() };
        let points: Vec<Option<&str>> =
            std::iter::once(None).chain(self.points.keys().map(|p| Some(p.as_str()))).collect();
        let classes: Vec<Option<ProgressClass>> =
            std::iter::once(None).chain(self.classes.iter().map(|(c, _)| Some(*c))).collect();
        self.resolve(None, None, None, sizes[0]).map_err(|(k, m)| (format!("{prefix}{k}"), m))?;
        for c in Column::ALL {
            for &p in &points {
                for &cl in &classes {
                    for &s in &sizes {
                        self.resolve(Some(c), p, cl, s).map_err(|(k, m)| {
                            let at = format!(
                                "{}{}{}",
                                c.name(),
                                p.map(|p| format!(", point {p}")).unwrap_or_default(),
                                s.map(|s| format!(", sgsize={s}")).unwrap_or_default()
                            );
                            (format!("{prefix}{k}"), format!("{m} (resolved for {at})"))
                        })?;
                    }
                }
            }
        }
        Ok(())
    }

    /// The kind of the base expectation.
    pub(crate) const fn base_kind(&self) -> Kind {
        self.base_kind
    }

    /// Whether any layer overrides the base for a column, class or point.
    pub(crate) fn has_column_overrides(&self) -> bool {
        !self.columns.is_empty()
            || !self.classes.is_empty()
            || !self.points.is_empty()
            || !self.column_params.is_empty()
    }

    /// Whether the whole test runs in the toolchain alone: a `static` or
    /// `diagnostic` test, or a refusal at the assemble or check stage, with
    /// no column, class or point override.
    pub(crate) fn is_toolchain(&self) -> bool {
        if self.has_column_overrides() {
            return false;
        }
        match self.base_kind {
            Kind::Static | Kind::Diagnostic | Kind::Encoding => true,
            Kind::Refused => matches!(
                self.base.get("stage").and_then(Toml::as_str).and_then(Stage::parse),
                Some(Stage::Assemble | Stage::Check)
            ),
            _ => false,
        }
    }

    /// The expectation at `column` (none: the base), point `point`,
    /// progress class `class` and `%sgsize` value `sgsize`.
    pub(crate) fn resolve(
        &self,
        column: Option<Column>,
        point: Option<&str>,
        class: Option<ProgressClass>,
        sgsize: Option<u32>,
    ) -> Result<Resolved, FieldError> {
        let mut t = self.base.clone();
        let mut overlay = |o: &Table| {
            for (k, v) in o {
                t.insert(k.clone(), v.clone());
            }
        };
        if let Some(o) = column.and_then(|c| self.columns.get(&c)) {
            overlay(o);
        }
        if let Some((_, o)) = class.and_then(|c| self.classes.iter().find(|(k, _)| *k == c)) {
            overlay(o);
        }
        if let Some(o) = point.and_then(|p| self.points.get(p)) {
            overlay(o);
        }
        if let Some(n) = sgsize {
            let key = format!("sgsize={n}");
            if let Some(o) = self.params.get(&key) {
                overlay(o);
            }
            if let Some(o) = column.and_then(|c| self.column_params.get(&(c, key))) {
                overlay(o);
            }
        }
        self.typed(t)
    }

    fn typed(&self, mut t: Table) -> Result<Resolved, FieldError> {
        let kind_name = t.get("kind").and_then(Toml::as_str).unwrap_or_default();
        let kind = Kind::parse(kind_name).ok_or_else(|| ("kind".to_string(), format!("unknown kind `{kind_name}`")))?;
        let check = match kind {
            Kind::Identical | Kind::PerMode => Check::Values(self.values(&mut t, kind == Kind::PerMode)?),
            Kind::Refused => {
                let r = refusal(&mut t)?;
                // An implementation reports no source line for a launch or
                // run refusal (only deadlock and livelock reports name one,
                // as `progress` tests check with `at_line`).
                if r.line.is_some() && !matches!(r.stage, Stage::Assemble | Stage::Check) {
                    return Err(("line".into(), "`line` is checked only for an assemble or check refusal".into()));
                }
                Check::Refused(r)
            }
            Kind::Diagnostic => {
                let codes = strings(&t, "codes")?;
                let lines = u32s(&t, "lines")?;
                if codes.len() != lines.len() {
                    return Err(("lines".into(), format!("{} codes but {} lines", codes.len(), lines.len())));
                }
                let strict = t.get("strict").map_or(Ok(false), |v| {
                    v.as_bool().ok_or(("strict".to_string(), "expected a boolean".to_string()))
                })?;
                Check::Diagnostic { codes, lines, strict }
            }
            Kind::Static => Check::Static(static_check(&t)?),
            Kind::Allowed => Check::Allowed(self.litmus(&t)?),
            Kind::Progress => {
                let want = match t.get("progress").and_then(Toml::as_str) {
                    Some("terminates") => ProgressWant::Terminates,
                    Some("no-progress") => ProgressWant::NoProgress,
                    Some("never-completes") => ProgressWant::NeverCompletes,
                    Some("may-hang") => ProgressWant::MayHang,
                    _ => {
                        return Err((
                            "progress".into(),
                            "expected terminates, no-progress, never-completes or may-hang".into(),
                        ))
                    }
                };
                let at_line = opt_u32(&t, "at_line")?;
                let code = opt_code(&t, "code")?;
                Check::Progress { want, at_line, code, values: self.values(&mut t, false)? }
            }
            Kind::Ub => Check::Ub {
                detect: t
                    .get("detect")
                    .map(|v| v.as_str().map(str::to_string))
                    .map_or(Ok(None), |d| d.map(Some).ok_or(("detect".to_string(), "expected a string".to_string())))?,
            },
            Kind::Encoding => return Err(("kind".into(), "an encoding expectation has no columns".into())),
        };
        Ok(Resolved { kind, check })
    }

    fn values(&self, t: &mut Table, every_buffer: bool) -> Result<Values, FieldError> {
        let compare_table = t
            .get(COMPARE)
            .map(|v| v.as_table().ok_or(("compare".to_string(), "expected a table".to_string())))
            .transpose()?;
        let mut buffers = Vec::with_capacity(self.buffers.len());
        let mut compare = Vec::with_capacity(self.buffers.len());
        for (name, ty, count) in &self.buffers {
            let want = match t.get(name) {
                None => None,
                Some(Toml::Array(a)) => {
                    let raw: Option<Vec<Raw<'_>>> = a
                        .iter()
                        .map(|v| match v {
                            Toml::Integer(i) => Some(Raw::Int(*i)),
                            Toml::Float(f) => Some(Raw::Float(*f)),
                            Toml::String(s) => Some(Raw::Str(s)),
                            _ => None,
                        })
                        .collect();
                    let raw = raw.ok_or_else(|| (name.clone(), "items are integers, floats or strings".to_string()))?;
                    Some(parse_list(&raw, *ty, *count).map_err(|m| (name.clone(), m))?)
                }
                Some(_) => return Err((name.clone(), "expected a list of values".into())),
            };
            if every_buffer && want.is_none() {
                return Err((name.clone(), "a per-mode expectation gives every buffer".into()));
            }
            buffers.push(want);
            let mode = match compare_table.and_then(|c| c.get(name)) {
                None => Compare::Exact,
                Some(v) => {
                    Compare::parse(v.as_str().unwrap_or_default()).map_err(|m| (format!("compare.{name}"), m))?
                }
            };
            compare.push(mode);
        }
        if let Some(k) = compare_table.and_then(|c| c.keys().find(|k| !self.buffers.iter().any(|b| &b.0 == *k))) {
            return Err((format!("compare.{k}"), "names no buffer".into()));
        }
        Ok(Values { buffers, compare })
    }

    fn word_ref(&self, s: &str) -> Option<WordRef> {
        let (name, rest) = s.split_once('[')?;
        let index: usize = rest.strip_suffix(']')?.trim().parse().ok()?;
        let b = self.buffers.iter().position(|b| b.0 == name.trim())?;
        (index < self.buffers[b].2).then_some((b, index))
    }

    fn litmus(&self, t: &Table) -> Result<Litmus, FieldError> {
        let outcome = strings(t, "outcome")?
            .iter()
            .map(|s| {
                self.word_ref(s)
                    .ok_or_else(|| ("outcome".to_string(), format!("`{s}` is not BUFFER[INDEX] of a declared buffer")))
            })
            .collect::<Result<Vec<_>, _>>()?;
        if outcome.is_empty() {
            return Err(("outcome".into(), "missing".into()));
        }
        let tuples = |key: &str, required: bool| -> Result<Vec<Vec<u64>>, FieldError> {
            let Some(v) = t.get(key) else {
                return if required { Err((key.to_string(), "missing".into())) } else { Ok(Vec::new()) };
            };
            let list = v.as_array().ok_or((key.to_string(), "expected a list of tuples".to_string()))?;
            list.iter()
                .map(|tuple| {
                    let words = tuple.as_array().and_then(|w| {
                        w.iter()
                            .map(|x| x.as_integer().and_then(|i| u64::try_from(i).ok()))
                            .collect::<Option<Vec<u64>>>()
                    });
                    match words {
                        Some(w) if w.len() == outcome.len() => Ok(w),
                        _ => Err((key.to_string(), format!("each tuple has {} non-negative integers", outcome.len()))),
                    }
                })
                .collect()
        };
        let allowed = tuples("allowed", true)?;
        let forbidden = tuples("forbidden", false)?;
        let interesting = tuples("interesting", false)?;
        if let Some(f) = forbidden.iter().find(|f| allowed.contains(f)) {
            return Err(("forbidden".into(), format!("{f:?} is also allowed")));
        }
        let mut strides = vec![0usize; self.buffers.len()];
        let mut instances = 1usize;
        if let Some(v) = t.get("instances") {
            let it = v.as_table().ok_or(("instances".to_string(), "expected a table".to_string()))?;
            instances = it
                .get("count")
                .and_then(to_u32)
                .filter(|&n| n > 0)
                .ok_or(("instances.count".to_string(), "expected a positive integer".to_string()))?
                as usize;
            if let Some(s) = it.get("stride") {
                let st = s.as_table().ok_or(("instances.stride".to_string(), "expected a table".to_string()))?;
                for (name, v) in st {
                    let b = self
                        .buffers
                        .iter()
                        .position(|b| &b.0 == name)
                        .ok_or_else(|| (format!("instances.stride.{name}"), "names no buffer".to_string()))?;
                    strides[b] = to_u32(v)
                        .ok_or_else(|| (format!("instances.stride.{name}"), "expected an integer".to_string()))?
                        as usize;
                }
            }
            if let Some(k) = it.keys().find(|k| *k != "count" && *k != "stride") {
                return Err((format!("instances.{k}"), "unknown key".into()));
            }
            for &(b, i) in &outcome {
                if i + (instances - 1) * strides[b] >= self.buffers[b].2 {
                    return Err((
                        "instances".into(),
                        format!("instance {} of `{}[{i}]` is past the buffer", instances - 1, self.buffers[b].0),
                    ));
                }
            }
        }
        Ok(Litmus { outcome, allowed, forbidden, interesting, instances, strides })
    }
}
