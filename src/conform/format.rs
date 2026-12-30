// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The test file schema, format 1 (`conformance/FORMAT.md` §2-§5; spec
//! R17.2): one [`Test`] per `NAME.toml`.
//!
//! Parsing is strict: every key is either understood or refused, every
//! value is checked against its field's type and range, and the
//! expectation is resolved for every column, point and sweep value the
//! test names (`super::expect`), so a malformed test fails to load instead
//! of passing or failing for the wrong reason.

use super::error::LoadError;
use super::expect::{Expect, Kind};
use super::fields::{to_dims, to_u32, to_value, FieldError, Fields};
use super::points::{Column, CAPABILITIES};
use super::target::{Launch, Setting, Value};
use super::values::{ElemType, Init};
use crate::ir::Version;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The test file format this module reads.
pub const TEST_FORMAT: u32 = 1;

/// The largest buffer a test may declare, in bytes: far above any test's
/// need (the litmus tests use 256 KiB), small enough that a malformed count
/// cannot exhaust the host.
pub const MAX_BUFFER_BYTES: usize = 16 << 20;

/// The most points one test may expand to after every sweep (FORMAT.md
/// §4: larger products are an error, never truncated).
pub const MAX_SWEEP_POINTS: usize = 256;

/// The test's informative state on a named build (`[status]`, README
/// "Conventions"). The runner does not judge by it; it reports `waits_on`
/// next to failures and checks that every `xfail` id is listed there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// `pass`, `fail` or `not-run`.
    pub today: String,
    /// The date the state was checked (`YYYY-MM-DD`).
    pub checked: String,
    /// What the build does.
    pub detail: String,
    /// The ids of the issues that keep the test from passing.
    pub waits_on: Vec<String>,
}

/// One buffer of a test (`[[buffer]]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BufferSpec {
    pub(crate) name: String,
    pub(crate) ty: ElemType,
    pub(crate) count: usize,
    pub(crate) init: Init,
}

/// One scalar argument (`[[scalar]]`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ScalarSpec {
    pub(crate) name: String,
    pub(crate) value: Value,
}

/// What a sweep axis varies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    /// `scalar.NAME`: the value of scalar argument `index`.
    Scalar(usize),
    /// `launch.grid`.
    Grid,
    /// `launch.block`.
    Block,
    /// An implementation setting (`[impl.<name>.sweep]`), by dotted key.
    Setting(String),
}

/// One value on a sweep axis.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum AxisValue {
    Scalar(Value),
    Dims([u32; 3]),
}

/// A sweep axis: a key and its values (values in file order; the axes of
/// one table in sorted key order).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SweepAxis {
    pub(crate) key: String,
    pub(crate) axis: Axis,
    pub(crate) values: Vec<AxisValue>,
}

/// One implementation's table (`[impl.<name>]`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ImplTable {
    pub(crate) set: Vec<Setting>,
    pub(crate) sweep: Vec<SweepAxis>,
    pub(crate) nightly_sweep: Option<Vec<SweepAxis>>,
}

/// A conformance test: the parsed `NAME.toml` and its `NAME.ximx` source.
#[derive(Clone, Debug)]
pub struct Test {
    pub(crate) path: PathBuf,
    pub(crate) source: String,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) spec: Vec<String>,
    pub(crate) since: Version,
    pub(crate) requires: Vec<String>,
    pub(crate) modes: Vec<Column>,
    pub(crate) entry: Option<String>,
    pub(crate) xfail: BTreeMap<String, String>,
    pub(crate) status: Option<Status>,
    pub(crate) tags: Vec<String>,
    pub(crate) only_points: Vec<String>,
    pub(crate) launch: Option<Launch>,
    pub(crate) buffers: Vec<BufferSpec>,
    pub(crate) scalars: Vec<ScalarSpec>,
    pub(crate) sgsizes: Vec<u32>,
    pub(crate) sweep: Vec<SweepAxis>,
    pub(crate) nightly_sweep: Option<Vec<SweepAxis>>,
    pub(crate) impls: BTreeMap<String, ImplTable>,
    pub(crate) expect: Expect,
}

impl Test {
    /// The stable dotted id (`collectives.ballot.b32`).
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The one-line title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The `.toml` file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The spec anchors it checks (R17.3).
    #[must_use]
    pub fn spec(&self) -> &[String] {
        &self.spec
    }

    /// Its `[status]`, if given.
    #[must_use]
    pub fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    /// The known-bug ids by column or point name (`xfail`); an empty id
    /// exempts a point from its column's mark.
    #[must_use]
    pub fn xfail(&self) -> &BTreeMap<String, String> {
        &self.xfail
    }

    /// Its tags (`ci`, `nightly`).
    #[must_use]
    pub fn tags(&self) -> &[String] {
        &self.tags
    }

    /// The kind of its base expectation.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        self.expect.base_kind().name()
    }

    /// The `.ximx` source text (empty for an `encoding` file).
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Whether the test runs only in the nightly profile (tagged
    /// `nightly` and not `ci`).
    #[must_use]
    pub fn nightly_only(&self) -> bool {
        self.tags.iter().any(|t| t == "nightly") && !self.tags.iter().any(|t| t == "ci")
    }

    /// Parses `toml_text` (the file `path`) with its source `source`.
    ///
    /// # Errors
    ///
    /// [`LoadError`] naming the first bad field.
    pub fn parse(toml_text: &str, path: &Path, source: String) -> Result<Test, LoadError> {
        let table: toml::Table = toml::from_str(toml_text)
            .map_err(|e| LoadError::Toml { path: path.into(), message: e.message().to_string() })?;
        let dir = path.parent().unwrap_or(Path::new("."));
        parse_test(Fields::new(table, ""), path, dir, source).map_err(|e| LoadError::field(path, e))
    }
}

/// Whether a parsed TOML table is an `encoding` file (several `[[case]]`
/// tables, no `.ximx` source; `conformance/encoding/README.md`).
pub(crate) fn is_encoding_file(table: &toml::Table) -> bool {
    table.get("expect").and_then(|e| e.get("kind")).and_then(toml::Value::as_str) == Some("encoding")
}

fn bad<T>(path: String, msg: impl Into<String>) -> Result<T, FieldError> {
    Err((path, msg.into()))
}

fn parse_version(f: &mut Fields) -> Result<Version, FieldError> {
    let Some(s) = f.opt_string("since")? else {
        return Ok(crate::ISA_VERSION);
    };
    let parsed = s.split_once('.').and_then(|(a, b)| Some(Version { major: a.parse().ok()?, minor: b.parse().ok()? }));
    parsed.map_or_else(|| bad(f.path("since"), format!("expected MAJOR.MINOR, found `{s}`")), Ok)
}

fn parse_status(f: &mut Fields) -> Result<Option<Status>, FieldError> {
    let Some(mut s) = f.opt_table("status")? else { return Ok(None) };
    let today = s.string("today")?;
    if !["pass", "fail", "not-run"].contains(&today.as_str()) {
        return bad(s.path("today"), format!("expected pass, fail or not-run, found `{today}`"));
    }
    let checked = match s.take("checked") {
        Some(toml::Value::Datetime(d)) if d.date.is_some() && d.time.is_none() => d.to_string(),
        Some(_) => return bad(s.path("checked"), "expected a date (YYYY-MM-DD)"),
        None => return bad(s.path("checked"), "missing"),
    };
    let detail = s.opt_string("detail")?.unwrap_or_default();
    let waits_on = s.strings("waits_on")?;
    s.finish()?;
    Ok(Some(Status { today, checked, detail, waits_on }))
}

fn parse_buffers(f: &mut Fields, dir: &Path) -> Result<Vec<BufferSpec>, FieldError> {
    let mut out: Vec<BufferSpec> = Vec::new();
    for mut b in f.tables("buffer")? {
        let name = b.string("name")?;
        let ty_name = b.string("type")?;
        let ty = ElemType::parse(&ty_name).ok_or_else(|| (b.path("type"), format!("unknown type `{ty_name}`")))?;
        let count = b.opt_u32("count")?.ok_or_else(|| (b.path("count"), "missing".to_string()))? as usize;
        if count.saturating_mul(ty.size()) > MAX_BUFFER_BYTES {
            return bad(b.path("count"), format!("a buffer holds at most {MAX_BUFFER_BYTES} bytes"));
        }
        let init_text = b.opt_string("init")?.unwrap_or_else(|| "zero".into());
        let read = |n: &str| std::fs::read(dir.join(n)).map_err(|e| format!("{n}: {e}"));
        let init = Init::parse(&init_text, ty, read).map_err(|m| (b.path("init"), m))?;
        init.bytes(ty, count).map_err(|m| (b.path("init"), m))?;
        if out.iter().any(|o| o.name == name) {
            return bad(b.path("name"), format!("buffer `{name}` is declared twice"));
        }
        b.finish()?;
        out.push(BufferSpec { name, ty, count, init });
    }
    Ok(out)
}

fn parse_scalars(f: &mut Fields) -> Result<Vec<ScalarSpec>, FieldError> {
    let mut out: Vec<ScalarSpec> = Vec::new();
    for mut s in f.tables("scalar")? {
        let name = s.string("name")?;
        let value = match s.take("value") {
            Some(v @ (toml::Value::Integer(_) | toml::Value::Float(_))) => to_value(&v).unwrap_or(Value::Int(0)),
            _ => return bad(s.path("value"), "expected a number"),
        };
        if out.iter().any(|o| o.name == name) {
            return bad(s.path("name"), format!("scalar `{name}` is declared twice"));
        }
        s.finish()?;
        out.push(ScalarSpec { name, value });
    }
    Ok(out)
}

fn parse_launch(f: &mut Fields) -> Result<Option<Launch>, FieldError> {
    let Some(mut l) = f.opt_table("launch")? else { return Ok(None) };
    let mut dims = |key: &str| -> Result<[u32; 3], FieldError> {
        match l.take(key) {
            None => Ok([1, 1, 1]),
            Some(v) => to_dims(&v).ok_or_else(|| (l.path(key), "expected three positive integers".to_string())),
        }
    };
    let grid = dims("grid")?;
    let block = dims("block")?;
    let cooperative = l.opt_bool("cooperative")?.unwrap_or(false);
    l.finish()?;
    Ok(Some(Launch { grid, block, cooperative }))
}

/// A contract sweep table (`[sweep]`): keys `scalar.NAME`, `launch.grid`,
/// `launch.block`.
fn parse_contract_sweep(t: Fields, scalars: &[ScalarSpec]) -> Result<Vec<SweepAxis>, FieldError> {
    let path = t.path("");
    let mut out = Vec::new();
    for (key, v) in t.into_sorted() {
        let at = format!("{path}{key}");
        let list = v
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or_else(|| (at.clone(), "expected a non-empty list".to_string()))?;
        let (axis, values) = match key.as_str() {
            "launch.grid" | "launch.block" => {
                let axis = if key == "launch.grid" { Axis::Grid } else { Axis::Block };
                let values = list.iter().map(|x| to_dims(x).map(AxisValue::Dims)).collect::<Option<Vec<_>>>();
                (axis, values.ok_or_else(|| (at.clone(), "expected lists of three positive integers".to_string()))?)
            }
            _ => {
                let Some(index) = key.strip_prefix("scalar.").and_then(|n| scalars.iter().position(|s| s.name == n))
                else {
                    return bad(at, "expected scalar.NAME (a declared [[scalar]]), launch.grid or launch.block");
                };
                let values = list
                    .iter()
                    .map(|x| {
                        matches!(x, toml::Value::Integer(_) | toml::Value::Float(_)).then(|| to_value(x)).flatten()
                    })
                    .map(|x| x.map(AxisValue::Scalar))
                    .collect::<Option<Vec<_>>>();
                (Axis::Scalar(index), values.ok_or_else(|| (at.clone(), "expected numbers".to_string()))?)
            }
        };
        out.push(SweepAxis { key, axis, values });
    }
    Ok(out)
}

/// An implementation sweep table: dotted setting keys, scalar values.
fn parse_impl_sweep(t: Fields) -> Result<Vec<SweepAxis>, FieldError> {
    let path = t.path("");
    let mut out = Vec::new();
    for (key, v) in t.into_sorted() {
        let at = format!("{path}{key}");
        let values = v
            .as_array()
            .filter(|a| !a.is_empty())
            .and_then(|a| a.iter().map(|x| to_value(x).map(AxisValue::Scalar)).collect::<Option<Vec<_>>>())
            .ok_or_else(|| (at, "expected a non-empty list of scalars".to_string()))?;
        out.push(SweepAxis { axis: Axis::Setting(key.clone()), key, values });
    }
    Ok(out)
}

fn parse_impls(f: &mut Fields, nightly: Option<&mut Fields>) -> Result<BTreeMap<String, ImplTable>, FieldError> {
    let mut out: BTreeMap<String, ImplTable> = BTreeMap::new();
    if let Some(t) = f.opt_table("impl")? {
        let path = t.path("");
        for (name, v) in t.into_table() {
            let toml::Value::Table(table) = v else {
                return bad(format!("{path}{name}"), "expected a table");
            };
            let mut it = Fields::new(table, &format!("{path}{name}"));
            let set = it.settings("set")?.into_iter().map(|(key, value)| Setting { key, value }).collect();
            let sweep = match it.opt_table("sweep")? {
                Some(s) => parse_impl_sweep(s)?,
                None => Vec::new(),
            };
            it.finish()?;
            out.insert(name, ImplTable { set, sweep, nightly_sweep: None });
        }
    }
    if let Some(n) = nightly {
        if let Some(t) = n.opt_table("impl")? {
            let path = t.path("");
            for (name, v) in t.into_table() {
                let toml::Value::Table(table) = v else {
                    return bad(format!("{path}{name}"), "expected a table");
                };
                let mut it = Fields::new(table, &format!("{path}{name}"));
                let sweep = it.opt_table("sweep")?.map(parse_impl_sweep).transpose()?;
                it.finish()?;
                out.entry(name).or_default().nightly_sweep = sweep;
            }
        }
    }
    Ok(out)
}

fn product(axes: &[&[SweepAxis]]) -> usize {
    axes.iter().flat_map(|a| a.iter()).fold(1usize, |n, a| n.saturating_mul(a.values.len()))
}

/// `xfail` keys are columns, `toolchain` or point names (checked against
/// the implementation's points when a run starts); every non-empty id is
/// listed in `[status] waits_on`, so a test with marks has a `[status]`.
fn check_xfail(xfail: &BTreeMap<String, String>, status: Option<&Status>) -> Result<(), FieldError> {
    for (k, v) in xfail {
        let name_ok = !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !name_ok {
            return bad(format!("xfail.{k}"), "a key is a column, `toolchain` or a point name");
        }
        if v.is_empty() {
            continue;
        }
        match status {
            None => return bad(format!("xfail.{k}"), "a test with an xfail id has a [status] whose waits_on lists it"),
            Some(s) if !s.waits_on.contains(v) => {
                return bad(
                    format!("xfail.{k}"),
                    format!("`{v}` is not in status.waits_on (README: the same id is listed there)"),
                )
            }
            Some(_) => {}
        }
    }
    Ok(())
}

fn parse_modes(f: &mut Fields) -> Result<Vec<Column>, FieldError> {
    match f.take("modes") {
        None => Ok(Column::ALL.to_vec()),
        Some(v) => v
            .as_array()
            .and_then(|a| a.iter().map(|m| m.as_str().and_then(Column::parse)).collect::<Option<Vec<_>>>())
            .filter(|m| !m.is_empty())
            .ok_or_else(|| ("modes".to_string(), "expected a non-empty list of simt, its, mimd".to_string())),
    }
}

/// `[params]`: the implementation-defined limits a test depends on; in
/// format 1 only `sgsize`, one value or a list (a sweep).
fn parse_params(f: &mut Fields) -> Result<Vec<u32>, FieldError> {
    let Some(mut p) = f.opt_table("params")? else { return Ok(Vec::new()) };
    let sizes = match p.take("sgsize") {
        None => Vec::new(),
        Some(toml::Value::Array(a)) => a
            .iter()
            .map(|x| to_u32(x).filter(|&n| n > 0))
            .collect::<Option<Vec<_>>>()
            .filter(|v| !v.is_empty())
            .ok_or_else(|| (p.path("sgsize"), "expected positive integers".to_string()))?,
        Some(v) => vec![to_u32(&v)
            .filter(|&n| n > 0)
            .ok_or_else(|| (p.path("sgsize"), "expected a positive integer".to_string()))?],
    };
    p.finish()?;
    Ok(sizes)
}

/// The cap of FORMAT.md §4 holds in both profiles and for every
/// implementation's table (and for an implementation that has none).
fn check_sweep_cap(
    sweep: &[SweepAxis],
    nightly: Option<&Vec<SweepAxis>>,
    impls: &BTreeMap<String, ImplTable>,
    sgsizes: usize,
) -> Result<(), FieldError> {
    let night = nightly.map_or(sweep, Vec::as_slice);
    let none = ImplTable::default();
    for (name, it) in impls.iter().chain([(&String::new(), &none)]) {
        let impl_night = it.nightly_sweep.as_ref().unwrap_or(&it.sweep);
        for (contract, own) in [(sweep, it.sweep.as_slice()), (night, impl_night.as_slice())] {
            let n = product(&[contract, own]).saturating_mul(sgsizes.max(1));
            if n > MAX_SWEEP_POINTS {
                let at = if name.is_empty() { "sweep".to_string() } else { format!("impl.{name}.sweep") };
                return bad(at, format!("the sweep has {n} points; at most {MAX_SWEEP_POINTS}"));
            }
        }
    }
    Ok(())
}

fn parse_test(mut f: Fields, path: &Path, dir: &Path, source: String) -> Result<Test, FieldError> {
    match f.opt_u32("format")? {
        Some(TEST_FORMAT) => {}
        Some(n) => {
            return bad("format".into(), format!("format {n} is not supported (this runner reads {TEST_FORMAT})"))
        }
        None => return bad("format".into(), "missing"),
    }
    let id = f.string("id")?;
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
        return bad("id".into(), format!("`{id}` is not a dotted id of letters, digits, `_` and `-`"));
    }
    let title = f.opt_string("title")?.unwrap_or_default();
    let spec = f.strings("spec")?;
    if spec.is_empty() {
        return bad("spec".into(), "a test cites at least one anchor (R17.3)");
    }
    let since = parse_version(&mut f)?;
    let requires = f.strings("requires")?;
    if let Some(c) = requires.iter().find(|c| !CAPABILITIES.contains(&c.as_str())) {
        return bad("requires".into(), format!("unknown capability `{c}` (spec R16.3: {})", CAPABILITIES.join(", ")));
    }
    let modes = parse_modes(&mut f)?;
    let entry = f.opt_string("entry")?;
    let xfail: BTreeMap<String, String> = f.settings("xfail")?.into_iter().map(|(k, v)| (k, v.to_string())).collect();
    let status = parse_status(&mut f)?;
    check_xfail(&xfail, status.as_ref())?;
    let tags = f.strings("tags")?;
    if let Some(t) = tags.iter().find(|t| !["ci", "nightly"].contains(&t.as_str())) {
        return bad("tags".into(), format!("unknown tag `{t}` (ci, nightly)"));
    }
    let only_points = f.strings("points")?;
    let launch = parse_launch(&mut f)?;
    let buffers = parse_buffers(&mut f, dir)?;
    let scalars = parse_scalars(&mut f)?;
    let sgsizes = parse_params(&mut f)?;
    let sweep = match f.opt_table("sweep")? {
        Some(t) => parse_contract_sweep(t, &scalars)?,
        None => Vec::new(),
    };
    let mut nightly = f.opt_table("nightly")?;
    let nightly_sweep = match nightly.as_mut() {
        Some(n) => n.opt_table("sweep")?.map(|t| parse_contract_sweep(t, &scalars)).transpose()?,
        None => None,
    };
    let impls = parse_impls(&mut f, nightly.as_mut())?;
    if let Some(n) = nightly {
        n.finish()?;
    }
    let expect_table = f.opt_table("expect")?.ok_or_else(|| ("expect".to_string(), "missing".to_string()))?;
    let expect = Expect::parse(expect_table, &buffers, &sgsizes)?;
    f.finish()?;

    if !expect.is_toolchain() && launch.is_none() {
        return bad("launch".into(), format!("a `{}` test needs a [launch] table", expect.base_kind().name()));
    }
    if expect.base_kind() == Kind::Encoding {
        return bad("expect.kind".into(), "an encoding file holds [[case]] tables (conformance/encoding/README.md)");
    }
    check_sweep_cap(&sweep, nightly_sweep.as_ref(), &impls, sgsizes.len())?;
    Ok(Test {
        path: path.to_path_buf(),
        source,
        id,
        title,
        spec,
        since,
        requires,
        modes,
        entry,
        xfail,
        status,
        tags,
        only_points,
        launch,
        buffers,
        scalars,
        sgsizes,
        sweep,
        nightly_sweep,
        impls,
        expect,
    })
}
