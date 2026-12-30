// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The contract columns of the instruction tables: the contract class of
//! every instruction, its mode exceptions, its capability, and the
//! specification anchors its reference page cites (spec chapters 2, 11,
//! 12, 16 and appendix A): one class and a list of exceptions, not one cell
//! per mode.
//!
//! After rule C1 (spec R11.1) every instruction behaves identically in the
//! three columns SIMT, ITS and MIMD, so a page states one contract class
//! and the list of mode exceptions, which is empty for every instruction
//! but `tmac` (spec R2.7).

/// How an instruction relates to the three-mode contract (spec
/// README.md, the per-instruction template).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ContractClass {
    /// Each thread computes its own result from its own operands.
    Lane,
    /// A memory access or fence, ordered by the memory model.
    Memory,
    /// A sub-group collective over the participants of a dynamic instance.
    SgTangled,
    /// A work-group collective.
    WgTangled,
    /// A named work-group barrier.
    Barrier,
    /// The grid barrier.
    Grid,
    /// A channel operation.
    Channel,
    /// An extension-unit operation, whose function the implementation
    /// defines.
    Extension,
}

impl ContractClass {
    /// The class's name on the reference pages.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            ContractClass::Lane => "Lane",
            ContractClass::Memory => "Memory",
            ContractClass::SgTangled => "SgTangled",
            ContractClass::WgTangled => "WgTangled",
            ContractClass::Barrier => "Barrier",
            ContractClass::Grid => "Grid",
            ContractClass::Channel => "Channel",
            ContractClass::Extension => "Extension",
        }
    }

    /// What the class promises in every column, with the rules that say
    /// so.
    pub(crate) const fn promise(self) -> &'static str {
        match self {
            ContractClass::Lane => {
                "each participating thread's result depends only on its own operands; divergence changes no value \
                 (R10.4, `cf-R10.4`), and no column changes the semantics (R2.6, `modes-invariants`)"
            }
            ContractClass::Memory => {
                "a per-thread memory operation; the memory model has no mode parameter, so every column allows \
                 exactly the same outcomes (R13.1, `mm-no-mode`)"
            }
            ContractClass::SgTangled => {
                "the result depends only on the participants of the dynamic instance and their operands (R11.1 \
                 `tangled-C1`, R11.2 `tangled-C0`, R11.4 `tangled-C2`), identical in every column, also in \
                 divergent control flow"
            }
            ContractClass::WgTangled => {
                "every live thread of the WG reaches it at one static instruction (R12.6, \
                 `sync-wg-collective-uniform`); the result is the two-level fold of R11.11 (`tangled-wg`), \
                 identical in every column"
            }
            ContractClass::Barrier => {
                "arrival is per thread; phases complete by rules B-1 to B-8 of chapter 12, identically in every \
                 column (R12.1, `sync-per-thread`)"
            }
            ContractClass::Grid => {
                "every live thread of the grid at one static instruction, under a cooperative launch (R12.8, \
                 `sync-grid-sync`)"
            }
            ContractClass::Channel => {
                "Planned: a word sent synchronizes-with the receive that takes it (R12.10, `sync-channel-order`); no \
                 OpenXIMX 0.1 implementation runs it"
            }
            ContractClass::Extension => {
                "implementation-defined: the result is the unit's function of the participating threads' operands, as \
                 the implementation documents it (R16.4, `ver-query`); OpenXIMX 0.1 states no rule of its own for \
                 extension units across columns"
            }
        }
    }
}

/// A column of the contract (spec R2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code, reason = "the set of columns is complete; only MIMD has a mode exception in OpenXIMX 0.1")]
pub(crate) enum Column {
    /// One PC per SG and a reconvergence stack.
    Simt,
    /// One PC per lane.
    Its,
    /// One scalar context per thread.
    Mimd,
}

impl Column {
    /// The column's name.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Column::Simt => "SIMT",
            Column::Its => "ITS",
            Column::Mimd => "MIMD",
        }
    }
}

/// A mode exception (spec R2.7): a column, and every configuration that
/// inherits it, refuses to launch a kernel that contains the instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ModeException {
    /// The column.
    pub(crate) column: Column,
    /// What happens and why, citing the rules.
    pub(crate) text: &'static str,
}

/// An optional feature an implementation MAY lack (spec R16.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Capability {
    /// `tmac`.
    Matrix,
    /// The `chan.*` instructions.
    Channels,
}

impl Capability {
    /// The capability's name in `requires` lists.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Capability::Matrix => "matrix",
            Capability::Channels => "channels",
        }
    }
}

/// A case of appendix A (or another anchored rule) that a page lists under
/// Exceptions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Case {
    /// The rule's anchor, as `spec/anchors.txt` lists it.
    pub(crate) anchor: &'static str,
    /// The case and its outcome, in a few words.
    pub(crate) text: &'static str,
}

/// A case citing `anchor`.
pub(crate) const fn case(anchor: &'static str, text: &'static str) -> Case {
    Case { anchor, text }
}

/// The spec file that defines anchors with each prefix, longest prefix
/// first (the prefixes of spec/anchors.txt).
pub(crate) const ANCHOR_FILES: &[(&str, &str)] = &[
    ("prog-model-", "03-program-model.md"),
    ("app-a-", "appendix-a-undefined.md"),
    ("tangled-", "11-tangled-operations.md"),
    ("modes-", "02-execution-modes.md"),
    ("state-", "04-architectural-state.md"),
    ("front-", "00-front-matter.md"),
    ("prog-", "14-forward-progress.md"),
    ("sync-", "12-synchronization.md"),
    ("text-", "07-text-format.md"),
    ("conf-", "17-conformance.md"),
    ("num-", "05-types-and-numerics.md"),
    ("fmt-", "06-instruction-formats.md"),
    ("enc-", "08-binary-encoding.md"),
    ("mat-", "appendix-b-matrix-fragments.md"),
    ("mig-", "15-placement-and-migration.md"),
    ("ver-", "16-versions-and-capabilities.md"),
    ("cf-", "10-control-flow.md"),
    ("mm-", "13-memory-model.md"),
];

/// The spec file (relative to `spec/`) that defines `anchor`, by its
/// prefix.
pub(crate) fn anchor_file(anchor: &str) -> Option<&'static str> {
    ANCHOR_FILES.iter().find(|(p, _)| anchor.starts_with(p)).map(|(_, f)| *f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longer_prefixes_win() {
        assert_eq!(anchor_file("prog-model-sg"), Some("03-program-model.md"));
        assert_eq!(anchor_file("prog-livelock"), Some("14-forward-progress.md"));
        assert_eq!(anchor_file("app-a-div-zero"), Some("appendix-a-undefined.md"));
        assert_eq!(anchor_file("zz-none"), None);
    }
}
