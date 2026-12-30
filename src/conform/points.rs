// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Columns, points and an implementation's declaration: the points file
//! `conformance/points/<implementation>.toml` (spec §17.3, R16.4, R17.5;
//! FORMAT.md §5).
//!
//! The contract has three columns (spec chapter 2). An implementation runs
//! *points*: named configurations, each inheriting one column, optionally
//! with a weaker progress class (SISD, MIMD `serial`: weakly parallel,
//! spec chapter 14). Every point runs every test of its column; that is
//! the oracle that a configuration never changes a correct result.
//!
//! ```toml
//! format         = 1
//! implementation = "simpipe"
//! capabilities   = ["matrix", "f16", "sg64"]
//! sgsize         = [8, 16, 32, 64]
//!
//! [[point]]
//! name   = "sisd"
//! column = "mimd"
//! progress = "weakly-parallel"
//! set    = { exec_model = "sisd" }
//! ```
//!
//! A file may instead (or also) hold `[[config]]` tables: named bundles of
//! settings that tests select with an implementation sweep key
//! (`points/simpipe-memory.toml`). The crate parses them; only the
//! implementation gives them meaning.

use super::error::LoadError;
use super::fields::Fields;
use super::target::Setting;
use std::fmt;
use std::path::Path;

/// The points file format this module reads.
pub const POINTS_FORMAT: u32 = 1;

/// The capabilities of spec chapter 16 (R16.3).
pub const CAPABILITIES: [&str; 5] = ["matrix", "f16", "sg64", "channels", "programs"];

/// A contract column (spec chapter 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Column {
    /// SIMT: one PC per SG with a reconvergence stack.
    Simt,
    /// Independent thread scheduling: one PC per lane.
    Its,
    /// One scalar context per thread.
    Mimd,
}

impl Column {
    /// The three columns, in the order reports use.
    pub const ALL: [Column; 3] = [Column::Simt, Column::Its, Column::Mimd];

    /// The column's name in test and points files.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Column::Simt => "simt",
            Column::Its => "its",
            Column::Mimd => "mimd",
        }
    }

    /// The column named `name`, if any.
    #[must_use]
    pub fn parse(name: &str) -> Option<Column> {
        Column::ALL.into_iter().find(|c| c.name() == name)
    }
}

impl fmt::Display for Column {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A progress class weaker than the column's own (spec chapter 14, R14.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ProgressClass {
    /// Threads may run one at a time between synchronization points.
    WeaklyParallel,
}

impl ProgressClass {
    /// The class's name (`[expect.progress_class.<name>]`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            ProgressClass::WeaklyParallel => "weakly-parallel",
        }
    }

    /// The class named `name`, if any.
    #[must_use]
    pub fn parse(name: &str) -> Option<ProgressClass> {
        (name == "weakly-parallel").then_some(ProgressClass::WeaklyParallel)
    }
}

/// A named configuration of an implementation and the column it inherits.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    name: String,
    column: Column,
    progress: Option<ProgressClass>,
    settings: Vec<Setting>,
}

impl Point {
    /// A point with no settings; mainly for tests and simple targets.
    #[must_use]
    pub fn new(name: impl Into<String>, column: Column) -> Point {
        Point { name: name.into(), column, progress: None, settings: Vec::new() }
    }

    /// The point with progress class `class`.
    #[must_use]
    pub fn with_progress(mut self, class: ProgressClass) -> Point {
        self.progress = Some(class);
        self
    }

    /// The point with one more setting.
    #[must_use]
    pub fn with_setting(mut self, setting: Setting) -> Point {
        self.settings.push(setting);
        self
    }

    /// The point's name (`simt`, `sisd`, `df-split`).
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The column it inherits.
    #[must_use]
    pub const fn column(&self) -> Column {
        self.column
    }

    /// Its progress class, when weaker than the column's.
    #[must_use]
    pub const fn progress(&self) -> Option<ProgressClass> {
        self.progress
    }

    /// The settings that select it, in key order.
    #[must_use]
    pub fn settings(&self) -> &[Setting] {
        &self.settings
    }
}

/// A named bundle of settings (`[[config]]`), selected by a test's
/// implementation sweep.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedConfig {
    name: String,
    settings: Vec<Setting>,
}

impl NamedConfig {
    /// The bundle's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Its settings, in key order.
    #[must_use]
    pub fn settings(&self) -> &[Setting] {
        &self.settings
    }
}

/// What an implementation declares in its points file (R16.4, R17.5).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Declaration {
    implementation: String,
    capabilities: Vec<String>,
    sgsizes: Vec<u32>,
    points: Vec<Point>,
    configs: Vec<NamedConfig>,
}

impl Declaration {
    /// A declaration built in code (for tests and simple targets).
    #[must_use]
    pub fn new(implementation: impl Into<String>, points: Vec<Point>) -> Declaration {
        Declaration { implementation: implementation.into(), points, ..Declaration::default() }
    }

    /// The declaration with capabilities `caps`.
    #[must_use]
    pub fn with_capabilities(mut self, caps: &[&str]) -> Declaration {
        self.capabilities = caps.iter().map(|c| (*c).to_string()).collect();
        self
    }

    /// The declaration with the `%sgsize` values `sizes`.
    #[must_use]
    pub fn with_sgsizes(mut self, sizes: &[u32]) -> Declaration {
        self.sgsizes = sizes.to_vec();
        self
    }

    /// Reads a points file.
    ///
    /// # Errors
    ///
    /// [`LoadError`] when the file cannot be read or is not format 1: an
    /// unknown key, capability, column or progress class, a repeated point
    /// or config name.
    pub fn load(path: &Path) -> Result<Declaration, LoadError> {
        let text =
            std::fs::read_to_string(path).map_err(|e| LoadError::Io { path: path.into(), message: e.to_string() })?;
        Declaration::parse(&text, path)
    }

    /// Parses the text of a points file; `path` names it in errors.
    ///
    /// # Errors
    ///
    /// As [`Declaration::load`].
    pub fn parse(text: &str, path: &Path) -> Result<Declaration, LoadError> {
        let table: toml::Table = toml::from_str(text)
            .map_err(|e| LoadError::Toml { path: path.into(), message: e.message().to_string() })?;
        parse_fields(Fields::new(table, "")).map_err(|e| LoadError::field(path, e))
    }

    /// The implementation's name: the key of the `[impl.<name>]` tables it
    /// reads (empty in a file of configs only).
    #[must_use]
    pub fn implementation(&self) -> &str {
        &self.implementation
    }

    /// The capabilities it provides.
    #[must_use]
    pub fn capabilities(&self) -> &[String] {
        &self.capabilities
    }

    /// Whether it provides capability `cap`.
    #[must_use]
    pub fn has_capability(&self, cap: &str) -> bool {
        self.capabilities.iter().any(|c| c == cap)
    }

    /// The `%sgsize` values it can run; empty means any.
    #[must_use]
    pub fn sgsizes(&self) -> &[u32] {
        &self.sgsizes
    }

    /// Its points, in file order.
    #[must_use]
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// Its named configs, in file order.
    #[must_use]
    pub fn configs(&self) -> &[NamedConfig] {
        &self.configs
    }

    /// The named config `name`, if declared.
    #[must_use]
    pub fn config(&self, name: &str) -> Option<&NamedConfig> {
        self.configs.iter().find(|c| c.name == name)
    }
}

fn settings(f: &mut Fields) -> Result<Vec<Setting>, (String, String)> {
    Ok(f.settings("set")?.into_iter().map(|(key, value)| Setting { key, value }).collect())
}

fn parse_fields(mut f: Fields) -> Result<Declaration, (String, String)> {
    match f.opt_u32("format")? {
        Some(POINTS_FORMAT) => {}
        Some(n) => {
            return Err(("format".into(), format!("format {n} is not supported (this runner reads {POINTS_FORMAT})")))
        }
        None => return Err(("format".into(), "missing".into())),
    }
    let implementation = f.opt_string("implementation")?.unwrap_or_default();
    let capabilities = f.strings("capabilities")?;
    if let Some(c) = capabilities.iter().find(|c| !CAPABILITIES.contains(&c.as_str())) {
        return Err((
            "capabilities".into(),
            format!("unknown capability `{c}` (spec R16.3: {})", CAPABILITIES.join(", ")),
        ));
    }
    let sgsizes = match f.take("sgsize") {
        None => Vec::new(),
        Some(v) => v
            .as_array()
            .and_then(|a| a.iter().map(super::fields::to_u32).collect::<Option<Vec<u32>>>())
            .filter(|s| s.iter().all(|&n| n > 0))
            .ok_or_else(|| ("sgsize".to_string(), "expected a list of positive integers".to_string()))?,
    };
    let mut points: Vec<Point> = Vec::new();
    for mut p in f.tables("point")? {
        let name = p.string("name")?;
        let column_name = p.string("column")?;
        let column =
            Column::parse(&column_name).ok_or_else(|| (p.path("column"), format!("unknown column `{column_name}`")))?;
        let progress = match p.opt_string("progress")?.as_deref() {
            None | Some("none") => None,
            Some(s) => Some(
                ProgressClass::parse(s)
                    .ok_or_else(|| (p.path("progress"), format!("unknown class `{s}` (none, weakly-parallel)")))?,
            ),
        };
        let settings = settings(&mut p)?;
        if points.iter().any(|q| q.name == name) {
            return Err((p.path("name"), format!("point `{name}` is declared twice")));
        }
        p.finish()?;
        points.push(Point { name, column, progress, settings });
    }
    let mut configs: Vec<NamedConfig> = Vec::new();
    for mut c in f.tables("config")? {
        let name = c.string("name")?;
        let settings = settings(&mut c)?;
        if configs.iter().any(|q| q.name == name) {
            return Err((c.path("name"), format!("config `{name}` is declared twice")));
        }
        c.finish()?;
        configs.push(NamedConfig { name, settings });
    }
    f.finish()?;
    Ok(Declaration { implementation, capabilities, sgsizes, points, configs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Declaration, LoadError> {
        Declaration::parse(text, Path::new("p.toml"))
    }

    #[test]
    fn a_points_file() {
        let d = parse(
            r#"format = 1
implementation = "sim"
capabilities = ["matrix"]
sgsize = [8, 32]
[[point]]
name = "sisd"
column = "mimd"
progress = "weakly-parallel"
set = { exec_model = "sisd", "x.y" = 2 }
[[config]]
name = "big"
set = { num_sms = 4 }
"#,
        )
        .unwrap();
        assert_eq!(d.implementation(), "sim");
        assert!(d.has_capability("matrix") && !d.has_capability("f16"));
        assert_eq!(d.sgsizes(), [8, 32]);
        let p = &d.points()[0];
        assert_eq!((p.name(), p.column(), p.progress()), ("sisd", Column::Mimd, Some(ProgressClass::WeaklyParallel)));
        let set: Vec<String> = p.settings().iter().map(ToString::to_string).collect();
        assert_eq!(set, ["exec_model=sisd", "x.y=2"]);
        assert_eq!(d.config("big").unwrap().settings()[0].to_string(), "num_sms=4");
    }

    #[test]
    fn refusals_name_the_field() {
        let bad = |t: &str| parse(t).unwrap_err().to_string();
        assert!(bad("format = 2").contains("format 2"));
        assert!(bad("format = 1\ncapabilities = [\"warp\"]").contains("unknown capability `warp`"));
        assert!(bad("format = 1\n[[point]]\nname = \"a\"\ncolumn = \"vliw\"").contains("point[0].column"));
        assert!(bad("format = 1\n[[point]]\nname = \"a\"\ncolumn = \"simt\"\nset = {}\nextra = 1")
            .contains("point[0].extra"));
        let twice = "format = 1\n[[point]]\nname = \"a\"\ncolumn = \"simt\"\n[[point]]\nname = \"a\"\ncolumn = \"its\"";
        assert!(bad(twice).contains("declared twice"));
    }
}
