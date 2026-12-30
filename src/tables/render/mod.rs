// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Renderings of the tables: the JSON reference for simpipe's guide and the
//! editor grammar, and the generated parts of the specification (spec
//! README.md, "the per-instruction reference template").
//!
//! [`generate`] produces every generated text of the specification from
//! the tables, the diagnostic catalogue and the timing data file:
//!
//! | Output | From | Module |
//! |---|---|---|
//! | `spec/09-instructions/README.md`: contents and the pseudocode helpers | tables | `index` |
//! | `spec/09-instructions/<section>.md`: one page per reference section, one entry per instruction in the fixed template | tables, timing | `page` |
//! | `spec/09-instructions/opcode-map.md` and the `opcode-map` region of `spec/08-binary-encoding.md` | tables | `opcode_map` |
//! | the code-table regions of `spec/08-binary-encoding.md` (SUB layouts, TY, RND, MEM, operand kinds, special registers, section kinds, kernel entry, hint keys) | tables, container constants | `encoding_tables` |
//! | the `format-classes` and `type-sets` regions of `spec/06-instruction-formats.md` | tables | `formats` |
//! | `spec/appendix-c-diagnostics.md` | `diag::catalogue` | `diagnostics` |
//!
//! The binary `gen-spec` writes them; `tests/spec_in_sync.rs` fails if a
//! committed file differs. Generation is deterministic: no map is iterated
//! in an order that depends on hashing, and the text depends on nothing but
//! its inputs.

mod diagnostics;
mod encoding_tables;
mod formats;
mod index;
mod opcode_map;
pub(super) mod page;

use super::reference::Reference;
use super::timing::Timing;
use super::{entries, InstrInfo, Section};
use std::fmt;

/// `reference` as pretty-printed JSON with a trailing newline: the form
/// simpipe commits as `docs/tools/data/openximx-isa.json`.
///
/// # Examples
///
/// ```
/// let json = openximx::tables::render::reference_json(&openximx::tables::reference()).unwrap();
/// assert!(json.contains("\"name\": \"ld.arg\""));
/// assert!(json.ends_with("}\n"));
/// ```
///
/// # Errors
///
/// [`RenderError::Json`] if serialization fails, which the reference's
/// plain strings, integers and sequences never cause.
pub fn reference_json(reference: &Reference) -> Result<String, RenderError> {
    let mut s = serde_json::to_string_pretty(reference).map_err(|e| RenderError::Json(e.to_string()))?;
    s.push('\n');
    Ok(s)
}

/// One text the generator produces: a whole file, or the region of a file
/// between the markers `<!-- gen:NAME begin -->` and `<!-- gen:NAME end -->`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Generated {
    /// The file, relative to the repository root
    /// (`spec/09-instructions/memory.md`).
    pub path: String,
    /// The region's name when the text replaces a region, `None` when it is
    /// the whole file.
    pub region: Option<&'static str>,
    /// The text, ending in a newline.
    pub text: String,
}

impl Generated {
    /// The file's contents with this text in place, given its current
    /// contents (`None` when the file does not exist yet).
    ///
    /// # Errors
    ///
    /// [`RenderError::MissingFile`] for a region of a file that does not
    /// exist; [`RenderError::Markers`] when the file does not hold the
    /// region's two markers, in order, exactly once.
    pub fn apply(&self, current: Option<&str>) -> Result<String, RenderError> {
        let Some(region) = self.region else { return Ok(self.text.clone()) };
        let current = current.ok_or_else(|| RenderError::MissingFile { path: self.path.clone() })?;
        let markers = || RenderError::Markers { path: self.path.clone(), region };
        // The markers are whole lines; a marker quoted inside a paragraph
        // does not count.
        let line_at = |marker: &str| -> Result<usize, RenderError> {
            let mut found = current.match_indices(marker).filter(|&(at, _)| {
                let starts = at == 0 || current.as_bytes()[at - 1] == b'\n';
                let ends = current[at + marker.len()..].starts_with('\n') || at + marker.len() == current.len();
                starts && ends
            });
            match (found.next(), found.next()) {
                (Some((at, _)), None) => Ok(at),
                _ => Err(markers()),
            }
        };
        let begin = format!("<!-- gen:{region} begin -->");
        let b = line_at(&begin)? + begin.len() + 1;
        let e = line_at(&format!("<!-- gen:{region} end -->"))?;
        if e < b {
            return Err(markers());
        }
        Ok(format!("{}{}{}", &current[..b], self.text, &current[e..]))
    }
}

/// Why the generated specification cannot be produced or applied.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderError {
    /// A table entry lacks reference data (encoding, semantics, example) or
    /// the timing data lack its class.
    Incomplete {
        /// The entry's mnemonic.
        name: &'static str,
        /// What is missing.
        what: &'static str,
    },
    /// A table entry cites an anchor whose prefix names no spec file.
    UnknownAnchor {
        /// The entry's mnemonic.
        name: &'static str,
        /// The anchor.
        anchor: &'static str,
    },
    /// The JSON reference could not be serialized; the serializer's message.
    Json(String),
    /// A region is generated into a file that does not exist.
    MissingFile {
        /// The file.
        path: String,
    },
    /// A file lacks a region's markers, or holds them twice or out of order.
    Markers {
        /// The file.
        path: String,
        /// The region.
        region: &'static str,
    },
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RenderError::Incomplete { name, what } => write!(f, "table entry `{name}` has no {what}"),
            RenderError::UnknownAnchor { name, anchor } => {
                write!(f, "table entry `{name}` cites `{anchor}`, whose prefix names no spec file")
            }
            RenderError::Json(e) => write!(f, "the JSON reference: {e}"),
            RenderError::MissingFile { path } => write!(f, "{path} does not exist"),
            RenderError::Markers { path, region } => write!(
                f,
                "{path}: the markers `<!-- gen:{region} begin -->` and `<!-- gen:{region} end -->` must each appear \
                 once, in order"
            ),
        }
    }
}

impl std::error::Error for RenderError {}

/// The directory of chapter 9, relative to the repository root.
const CHAPTER_9: &str = "spec/09-instructions";

/// Every generated text of the specification.
///
/// # Errors
///
/// [`RenderError::Incomplete`] if a table entry lacks its encoding or
/// reference data, or the timing data lack one of its classes.
///
/// # Examples
///
/// ```
/// use openximx::tables::{render, timing::Timing};
/// let json = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/spec/data/simpipe-timing.json")).unwrap();
/// let out = render::generate(&Timing::from_json(&json).unwrap()).unwrap();
/// assert!(out.iter().any(|g| g.path == "spec/09-instructions/memory.md"));
/// assert!(out.iter().any(|g| g.region == Some("opcode-map")));
/// ```
pub fn generate(timing: &Timing) -> Result<Vec<Generated>, RenderError> {
    let whole = |path: String, text: String| Generated { path, region: None, text };
    let mut out = vec![whole(format!("{CHAPTER_9}/README.md"), index::readme())];
    for (number, &section) in Section::ALL.iter().enumerate() {
        let path = format!("{CHAPTER_9}/{}.md", page_file(section));
        out.push(whole(path, page::section_page(number + 1, section, timing)?));
    }
    let map = opcode_map::table()?;
    out.push(whole(format!("{CHAPTER_9}/opcode-map.md"), opcode_map::page(&map)));
    out.push(Generated { path: "spec/08-binary-encoding.md".into(), region: Some("opcode-map"), text: map });
    for (region, text) in encoding_tables::regions() {
        out.push(Generated { path: "spec/08-binary-encoding.md".into(), region: Some(region), text });
    }
    let ch6 = "spec/06-instruction-formats.md";
    out.push(Generated { path: ch6.into(), region: Some("format-classes"), text: formats::format_classes() });
    out.push(Generated { path: ch6.into(), region: Some("type-sets"), text: formats::type_sets() });
    out.push(whole("spec/appendix-c-diagnostics.md".into(), diagnostics::appendix()));
    Ok(out)
}

/// The file name (without `.md`) of a section's page.
const fn page_file(section: Section) -> &'static str {
    match section {
        Section::Data => "data-movement",
        Section::Arithmetic => "arithmetic",
        Section::Bits => "bits",
        Section::Compare => "comparison",
        Section::Special => "special-functions",
        Section::Memory => "memory",
        Section::Atomic => "atomics",
        Section::Control => "control-flow",
        Section::Sync => "synchronization",
        Section::Subgroup => "sub-group",
        Section::Units => "matrix-and-extension",
        Section::Channel => "channels",
    }
}

/// The entries of a section, in table order.
fn section_entries(section: Section) -> impl Iterator<Item = &'static InstrInfo> {
    entries().filter(move |e| e.section == section)
}

/// The Markdown heading anchor of an instruction's entry, as GitHub and
/// mdBook derive it from the heading `` `ld` — Load ``.
fn entry_anchor(e: &InstrInfo) -> String {
    let title = e.docs.map_or("", |d| d.title);
    let heading = format!("{} — {}", e.name, title).to_lowercase();
    heading
        .chars()
        .filter_map(|c| match c {
            'a'..='z' | '0'..='9' | '-' | '_' => Some(c),
            ' ' => Some('-'),
            _ => None,
        })
        .collect()
}

/// The comment that heads every generated file.
const GENERATED_NOTE: &str = "<!-- GENERATED by `cargo run --bin gen-spec` from the openximx crate (src/tables/, \
     src/diag/catalogue/, spec/data/simpipe-timing.json). Do not edit: tests/spec_in_sync.rs fails if this file \
     differs from the generator's output. -->\n";

#[cfg(test)]
mod tests {
    use super::*;

    fn region(text: &str) -> Generated {
        Generated { path: "x.md".into(), region: Some("r"), text: text.into() }
    }

    #[test]
    fn regions_are_replaced_between_their_markers() {
        let file = "a\n<!-- gen:r begin -->\nold\n<!-- gen:r end -->\nz\n";
        assert_eq!(region("new\n").apply(Some(file)).unwrap(), "a\n<!-- gen:r begin -->\nnew\n<!-- gen:r end -->\nz\n");
        let swapped = "<!-- gen:r end -->\n<!-- gen:r begin -->\n";
        assert!(matches!(region("x\n").apply(Some(swapped)), Err(RenderError::Markers { .. })));
        assert!(matches!(region("x\n").apply(Some("none")), Err(RenderError::Markers { .. })));
        assert!(matches!(region("x\n").apply(None), Err(RenderError::MissingFile { .. })));
        let whole = Generated { path: "y.md".into(), region: None, text: "all\n".into() };
        assert_eq!(whole.apply(Some("old")).unwrap(), "all\n");
    }

    #[test]
    fn anchors_follow_the_heading() {
        let e = super::super::lookup("atom.noret").unwrap();
        assert_eq!(entry_anchor(e), "atomnoret--atomic-without-a-result-reduction-to-memory");
    }
}
