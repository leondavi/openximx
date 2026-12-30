// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Fixed-size bit sets of registers and predicates, and a dense bit set of
//! PCs: the lattice elements of the data-flow analyses.
//!
//! Every data-flow fact of this module is a set of registers and
//! predicates (varying values for [`super::divergence`], live values for
//! [`super::liveness`], watched values for [`super::SpinLoops`]). A
//! [`ValueSet`] holds one in 33 bytes with no allocation, so a per-PC
//! table of them is one flat vector, and a transfer function is a few word
//! operations. The register range is the architectural one of spec R4.1
//! (`r0`-`r254`), the predicate range that of R4.4 (`p0`-`p7`).

use crate::ids::{Pc, PredId, RegId};

/// The 64-bit words of a [`RegSet`]: 256 bits cover `r0`-`r254` (spec R4.1).
const REG_WORDS: usize = 4;

/// A set of general registers, one bit per register.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct RegSet([u64; REG_WORDS]);

impl RegSet {
    /// The empty set.
    pub const EMPTY: RegSet = RegSet([0; REG_WORDS]);
    /// Every architectural register `r0`-`r254` (bit 255 is never set).
    pub const ALL: RegSet = RegSet([u64::MAX, u64::MAX, u64::MAX, u64::MAX >> 1]);

    /// The set holding `regs`.
    #[must_use]
    pub fn of(regs: impl IntoIterator<Item = RegId>) -> RegSet {
        let mut s = RegSet::EMPTY;
        for r in regs {
            s.insert(r);
        }
        s
    }

    /// Adds `r`; returns true if it was not in the set.
    #[inline]
    pub fn insert(&mut self, r: RegId) -> bool {
        let (w, b) = Self::slot(r);
        let had = self.0[w] & b != 0;
        self.0[w] |= b;
        !had
    }

    /// Removes `r`.
    #[inline]
    pub fn remove(&mut self, r: RegId) {
        let (w, b) = Self::slot(r);
        self.0[w] &= !b;
    }

    /// True if `r` is in the set.
    #[inline]
    #[must_use]
    pub fn contains(&self, r: RegId) -> bool {
        let (w, b) = Self::slot(r);
        self.0[w] & b != 0
    }

    /// Adds every register of `other`; returns true if the set grew.
    #[inline]
    pub fn union_with(&mut self, other: &RegSet) -> bool {
        let mut grew = 0;
        for (a, b) in self.0.iter_mut().zip(other.0) {
            grew |= b & !*a;
            *a |= b;
        }
        grew != 0
    }

    /// Keeps only the registers that are also in `other`.
    #[inline]
    pub fn intersect_with(&mut self, other: &RegSet) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a &= b;
        }
    }

    /// Removes every register of `other`.
    #[inline]
    pub fn subtract(&mut self, other: &RegSet) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a &= !b;
        }
    }

    /// True if the two sets share a register.
    #[inline]
    #[must_use]
    pub fn intersects(&self, other: &RegSet) -> bool {
        self.0.iter().zip(other.0).any(|(a, b)| a & b != 0)
    }

    /// True if the set has no register.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|&w| w == 0)
    }

    /// The number of registers in the set.
    #[inline]
    #[must_use]
    pub fn len(&self) -> u32 {
        self.0.iter().map(|w| w.count_ones()).sum()
    }

    /// The registers in ascending order.
    pub fn iter(&self) -> impl Iterator<Item = RegId> + '_ {
        self.0
            .iter()
            .enumerate()
            .flat_map(|(wi, &word)| Bits(word).filter_map(move |b| u8::try_from(wi * 64 + b).ok().and_then(RegId::new)))
    }

    #[inline]
    fn slot(r: RegId) -> (usize, u64) {
        let i = usize::from(r.get());
        (i / 64, 1u64 << (i % 64))
    }
}

/// A set of predicate registers, one bit per predicate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct PredSet(u8);

impl PredSet {
    /// The empty set.
    pub const EMPTY: PredSet = PredSet(0);
    /// Every predicate `p0`-`p7`.
    pub const ALL: PredSet = PredSet(u8::MAX);

    /// Adds `p`; returns true if it was not in the set.
    #[inline]
    pub fn insert(&mut self, p: PredId) -> bool {
        let had = self.contains(p);
        self.0 |= 1 << p.get();
        !had
    }

    /// Removes `p`.
    #[inline]
    pub fn remove(&mut self, p: PredId) {
        self.0 &= !(1 << p.get());
    }

    /// True if `p` is in the set.
    #[inline]
    #[must_use]
    pub const fn contains(self, p: PredId) -> bool {
        self.0 >> p.get() & 1 != 0
    }

    /// Adds every predicate of `other`; returns true if the set grew.
    #[inline]
    pub fn union_with(&mut self, other: PredSet) -> bool {
        let grew = other.0 & !self.0 != 0;
        self.0 |= other.0;
        grew
    }

    /// Keeps only the predicates that are also in `other`.
    #[inline]
    pub fn intersect_with(&mut self, other: PredSet) {
        self.0 &= other.0;
    }

    /// Removes every predicate of `other`.
    #[inline]
    pub fn subtract(&mut self, other: PredSet) {
        self.0 &= !other.0;
    }

    /// True if the two sets share a predicate.
    #[inline]
    #[must_use]
    pub const fn intersects(self, other: PredSet) -> bool {
        self.0 & other.0 != 0
    }

    /// True if the set has no predicate.
    #[inline]
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The predicates in ascending order.
    pub fn iter(self) -> impl Iterator<Item = PredId> {
        Bits(u64::from(self.0)).filter_map(|b| u8::try_from(b).ok().and_then(PredId::new))
    }
}

/// A set of registers and predicates: a data-flow fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct ValueSet {
    /// The general registers.
    pub regs: RegSet,
    /// The predicates.
    pub preds: PredSet,
}

impl ValueSet {
    /// The empty set.
    pub const EMPTY: ValueSet = ValueSet { regs: RegSet::EMPTY, preds: PredSet::EMPTY };
    /// Every register and predicate.
    pub const ALL: ValueSet = ValueSet { regs: RegSet::ALL, preds: PredSet::ALL };

    /// Adds every value of `other`; returns true if the set grew.
    #[inline]
    pub fn union_with(&mut self, other: &ValueSet) -> bool {
        let r = self.regs.union_with(&other.regs);
        let p = self.preds.union_with(other.preds);
        r | p
    }

    /// Keeps only the values that are also in `other`.
    #[inline]
    pub fn intersect_with(&mut self, other: &ValueSet) {
        self.regs.intersect_with(&other.regs);
        self.preds.intersect_with(other.preds);
    }

    /// Removes every value of `other`.
    #[inline]
    pub fn subtract(&mut self, other: &ValueSet) {
        self.regs.subtract(&other.regs);
        self.preds.subtract(other.preds);
    }

    /// True if the two sets share a value.
    #[inline]
    #[must_use]
    pub fn intersects(&self, other: &ValueSet) -> bool {
        self.regs.intersects(&other.regs) || self.preds.intersects(other.preds)
    }

    /// True if the set has no value.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.regs.is_empty() && self.preds.is_empty()
    }
}

/// A set of PCs of one kernel, dense, one bit per instruction.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PcSet {
    words: Vec<u64>,
    len: usize,
}

impl PcSet {
    /// The empty set over the PCs `0..len`.
    #[must_use]
    pub fn new(len: usize) -> PcSet {
        PcSet { words: vec![0; len.div_ceil(64)], len }
    }

    /// The number of PCs the set ranges over (not the number it holds).
    #[must_use]
    pub const fn universe(&self) -> usize {
        self.len
    }

    /// Adds `pc`; returns true if it was not in the set. A PC outside the
    /// universe is ignored.
    #[inline]
    pub fn insert(&mut self, pc: Pc) -> bool {
        let i = pc.index();
        if i >= self.len {
            return false;
        }
        let (w, b) = (i / 64, 1u64 << (i % 64));
        let had = self.words[w] & b != 0;
        self.words[w] |= b;
        !had
    }

    /// Removes `pc`.
    #[inline]
    pub fn remove(&mut self, pc: Pc) {
        let i = pc.index();
        if i < self.len {
            self.words[i / 64] &= !(1u64 << (i % 64));
        }
    }

    /// True if `pc` is in the set.
    #[inline]
    #[must_use]
    pub fn contains(&self, pc: Pc) -> bool {
        let i = pc.index();
        i < self.len && self.words[i / 64] >> (i % 64) & 1 != 0
    }

    /// The smallest PC in the set at or above `from`, if any.
    #[must_use]
    pub fn next_from(&self, from: usize) -> Option<Pc> {
        if from >= self.len {
            return None;
        }
        let mut w = from / 64;
        let mut word = self.words[w] & (u64::MAX << (from % 64));
        loop {
            if word != 0 {
                let i = w * 64 + word.trailing_zeros() as usize;
                return u32::try_from(i).ok().map(Pc);
            }
            w += 1;
            word = *self.words.get(w)?;
        }
    }

    /// Removes every PC.
    pub fn clear(&mut self) {
        self.words.fill(0);
    }

    /// The number of PCs in the set.
    #[must_use]
    pub fn count(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }

    /// The PCs in ascending order.
    pub fn iter(&self) -> impl Iterator<Item = Pc> + '_ {
        self.words
            .iter()
            .enumerate()
            .flat_map(|(wi, &word)| Bits(word).filter_map(move |b| u32::try_from(wi * 64 + b).ok().map(Pc)))
    }
}

/// The positions of the set bits of a word, in ascending order.
struct Bits(u64);

impl Iterator for Bits {
    type Item = usize;

    #[inline]
    fn next(&mut self) -> Option<usize> {
        if self.0 == 0 {
            return None;
        }
        let b = self.0.trailing_zeros() as usize;
        self.0 &= self.0 - 1;
        Some(b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(n: u8) -> RegId {
        RegId::new(n).unwrap()
    }

    fn p(n: u8) -> PredId {
        PredId::new(n).unwrap()
    }

    #[test]
    fn register_sets() {
        let mut s = RegSet::EMPTY;
        assert!(s.insert(r(0)));
        assert!(!s.insert(r(0)));
        assert!(s.insert(r(254)));
        assert!(s.insert(r(64)));
        assert_eq!(s.iter().map(RegId::get).collect::<Vec<_>>(), [0, 64, 254]);
        assert_eq!(s.len(), 3);
        s.remove(r(64));
        assert!(!s.contains(r(64)));
        let mut t = RegSet::of([r(1), r(254)]);
        assert!(t.intersects(&s));
        assert!(t.union_with(&s));
        assert!(!t.union_with(&s));
        t.subtract(&s);
        assert_eq!(t, RegSet::of([r(1)]));
        assert_eq!(RegSet::ALL.len(), 255);
        assert_eq!(RegSet::ALL.iter().last(), Some(r(254)));
    }

    #[test]
    fn predicate_and_value_sets() {
        let mut s = PredSet::EMPTY;
        assert!(s.insert(p(7)));
        assert!(s.contains(p(7)));
        assert_eq!(s.iter().collect::<Vec<_>>(), [p(7)]);
        s.remove(p(7));
        assert!(s.is_empty());
        let mut v = ValueSet::EMPTY;
        let w = ValueSet { regs: RegSet::of([r(3)]), preds: PredSet::ALL };
        assert!(v.union_with(&w));
        assert!(!v.union_with(&w));
        assert!(v.intersects(&w));
        v.subtract(&w);
        assert!(v.is_empty());
    }

    #[test]
    fn pc_sets() {
        let mut s = PcSet::new(130);
        assert!(s.insert(Pc(0)));
        assert!(s.insert(Pc(129)));
        assert!(!s.insert(Pc(130)), "outside the universe");
        assert_eq!(s.iter().collect::<Vec<_>>(), [Pc(0), Pc(129)]);
        assert_eq!(s.next_from(1), Some(Pc(129)));
        assert_eq!(s.next_from(130), None);
        assert_eq!(s.count(), 2);
        s.remove(Pc(0));
        assert!(!s.contains(Pc(0)));
        s.clear();
        assert_eq!(s.next_from(0), None);
    }
}
