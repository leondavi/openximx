// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The informative timing and energy data of the reference pages: per
//! pipeline class the default latency and issue cost under simpipe's GPU
//! presets and the configuration keys that change them, and per energy
//! class the entry of simpipe's energy table (spec README.md, template
//! sections Unit and Energy).
//!
//! The data are simpipe's, not the ISA's (the encoding carries no timing,
//! spec R8.4), so they live in a data file,
//! `spec/data/simpipe-timing.json`. The file is written by
//! hand from the presets of simpipe's `GpuConfig`. The format, version 1, is one JSON
//! object:
//!
//! ```json
//! {
//!   "format": 1,
//!   "source": "where the numbers come from",
//!   "presets": ["edu-tiny", "edu-small", "research-medium", "research-large"],
//!   "pipes": {
//!     "alu": {
//!       "unit": "ALU",
//!       "latency": "alu.latency: 4 cycles in every preset",
//!       "issue": "ceil(%sgsize / alu.lanes) cycles of one ALU pipeline",
//!       "keys": ["gpu.alu.latency", "gpu.alu.lanes", "gpu.alu.units"],
//!       "cycles": { "edu-tiny": 4, "edu-small": 4, "research-medium": 4, "research-large": 4 }
//!     }
//!   },
//!   "energy": {
//!     "alu": { "entry": "cu.alu_pj", "default": "1.2 pJ per active thread", "keys": ["gpu.energy.overrides"] }
//!   }
//! }
//! ```
//!
//! `pipes` has exactly one member per pipeline class of the tables
//! (`alu`, `divide`, `sfu`, `load-store`, `atomic`, `fence`, `control`,
//! `barrier`, `grid-sync`, `sg-exchange`, `sg-reduce`, `wg-collective`,
//! `matrix`, `custom`, `channel`) and `energy` one per energy class
//! (`alu`, `sfu`, `load-store`, `control`, `matrix`, `custom`, `channel`); unknown
//! members are refused, so the file and the tables cannot drift apart.

use super::pipe::{EnergyClass, PipeClass};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;

/// The data file's path in the repository.
pub const DATA_FILE: &str = "spec/data/simpipe-timing.json";

/// The format version this crate reads.
const FORMAT: u32 = 1;

/// The timing of one pipeline class.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct PipeTiming {
    /// The functional unit, as `Unit::name` spells it.
    pub(crate) unit: String,
    /// The default result latency, with the values under the presets.
    pub(crate) latency: String,
    /// The issue cost: how long the instruction occupies its unit.
    pub(crate) issue: String,
    /// The configuration keys that change the timing.
    pub(crate) keys: Vec<String>,
    /// The default result latency in cycles under each preset, where it is
    /// one number (empty when it depends on more than the preset, such as
    /// the memory path); when present it names exactly the file's presets.
    #[serde(default)]
    pub(crate) cycles: BTreeMap<String, u32>,
}

/// The energy of one energy class.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct EnergyEntry {
    /// The entry of simpipe's energy table, `cu.alu_pj`.
    pub(crate) entry: String,
    /// Its default value and what it is charged per.
    pub(crate) default: String,
    /// The configuration keys that change it.
    pub(crate) keys: Vec<String>,
}

/// The file as it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: u32,
    source: String,
    presets: Vec<String>,
    pipes: BTreeMap<String, PipeTiming>,
    energy: BTreeMap<String, EnergyEntry>,
}

/// The timing and energy data of the reference, checked against the
/// tables' pipeline and energy classes.
///
/// # Examples
///
/// ```
/// let json = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/spec/data/simpipe-timing.json")).unwrap();
/// let timing = openximx::tables::timing::Timing::from_json(&json).unwrap();
/// assert!(timing.source().contains("simpipe"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timing {
    source: String,
    presets: Vec<String>,
    pipes: BTreeMap<String, PipeTiming>,
    energy: BTreeMap<String, EnergyEntry>,
}

impl Timing {
    /// Reads the data file's text.
    ///
    /// # Errors
    ///
    /// [`TimingError`] if the text is not the JSON of format 1, or if its
    /// classes are not exactly the tables' classes.
    pub fn from_json(text: &str) -> Result<Timing, TimingError> {
        let f: File = serde_json::from_str(text).map_err(|e| TimingError::Json(e.to_string()))?;
        if f.format != FORMAT {
            return Err(TimingError::Format(f.format));
        }
        if f.presets.is_empty() {
            return Err(TimingError::NoPresets);
        }
        check_keys("pipes", &f.pipes, &PipeClass::ALL.map(PipeClass::key))?;
        for (class, p) in &f.pipes {
            if !p.cycles.is_empty() && !p.cycles.keys().eq(sorted(&f.presets).iter()) {
                return Err(TimingError::Presets { class: class.clone() });
            }
        }
        check_keys("energy", &f.energy, &EnergyClass::ALL.map(EnergyClass::key))?;
        Ok(Timing { source: f.source, presets: f.presets, pipes: f.pipes, energy: f.energy })
    }

    /// Where the numbers come from.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The presets the numbers are given for.
    pub(crate) fn presets(&self) -> &[String] {
        &self.presets
    }

    /// The timing of pipeline class `class`.
    pub(crate) fn pipe(&self, class: PipeClass) -> Option<&PipeTiming> {
        self.pipes.get(class.key())
    }

    /// The energy entry of energy class `class`.
    pub(crate) fn energy(&self, class: EnergyClass) -> Option<&EnergyEntry> {
        self.energy.get(class.key())
    }
}

/// `presets`, sorted (the order of a `BTreeMap`'s keys).
fn sorted(presets: &[String]) -> Vec<String> {
    let mut v = presets.to_vec();
    v.sort();
    v
}

/// Fails unless the members of `map` are exactly `want`.
fn check_keys<V>(what: &'static str, map: &BTreeMap<String, V>, want: &[&'static str]) -> Result<(), TimingError> {
    if let Some(&missing) = want.iter().find(|k| !map.contains_key(**k)) {
        return Err(TimingError::Missing { what, class: missing });
    }
    if let Some(extra) = map.keys().find(|k| !want.contains(&k.as_str())) {
        return Err(TimingError::Unknown { what, class: extra.clone() });
    }
    Ok(())
}

/// Why a timing data file was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TimingError {
    /// The text is not JSON of the expected shape; the parser's message.
    Json(String),
    /// The file declares a format version this crate does not read.
    Format(u32),
    /// The file names no preset.
    NoPresets,
    /// A class of the tables has no member in `pipes` or `energy`.
    Missing {
        /// `pipes` or `energy`.
        what: &'static str,
        /// The class's key.
        class: &'static str,
    },
    /// A pipeline class's `cycles` does not name exactly the presets.
    Presets {
        /// The class's key.
        class: String,
    },
    /// A member names no class of the tables.
    Unknown {
        /// `pipes` or `energy`.
        what: &'static str,
        /// The member's key.
        class: String,
    },
}

impl fmt::Display for TimingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TimingError::Json(e) => write!(f, "{DATA_FILE}: {e}"),
            TimingError::Format(v) => write!(f, "{DATA_FILE}: format {v}, but this crate reads format {FORMAT}"),
            TimingError::NoPresets => write!(f, "{DATA_FILE}: `presets` is empty"),
            TimingError::Presets { class } => {
                write!(f, "{DATA_FILE}: `pipes.{class}.cycles` must name exactly the presets of `presets`")
            }
            TimingError::Missing { what, class } => write!(f, "{DATA_FILE}: `{what}` has no entry `{class}`"),
            TimingError::Unknown { what, class } => {
                write!(f, "{DATA_FILE}: `{what}.{class}` is not a class of the instruction tables")
            }
        }
    }
}

impl std::error::Error for TimingError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn committed() -> String {
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/spec/data/simpipe-timing.json")).unwrap()
    }

    #[test]
    fn the_committed_file_is_complete() {
        let t = Timing::from_json(&committed()).unwrap();
        assert!(PipeClass::ALL.iter().all(|&c| t.pipe(c).is_some()));
        assert!(EnergyClass::ALL.iter().all(|&c| t.energy(c).is_some()));
        assert_eq!(t.presets().len(), 4);
    }

    #[test]
    fn bad_files_are_refused_with_a_reason() {
        assert!(matches!(Timing::from_json("{"), Err(TimingError::Json(_))));
        let text = committed();
        let v2 = text.replacen("\"format\": 1", "\"format\": 2", 1);
        assert_eq!(Timing::from_json(&v2), Err(TimingError::Format(2)));
        let short = text.replacen("\"research-large\": 4", "\"research-largest\": 4", 1);
        assert_eq!(Timing::from_json(&short), Err(TimingError::Presets { class: "alu".into() }));
        let renamed = text.replacen("\"sg-reduce\":", "\"sg-reduction\":", 1);
        let e = Timing::from_json(&renamed).unwrap_err();
        assert_eq!(e, TimingError::Missing { what: "pipes", class: "sg-reduce" });
        assert!(e.to_string().contains("has no entry `sg-reduce`"));
    }
}
