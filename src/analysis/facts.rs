// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The per-instruction facts a [`super::CfgView`] reports beyond control
//! flow: where an instruction's result comes from ([`ValueSource`], read by
//! the divergence analysis) and what it does that the spin-loop
//! classification, the lints and the report look for ([`Effects`]).
//!
//! The classification of OpenXIMX's instructions and special registers
//! into these facts is normative; every [`super::CfgView`] implementation
//! (the crate's own for OXIR, simpipe's `ximx/cfg_view.rs` for `.simt` and
//! OpenCL kernels) MUST follow this table (spec R4.5, `{#state-sregs}`, for
//! the special registers, spec chapter 11 for the tangled instructions):
//!
//! | Instruction | [`ValueSource`] | [`Effects`] |
//! |---|---|---|
//! | arithmetic, logic, `cmp`, `sel`, `cvt`, SFU, `mov` | [`ValueSource::Operands`] | none |
//! | any instruction reading `%lid`, `%gid`, `%lane`, `%cuid`, `%clock`, `%role`, `%rlid`, `%rsize` | [`ValueSource::Varying`] | as the instruction |
//! | (special registers `%wgsize`, `%wgid`, `%nwg`, `%sgid`, `%sgsize` and immediates count as uniform operands) | | |
//! | `ld.arg` | [`ValueSource::Uniform`] | none |
//! | `ld.global`, `ld.local` | [`ValueSource::Varying`] | [`Effects::MEMORY_READ`] |
//! | `atom` | [`ValueSource::Varying`] | [`Effects::MEMORY_READ`], [`Effects::ATOMIC`] |
//! | `atom.noret` | (no result) | [`Effects::ATOMIC`] |
//! | `sgvote`, `sgreduce` | [`ValueSource::Collective`] | [`Effects::SG_COLLECTIVE`] |
//! | `sgshuffle`, `sgscan`, `tmac`, `xop` | [`ValueSource::Varying`] | [`Effects::SG_COLLECTIVE`] |
//! | `wgreduce`, `wgbcast` | [`ValueSource::Collective`] | [`Effects::WG_COLLECTIVE`] |
//! | `wgscan` | [`ValueSource::Varying`] | [`Effects::WG_COLLECTIVE`] |
//! | `barrier.wait`, `barrier.arrive` | (no result) | [`Effects::BARRIER`] |
//! | `grid.sync` | (no result) | [`Effects::GRID_SYNC`] |
//! | `chan.recv`, `chan.tryrecv`, `chan.count` | [`ValueSource::Varying`] | [`Effects::CHANNEL`] |
//! | `chan.send`, `chan.trysend` | [`ValueSource::Varying`] (the success predicate) | [`Effects::CHANNEL`] |
//! | `st`, `fence`, `bra`, `exit`, `nop` | (no result) | none |
//!
//! The special registers `%cuid`, `%role`, `%rlid` and `%rsize` are not
//! uniform over an SG in the table of spec R4.5. Loads other
//! than `ld.arg` are varying even at a uniform address, because another
//! thread may write the location between two lanes' reads.
//! `sgvote` and `sgreduce` give every participant of one dynamic instance
//! the same value (spec R11.5, R11.6), which is why their source is
//! [`ValueSource::Collective`] rather than [`ValueSource::Varying`].

/// Where the value an instruction writes comes from, for the uniformity
/// lattice of [`super::divergence`].
///
/// For an instruction that writes nothing the value is not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ValueSource {
    /// A function of the instruction's register and predicate operands
    /// (immediates and uniform special registers are constants): uniform
    /// when every operand is.
    Operands,
    /// The same in every lane of the SG whatever the operands (`ld.arg`).
    Uniform,
    /// May differ between lanes whatever the operands (lane indices, loads,
    /// atomics, shuffles, scans).
    Varying,
    /// The same in every participant of one dynamic instance of a tangled
    /// instruction (`sgvote`, `sgreduce`, `wgreduce`, `wgbcast`)
    /// counts it uniform only outside every divergent region.
    Collective,
}

/// What an instruction does, as far as the analyses and lints care: a set
/// of flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Effects(u8);

impl Effects {
    /// No effect of interest.
    pub const NONE: Effects = Effects(0);
    /// Reads memory another thread may write: `ld.global`, `ld.local`, and
    /// `atom` with a result (the reads a spin loop polls; simpipe's
    /// `spin_loops`).
    pub const MEMORY_READ: Effects = Effects(1 << 0);
    /// An atomic: `atom`, `atom.noret`.
    pub const ATOMIC: Effects = Effects(1 << 1);
    /// An SG tangled instruction (spec 11.1): `sgshuffle`, `sgvote`,
    /// `sgreduce`, `sgscan`, `tmac`, `xop`.
    pub const SG_COLLECTIVE: Effects = Effects(1 << 2);
    /// A WG collective (spec 11.5): `wgreduce`, `wgscan`, `wgbcast`.
    pub const WG_COLLECTIVE: Effects = Effects(1 << 3);
    /// A WG barrier: `barrier.wait`, `barrier.arrive` (spec chapter 12, B-1).
    pub const BARRIER: Effects = Effects(1 << 4);
    /// A grid barrier: `grid.sync`.
    pub const GRID_SYNC: Effects = Effects(1 << 5);
    /// A channel instruction `chan.*` (programs).
    pub const CHANNEL: Effects = Effects(1 << 6);

    /// The union of two sets of flags.
    #[inline]
    #[must_use]
    pub const fn with(self, other: Effects) -> Effects {
        Effects(self.0 | other.0)
    }

    /// True if every flag of `other` is set.
    #[inline]
    #[must_use]
    pub const fn contains(self, other: Effects) -> bool {
        self.0 & other.0 == other.0
    }

    /// True if any flag of `other` is set.
    #[inline]
    #[must_use]
    pub const fn intersects(self, other: Effects) -> bool {
        self.0 & other.0 != 0
    }

    /// True for an SG or WG collective.
    #[inline]
    #[must_use]
    pub const fn is_collective(self) -> bool {
        self.intersects(Effects::SG_COLLECTIVE.with(Effects::WG_COLLECTIVE))
    }

    /// True for a WG or grid barrier.
    #[inline]
    #[must_use]
    pub const fn is_barrier(self) -> bool {
        self.intersects(Effects::BARRIER.with(Effects::GRID_SYNC))
    }
}

impl std::ops::BitOr for Effects {
    type Output = Effects;

    fn bitor(self, rhs: Effects) -> Effects {
        self.with(rhs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_flags() {
        let e = Effects::MEMORY_READ | Effects::ATOMIC;
        assert!(e.contains(Effects::ATOMIC));
        assert!(!e.contains(Effects::ATOMIC | Effects::BARRIER));
        assert!(e.intersects(Effects::ATOMIC | Effects::BARRIER));
        assert!(!e.is_collective());
        assert!(Effects::WG_COLLECTIVE.is_collective());
        assert!(Effects::GRID_SYNC.is_barrier());
        assert!(!Effects::NONE.is_barrier());
    }
}
