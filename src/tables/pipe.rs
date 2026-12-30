// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Pipeline and energy classes: the informative timing columns of the
//! instruction tables (spec README.md, template sections Unit and Energy).
//!
//! The tables say which class an instruction belongs to; the numbers of a
//! class (default latency and issue cost under simpipe's presets, the
//! configuration keys that change them, and the energy-table entry) are
//! simpipe's, and come from the data file `spec/data/simpipe-timing.json`
//! that [`super::timing`] reads. Nothing here is normative: the encoding
//! carries no timing (spec R8.4).

/// The pipeline class of an instruction: which timing rule simpipe applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum PipeClass {
    /// A single ALU operation.
    Alu,
    /// `div` and `rem`: the SFU, with a longer latency for integers.
    Divide,
    /// A special function on the SFU.
    Sfu,
    /// A load or store through the memory hierarchy (`ld.arg`: the ALU).
    LoadStore,
    /// An atomic at its serialization point.
    Atomic,
    /// A memory fence.
    Fence,
    /// A branch, `exit` or `nop`.
    Control,
    /// A named barrier.
    Barrier,
    /// The grid barrier.
    GridSync,
    /// `sgvote` and `sgshuffle`.
    SgExchange,
    /// `sgreduce` and `sgscan`.
    SgReduce,
    /// A WG collective.
    WgCollective,
    /// The matrix unit.
    Matrix,
    /// An extension unit.
    Custom,
    /// A channel operation (no OpenXIMX 0.1 timing).
    Channel,
}

impl PipeClass {
    /// Every class, in the order the data file lists them.
    pub(crate) const ALL: [PipeClass; 15] = [
        PipeClass::Alu,
        PipeClass::Divide,
        PipeClass::Sfu,
        PipeClass::LoadStore,
        PipeClass::Atomic,
        PipeClass::Fence,
        PipeClass::Control,
        PipeClass::Barrier,
        PipeClass::GridSync,
        PipeClass::SgExchange,
        PipeClass::SgReduce,
        PipeClass::WgCollective,
        PipeClass::Matrix,
        PipeClass::Custom,
        PipeClass::Channel,
    ];

    /// The class's key in the data file and on the pages.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            PipeClass::Alu => "alu",
            PipeClass::Divide => "divide",
            PipeClass::Sfu => "sfu",
            PipeClass::LoadStore => "load-store",
            PipeClass::Atomic => "atomic",
            PipeClass::Fence => "fence",
            PipeClass::Control => "control",
            PipeClass::Barrier => "barrier",
            PipeClass::GridSync => "grid-sync",
            PipeClass::SgExchange => "sg-exchange",
            PipeClass::SgReduce => "sg-reduce",
            PipeClass::WgCollective => "wg-collective",
            PipeClass::Matrix => "matrix",
            PipeClass::Custom => "custom",
            PipeClass::Channel => "channel",
        }
    }
}

/// The energy class of an instruction: which entry of simpipe's energy
/// table its execution charges, besides issue and register-file energy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum EnergyClass {
    /// An ALU operation.
    Alu,
    /// A special-function operation.
    Sfu,
    /// A load, store or atomic (plus the caches and memory it reaches).
    LoadStore,
    /// A control instruction, barrier or collective step.
    Control,
    /// Matrix multiply-accumulates.
    Matrix,
    /// An extension unit's own energy.
    Custom,
    /// A channel operation (none in OpenXIMX 0.1).
    Channel,
}

impl EnergyClass {
    /// Every class, in the order the data file lists them.
    pub(crate) const ALL: [EnergyClass; 7] = [
        EnergyClass::Alu,
        EnergyClass::Sfu,
        EnergyClass::LoadStore,
        EnergyClass::Control,
        EnergyClass::Matrix,
        EnergyClass::Custom,
        EnergyClass::Channel,
    ];

    /// The class's key in the data file and on the pages.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            EnergyClass::Alu => "alu",
            EnergyClass::Sfu => "sfu",
            EnergyClass::LoadStore => "load-store",
            EnergyClass::Control => "control",
            EnergyClass::Matrix => "matrix",
            EnergyClass::Custom => "custom",
            EnergyClass::Channel => "channel",
        }
    }
}
