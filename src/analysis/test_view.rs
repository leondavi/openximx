// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! A hand-built [`CfgView`] for the unit tests of the analyses: each
//! instruction is given by its flow, guard and data-flow facts, with no
//! text to parse. The behavioural tests in `tests/` use a text kit
//! instead.

use super::{CfgView, Effects, Flow, Guard, ValueSet, ValueSource};
use crate::ids::{Pc, PredId, RegId};

/// One instruction of a [`TestKernel`].
#[derive(Clone, Debug)]
pub(crate) struct T {
    flow: Flow,
    guard: Option<Guard>,
    defs: ValueSet,
    uses: ValueSet,
    source: ValueSource,
    effects: Effects,
    barrier: Option<u8>,
    counted: bool,
}

impl T {
    fn new(flow: Flow) -> T {
        T {
            flow,
            guard: None,
            defs: ValueSet::EMPTY,
            uses: ValueSet::EMPTY,
            source: ValueSource::Operands,
            effects: Effects::NONE,
            barrier: None,
            counted: false,
        }
    }

    /// An instruction that falls through.
    pub(crate) fn op() -> T {
        T::new(Flow::Next)
    }

    /// A `bra` to `target`.
    pub(crate) fn bra(target: u32) -> T {
        T::new(Flow::Branch { target: Pc(target) })
    }

    /// An `exit`.
    pub(crate) fn exit() -> T {
        T::new(Flow::Exit)
    }

    /// Guarded by `@p<n>`.
    pub(crate) fn guard(mut self, n: u8) -> T {
        self.guard = Some(Guard { pred: pred(n), negated: false });
        self.uses.preds.remove(pred(n));
        self
    }

    /// Writes `r<n>`.
    pub(crate) fn def(mut self, n: u8) -> T {
        self.defs.regs.insert(reg(n));
        self
    }

    /// Writes `p<n>`.
    pub(crate) fn def_p(mut self, n: u8) -> T {
        self.defs.preds.insert(pred(n));
        self
    }

    /// Reads `r<n>`.
    pub(crate) fn use_r(mut self, n: u8) -> T {
        self.uses.regs.insert(reg(n));
        self
    }

    /// Reads `p<n>` as an operand.
    pub(crate) fn use_p(mut self, n: u8) -> T {
        self.uses.preds.insert(pred(n));
        self
    }

    /// Its result comes from `source`.
    pub(crate) fn src(mut self, source: ValueSource) -> T {
        self.source = source;
        self
    }

    /// It has `effects`.
    pub(crate) fn fx(mut self, effects: Effects) -> T {
        self.effects = effects;
        self
    }

    /// A barrier with id `id`.
    pub(crate) fn barrier(mut self, id: u8) -> T {
        self.effects = Effects::BARRIER;
        self.barrier = Some(id);
        self
    }

    /// The barrier has a thread count.
    pub(crate) fn counted(mut self) -> T {
        self.counted = true;
        self
    }
}

pub(crate) fn reg(n: u8) -> RegId {
    RegId::new(n).expect("test registers are below r255")
}

pub(crate) fn pred(n: u8) -> PredId {
    PredId::new(n).expect("test predicates are p0-p7")
}

/// A kernel of [`T`] instructions.
#[derive(Clone, Debug)]
pub(crate) struct TestKernel(Vec<T>);

impl TestKernel {
    pub(crate) fn new(instrs: impl IntoIterator<Item = T>) -> TestKernel {
        TestKernel(instrs.into_iter().collect())
    }
}

impl CfgView for TestKernel {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn flow(&self, pc: Pc) -> Flow {
        self.0[pc.index()].flow
    }
    fn guard(&self, pc: Pc) -> Option<Guard> {
        self.0[pc.index()].guard
    }
    fn defs(&self, pc: Pc) -> ValueSet {
        self.0[pc.index()].defs
    }
    fn uses(&self, pc: Pc) -> ValueSet {
        self.0[pc.index()].uses
    }
    fn value_source(&self, pc: Pc) -> ValueSource {
        self.0[pc.index()].source
    }
    fn effects(&self, pc: Pc) -> Effects {
        self.0[pc.index()].effects
    }
    fn barrier_id(&self, pc: Pc) -> Option<u8> {
        self.0[pc.index()].barrier
    }
    fn barrier_is_counted(&self, pc: Pc) -> bool {
        self.0[pc.index()].counted
    }
}
