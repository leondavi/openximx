// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! W102 and W103: a register or predicate read before any instruction
//! writes it, on some path from the entry.
//!
//! This is the classic "definitely assigned" forward data-flow analysis,
//! a meet over predecessors by intersection (A. V. Aho, M. S. Lam,
//! R. Sethi, J. D. Ullman, *Compilers: Principles, Techniques, and Tools*,
//! 2nd ed., Addison-Wesley, 2006, section 9.2), extended for predication:
//! a write under a guard (`@p0 mov r1, 5`) defines `r1` only for later
//! reads under the same guard, until `p0` is written again, and writes
//! under both `@p0` and `@!p0` define it for every lane (the predicated
//! idiom `@p0 shl r8, r6, 2; @p0 add r8, r8, r0`).
//!
//! A register's value at thread start is undefined (spec R4.2) and a
//! predicate is false (R4.4); W102 and W103 point at code that depends on
//! that without saying so, which is usually a missing `mov` or `cmp`. The
//! registers read and written come from the analyses' view of the kernel
//! ([`CfgView::defs`] and [`CfgView::uses`]), so the linter and the
//! analyses classify operands the same way.
//!
//! Complexity: O(n d) for n instructions, with d the passes to a fixed
//! point (the loop-nesting depth plus two); the state is 17 value sets of
//! 33 bytes per instruction.

use super::{pc_at, Subject};
use crate::analysis::{CfgView, PcSet, ValueSet};
use crate::diag::{codes, Diagnostic};
use crate::ids::{PredId, RegId};
use crate::ir::instr::Slot;
use crate::ir::{Guard, Instr, Kernel, Operand};
use crate::span::Span;

/// Guards a value can be written under: `@p0` to `@p7` and `@!p0` to
/// `@!p7`, indexed `2 * p + negated`.
const GUARDS: usize = 2 * PredId::COUNT as usize;

fn guard_index(g: Guard) -> usize {
    2 * usize::from(g.pred.get()) + usize::from(g.negated)
}

/// What is definitely written on every path into an instruction.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Defined {
    /// Written for every lane.
    all: ValueSet,
    /// Written under each guard, for the lanes where the guard holds.
    guarded: [ValueSet; GUARDS],
}

impl Defined {
    const NONE: Defined = Defined { all: ValueSet::EMPTY, guarded: [ValueSet::EMPTY; GUARDS] };
    const ALL: Defined = Defined { all: ValueSet::ALL, guarded: [ValueSet::ALL; GUARDS] };

    fn has_reg(&self, r: RegId, guard: Option<Guard>) -> bool {
        self.all.regs.contains(r) || guard.is_some_and(|g| self.guarded[guard_index(g)].regs.contains(r))
    }

    fn has_pred(&self, p: PredId, guard: Option<Guard>) -> bool {
        self.all.preds.contains(p) || guard.is_some_and(|g| self.guarded[guard_index(g)].preds.contains(p))
    }

    fn meet(&mut self, other: &Defined) {
        self.all.intersect_with(&other.all);
        for (a, b) in self.guarded.iter_mut().zip(&other.guarded) {
            a.intersect_with(b);
        }
    }

    /// The state after an instruction with guard `guard` that writes
    /// `defs`.
    fn after(mut self, guard: Option<Guard>, defs: &ValueSet) -> Defined {
        match guard {
            None => {
                self.all.union_with(defs);
            }
            Some(g) => {
                let gi = guard_index(g);
                self.guarded[gi].union_with(defs);
                // Written under `p` and under `!p`: written for every lane.
                let mut both = self.guarded[gi];
                both.intersect_with(&self.guarded[gi ^ 1]);
                self.all.union_with(&both);
            }
        }
        // A new value of predicate `q` voids what was written under it.
        for q in defs.preds.iter() {
            for negated in [false, true] {
                self.guarded[guard_index(Guard { pred: q, negated })] = ValueSet::EMPTY;
            }
        }
        self
    }
}

/// The state on entry to every instruction, at the fixed point.
fn solve(kernel: &Kernel, reachable: &PcSet) -> Vec<Defined> {
    let n = kernel.instrs().len();
    let mut preds_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    for pc in reachable.iter() {
        for t in super::reach::successors_of(kernel, pc) {
            preds_of[t.index()].push(pc.index());
        }
    }
    let mut state = vec![Defined::ALL; n];
    let mut changed = true;
    while changed {
        changed = false;
        for pc in reachable.iter() {
            let i = pc.index();
            let mut d = if i == 0 { Defined::NONE } else { Defined::ALL };
            for &p in &preds_of[i] {
                let at = pc_at(p);
                d.meet(&state[p].after(kernel.guard(at), &kernel.defs(at)));
            }
            if d != state[i] {
                state[i] = d;
                changed = true;
            }
        }
    }
    state
}

/// W102 and W103, once per register or predicate, at its first read.
pub(super) fn reads_before_writes(s: &Subject<'_>, reachable: &PcSet, out: &mut Vec<Diagnostic>) {
    let state = solve(s.kernel, reachable);
    let mut warned = ValueSet::EMPTY;
    for pc in reachable.iter() {
        let ins = &s.kernel.instrs()[pc.index()];
        let before = &state[pc.index()];
        let guard = ins.guard();
        let uses = s.kernel.uses(pc);
        for r in uses.regs.iter() {
            if !before.has_reg(r, guard) && warned.regs.insert(r) {
                let msg = format!("`r{}` is read before it is written (its value is undefined)", r.get());
                out.push(located(s, pc, read_site(s, pc, ins, |o| o.regs().any(|x| x == r)), msg, codes::W102));
            }
        }
        // The guard is read by every lane, before the guard applies.
        let reads = guard.map(|g| (g.pred, None)).into_iter().chain(uses.preds.iter().map(|p| (p, guard)));
        for (p, under) in reads {
            if !before.has_pred(p, under) && warned.preds.insert(p) {
                let site = if under.is_none() && guard.is_some_and(|g| g.pred == p) {
                    s.spans.parts.get(pc.index()).and_then(|x| x.guard)
                } else {
                    read_site(s, pc, ins, |o| matches!(o, Operand::Pred { pred, .. } if pred == p))
                };
                let msg = format!("`p{}` is read before it is written (it reads false)", p.get());
                out.push(located(s, pc, site, msg, codes::W103));
            }
        }
    }
}

/// The span of the first source operand of `ins` that `reads` accepts.
fn read_site(s: &Subject<'_>, pc: crate::ids::Pc, ins: &Instr, reads: impl Fn(Operand) -> bool) -> Option<Span> {
    let parts = s.spans.parts.get(pc.index())?;
    Slot::ALL[1..]
        .iter()
        .find(|slot| ins.operand(**slot).is_some_and(&reads))
        .and_then(|slot| parts.operands[slot.index()])
}

fn located(
    s: &Subject<'_>,
    pc: crate::ids::Pc,
    site: Option<Span>,
    msg: String,
    code: crate::diag::Code,
) -> Diagnostic {
    let (stmt, line) = s.at(pc);
    Diagnostic::warning(code, msg).at(site.unwrap_or(stmt), line)
}
