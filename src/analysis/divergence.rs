// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Uniformity and divergence analysis (spec chapter 11).
//!
//! For every instruction this decides whether the values it writes are
//! *uniform*: the same in every lane of one dynamic instance (spec R11.1,
//! `{#tangled-C1}`)
//! of the instruction, guard-false lanes included. Because dynamic
//! instances are defined identically in SIMT, ITS and MIMD (rule C1,
//! DESIGN.md section 4.3), so is uniformity. The analysis is sound in one
//! direction only: **it never reports `uniform` for a value that can
//! differ between the lanes of an instance**; it may report `varying` for
//! one that cannot.
//!
//! **Lattice and sources.** A forward data-flow analysis over the CFG of
//! R10.1 on the two-point lattice uniform < varying, per register and
//! predicate: the fact at a PC is the set of values that may be varying
//! there ([`ValueSet`]). Registers are varying at thread start (their
//! contents are undefined, spec R4.2); predicates are uniform (false, spec
//! R4.4). An instruction's result is varying when its [`ValueSource`] says
//! so ([`super::facts`] gives the normative table), when it is a function
//! of a varying operand, when it is a collective inside a divergent region,
//! or when its guard is varying. A write under a uniform guard
//! leaves the old value where the guard is false, so the register stays
//! varying if it was.
//!
//! **Divergent branches and gathering points.** A conditional branch is
//! divergent when its guard is varying. The lanes it separates are in one
//! instance again when they reach one PC with equal iteration counts
//! (R11.1). They all do so at the branch's *gathering point*: the first of
//! its reconvergence point (R10.2), the reconvergence point of that one,
//! and so on, that no path from the branch reaches over a feedback edge to
//! the head of a loop around it. (If the point is itself the head of a loop
//! around the branch, the edge that arrives there is allowed: every lane
//! takes exactly one.) Mostly that is the reconvergence point itself; for a
//! `continue` that jumps over it to the loop's head it is a PC after the
//! loop. A branch from which a lane can go where no path leads to the exit
//! (R10.2 does not see such paths) has no gathering point: that lane need
//! not come. The branch's *region* is every instruction reachable from it
//! without passing the gathering point, or every reachable instruction
//! when there is none.
//!
//! **Sync dependence.** Two lanes that a branch `b` separated can meet
//! before the gathering point too, at each PC where a path from one side
//! of `b` joins a path from the other. A value written on the way may
//! differ between them, so it is varying there: the *sync dependence* of
//! at what LLVM calls the *join nodes* of `b`. (The gated SSA form
//! of Sampaio et al., TOPLAS 2013, sections 3.2 and 3.3, has gamma
//! functions only at the branch's post-dominator.) The join nodes are found
//! by propagating labels from the two sides, in weak topological order: a
//! node that two different labels reach is a join node and passes on a
//! label of its own. Take a loop L around `b`. Two lanes that both begin
//! L's next iteration meet at its head, so propagation ends there. When
//! only one of them does, they can meet again only outside L; the lane that
//! went round is a further label on every edge that leaves L, and has
//! written, possibly, everything that L writes. This gives the *temporal
//! divergence* of a value defined in a loop and used after it (the eta
//! functions of Sampaio et al.). Values are marked varying even where they
//! are dead, which changes no reported fact.
//!
//! Why this is enough, in short (`tests/analysis_divergence.rs` checks the
//! result on all small kernels): let two lanes of one instance hold different values
//! of a register, and take the last instance both were in before. All lanes
//! start in one, so there is one; it is an instance of a divergent branch
//! `b` that sent them to different sides. The last label on each lane's
//! path is the same only if both went through one join node of `b`, and
//! there every value written since `b` is varying already.
//!
//! **Divergent regions.** An instruction is in a divergent region when it
//! may run with part of an SG: inside the region of a divergent branch, or
//! under a varying guard (the `divergent_region` of the `analyze-1`
//! report). An early return (rule E1) or a guarded exit (E2) creates no
//! region: the lanes that leave are gone, not waiting.
//!
//! **Algorithm and complexity.** A work list in reverse postorder; a node
//! is revisited when a predecessor's fact, its forced set as a join node,
//! or its region membership grows. Facts only grow (at most 263 bits per
//! PC), so the analysis terminates. With n instructions, e edges, R = 263 values per set and h the number of
//! times any one fact grows (at most R), the data flow costs
//! O(h (n + e) R / 64) word operations. Each of the b divergent branches
//! adds one region search, O(n + e), and one label propagation, which visits
//! a node again only behind a feedback edge of a loop that does not contain
//! the branch; with k the largest number of visits to a node (at most
//! R + 2, in practice the loop depth) and d the loop depth around the
//! branch it costs O((k + d) (n + e) R / 64). Finding the next pending node scans
//! the pending bit set from a cursor in reverse postorder: a full pass
//! costs O(n / 64) words, and a visit at most that, so the scan adds
//! O(v n / 64) for v visits (v <= h n): small next to the data flow,
//! since R / 64 > 1 words move per set operation anyway. Memory is
//! O(n R / 64). Every buffer is allocated before the loop; the loop
//! itself does not allocate.
//!
//! References:
//! - B. Coutinho, D. Sampaio, F. M. Q. Pereira, W. Meira Jr., "Divergence
//!   Analysis and Optimizations", *PACT 2011*, pp. 320-329,
//!   doi:10.1109/PACT.2011.63.
//! - D. Sampaio, R. Martins de Souza, C. Collange, F. M. Q. Pereira,
//!   "Divergence Analysis", *ACM Transactions on Programming Languages and
//!   Systems* 35(4), 2013, pp. 1-36, doi:10.1145/2523815.
//! - LLVM Project, "Convergence And Uniformity",
//!   <https://llvm.org/docs/ConvergenceAndUniformity.html> (uniformity
//!   analysis, divergent branch, join node, temporal divergence).

use super::cfg::{to_u32, Cfg};
use super::loops::{LoopForest, LoopId};
use super::reconv::PostDominators;
use super::sets::{PcSet, ValueSet};
use super::{CfgView, Flow, ValueSource};
use crate::ids::{Pc, PredId};

/// The data-flow facts of one instruction, read from the view once.
#[derive(Clone, Copy, Debug)]
struct Fact {
    defs: ValueSet,
    uses: ValueSet,
    guard: Option<PredId>,
    source: ValueSource,
    cond_branch: bool,
    /// Not a branch or exit: an instruction that runs with a partial SG
    /// when its guard is varying.
    plain: bool,
}

/// No label.
const NO_LABEL: u32 = u32::MAX;

/// The stamp of a loop that a lane has gone round, in the label propagation;
/// not a generation of the region search.
const GONE_ROUND: u32 = u32::MAX;

/// A range of WTO positions as slice indices.
const fn as_range(r: std::ops::Range<u32>) -> std::ops::Range<usize> {
    r.start as usize..r.end as usize
}

/// The divergence facts of one kernel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Divergence {
    uniform: PcSet,
    region: PcSet,
    varying_guard: PcSet,
    divergent: PcSet,
    varying_in: Vec<ValueSet>,
    /// The divergent branches that have a gathering point, with it, by PC.
    gather: Vec<(Pc, Pc)>,
}

impl Divergence {
    /// Runs the analysis on `view`, whose CFG and post-dominators are `cfg`
    /// and `pdom`.
    #[must_use]
    pub fn new<V: CfgView + ?Sized>(view: &V, cfg: &Cfg, pdom: &PostDominators) -> Divergence {
        Divergence::with_loops(view, cfg, pdom, &LoopForest::new(cfg))
    }

    /// [`Divergence::new`] with the loop forest of `cfg` at hand.
    pub(super) fn with_loops<V: CfgView + ?Sized>(
        view: &V,
        cfg: &Cfg,
        pdom: &PostDominators,
        loops: &LoopForest,
    ) -> Divergence {
        Solver::new(view, cfg, pdom, loops).solve()
    }

    /// True if every value the instruction at `pc` writes is the same in
    /// every lane of each of its dynamic instances. For an instruction
    /// that writes nothing (a store, a branch, a barrier), true if its
    /// operands and its guard are uniform. False for a PC out of range.
    #[must_use]
    pub fn is_uniform(&self, pc: Pc) -> bool {
        self.uniform.contains(pc)
    }

    /// True if the instruction at `pc` may run with part of an SG: it is in
    /// the region of a divergent branch, or its guard is varying.
    #[must_use]
    pub fn in_divergent_region(&self, pc: Pc) -> bool {
        self.region.contains(pc)
    }

    /// True if the instruction at `pc` is guarded by a varying predicate.
    #[must_use]
    pub fn has_varying_guard(&self, pc: Pc) -> bool {
        self.varying_guard.contains(pc)
    }

    /// True if `pc` is a conditional branch whose guard is varying.
    #[must_use]
    pub fn is_divergent_branch(&self, pc: Pc) -> bool {
        self.divergent.contains(pc)
    }

    /// True unless `pc` is a divergent branch: the per-branch `uniform` of
    /// the `analyze-1` report (an unguarded branch is uniform).
    #[must_use]
    pub fn is_uniform_branch(&self, pc: Pc) -> bool {
        !self.is_divergent_branch(pc)
    }

    /// The divergent branches, in PC order.
    pub fn divergent_branches(&self) -> impl Iterator<Item = Pc> + '_ {
        self.divergent.iter()
    }

    /// The gathering point of the divergent branch at `pc`: the first PC at
    /// which all lanes that the branch separates are in one dynamic instance
    /// again (module documentation). `None` if there is none, or if `pc` is
    /// not a divergent branch.
    #[must_use]
    pub fn gathering_point(&self, pc: Pc) -> Option<Pc> {
        self.gather.binary_search_by_key(&pc, |g| g.0).ok().map(|i| self.gather[i].1)
    }

    /// The registers and predicates that may be varying just before the
    /// instruction at `pc` runs; `None` for a PC out of range.
    #[must_use]
    pub fn varying_before(&self, pc: Pc) -> Option<&ValueSet> {
        self.varying_in.get(pc.index())
    }
}

/// The values that may be varying at thread start: every register
/// (undefined, spec R4.2), no predicate (false, spec R4.4).
const ENTRY: ValueSet = ValueSet { regs: super::sets::RegSet::ALL, preds: super::sets::PredSet::EMPTY };

/// The work-list solver.
struct Solver<'a> {
    cfg: &'a Cfg,
    pdom: &'a PostDominators,
    loops: &'a LoopForest,
    facts: Vec<Fact>,
    /// Processing order (reverse postorder, then unreachable PCs) and each
    /// PC's position in it.
    order: Vec<u32>,
    position: Vec<u32>,
    pending: PcSet,
    vin: Vec<ValueSet>,
    vout: Vec<ValueSet>,
    /// Values forced varying at a join node (sync dependence).
    forced: Vec<ValueSet>,
    region: PcSet,
    varying_guard: PcSet,
    divergent: PcSet,
    gather: Vec<(Pc, Pc)>,
    /// Region search: a generation stamp per node and per loop, and a stack.
    stamp: Vec<u32>,
    loop_stamp: Vec<u32>,
    generation: u32,
    stack: Vec<u32>,
    /// Label propagation: each node's label and the values written on the
    /// way to it, the nodes that have a label, the WTO positions to visit,
    /// and the loops around the branch that a lane has gone round.
    label: Vec<u32>,
    written: Vec<ValueSet>,
    labelled: Vec<u32>,
    to_visit: PcSet,
    /// No position before this one is in `to_visit`.
    first: usize,
    rounds: Vec<LoopId>,
}

impl<'a> Solver<'a> {
    fn new<V: CfgView + ?Sized>(view: &V, cfg: &'a Cfg, pdom: &'a PostDominators, loops: &'a LoopForest) -> Self {
        let n = cfg.len();
        let facts = (0..cfg.exit_ix())
            .map(|i| {
                let pc = Pc(i);
                let guard = view.guard(pc).map(|g| g.pred);
                let flow = view.flow(pc);
                Fact {
                    defs: view.defs(pc),
                    uses: view.uses(pc),
                    guard,
                    source: view.value_source(pc),
                    cond_branch: matches!(flow, Flow::Branch { .. }) && guard.is_some(),
                    plain: flow == Flow::Next,
                }
            })
            .collect();
        let mut order: Vec<u32> = cfg.reverse_postorder().into_iter().filter(|&v| v < cfg.exit_ix()).collect();
        let mut placed = PcSet::new(n);
        for &v in &order {
            placed.insert(Pc(v));
        }
        order.extend((0..cfg.exit_ix()).filter(|&v| !placed.contains(Pc(v))));
        let mut position = vec![0; n];
        for (at, &v) in order.iter().enumerate() {
            position[v as usize] = to_u32(at);
        }
        let mut pending = PcSet::new(n);
        for at in 0..cfg.exit_ix() {
            pending.insert(Pc(at));
        }
        Solver {
            cfg,
            pdom,
            loops,
            facts,
            order,
            position,
            pending,
            vin: vec![ValueSet::EMPTY; n],
            vout: vec![ValueSet::EMPTY; n],
            forced: vec![ValueSet::EMPTY; n],
            region: PcSet::new(n),
            varying_guard: PcSet::new(n),
            divergent: PcSet::new(n),
            gather: Vec::new(),
            stamp: vec![0; n],
            loop_stamp: vec![0; loops.len()],
            generation: 0,
            stack: Vec::with_capacity(n),
            label: vec![NO_LABEL; n],
            written: vec![ValueSet::EMPTY; n],
            labelled: Vec::with_capacity(n),
            to_visit: PcSet::new(n),
            first: 0,
            rounds: Vec::with_capacity(loops.len()),
        }
    }

    fn solve(mut self) -> Divergence {
        // The pending set holds positions in `order`; the scan goes on from
        // the cursor and wraps around, so passes follow reverse postorder.
        let mut cursor = 0;
        while let Some(at) = self.pending.next_from(cursor).or_else(|| self.pending.next_from(0)) {
            self.pending.remove(at);
            cursor = at.index() + 1;
            let v = self.order[at.index()];
            self.visit(v);
        }
        self.gather.sort_unstable();
        let n = self.cfg.len();
        let mut uniform = PcSet::new(n);
        for v in 0..self.cfg.exit_ix() {
            let f = &self.facts[v as usize];
            let vin = &self.vin[v as usize];
            let u = if f.defs.is_empty() {
                !f.guard.is_some_and(|p| vin.preds.contains(p)) && !f.uses.intersects(vin)
            } else {
                !f.defs.intersects(&self.vout[v as usize])
            };
            if u {
                uniform.insert(Pc(v));
            }
        }
        Divergence {
            uniform,
            region: self.region,
            varying_guard: self.varying_guard,
            divergent: self.divergent,
            varying_in: self.vin,
            gather: self.gather,
        }
    }

    /// Recomputes node `v`'s facts and schedules what they affect.
    fn visit(&mut self, v: u32) {
        let preds = self.cfg.pred_of(v);
        let mut vin = self.forced[v as usize];
        if preds.is_empty() || v == 0 {
            vin.union_with(&ENTRY);
        }
        for &p in preds {
            vin.union_with(&self.vout[p as usize]);
        }
        self.vin[v as usize] = vin;
        let f = self.facts[v as usize];
        let guard_varying = f.guard.is_some_and(|p| vin.preds.contains(p));
        if guard_varying {
            self.varying_guard.insert(Pc(v));
            if f.plain {
                self.region.insert(Pc(v));
            }
            if f.cond_branch && self.divergent.insert(Pc(v)) {
                let gather = self.mark_region(v);
                self.gather.extend(gather.map(|g| (Pc(v), Pc(g))));
                self.force_joins(v, gather);
            }
        }
        let varying = guard_varying
            || match f.source {
                ValueSource::Uniform => false,
                ValueSource::Varying => true,
                ValueSource::Collective => self.region.contains(Pc(v)),
                // `Operands` and any later source: varying with an operand.
                _ => f.uses.intersects(&vin),
            };
        let mut out = vin;
        if varying {
            out.union_with(&f.defs);
        } else if f.guard.is_none() {
            out.subtract(&f.defs);
        }
        if out != self.vout[v as usize] {
            self.vout[v as usize] = out;
            for &s in self.cfg.succ_of(v) {
                self.schedule(s);
            }
        }
    }

    /// Marks the region of the divergent branch `b`, schedules the
    /// collectives that become varying in it, and returns `b`'s gathering
    /// point (module documentation).
    fn mark_region(&mut self, b: u32) -> Option<u32> {
        self.generation += 1;
        let generation = self.generation;
        let (cfg, loops) = (self.cfg, self.loops);
        let mut gather = self.pdom.reconvergence(Pc(b)).map(|r| r.0);
        // The loops around the gathering point that a path to it goes round
        // are stamped; one that arrives at it from inside a loop around b
        // counts only behind it.
        let mut arrives_round = false;
        let mut from = b;
        self.stack.clear();
        loop {
            for &x in cfg.succ_of(from) {
                if let Some(l) = loops.innermost(Pc(x)).filter(|_| loops.is_back_edge(Pc(from), Pc(x))) {
                    if Some(x) == gather && self.in_loop(l, b) {
                        arrives_round = true;
                    } else {
                        self.loop_stamp[l.index()] = generation;
                    }
                }
                if x != cfg.exit_ix() && Some(x) != gather && self.stamp[x as usize] != generation {
                    self.stamp[x as usize] = generation;
                    self.stack.push(x);
                }
            }
            if let Some(x) = self.stack.pop() {
                from = x;
            } else if let Some(g) = gather {
                if loops.enclosing(Pc(g)).all(|l| self.loop_stamp[l.index()] != generation) {
                    return gather;
                }
                // Not all lanes meet at g: it is in the region.
                if let Some(l) = loops.innermost(Pc(g)).filter(|_| std::mem::take(&mut arrives_round)) {
                    self.loop_stamp[l.index()] = generation;
                }
                gather = self.pdom.reconvergence(Pc(g)).map(|r| r.0);
                self.stamp[g as usize] = generation;
                from = g;
            } else {
                return None;
            }
            if !self.pdom.leads_on(Pc(b), Pc(from)) {
                // A lane here never comes to the gathering point, so there
                // is none: the search goes on behind it.
                if let Some(g) = gather.take().filter(|&g| self.stamp[g as usize] != generation) {
                    self.stamp[g as usize] = generation;
                    self.stack.push(g);
                }
            }
            if self.region.insert(Pc(from)) && self.facts[from as usize].source == ValueSource::Collective {
                self.schedule(from);
            }
        }
    }

    /// Forces the values written since the divergent branch `b` varying at
    /// `b`'s join nodes, up to `gather` if given (module documentation,
    /// *Sync dependence*).
    fn force_joins(&mut self, b: u32, gather: Option<u32>) {
        let (cfg, loops) = (self.cfg, self.loops);
        // Labels: a join node's own index, then the branch's two sides,
        // then one for each loop that a lane has gone round.
        let side = to_u32(cfg.len()) + 1;
        let round = side + 2;
        self.first = cfg.len();
        for (label, &x) in (side..).zip(cfg.succ_of(b)) {
            self.flow_to(b, (b, x), gather, label, &ValueSet::EMPTY);
        }
        loop {
            // Edges that leave a loop go forward in the WTO, so the lanes
            // that went round are placed before anything behind the loop
            // is visited.
            while let Some(l) = self.rounds.pop() {
                let body = &loops.wto()[as_range(loops.get(l).wto_range())];
                let mut written = ValueSet::EMPTY;
                for &u in body {
                    written.union_with(&self.facts[u.index()].defs);
                }
                for &u in body {
                    for &x in cfg.succ_of(u.0) {
                        if !self.in_loop(l, x) {
                            self.flow_to(b, (u.0, x), gather, round + to_u32(l.index()), &written);
                        }
                    }
                }
            }
            let Some(at) = self.to_visit.next_from(self.first) else { break };
            self.first = at.index();
            self.to_visit.remove(at);
            let u = loops.wto()[at.index()].0;
            let mut written = self.written[u as usize];
            written.union_with(&self.facts[u as usize].defs);
            for &x in cfg.succ_of(u) {
                self.flow_to(b, (u, x), gather, self.label[u as usize], &written);
            }
        }
        while let Some(x) = self.labelled.pop() {
            let written = std::mem::replace(&mut self.written[x as usize], ValueSet::EMPTY);
            if std::mem::replace(&mut self.label[x as usize], NO_LABEL) == x
                && self.forced[x as usize].union_with(&written)
            {
                self.schedule(x);
            }
        }
        for l in loops.enclosing(Pc(b)) {
            self.loop_stamp[l.index()] = 0;
        }
    }

    /// Carries `label` and the values `written` over the edge `(u, x)`.
    fn flow_to(&mut self, b: u32, (u, x): (u32, u32), gather: Option<u32>, label: u32, written: &ValueSet) {
        if x == self.cfg.exit_ix() {
            return;
        }
        let at = x as usize;
        let old = self.label[at];
        if old == NO_LABEL {
            self.labelled.push(x);
        }
        let new = if old == NO_LABEL || old == label { label } else { x };
        self.label[at] = new;
        let grown = self.written[at].union_with(written);
        if Some(x) == gather || (new == old && !grown) {
            return;
        }
        let around_b = self.loops.innermost(Pc(x)).filter(|&l| self.in_loop(l, b));
        match around_b {
            // The next iteration of a loop around b.
            Some(l) if self.loops.is_back_edge(Pc(u), Pc(x)) => {
                if self.loop_stamp[l.index()] != GONE_ROUND {
                    self.loop_stamp[l.index()] = GONE_ROUND;
                    self.rounds.push(l);
                }
            }
            _ => {
                if let Some(at) = self.loops.wto_index(Pc(x)) {
                    self.to_visit.insert(Pc(at));
                    self.first = self.first.min(at as usize);
                }
            }
        }
    }

    /// True if the instruction `x` is in the loop `l`.
    fn in_loop(&self, l: LoopId, x: u32) -> bool {
        self.loops.wto_index(Pc(x)).is_some_and(|at| self.loops.get(l).wto_range().contains(&at))
    }

    fn schedule(&mut self, v: u32) {
        if v < self.cfg.exit_ix() {
            self.pending.insert(Pc(self.position[v as usize]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::test_view::{TestKernel, T};
    use crate::analysis::{Analysis, Effects};

    fn div(instrs: Vec<T>) -> Divergence {
        Analysis::new(&TestKernel::new(instrs)).divergence().clone()
    }

    fn lane(r: u8) -> T {
        T::op().def(r).src(ValueSource::Varying)
    }

    fn konst(r: u8) -> T {
        T::op().def(r)
    }

    #[test]
    fn sources_and_operands() {
        // 0: r0 = %lane; 1: r1 = 5; 2: r2 = r0 + r1; 3: r3 = r1 + r1;
        // 4: r4 = ld.arg; 5: r5 = r9 (never written); 6: exit
        let d = div(vec![
            lane(0),
            konst(1),
            T::op().def(2).use_r(0).use_r(1),
            T::op().def(3).use_r(1),
            T::op().def(4).src(ValueSource::Uniform),
            T::op().def(5).use_r(9),
            T::exit(),
        ]);
        let u: Vec<bool> = (0..6).map(|p| d.is_uniform(Pc(p))).collect();
        assert_eq!(u, [false, true, false, true, true, false]);
        assert!(!d.in_divergent_region(Pc(2)));
    }

    #[test]
    fn if_else_writes_are_varying_at_the_join_only() {
        // 0: r0 = %lane; 1: p0 = r0 < 4; 2: @p0 bra 5; 3: r1 = 1; 4: bra 6;
        // 5: r1 = 2; 6: r2 = r1; 7: exit
        let d = div(vec![
            lane(0),
            T::op().def_p(0).use_r(0),
            T::bra(5).guard(0),
            konst(1),
            T::bra(6),
            konst(1),
            T::op().def(2).use_r(1),
            T::exit(),
        ]);
        assert!(d.is_divergent_branch(Pc(2)));
        assert!(!d.is_uniform_branch(Pc(2)));
        assert!(d.is_uniform(Pc(3)) && d.is_uniform(Pc(5)), "uniform within each side");
        assert!(d.in_divergent_region(Pc(3)) && d.in_divergent_region(Pc(5)));
        assert!(!d.in_divergent_region(Pc(6)));
        assert!(!d.is_uniform(Pc(6)), "sync dependence at the join");
        assert_eq!(d.divergent_branches().collect::<Vec<_>>(), [Pc(2)]);
    }

    #[test]
    fn uniform_loop_stays_uniform() {
        // 0: r0 = 0; 1: r0 = r0 + 1; 2: p0 = r0 < 8; 3: @p0 bra 1; 4: r1 = r0; 5: exit
        let d = div(vec![
            konst(0),
            T::op().def(0).use_r(0),
            T::op().def_p(0).use_r(0),
            T::bra(1).guard(0),
            T::op().def(1).use_r(0),
            T::exit(),
        ]);
        assert!(d.is_uniform_branch(Pc(3)));
        assert!((0..5).all(|p| d.is_uniform(Pc(p))));
        assert!((0..5).all(|p| !d.in_divergent_region(Pc(p))));
    }

    #[test]
    fn loop_with_varying_exit_is_temporally_divergent() {
        // 0: r9 = %lane; 1: r0 = 0; 2: r0 = r0 + 1; 3: p0 = r0 < r9;
        // 4: @p0 bra 2; 5: r1 = r0; 6: exit
        let d = div(vec![
            lane(9),
            konst(0),
            T::op().def(0).use_r(0),
            T::op().def_p(0).use_r(0).use_r(9),
            T::bra(2).guard(0),
            T::op().def(1).use_r(0),
            T::exit(),
        ]);
        assert!(d.is_divergent_branch(Pc(4)));
        assert!(d.is_uniform(Pc(2)), "every lane still in the loop has the same count");
        assert!(d.in_divergent_region(Pc(2)));
        assert!(!d.is_uniform(Pc(5)), "lanes left at different iterations");
    }

    #[test]
    fn early_return_creates_no_region() {
        // 0: r0 = %lane; 1: p0 = r0 < 4; 2: @p0 bra 6 (to exit: E1);
        // 3: r1 = 7; 4: r2 = sgreduce r0; 5: exit; 6: exit
        let d = div(vec![
            lane(0),
            T::op().def_p(0).use_r(0),
            T::bra(6).guard(0),
            konst(1),
            T::op().def(2).use_r(0).src(ValueSource::Collective).fx(Effects::SG_COLLECTIVE),
            T::exit(),
            T::exit(),
        ]);
        assert!(d.is_divergent_branch(Pc(2)));
        assert!(!d.in_divergent_region(Pc(3)));
        assert!(d.is_uniform(Pc(3)));
        assert!(d.is_uniform(Pc(4)), "a collective outside every region is uniform");
    }

    #[test]
    fn guards_and_collectives() {
        // 0: r0 = %lane; 1: p1 = r0 < 2; 2: r1 = 1; 3: @p1 r1 = 5;
        // 4: p2 = 1 < 2 (uniform); 5: @p2 r2 = 3; 6: @p2 r1 = 4;
        // 7: r3 = sgreduce r0; 8: @p1 r4 = sgreduce r0; 9: exit
        let coll = || T::op().src(ValueSource::Collective).fx(Effects::SG_COLLECTIVE);
        let d = div(vec![
            lane(0),
            T::op().def_p(1).use_r(0),
            konst(1),
            konst(1).guard(1),
            T::op().def_p(2),
            konst(2).guard(2),
            konst(1).guard(2),
            coll().def(3).use_r(0),
            coll().def(4).use_r(0).guard(1),
            T::exit(),
        ]);
        assert!(!d.is_uniform(Pc(3)), "a write under a varying guard");
        assert!(d.in_divergent_region(Pc(3)) && d.has_varying_guard(Pc(3)));
        assert!(!d.is_uniform(Pc(5)), "r2 was undefined (varying) where the guard is false");
        assert!(!d.is_uniform(Pc(6)), "r1 was varying where the guard is false");
        assert!(d.is_uniform(Pc(7)));
        assert!(!d.is_uniform(Pc(8)));
        assert!(!d.in_divergent_region(Pc(7)));
    }

    #[test]
    fn predicate_operands_carry_divergence() {
        // 0: r0 = %lane; 1: p1 = r0 < 2; 2: r1 = sel 1, 2, p1; 3: exit
        let d = div(vec![lane(0), T::op().def_p(1).use_r(0), T::op().def(1).use_p(1), T::exit()]);
        assert!(!d.is_uniform(Pc(2)));
    }

    #[test]
    fn collective_inside_a_divergent_region_is_varying() {
        // 0: r0 = %lane; 1: p0 = r0 < 4; 2: @p0 bra 4; 3: r1 = sgreduce r0;
        // 4: nop; 5: exit
        let d = div(vec![
            lane(0),
            T::op().def_p(0).use_r(0),
            T::bra(4).guard(0),
            T::op().def(1).use_r(0).src(ValueSource::Collective),
            T::op(),
            T::exit(),
        ]);
        assert!(d.in_divergent_region(Pc(3)));
        assert!(!d.is_uniform(Pc(3)));
        assert_eq!(d.varying_before(Pc(3)).map(|v| v.preds.is_empty()), Some(false));
    }
}
