// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Backward register and predicate liveness (spec chapter 15; DualFlow
//! `state = copy`).
//!
//! A value is *live* at a point if some path from there reads it before
//! writing it. DualFlow's `copy` state moves a thread's live registers
//! when it splits or merges, so its cost uses `R_live`, the number of
//! registers live at the split PC (DESIGN.md section 6.3); without this
//! analysis it falls back to the kernel's register count.
//!
//! The analysis is the classic backward data flow over the CFG of R10.1:
//! `live_in(i) = uses(i) ∪ guard(i) ∪ (live_out(i) − kill(i))`, with
//! `live_out(i)` the union of the successors' `live_in` (empty at the
//! virtual exit). Only an unguarded write kills: where the guard of a
//! guarded write is false the old value survives, so it stays live. The
//! edges that the exit rules E1 and E2 drop lead only to an `exit`, which
//! reads nothing, so dropping them changes no result.
//!
//! **Complexity.** A work list in postorder; with n instructions, e edges,
//! R = 263 values per set and h the number of times a fact grows (at most
//! R per PC), O(h (n + e) R / 64) word operations, plus O(v n / 64) for
//! the cursor scans of the pending set over v visits (as in
//! [`super::divergence`]); O(n R / 64) memory. The loop does not
//! allocate.
//!
//! Reference: A. V. Aho, M. S. Lam, R. Sethi, J. D. Ullman, *Compilers:
//! Principles, Techniques, and Tools*, 2nd ed., Addison-Wesley, 2006,
//! chapter 9 (data-flow analysis; live variables). A textbook without a
//! DOI, cited by chapter.

use super::cfg::{to_u32, Cfg};
use super::sets::{PcSet, ValueSet};
use super::CfgView;
use crate::ids::Pc;

/// The live registers and predicates of one kernel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Liveness {
    live_in: Vec<ValueSet>,
}

impl Liveness {
    /// Runs the analysis on `view`, whose CFG is `cfg`.
    #[must_use]
    pub fn new<V: CfgView + ?Sized>(view: &V, cfg: &Cfg) -> Liveness {
        let n = cfg.len();
        let exit = cfg.exit_ix();
        let gen_kill: Vec<(ValueSet, ValueSet)> = (0..exit)
            .map(|i| {
                let pc = Pc(i);
                let mut gen = view.uses(pc);
                let guard = view.guard(pc);
                if let Some(g) = guard {
                    gen.preds.insert(g.pred);
                }
                let kill = if guard.is_some() { ValueSet::EMPTY } else { view.defs(pc) };
                (gen, kill)
            })
            .collect();
        // Postorder (successors before predecessors) of the reachable
        // nodes, then the unreachable ones.
        let mut order: Vec<u32> = cfg.reverse_postorder().into_iter().rev().filter(|&v| v < exit).collect();
        let mut placed = PcSet::new(n);
        for &v in &order {
            placed.insert(Pc(v));
        }
        order.extend((0..exit).filter(|&v| !placed.contains(Pc(v))));
        let mut position = vec![0u32; n];
        for (at, &v) in order.iter().enumerate() {
            position[v as usize] = to_u32(at);
        }
        let mut pending = PcSet::new(n);
        for at in 0..exit {
            pending.insert(Pc(at));
        }
        let mut live_in = vec![ValueSet::EMPTY; n];
        let mut cursor = 0;
        while let Some(at) = pending.next_from(cursor).or_else(|| pending.next_from(0)) {
            pending.remove(at);
            cursor = at.index() + 1;
            let v = order[at.index()];
            let mut live = ValueSet::EMPTY;
            for &s in cfg.succ_of(v) {
                if s < exit {
                    live.union_with(&live_in[s as usize]);
                }
            }
            let (gen, kill) = &gen_kill[v as usize];
            live.subtract(kill);
            live.union_with(gen);
            if live != live_in[v as usize] {
                live_in[v as usize] = live;
                for &p in cfg.pred_of(v) {
                    pending.insert(Pc(position[p as usize]));
                }
            }
        }
        Liveness { live_in }
    }

    /// The values live just before the instruction at `pc` runs; empty for
    /// a PC out of range.
    #[must_use]
    pub fn live_in(&self, pc: Pc) -> ValueSet {
        self.live_in.get(pc.index()).copied().unwrap_or_default()
    }

    /// The values live just after the instruction at `pc` runs: the union
    /// over its successors in `cfg`, the CFG the analysis ran on.
    #[must_use]
    pub fn live_out(&self, cfg: &Cfg, pc: Pc) -> ValueSet {
        let mut live = ValueSet::EMPTY;
        if pc.index() < cfg.len() {
            for &s in cfg.succ_of(pc.0) {
                live.union_with(&self.live_in(Pc(s)));
            }
        }
        live
    }

    /// `R_live` at `pc`: the number of general registers live before it.
    #[must_use]
    pub fn live_reg_count(&self, pc: Pc) -> u32 {
        self.live_in(pc).regs.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::test_view::{pred, reg, TestKernel, T};

    fn regs(v: ValueSet) -> Vec<u8> {
        v.regs.iter().map(crate::ids::RegId::get).collect()
    }

    #[test]
    fn hand_example() {
        // 0: r0 = ld.arg          live after: r0
        // 1: r1 = r0 + 1          live after: r0 r1
        // 2: p0 = r1 < r0         live after: r0 r1 p0
        // 3: @p0 r2 = r1          r2 stays live through the guarded write
        // 4: @p0 bra 1            live after: r0 r1 (loop) and r2 (after)
        // 5: st [r0], r2
        // 6: exit
        let k = TestKernel::new([
            T::op().def(0),
            T::op().def(1).use_r(0),
            T::op().def_p(0).use_r(1).use_r(0),
            T::op().def(2).use_r(1).guard(0),
            T::bra(1).guard(0),
            T::op().use_r(0).use_r(2),
            T::exit(),
        ]);
        let cfg = Cfg::new(&k);
        let l = Liveness::new(&k, &cfg);
        assert_eq!(regs(l.live_in(Pc(0))), [2], "r2 may be read before it is written");
        assert_eq!(regs(l.live_in(Pc(1))), [0, 2]);
        assert_eq!(regs(l.live_in(Pc(3))), [0, 1, 2]);
        assert!(l.live_in(Pc(3)).preds.contains(pred(0)));
        assert_eq!(regs(l.live_in(Pc(4))), [0, 2]);
        assert_eq!(regs(l.live_out(&cfg, Pc(4))), [0, 2]);
        assert_eq!(regs(l.live_in(Pc(5))), [0, 2]);
        assert!(l.live_in(Pc(6)).is_empty());
        assert_eq!(l.live_reg_count(Pc(3)), 3);
        assert!(!l.live_in(Pc(5)).regs.contains(reg(1)));
        assert!(l.live_in(Pc(99)).is_empty());
    }
}
