// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The whole vocabulary of OpenXIMX as one value: the instruction forms by
//! section, the directives, special registers, older spellings, types,
//! models and the diagnostic catalogue. simpipe's guide renders its ISA
//! reference page from the JSON form of this value ([`super::render`]),
//! and the editor grammar takes its word lists from it.

use super::directive::{self, DirectiveInfo};
use super::sreg::{self, SregInfo};
use super::{entries, spelling, Form, Section};
use crate::diag::{catalogue, CodeInfo};
use crate::ir::{Model, Ty};
use serde::Serialize;

/// Everything the ISA reference shows, as data.
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct Reference {
    /// The OpenXIMX version described, `0.1`.
    pub version: String,
    /// The instruction forms, by section in reference order.
    pub sections: Vec<SectionRef>,
    /// The directives.
    pub directives: &'static [DirectiveInfo],
    /// Older directive names: (older, primary).
    pub older_directives: &'static [(&'static str, &'static str)],
    /// The special registers.
    pub special_registers: &'static [SregInfo],
    /// Older special-register names: (older, primary).
    pub older_special_registers: &'static [(&'static str, &'static str)],
    /// Older instruction spellings: (older, primary).
    pub older_mnemonics: &'static [(&'static str, &'static str)],
    /// Older modifier spellings: (older, primary).
    pub older_modifiers: &'static [(&'static str, &'static str)],
    /// The type suffixes.
    pub types: Vec<&'static str>,
    /// The execution models, as `.model` spells them.
    pub models: Vec<&'static str>,
    /// The diagnostic catalogue.
    pub diagnostics: Vec<&'static CodeInfo>,
}

/// One section of the instruction reference with its forms.
#[derive(Clone, Debug, Serialize)]
#[non_exhaustive]
pub struct SectionRef {
    /// The section.
    pub id: Section,
    /// Its heading.
    pub title: &'static str,
    /// Its forms, in table order.
    pub instructions: Vec<&'static Form>,
}

/// The reference data of this crate's OpenXIMX version.
///
/// # Examples
///
/// ```
/// let r = openximx::tables::reference();
/// assert_eq!(r.sections.iter().map(|s| s.instructions.len()).sum::<usize>(), 62);
/// assert_eq!(r.version, "0.1");
/// ```
#[must_use]
pub fn reference() -> Reference {
    Reference {
        version: crate::ISA_VERSION.to_string(),
        sections: Section::ALL
            .iter()
            .map(|&id| SectionRef {
                id,
                title: id.title(),
                instructions: entries().filter(|e| e.section == id).flat_map(|e| e.forms.iter()).collect(),
            })
            .collect(),
        directives: directive::DIRECTIVES,
        older_directives: directive::OLDER_NAMES,
        special_registers: sreg::SREGS,
        older_special_registers: sreg::OLDER_NAMES,
        older_mnemonics: spelling::OLDER_MNEMONICS,
        older_modifiers: spelling::OLDER_MODIFIERS,
        types: Ty::ALL.iter().map(|t| t.name()).collect(),
        models: Model::ALL.iter().map(|m| m.name()).collect(),
        diagnostics: catalogue::entries().collect(),
    }
}
