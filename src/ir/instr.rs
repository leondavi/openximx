// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! One instruction of the IR (spec section 6.1, R6.1).
//!
//! An [`Instr`] is the tuple of fields R6.1 lists and nothing else: no
//! mnemonic string, no modifier order, no record of which spelling the
//! source used. Its fields are private; an instruction is made by
//! [`InstrBuilder::finish`], which checks the operand signature of the
//! instruction's table entry and the per-instruction validity rules of spec
//! section 6.6 (the crate's validator). So every `Instr` that
//! exists is valid, whichever front end made it, and both front ends report
//! a violation with the same code (spec chapter 8, R8.3).

use super::opcode::Opcode;
use super::operand::Operand;
use super::types::{Cache, MemOrder, Rnd, Scope, Ty, VecWidth};
use super::validate;
use crate::diag::Diagnostic;
use crate::ids::{Pc, PredId, RegId};

/// A guard `@p` or `@!p` on an instruction (spec section 6.3, R6.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Guard {
    /// The predicate tested.
    pub pred: PredId,
    /// True for `@!p`: the instruction runs where the predicate is false.
    pub negated: bool,
}

/// The number of operand slots: D and S0-S3 (spec section 6.2).
pub const SLOTS: usize = 5;

/// An operand slot (spec section 6.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Slot {
    /// The destination slot.
    D,
    /// Source slot 0.
    S0,
    /// Source slot 1.
    S1,
    /// Source slot 2.
    S2,
    /// Source slot 3.
    S3,
}

impl Slot {
    /// Every slot, in slot order.
    pub const ALL: [Slot; SLOTS] = [Slot::D, Slot::S0, Slot::S1, Slot::S2, Slot::S3];

    /// The source slot `k` (0-3).
    #[must_use]
    pub const fn src(k: usize) -> Option<Slot> {
        match k {
            0 => Some(Slot::S0),
            1 => Some(Slot::S1),
            2 => Some(Slot::S2),
            3 => Some(Slot::S3),
            _ => None,
        }
    }

    /// The slot's position: 0 for D, 1-4 for S0-S3.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The slot's name: `D`, `S0`-`S3`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Slot::D => "D",
            Slot::S0 => "S0",
            Slot::S1 => "S1",
            Slot::S2 => "S2",
            Slot::S3 => "S3",
        }
    }
}

/// One instruction (spec section 6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Instr {
    opcode: Opcode,
    ty: Ty,
    ty2: Option<Ty>,
    rnd: Rnd,
    guard: Option<Guard>,
    order: MemOrder,
    scope: Scope,
    cache: Cache,
    width: VecWidth,
    slots: [Option<Operand>; SLOTS],
    target: Option<Pc>,
}

impl Instr {
    /// A builder for an instruction with this opcode, every other field at
    /// its default (R6.2): the table's default type, no guard, the
    /// opcode's default order, scope `dev`, no cache hint, width 1, empty
    /// slots.
    pub fn build(opcode: Opcode) -> InstrBuilder {
        InstrBuilder::new(opcode)
    }

    /// The opcode, with its sub-fields.
    #[must_use]
    pub const fn opcode(&self) -> Opcode {
        self.opcode
    }

    /// The type (the destination type of `cvt`, the accumulator type of
    /// `dot4` and `tmac`).
    #[must_use]
    pub const fn ty(&self) -> Ty {
        self.ty
    }

    /// The second type: the source type of `cvt`, the input type of `dot4`
    /// and `tmac`; `None` for every other instruction.
    #[must_use]
    pub const fn ty2(&self) -> Option<Ty> {
        self.ty2
    }

    /// The rounding direction (`cvt` only; [`Rnd::None`] elsewhere).
    #[must_use]
    pub const fn rnd(&self) -> Rnd {
        self.rnd
    }

    /// The guard, if any.
    #[must_use]
    pub const fn guard(&self) -> Option<Guard> {
        self.guard
    }

    /// The memory order.
    #[must_use]
    pub const fn order(&self) -> MemOrder {
        self.order
    }

    /// The memory scope (`dev` where the instruction has none).
    #[must_use]
    pub const fn scope(&self) -> Scope {
        self.scope
    }

    /// The cache hint.
    #[must_use]
    pub const fn cache(&self) -> Cache {
        self.cache
    }

    /// The vector width of an `ld` or `st`.
    #[must_use]
    pub const fn width(&self) -> VecWidth {
        self.width
    }

    /// The operand in `slot`, if the slot is used.
    #[must_use]
    pub const fn operand(&self, slot: Slot) -> Option<Operand> {
        self.slots[slot.index()]
    }

    /// The destination operand.
    #[must_use]
    pub const fn dst(&self) -> Option<Operand> {
        self.slots[0]
    }

    /// Source operand `k` (0-3); `None` for an empty slot or `k` above 3.
    #[must_use]
    pub fn src(&self, k: usize) -> Option<Operand> {
        Slot::src(k).and_then(|s| self.operand(s))
    }

    /// The five slots, D first.
    #[must_use]
    pub const fn slots(&self) -> &[Option<Operand>; SLOTS] {
        &self.slots
    }

    /// The branch target of a `bra`; `None` for every other instruction.
    #[must_use]
    pub const fn target(&self) -> Option<Pc> {
        self.target
    }

    /// True for a guarded `bra`: the only instruction with a reconvergence
    /// point (spec R10.2).
    #[must_use]
    pub fn is_cond_branch(&self) -> bool {
        self.opcode == Opcode::Bra && self.guard.is_some()
    }

    /// Every register the instruction names (vector elements and memory
    /// bases included), in slot order; a register can appear twice.
    pub fn regs(&self) -> impl Iterator<Item = RegId> + '_ {
        self.slots.iter().flatten().flat_map(|o| o.regs())
    }

    /// The highest register the instruction names, if any.
    #[must_use]
    pub fn max_reg(&self) -> Option<RegId> {
        self.slots.iter().flatten().filter_map(|o| o.max_reg()).max()
    }

    /// Replaces the branch target (the front end resolves labels after the
    /// whole kernel is read).
    pub(crate) fn set_target(&mut self, pc: Pc) {
        if self.opcode == Opcode::Bra {
            self.target = Some(pc);
        }
    }
}

/// Builds an [`Instr`], checking it on [`InstrBuilder::finish`].
#[derive(Clone, Copy, Debug)]
#[must_use]
pub struct InstrBuilder {
    instr: Instr,
}

impl InstrBuilder {
    fn new(opcode: Opcode) -> InstrBuilder {
        let order = match opcode {
            Opcode::Atom(..) | Opcode::AtomNoret(..) => MemOrder::Relaxed,
            Opcode::Fence => MemOrder::Sc,
            _ => MemOrder::Weak,
        };
        InstrBuilder {
            instr: Instr {
                opcode,
                ty: crate::tables::info(opcode).default_ty,
                ty2: None,
                rnd: Rnd::None,
                guard: None,
                order,
                scope: Scope::Dev,
                cache: Cache::Default,
                width: VecWidth::X1,
                slots: [None; SLOTS],
                target: (opcode == Opcode::Bra).then_some(Pc(0)),
            },
        }
    }

    /// Sets the type.
    pub fn ty(mut self, ty: Ty) -> Self {
        self.instr.ty = ty;
        self
    }

    /// Sets the second type (`cvt`, `dot4`, `tmac`).
    pub fn ty2(mut self, ty: Ty) -> Self {
        self.instr.ty2 = Some(ty);
        self
    }

    /// Sets the rounding direction.
    pub fn rnd(mut self, rnd: Rnd) -> Self {
        self.instr.rnd = rnd;
        self
    }

    /// Sets the guard.
    pub fn guard(mut self, guard: Guard) -> Self {
        self.instr.guard = Some(guard);
        self
    }

    /// Sets the memory order.
    pub fn order(mut self, order: MemOrder) -> Self {
        self.instr.order = order;
        self
    }

    /// Sets the memory scope.
    pub fn scope(mut self, scope: Scope) -> Self {
        self.instr.scope = scope;
        self
    }

    /// Sets the cache hint.
    pub fn cache(mut self, cache: Cache) -> Self {
        self.instr.cache = cache;
        self
    }

    /// Sets the vector width.
    pub fn width(mut self, width: VecWidth) -> Self {
        self.instr.width = width;
        self
    }

    /// Puts `operand` in `slot`.
    pub fn operand(mut self, slot: Slot, operand: Operand) -> Self {
        self.instr.slots[slot.index()] = Some(operand);
        self
    }

    /// Sets the branch target (`bra` only; ignored otherwise).
    pub fn target(mut self, pc: Pc) -> Self {
        self.instr.set_target(pc);
        self
    }

    /// The instruction as built so far, unchecked (for reading fields the
    /// front end needs before the operands are bound).
    pub(crate) const fn peek(&self) -> Instr {
        self.instr
    }

    /// The instruction, after checking the operand signature of its table
    /// entry (E104 for a missing or extra operand, E201-E205 for a wrong
    /// kind) and the per-instruction validity rules V-1 to V-17 and V-21
    /// of spec section 6.6.
    ///
    /// # Errors
    ///
    /// The first rule the instruction breaks, as a diagnostic without a
    /// location (the caller knows where the instruction came from).
    pub fn finish(self) -> Result<Instr, Diagnostic> {
        validate::validate_instr(&self.instr)?;
        Ok(self.instr)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::codes;
    use crate::ir::types::{BarrierFence, Space};

    fn r(n: u8) -> Operand {
        Operand::Reg(RegId::new(n).unwrap())
    }

    #[test]
    fn builder_applies_defaults() {
        let i =
            Instr::build(Opcode::Add).operand(Slot::D, r(1)).operand(Slot::S0, r(2)).operand(Slot::S1, Operand::Imm(3));
        let i = i.finish().unwrap();
        assert_eq!(i.ty(), Ty::U32);
        assert_eq!(i.order(), MemOrder::Weak);
        assert_eq!(i.max_reg(), RegId::new(2));
        assert_eq!(i.regs().count(), 2);
        assert_eq!(Instr::build(Opcode::Fence).finish().unwrap().order(), MemOrder::Sc);
        assert_eq!(
            Instr::build(Opcode::Sqrt)
                .ty(Ty::F32)
                .operand(Slot::D, r(0))
                .operand(Slot::S0, r(0))
                .finish()
                .map(|i| i.ty()),
            Ok(Ty::F32)
        );
    }

    #[test]
    fn builder_checks_the_signature_and_rules() {
        let missing = Instr::build(Opcode::Add).operand(Slot::D, r(1)).operand(Slot::S0, r(2)).finish();
        assert_eq!(missing.map_err(|d| d.code()), Err(codes::E104));
        let guarded_barrier = Instr::build(Opcode::BarrierWait(BarrierFence::Plain))
            .guard(Guard { pred: PredId::new(0).unwrap(), negated: false })
            .finish();
        assert_eq!(guarded_barrier.map_err(|d| d.code()), Err(codes::E404));
        let st_arg = Instr::build(Opcode::St(Space::Arg))
            .operand(Slot::S0, Operand::Mem(super::super::operand::MemRef { base: None, offset: 0 }))
            .operand(Slot::S1, r(1))
            .finish();
        assert_eq!(st_arg.map_err(|d| d.code()), Err(codes::E302));
    }
}
