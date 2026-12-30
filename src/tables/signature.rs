// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The binding vocabulary of a table entry: operand kinds and kind sets
//! (spec section 6.2), modifier groups (section 6.4), the number of type
//! suffixes and the text order of the operands (section 6.5). Re-exported
//! by [`super`].

/// An operand kind (spec section 6.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Kind {
    /// A general register.
    Reg,
    /// A predicate, not negated.
    Pred,
    /// A predicate that may be negated (P!).
    PredNeg,
    /// A special register.
    Sreg,
    /// An immediate.
    Imm,
    /// A memory reference.
    Mem,
    /// A register vector.
    Vec,
    /// A channel.
    Chan,
}

/// A set of operand kinds a slot accepts; [`KindSet::NONE`] in the set
/// means the slot may be empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct KindSet(u16);

impl KindSet {
    /// The slot may be empty.
    pub const NONE: KindSet = KindSet(1);
    /// The slot is always empty.
    pub const EMPTY: KindSet = KindSet::NONE;
    /// A register.
    pub const R: KindSet = KindSet::bit(Kind::Reg);
    /// A predicate that cannot be negated.
    pub const P: KindSet = KindSet::bit(Kind::Pred);
    /// A predicate that may be negated.
    pub const P_NEG: KindSet = KindSet::bit(Kind::PredNeg);
    /// An immediate.
    pub const L: KindSet = KindSet::bit(Kind::Imm);
    /// A memory reference.
    pub const M: KindSet = KindSet::bit(Kind::Mem);
    /// A register vector.
    pub const V: KindSet = KindSet::bit(Kind::Vec);
    /// A channel.
    pub const C: KindSet = KindSet::bit(Kind::Chan);
    /// A value: a register, a special register or an immediate.
    pub const VALUE: KindSet = KindSet(KindSet::R.0 | KindSet::bit(Kind::Sreg).0 | KindSet::L.0);

    const fn bit(k: Kind) -> KindSet {
        KindSet(2 << k as u16)
    }

    /// The union of two sets.
    #[must_use]
    pub const fn or(self, other: KindSet) -> KindSet {
        KindSet(self.0 | other.0)
    }

    /// True if the set holds `kind`.
    #[must_use]
    pub const fn has(self, kind: Kind) -> bool {
        self.0 & KindSet::bit(kind).0 != 0
    }

    /// True if the slot may be empty.
    #[must_use]
    pub const fn allows_none(self) -> bool {
        self.0 & 1 != 0
    }

    /// True if the slot is always empty.
    #[must_use]
    pub const fn is_empty_slot(self) -> bool {
        self.0 == 1
    }
}

/// A modifier group an instruction accepts (spec section 6.4). Types are
/// not a group here: [`super::InstrInfo::type_suffixes`] says how many an
/// instruction takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Group {
    /// `global` `local` `arg`.
    Space,
    /// The atomic operations.
    AtomOp,
    /// `add` `min` `max` of reductions and scans.
    RedOp,
    /// `incl` `excl`.
    ScanKind,
    /// The comparisons of `cmp`.
    Cmp,
    /// `any` `all` `ballot`.
    VoteMode,
    /// `idx` `up` `down` `xor`.
    ShflMode,
    /// `m8n8k8` `m16n16k16`.
    Tile,
    /// `hi`.
    MulPart,
    /// The memory orders.
    Order,
    /// The memory scopes (on a barrier: its fence scope).
    Scope,
    /// `cg`.
    Cache,
    /// `v2` `v4`.
    Vector,
    /// The rounding spellings of `cvt`.
    Rounding,
    /// `thin` `wide` on `bra`.
    Hint,
}

/// How many type suffixes an instruction's text form takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypeSuffixes {
    /// None: the IR type is the default.
    None,
    /// At most one; the default when absent.
    One,
    /// Exactly two: the type and the second type (`cvt`, `dot4`, `tmac`).
    Two,
}

/// The order in which an instruction's text form writes its operands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TextOrder {
    /// The slots the signature uses, in slot order D, S0-S3.
    Slots,
    /// S1 first, then the other used slots in slot order (`chan.tryrecv
    /// p, d, c`, whose predicate destination is held in S1).
    S1First,
}
