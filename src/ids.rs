// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Newtypes for the indices and masks of the ISA.
//!
//! Every index that the IR, the analyses or the binary form pass around has
//! its own type, so a register number can never be used as a PC or a
//! predicate by mistake. The ranges are
//! the architectural limits of spec chapter 4 and DESIGN.md section 7:
//!
//! | Type | Names | Range |
//! |---|---|---|
//! | [`Pc`] | an instruction of one kernel | `0..u32::MAX` |
//! | [`RegId`] | a general register `r0`-`r254` | [`RegId::MAX`] = 254 (R4.1) |
//! | [`PredId`] | a predicate `p0`-`p7` | [`PredId::MAX`] = 7 (R4.4) |
//! | [`ChanId`] | a channel of a program | `u8` |
//! | [`LitIndex`] | an entry of a kernel's literal pool (`.xbin`) | `u8` |
//! | [`KernelId`] | a kernel of a module | `u32` |
//! | [`LaneMask`] | a set of lanes of one SG | lanes `0..64` (`%sgsize` <= 64) |
//!
//! The constructors that take raw numbers check the range and return
//! `Option`, so values decoded from untrusted input never panic.

use std::fmt;

/// The index of an instruction within its kernel (program counter).
///
/// PCs are dense: the instructions of a kernel are `Pc(0)` to
/// `Pc(len - 1)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Pc(pub u32);

impl Pc {
    /// The PC as a `usize`, for indexing per-instruction tables.
    #[inline]
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// The PC of instruction `index`. A kernel holds at most 2^24
    /// instructions (spec section 8.8.9), so every index of a valid kernel
    /// fits; a larger index saturates to `u32::MAX`, which no instruction
    /// has.
    #[inline]
    #[must_use]
    pub fn from_index(index: usize) -> Pc {
        Pc(u32::try_from(index).unwrap_or(u32::MAX))
    }

    /// The PC of the next instruction, or `None` on overflow.
    #[inline]
    #[must_use]
    pub const fn next(self) -> Option<Pc> {
        match self.0.checked_add(1) {
            Some(n) => Some(Pc(n)),
            None => None,
        }
    }
}

impl fmt::Display for Pc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A general register `r0`-`r254` (spec R4.1).
///
/// The value 255 is not a register: the binary form uses it for "no base
/// register" in a memory operand (spec chapter 8), so it can never be
/// constructed here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RegId(u8);

impl RegId {
    /// The highest register number, `r254` (spec R4.1).
    pub const MAX: u8 = 254;
    /// The number of architectural registers, `r0`-`r254`.
    pub const COUNT: u16 = Self::MAX as u16 + 1;

    /// The register `r<n>`, or `None` if `n` is above [`RegId::MAX`].
    #[inline]
    #[must_use]
    pub const fn new(n: u8) -> Option<RegId> {
        if n <= Self::MAX {
            Some(RegId(n))
        } else {
            None
        }
    }

    /// The register number.
    #[inline]
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }

    /// The register `n` places above this one, or `None` past `r254`
    /// (for the elements of a register vector).
    #[inline]
    #[must_use]
    pub const fn offset(self, n: u8) -> Option<RegId> {
        match self.0.checked_add(n) {
            Some(r) => RegId::new(r),
            None => None,
        }
    }
}

impl fmt::Display for RegId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "r{}", self.0)
    }
}

/// A predicate register `p0`-`p7` (spec R4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PredId(u8);

impl PredId {
    /// The highest predicate number, `p7` (spec R4.4).
    pub const MAX: u8 = 7;
    /// The number of predicate registers.
    pub const COUNT: u8 = Self::MAX + 1;

    /// The predicate `p<n>`, or `None` if `n` is above [`PredId::MAX`].
    #[inline]
    #[must_use]
    pub const fn new(n: u8) -> Option<PredId> {
        if n <= Self::MAX {
            Some(PredId(n))
        } else {
            None
        }
    }

    /// The predicate number.
    #[inline]
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

impl fmt::Display for PredId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "p{}", self.0)
    }
}

/// A channel of a MIMD program: an index into the kernel's channel table
/// (spec chapter 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChanId(pub u8);

impl fmt::Display for ChanId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "chan#{}", self.0)
    }
}

/// An entry of a kernel's literal pool in the binary form (spec chapter 8).
///
/// The text form has no literal pool; the encoder assigns these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LitIndex(pub u8);

/// The index of a kernel within its module, in source order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct KernelId(pub u32);

impl KernelId {
    /// The id as a `usize`, for indexing [`crate::ir::Module`]'s kernels.
    #[inline]
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// A set of lanes of one SG, lane `i` in bit `i`.
///
/// 64 bits cover every SG width the ISA allows (`%sgsize` is 1 to 64, spec
/// section 4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct LaneMask(pub u64);

impl LaneMask {
    /// The widest SG the ISA allows (spec section 4.3).
    pub const MAX_LANES: u32 = 64;
    /// No lane.
    pub const EMPTY: LaneMask = LaneMask(0);

    /// The lanes `0..n` of an SG of width `n`; `n` above
    /// [`LaneMask::MAX_LANES`] is clamped to it.
    #[inline]
    #[must_use]
    pub const fn first(n: u32) -> LaneMask {
        if n >= Self::MAX_LANES {
            LaneMask(u64::MAX)
        } else {
            LaneMask((1u64 << n) - 1)
        }
    }

    /// True if lane `lane` is in the set (false for lanes past 63).
    #[inline]
    #[must_use]
    pub const fn contains(self, lane: u32) -> bool {
        lane < Self::MAX_LANES && self.0 & (1u64 << lane) != 0
    }

    /// The number of lanes in the set.
    #[inline]
    #[must_use]
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }

    /// True if the set has no lane.
    #[inline]
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_range_excludes_255() {
        assert_eq!(RegId::new(254).map(RegId::get), Some(254));
        assert_eq!(RegId::new(255), None);
        assert_eq!(RegId::new(250).and_then(|r| r.offset(4)).map(RegId::get), Some(254));
        assert_eq!(RegId::new(251).and_then(|r| r.offset(4)), None);
    }

    #[test]
    fn predicate_range_is_p0_to_p7() {
        assert!(PredId::new(7).is_some());
        assert!(PredId::new(8).is_none());
        assert_eq!(PredId::new(3).map(|p| p.to_string()), Some("p3".to_string()));
    }

    #[test]
    fn lane_masks() {
        assert_eq!(LaneMask::first(0), LaneMask::EMPTY);
        assert_eq!(LaneMask::first(32).count(), 32);
        assert_eq!(LaneMask::first(64).0, u64::MAX);
        assert_eq!(LaneMask::first(65).0, u64::MAX);
        assert!(LaneMask::first(8).contains(7));
        assert!(!LaneMask::first(8).contains(8));
        assert!(!LaneMask(u64::MAX).contains(64));
    }

    #[test]
    fn pc_next_saturates_to_none() {
        assert_eq!(Pc(3).next(), Some(Pc(4)));
        assert_eq!(Pc(u32::MAX).next(), None);
    }
}
