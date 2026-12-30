// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Operands: registers, predicates, special registers, immediates, memory
//! references, register vectors and channels (spec section 6.2).
//!
//! An instruction has five operand slots (D, S0-S3); an empty slot is
//! `None` in [`super::Instr`], which matches the binary form's kind 0. An
//! immediate is stored as its raw 32-bit pattern (spec chapter 8, R8.16):
//! the type that decides how it was written belongs to the instruction, and
//! the emitter uses it to print a literal that reassembles to the same bits.

use crate::ids::{ChanId, PredId, RegId};
use std::fmt;

/// One operand of an instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Operand {
    /// A general register.
    Reg(RegId),
    /// A predicate, negated (`!p1`) where the signature allows it.
    Pred {
        /// The predicate.
        pred: PredId,
        /// True for `!p`.
        negated: bool,
    },
    /// A special register.
    Sreg(Sreg),
    /// An immediate: a raw 32-bit pattern.
    Imm(u32),
    /// A memory reference.
    Mem(MemRef),
    /// Consecutive registers.
    Vec(VecRef),
    /// A channel of a MIMD program.
    Chan(ChanId),
}

impl Operand {
    /// The predicate `p`, not negated.
    #[must_use]
    pub const fn pred(pred: PredId) -> Operand {
        Operand::Pred { pred, negated: false }
    }

    /// The registers the operand names: a register, a memory reference's
    /// base, or a vector's elements.
    pub fn regs(self) -> impl Iterator<Item = RegId> {
        let (first, count) = match self {
            Operand::Reg(r) | Operand::Mem(MemRef { base: Some(r), .. }) => (Some(r), 1),
            Operand::Vec(v) => (Some(v.first()), v.count()),
            _ => (None, 0),
        };
        (0..count).filter_map(move |i| first.and_then(|r| r.offset(i)))
    }

    /// The highest register the operand names, if any.
    #[must_use]
    pub fn max_reg(self) -> Option<RegId> {
        match self {
            Operand::Reg(r) | Operand::Mem(MemRef { base: Some(r), .. }) => Some(r),
            Operand::Vec(v) => Some(v.last()),
            _ => None,
        }
    }
}

/// A memory reference `[base + offset]` (spec section 6.2, kind M). Plain
/// data: every base and offset is valid; the `ld.arg` rules are V-9's.
///
/// Without a base register the offset is an absolute address, or for
/// `ld.arg` a parameter index (spec chapter 8, R8.17).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MemRef {
    /// The base register, or `None` for an absolute address.
    pub base: Option<RegId>,
    /// The signed 32-bit offset; address arithmetic wraps at 32 bits.
    pub offset: i32,
}

/// `count` consecutive registers from `first` (spec section 6.2, kind V):
/// 1 to [`VecRef::MAX_COUNT`] registers, the last at most `r254`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VecRef {
    first: RegId,
    count: u8,
}

impl VecRef {
    /// The longest register vector (spec section 8.8.9).
    pub const MAX_COUNT: u8 = 64;

    /// The vector of `count` registers from `first`, or `None` if `count`
    /// is 0 or above [`VecRef::MAX_COUNT`], or the last register would be
    /// past `r254`.
    #[must_use]
    pub fn new(first: RegId, count: u8) -> Option<VecRef> {
        if count == 0 || count > Self::MAX_COUNT {
            return None;
        }
        first.offset(count - 1).map(|_| VecRef { first, count })
    }

    /// The first register.
    #[must_use]
    pub const fn first(self) -> RegId {
        self.first
    }

    /// The number of registers.
    #[must_use]
    pub const fn count(self) -> u8 {
        self.count
    }

    /// The last register.
    #[must_use]
    pub fn last(self) -> RegId {
        // `new` checked that `first + count - 1` is a register.
        self.first.offset(self.count - 1).unwrap_or(self.first)
    }
}

/// A dimension of the per-dimension special registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dim {
    /// `.x`
    X,
    /// `.y`
    Y,
    /// `.z`
    Z,
}

impl Dim {
    /// The dimension's suffix: `x`, `y` or `z`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Dim::X => "x",
            Dim::Y => "y",
            Dim::Z => "z",
        }
    }

    /// The dimension spelled `s`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Dim> {
        match s {
            "x" => Some(Dim::X),
            "y" => Some(Dim::Y),
            "z" => Some(Dim::Z),
            _ => None,
        }
    }
}

/// A special register (spec section 4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Sreg {
    /// `%lid.{x,y,z}`: the thread's index in its WG.
    Lid(Dim),
    /// `%wgsize.{x,y,z}`: the WG size.
    WgSize(Dim),
    /// `%wgid.{x,y,z}`: the WG's index in the grid.
    WgId(Dim),
    /// `%nwg.{x,y,z}`: the grid size in WGs.
    Nwg(Dim),
    /// `%gid.{x,y,z}`: the global thread index.
    Gid(Dim),
    /// `%lane`: the lane in the SG.
    Lane,
    /// `%sgid`: the SG index in the WG.
    SgId,
    /// `%sgsize`: the SG width.
    SgSize,
    /// `%cuid`: the compute unit (placement-dependent).
    CuId,
    /// `%clock`: the cycle counter (informative only).
    Clock,
    /// `%role`: the role in a program.
    Role,
    /// `%rlid`: the index in the role.
    RoleLid,
    /// `%rsize`: the size of the role.
    RoleSize,
}

impl Sreg {
    /// Older spellings of the special registers' names, accepted by the
    /// front end: (older, primary) (spec appendix D).
    pub const LEGACY_NAMES: [(&'static str, &'static str); 8] = [
        ("tid", "lid"),
        ("ntid", "wgsize"),
        ("ctaid", "wgid"),
        ("nctaid", "nwg"),
        ("laneid", "lane"),
        ("warpid", "sgid"),
        ("warpsize", "sgsize"),
        ("smid", "cuid"),
    ];

    /// The special register written `text` (with its `%`), in a primary or
    /// older spelling.
    #[must_use]
    pub fn parse(text: &str) -> Option<Sreg> {
        let s = text.strip_prefix('%')?;
        let primary =
            |n: &str| -> String { Self::LEGACY_NAMES.iter().find(|(l, _)| *l == n).map_or(n, |(_, p)| *p).to_string() };
        if let Some((base, d)) = s.split_once('.') {
            let d = Dim::parse(d)?;
            return Some(match primary(base).as_str() {
                "lid" => Sreg::Lid(d),
                "wgsize" => Sreg::WgSize(d),
                "wgid" => Sreg::WgId(d),
                "nwg" => Sreg::Nwg(d),
                "gid" => Sreg::Gid(d),
                _ => return None,
            });
        }
        Some(match primary(s).as_str() {
            "lane" => Sreg::Lane,
            "sgid" => Sreg::SgId,
            "sgsize" => Sreg::SgSize,
            "cuid" => Sreg::CuId,
            "clock" => Sreg::Clock,
            "role" => Sreg::Role,
            "rlid" => Sreg::RoleLid,
            "rsize" => Sreg::RoleSize,
            _ => return None,
        })
    }

    /// True for the program special registers.
    #[must_use]
    pub const fn is_program(self) -> bool {
        matches!(self, Sreg::Role | Sreg::RoleLid | Sreg::RoleSize)
    }
}

impl fmt::Display for Sreg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, dim) = match *self {
            Sreg::Lid(d) => ("lid", Some(d)),
            Sreg::WgSize(d) => ("wgsize", Some(d)),
            Sreg::WgId(d) => ("wgid", Some(d)),
            Sreg::Nwg(d) => ("nwg", Some(d)),
            Sreg::Gid(d) => ("gid", Some(d)),
            Sreg::Lane => ("lane", None),
            Sreg::SgId => ("sgid", None),
            Sreg::SgSize => ("sgsize", None),
            Sreg::CuId => ("cuid", None),
            Sreg::Clock => ("clock", None),
            Sreg::Role => ("role", None),
            Sreg::RoleLid => ("rlid", None),
            Sreg::RoleSize => ("rsize", None),
        };
        match dim {
            Some(d) => write!(f, "%{name}.{}", d.name()),
            None => write!(f, "%{name}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(n: u8) -> RegId {
        RegId::new(n).unwrap()
    }

    #[test]
    fn special_registers_parse_and_print() {
        for s in ["%lid.x", "%wgsize.z", "%gid.y", "%lane", "%sgsize", "%rsize", "%clock"] {
            assert_eq!(Sreg::parse(s).map(|x| x.to_string()), Some(s.to_string()));
        }
        assert_eq!(Sreg::parse("%tid.x"), Some(Sreg::Lid(Dim::X)));
        assert_eq!(Sreg::parse("%laneid"), Some(Sreg::Lane));
        assert_eq!(Sreg::parse("%lid"), None);
        assert_eq!(Sreg::parse("%lane.x"), None);
        assert_eq!(Sreg::parse("lane"), None);
    }

    #[test]
    fn vectors_stay_within_r254() {
        assert!(VecRef::new(r(251), 4).is_some());
        assert!(VecRef::new(r(252), 4).is_none());
        assert!(VecRef::new(r(0), 0).is_none());
        assert!(VecRef::new(r(0), 65).is_none());
        let v = Operand::Vec(VecRef::new(r(4), 3).unwrap());
        assert_eq!(v.regs().map(RegId::get).collect::<Vec<_>>(), [4, 5, 6]);
        assert_eq!(v.max_reg(), Some(r(6)));
        let m = Operand::Mem(MemRef { base: None, offset: 8 });
        assert_eq!(m.regs().count(), 0);
    }
}
