// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Memory-polling (spin) loop classification (spec chapter 14, the ITS
//! yield rule R14.3, `{#prog-its-yield}`).
//!
//! A *spin loop* is a loop whose continuation depends on a value it reads
//! from memory that other threads may write: a lock, a flag, a queue. Only
//! such a loop can wait for another lane of its own SG, so only its back
//! edges count towards an ITS yield, and only it can livelock under SIMT
//! (A. ElTantawy, T. M. Aamodt, "MIMD Synchronization on SIMT
//! Architectures", MICRO 2016, pp. 1-14, doi:10.1109/MICRO.2016.7783714,
//! on SIMT-induced deadlock). Lint X302
//! ([`crate::lint::portability()`]) reports one with a varying exit.
//!
//! simpipe's engine runs this classification on the kernels it executes, so
//! the linter and the engine agree. It works as follows:
//!
//! - A *backward branch* is a `bra` (guarded or not) whose target `t` is
//!   at or before it. The backward branches to one target close one loop:
//!   `t` plus every instruction from which one of them can be reached
//!   without passing `t`, over the raw edges (fall-through unless the
//!   instruction is an unguarded `bra` or `exit`, and every `bra`'s target
//!   edge; the exit rules E1/E2 of the reconvergence CFG do not apply).
//!   So a loop that polls on one path of its body and tests the value on
//!   another, each with its own jump back, is one loop.
//! - The loop *reads memory* if one of its instructions has
//!   [`Effects::MEMORY_READ`] (`ld.global`, `ld.local`, `atom` with a
//!   result). A loop that does not is no spin loop.
//! - Its [`Watch`] starts with the guards of its branches and exits and is
//!   closed over the loop: an instruction that writes a watched value adds
//!   its operands (registers, address registers, predicates and its
//!   guard). If no memory read writes a watched register, the loop is no
//!   spin loop; else the reads' results are watched too and the set is
//!   closed again. A register the exits do not depend on, such as a count
//!   of attempts, is not watched.
//! - That closure ignores the order of the instructions, so a register
//!   that holds a loaded value in one part of the body and the loop's
//!   counter in another (register allocation does this all the time) links
//!   the counter to the load. The loop is a spin loop only if, *in order*,
//!   a value read from memory in the loop reaches the guard of one of its
//!   branches or exits: a write replaces the values its destination held
//!   before, a guarded write may leave them, a write whose operands or
//!   guard derive from a loaded value derives from it too, and where paths
//!   meet a value derived on one of them counts (`from_memory`).
//! - Past a budget of [`SPIN_BUDGET`] steps, the remaining backward
//!   branches watch everything ([`Watch::ALL`]).
//!
//! **Which way it errs.** A counted loop taken for a spin loop releases
//! waiting lanes too early and costs cycles; a spin loop taken for a
//! counted one never releases them and hangs. So every doubt makes a spin
//! loop: a value counts if it may derive from a load on any path through
//! the body, feasible or not, and any branch of the body counts, not only
//! the exits (it may decide what the exits test). No loop that polls memory
//! is missed. Let C be the instructions that a set of lanes repeats for
//! ever, and `m` the lowest PC in C. Every edge of C into `m` is a backward
//! branch, and every instruction of C reaches `m`, so the loop of target
//! `m` contains C, and its back edges are taken for ever. If what the lanes
//! do depends on memory, a value read in C reaches the guard of a branch in
//! C along the path they take, which stays in the loop and is one of the
//! paths followed.
//!
//! Complexity: O(l (n + e) + l c n + s h (n + e)) for l backward branches,
//! n instructions, e edges, c closure rounds (each adds a value, so c <=
//! 263), s loops that pass the closure and h growths of the derived values
//! at one instruction (h <= 263, in practice a few), bounded overall by
//! the budget.

use super::cfg::to_u32;
use super::sets::{PredSet, RegSet, ValueSet};
use super::{CfgView, Effects, Flow};
use crate::ids::Pc;

/// The step budget of the whole classification: past it, the remaining
/// backward branches count as spin loops that watch everything. The value
/// bounds the time a launch of a huge kernel with many loops spends here.
pub const SPIN_BUDGET: u64 = 1 << 26;

/// The registers and predicates whose values decide whether a spin loop
/// goes on: what its no-progress test compares from one iteration to the
/// next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Watch(ValueSet);

impl Watch {
    /// Every register and predicate (the budget ran out).
    pub const ALL: Watch = Watch(ValueSet::ALL);

    /// The watched registers.
    #[must_use]
    pub const fn regs(&self) -> &RegSet {
        &self.0.regs
    }

    /// The watched predicates.
    #[must_use]
    pub const fn preds(&self) -> PredSet {
        self.0.preds
    }
}

/// The spin loops of one kernel: per backward branch, its watch and its
/// loop body.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SpinLoops {
    /// Per PC: the watch of the spin loop whose backward branch it is.
    watch: Vec<Option<Watch>>,
    /// The bodies of the spin loops, concatenated in PC order of their
    /// branches; `body_at[k]..body_at[k + 1]` for the k-th spin loop.
    body: Vec<Pc>,
    body_at: Vec<u32>,
    /// The PCs of the spin loops' branches, ascending.
    branches: Vec<Pc>,
}

impl SpinLoops {
    /// Classifies the backward branches of `view`.
    #[must_use]
    pub fn new<V: CfgView + ?Sized>(view: &V) -> SpinLoops {
        classify(view)
    }

    /// True if the kernel has no spin loop.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.branches.is_empty()
    }

    /// The watch of the spin loop closed by the backward branch at `pc`;
    /// `None` if `pc` is not such a branch.
    #[must_use]
    pub fn watch(&self, pc: Pc) -> Option<Watch> {
        self.watch.get(pc.index()).copied().flatten()
    }

    /// The backward branches that close spin loops, in PC order.
    #[must_use]
    pub fn branches(&self) -> &[Pc] {
        &self.branches
    }

    /// The loop body of the spin loop closed by the branch at `pc` (its
    /// target first, then the rest in search order; the same instructions
    /// for every branch back to that target); `None` if `pc` is not such a
    /// branch, and empty for a loop classified by the budget alone.
    #[must_use]
    pub fn body(&self, pc: Pc) -> Option<&[Pc]> {
        let k = self.branches.binary_search(&pc).ok()?;
        Some(&self.body[self.body_at[k] as usize..self.body_at[k + 1] as usize])
    }

    /// What each instruction's no-progress test watches, by PC: `None` for
    /// all but the backward branches of spin loops.
    #[must_use]
    pub fn as_slice(&self) -> &[Option<Watch>] {
        &self.watch
    }

    /// The exits of the spin loop closed by the branch at `branch` whose
    /// guard, where the exit tests it, may hold a value derived from a
    /// memory read of the loop, in the same iteration or an earlier one
    /// (in order, as the classification decides it; see the module
    /// documentation). Empty if `branch` closes no spin loop or the
    /// classification came from the budget.
    ///
    /// The classification counts every branch of the body and every
    /// backward `bra`; this names the exits that poll. Lint X302 uses it.
    /// An exit is a guarded `bra` with a successor outside the loop, a
    /// branch back to the loop's target, or a guarded `exit`.
    ///
    /// Complexity: that of one loop's classification.
    #[must_use]
    pub fn polling_exits<V: CfgView + ?Sized>(&self, view: &V, branch: Pc) -> Vec<Pc> {
        let Some(body) = self.body(branch).filter(|b| !b.is_empty()) else {
            return Vec::new();
        };
        let mut in_body = vec![false; view.len()];
        for &pc in body {
            in_body[pc.index()] = true;
        }
        let Some(derived) = from_memory(view, body.iter().copied(), &in_body, &mut { SPIN_BUDGET }) else {
            return Vec::new();
        };
        let leaves = |pc: Pc| match view.flow(pc) {
            Flow::Exit => true,
            Flow::Branch { target } => {
                target == body[0] && target <= pc
                    || raw_successors(view, pc)
                        .into_iter()
                        .flatten()
                        .any(|s| !in_body.get(s.index()).is_some_and(|&b| b))
            }
            Flow::Next => false,
        };
        body.iter().copied().filter(|&pc| leaves(pc) && guard_in(view, pc, &derived[pc.index()])).collect()
    }
}

/// [`SpinLoops::new`] as a function: the name simpipe's engine uses.
#[must_use]
pub fn spin_loops<V: CfgView + ?Sized>(view: &V) -> SpinLoops {
    SpinLoops::new(view)
}

fn classify<V: CfgView + ?Sized>(view: &V) -> SpinLoops {
    let n = view.len();
    let pc = |i: usize| Pc(to_u32(i));
    let mut out = SpinLoops { watch: vec![None; n], body: Vec::new(), body_at: vec![0], branches: Vec::new() };
    let reads = |i: usize| view.effects(pc(i)).contains(Effects::MEMORY_READ);
    if !(0..n).any(reads) {
        return out;
    }
    // Predecessors over the raw edges.
    let mut preds: Vec<Vec<u32>> = vec![Vec::new(); n];
    for i in 0..n {
        let flow = view.flow(pc(i));
        let guarded = view.is_guarded(pc(i));
        let falls = i + 1 < n && (guarded || !matches!(flow, Flow::Branch { .. } | Flow::Exit));
        if falls {
            preds[i + 1].push(pc(i).0);
        }
        if let Flow::Branch { target } = flow {
            if target.index() < n {
                preds[target.index()].push(pc(i).0);
            }
        }
    }
    let mut budget = SPIN_BUDGET;
    let mut mark = vec![u32::MAX; n];
    let mut stack = Vec::new();
    let mut body: Vec<u32> = Vec::new();
    for i in 0..n {
        let Flow::Branch { target } = view.flow(pc(i)) else { continue };
        if target.index() > i {
            continue;
        }
        let tag = pc(i).0;
        if budget == 0 {
            out.push(pc(i), Watch::ALL, &[]);
            continue;
        }
        let t = target.0;
        mark[t as usize] = tag;
        body.clear();
        body.push(t);
        stack.clear();
        // Every backward branch to `t` closes the same loop.
        for &b in &preds[t as usize] {
            if b >= t && mark[b as usize] != tag && view.flow(pc(b as usize)) == (Flow::Branch { target }) {
                mark[b as usize] = tag;
                stack.push(b);
            }
        }
        while let Some(x) = stack.pop() {
            budget = budget.saturating_sub(1);
            body.push(x);
            for &p in &preds[x as usize] {
                if mark[p as usize] != tag {
                    mark[p as usize] = tag;
                    stack.push(p);
                }
            }
        }
        if !body.iter().any(|&x| reads(x as usize)) {
            continue;
        }
        if budget == 0 {
            out.push(pc(i), Watch::ALL, &body);
            continue;
        }
        if let Some(w) = watched(view, &body, &mut budget) {
            if polls(view, &body, &mut budget) {
                out.push(pc(i), w, &body);
            }
        }
    }
    out
}

impl SpinLoops {
    fn push(&mut self, branch: Pc, watch: Watch, body: &[u32]) {
        self.watch[branch.index()] = Some(watch);
        self.branches.push(branch);
        self.body.extend(body.iter().map(|&x| Pc(x)));
        self.body_at.push(to_u32(self.body.len()));
    }
}

/// True if, following the instructions in order, a value the loop `body`
/// reads from memory may reach the guard of one of its branches or exits.
/// If not, its trip count is set by registers when it starts: it ends, or
/// not, whatever other threads do. With the budget spent, true.
fn polls<V: CfgView + ?Sized>(view: &V, body: &[u32], budget: &mut u64) -> bool {
    let mut in_body = vec![false; view.len()];
    for &x in body {
        in_body[x as usize] = true;
    }
    let Some(derived) = from_memory(view, body.iter().map(|&x| Pc(x)), &in_body, budget) else { return true };
    body.iter().any(|&x| {
        matches!(view.flow(Pc(x)), Flow::Branch { .. } | Flow::Exit) && guard_in(view, Pc(x), &derived[x as usize])
    })
}

/// True if the guard of the instruction at `pc` is in `set`.
fn guard_in<V: CfgView + ?Sized>(view: &V, pc: Pc, set: &ValueSet) -> bool {
    view.guard(pc).is_some_and(|g| set.preds.contains(g.pred))
}

/// The raw successors of `pc`: the fall-through, unless it is an unguarded
/// `bra` or `exit`, and a `bra`'s target.
fn raw_successors<V: CfgView + ?Sized>(view: &V, pc: Pc) -> [Option<Pc>; 2] {
    let flow = view.flow(pc);
    let falls = view.is_guarded(pc) || !matches!(flow, Flow::Branch { .. } | Flow::Exit);
    let target = match flow {
        Flow::Branch { target } => Some(target),
        _ => None,
    };
    [falls.then(|| pc.next()).flatten(), target]
}

/// Per PC, the values that on entry to the instruction may derive from a
/// memory read of the loop `body` (`in_body` as a set); `None` with the
/// budget spent.
///
/// A forward data flow over the raw edges between the loop's instructions.
/// An unguarded write replaces its destination (a narrow load extends to
/// the whole register, spec R5.8); a guarded one keeps the old value where
/// the guard is false, and its result depends on the guard. A collective
/// takes the values of the other lanes at the same instruction, which the
/// same set describes.
fn from_memory<V: CfgView + ?Sized>(
    view: &V,
    body: impl Iterator<Item = Pc>,
    in_body: &[bool],
    budget: &mut u64,
) -> Option<Vec<ValueSet>> {
    let n = view.len();
    let reads = |pc: Pc| view.effects(pc).contains(Effects::MEMORY_READ);
    let mut derived = vec![ValueSet::EMPTY; n];
    let mut work: Vec<Pc> = body.filter(|&pc| reads(pc)).collect();
    let mut queued = vec![false; n];
    for &pc in &work {
        queued[pc.index()] = true;
    }
    while let Some(pc) = work.pop() {
        if *budget == 0 {
            return None;
        }
        *budget -= 1;
        queued[pc.index()] = false;
        let before = derived[pc.index()];
        let defs = view.defs(pc);
        let mut after = before;
        let derives = reads(pc) || guard_in(view, pc, &before) || view.uses(pc).intersects(&before);
        if derives {
            after.union_with(&defs);
        } else if !view.is_guarded(pc) {
            after.subtract(&defs);
        }
        for s in raw_successors(view, pc).into_iter().flatten().filter(|s| in_body.get(s.index()).is_some_and(|&b| b)) {
            if derived[s.index()].union_with(&after) && !queued[s.index()] {
                queued[s.index()] = true;
                work.push(s);
            }
        }
    }
    Some(derived)
}

/// The watch of the loop made of `body`, or `None` if no value it reads
/// from memory is linked to one of its branches and exits, whatever the
/// order of the instructions ([`polls`] then follows the order).
fn watched<V: CfgView + ?Sized>(view: &V, body: &[u32], budget: &mut u64) -> Option<Watch> {
    let mut w = ValueSet::EMPTY;
    for &x in body {
        let pc = Pc(x);
        if matches!(view.flow(pc), Flow::Branch { .. } | Flow::Exit) {
            if let Some(g) = view.guard(pc) {
                w.preds.insert(g.pred);
            }
        }
    }
    close(view, body, &mut w, budget);
    let reads = |x: u32| view.effects(Pc(x)).contains(Effects::MEMORY_READ);
    let from_memory = body.iter().any(|&x| reads(x) && view.defs(Pc(x)).regs.intersects(&w.regs));
    if !from_memory {
        return None;
    }
    for &x in body {
        if reads(x) {
            w.regs.union_with(&view.defs(Pc(x)).regs);
        }
    }
    close(view, body, &mut w, budget);
    Some(Watch(w))
}

/// Closes `w` over the operands of what writes a watched value within the
/// loop `body`; with the budget spent, `w` watches everything.
fn close<V: CfgView + ?Sized>(view: &V, body: &[u32], w: &mut ValueSet, budget: &mut u64) {
    loop {
        let mut grew = false;
        for &x in body {
            *budget = budget.saturating_sub(1);
            let pc = Pc(x);
            if !view.defs(pc).intersects(w) {
                continue;
            }
            grew |= w.union_with(&view.uses(pc));
            if let Some(g) = view.guard(pc) {
                grew |= w.preds.insert(g.pred);
            }
        }
        if !grew {
            return;
        }
        if *budget == 0 {
            *w = ValueSet::ALL;
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::test_view::{pred, reg, TestKernel, T};

    fn load(d: u8, addr: u8) -> T {
        T::op().def(d).use_r(addr).fx(Effects::MEMORY_READ)
    }

    #[test]
    fn a_loop_without_memory_reads_is_no_spin_loop() {
        // 0: r1 = r1 + 1; 1: p0 = r1 < 9; 2: @p0 bra 0; 3: exit
        let k = TestKernel::new([T::op().def(1).use_r(1), T::op().def_p(0).use_r(1), T::bra(0).guard(0), T::exit()]);
        assert!(spin_loops(&k).is_empty());
    }

    #[test]
    fn a_polling_loop_watches_what_ends_it() {
        // 0: r7 = r7 + 1 (attempts); 1: r3 = ld [r0]; 2: p0 = r3 != 0;
        // 3: @p0 bra 0; 4: exit
        let k = TestKernel::new([
            T::op().def(7).use_r(7),
            load(3, 0),
            T::op().def_p(0).use_r(3),
            T::bra(0).guard(0),
            T::exit(),
        ]);
        let s = spin_loops(&k);
        assert_eq!(s.branches(), [Pc(3)]);
        let w = s.watch(Pc(3)).unwrap();
        assert_eq!(w.regs().iter().collect::<Vec<_>>(), [reg(0), reg(3)]);
        assert_eq!(w.preds().iter().collect::<Vec<_>>(), [pred(0)]);
        assert_eq!(s.body(Pc(3)).map(<[Pc]>::len), Some(4));
        assert_eq!(s.watch(Pc(2)), None);
        assert_eq!(s.as_slice().len(), 5);
    }

    #[test]
    fn a_counted_loop_that_reads_memory_is_no_spin_loop() {
        // 0: r2 = ld [r0]; 1: r4 = r4 + 1; 2: p0 = r4 < r3; 3: @p0 bra 0; 4: exit
        let k = TestKernel::new([
            load(2, 0),
            T::op().def(4).use_r(4),
            T::op().def_p(0).use_r(4).use_r(3),
            T::bra(0).guard(0),
            T::exit(),
        ]);
        assert!(spin_loops(&k).is_empty());
    }

    /// The branches of `k` that close spin loops, as PCs.
    fn spins(k: &TestKernel) -> Vec<u32> {
        spin_loops(k).branches().iter().map(|pc| pc.0).collect()
    }

    /// `r<d> = f(r<a>)`.
    fn mov(d: u8, a: u8) -> T {
        T::op().def(d).use_r(a)
    }

    /// `p<d> = f(r<a>)`.
    fn cmp(d: u8, a: u8) -> T {
        T::op().def_p(d).use_r(a)
    }

    #[test]
    fn a_counter_that_reuses_a_loads_register_is_no_spin() {
        // 0: r5 = ld [r0]; 1: r6 += r5; 2: r5 = r1 + 1; 3: r1 = r5;
        // 4: p0 = r5 < n; 5: @p0 bra 0. In order, r5 is the counter at 4.
        let body = |last: T| {
            TestKernel::new([load(5, 0), mov(6, 6).use_r(5), last, mov(1, 5), cmp(0, 5), T::bra(0).guard(0), T::exit()])
        };
        assert!(spins(&body(mov(5, 1))).is_empty());
        // Under a guard the load's value may survive to the test.
        assert_eq!(spins(&body(mov(5, 1).guard(3))), [5]);
        // And a counter that is computed from the loaded value polls.
        assert_eq!(spins(&body(mov(5, 5))), [5]);
    }

    #[test]
    fn a_predicate_reused_by_the_exit_test_is_no_spin() {
        // 0: r5 = ld [r0]; 1: p0 = r5; 2: @p0 r6 += 1; 3: r3 += 1;
        // 4: p0 = r3 < n; 5: @p0 bra 0.
        let body = |test: T| {
            TestKernel::new([load(5, 0), cmp(0, 5), mov(6, 6).guard(0), mov(3, 3), test, T::bra(0).guard(0), T::exit()])
        };
        assert!(spins(&body(cmp(0, 3))).is_empty());
        // A guarded test keeps the old predicate where its guard is false,
        // and one that tests r6 depends on the load through r6's guard.
        assert_eq!(spins(&body(cmp(0, 3).guard(4))), [5]);
        assert_eq!(spins(&body(cmp(0, 6))), [5]);
    }

    #[test]
    fn a_load_on_one_path_and_a_count_on_the_other_spin() {
        // 0: @p1 bra 3; 1: r5 = ld [r0]; 2: bra 4; 3: r5 = r1 + 1;
        // 4: p0 = r5; 5: @p0 bra 0; 6: exit. At 4 the paths meet.
        let k = |join: T| {
            TestKernel::new([
                T::bra(3).guard(1),
                load(5, 0),
                T::bra(4),
                mov(5, 1),
                join,
                cmp(0, 5),
                T::bra(0).guard(0),
                T::exit(),
            ])
        };
        assert_eq!(spins(&k(mov(7, 7))), [6]);
        // A count after the paths meet replaces both.
        assert!(spins(&k(mov(5, 1))).is_empty());
    }

    #[test]
    fn a_branch_inside_the_body_counts() {
        // The exit counts r3, but a branch on a loaded value decides
        // whether r3 counts: 0: r5 = ld; 1: p1 = r5; 2: @p1 bra 4;
        // 3: r3 += 1; 4: p0 = r3; 5: @p0 bra 0.
        let k = TestKernel::new([
            load(5, 0),
            cmp(1, 5),
            T::bra(4).guard(1),
            mov(3, 3),
            cmp(0, 3),
            T::bra(0).guard(0),
            T::exit(),
        ]);
        assert_eq!(spins(&k), [5]);
    }

    #[test]
    fn nested_loops_are_told_apart() {
        // 0: r4 = 0; 1: r5 = ld; 2: r5 = r4 + 1; 3: r4 = r5; 4: p0 = r5;
        // 5: @p0 bra 1; 6: r1 += 1; 7: p1 = r1; 8: @p1 bra 0; 9: exit
        let k = |inner: T, outer: T| {
            TestKernel::new([
                T::op().def(4),
                load(5, 0),
                inner,
                mov(4, 5),
                cmp(0, 5),
                T::bra(1).guard(0),
                mov(1, 1),
                outer,
                T::bra(0).guard(1),
                T::exit(),
            ])
        };
        assert!(spins(&k(mov(5, 4), cmp(1, 1))).is_empty());
        // An inner loop that polls makes the outer one wait too.
        assert_eq!(spins(&k(mov(7, 4), cmp(1, 1))), [5, 8]);
        // An outer exit that tests the inner loop's last load polls alone.
        let last = TestKernel::new([
            T::op().def(4),
            load(5, 0),
            mov(4, 4),
            cmp(0, 4),
            T::bra(1).guard(0),
            cmp(1, 5),
            T::bra(0).guard(1),
            T::exit(),
        ]);
        assert_eq!(spins(&last), [6]);
    }

    #[test]
    fn jumps_back_to_one_target_close_one_loop() {
        // 0: r1 += 1; 1: p1 = r1; 2: @p1 bra 5; 3: r6 = ld; 4: bra 0;
        // 5: p2 = r6; 6: @p2 bra 8; 7: bra 0; 8: exit. One path loads the
        // flag, the other tests it: neither alone polls, together they do.
        let k = |flag: T| {
            TestKernel::new([
                mov(1, 1),
                cmp(1, 1),
                T::bra(5).guard(1),
                flag,
                T::bra(0),
                cmp(2, 6),
                T::bra(8).guard(2),
                T::bra(0),
                T::exit(),
            ])
        };
        let s = spin_loops(&k(load(6, 0)));
        assert_eq!(s.branches(), [Pc(4), Pc(7)]);
        assert_eq!(s.body(Pc(4)), s.body(Pc(7)));
        assert_eq!(s.watch(Pc(4)), s.watch(Pc(7)));
        assert_eq!(s.polling_exits(&k(load(6, 0)), Pc(4)), [Pc(6)]);
        assert!(spins(&k(mov(6, 6))).is_empty());
    }

    #[test]
    fn with_the_budget_spent_a_loop_polls() {
        let k = TestKernel::new([load(5, 0), mov(5, 1), cmp(0, 5), T::bra(0).guard(0), T::exit()]);
        assert!(spins(&k).is_empty());
        assert!(polls(&k, &[0, 1, 2, 3], &mut 1));
        assert!(!polls(&k, &[0, 1, 2, 3], &mut 100));
    }

    /// Walks random kernels with random branch outcomes and records, for
    /// every value, when the oldest and the latest memory read it derives
    /// from happened. Whenever a thread comes back to a PC with nothing
    /// lower in between, it went round a loop; if it tested a value read
    /// since it entered that loop, the branch back must close a spin loop.
    /// Nothing here uses the analysis's data flow, so a loop that polls and
    /// is taken for a counted one (whose waiting lanes would never be
    /// released) fails.
    #[test]
    fn no_walk_polls_in_a_loop_taken_for_a_counted_one() {
        const REGS: u64 = 4;
        const PREDS: u64 = 3;
        let mut x = 0x2545_F491_4F6C_DD1D_u64;
        let mut rnd = move |n: u64| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 20) % n
        };
        let small = |v: u64| u8::try_from(v).unwrap();
        let (mut polled, mut counted) = (0u32, 0u32);
        for seed in 0..20_000 {
            let n = 4 + rnd(10);
            let mut ops = Vec::new();
            for _ in 0..n {
                let (d, a, b) = (small(rnd(REGS)), small(rnd(REGS)), small(rnd(REGS)));
                let op = match rnd(10) {
                    0 | 1 => load(d, a),
                    2..=4 => mov(d, a).use_r(b),
                    5 | 6 => cmp(small(rnd(PREDS)), a),
                    _ => T::bra(u32::try_from(rnd(n)).unwrap()),
                };
                ops.push(if rnd(5) < 3 { op.guard(small(rnd(PREDS))) } else { op });
            }
            ops.push(T::exit());
            let k = TestKernel::new(ops);
            let s = spin_loops(&k);
            let backward = |pc: Pc| matches!(k.flow(pc), Flow::Branch { target } if target <= pc);
            counted +=
                u32::try_from((0..k.len()).filter(|&i| backward(Pc(to_u32(i)))).count() - s.branches().len()).unwrap();
            // Per value, the times of the reads it derives from.
            let mut from: Vec<Vec<usize>> = vec![Vec::new(); 256 + 64];
            let ids = |v: &ValueSet| -> Vec<usize> {
                v.regs
                    .iter()
                    .map(|r| usize::from(r.get()))
                    .chain(v.preds.iter().map(|p| 256 + usize::from(p.get())))
                    .collect()
            };
            // The PCs executed, and per step the reads its guard derives from.
            let (mut trace, mut tested): (Vec<Pc>, Vec<Vec<usize>>) = (Vec::new(), Vec::new());
            let mut pc = Pc(0);
            while trace.len() < 120 && pc.index() < k.len() {
                let now = trace.len();
                let guard: Vec<usize> =
                    k.guard(pc).map_or(Vec::new(), |g| from[256 + usize::from(g.pred.get())].clone());
                let taken = !k.is_guarded(pc) || rnd(2) == 0;
                trace.push(pc);
                let branches = matches!(k.flow(pc), Flow::Branch { .. } | Flow::Exit);
                tested.push(if branches { guard.clone() } else { Vec::new() });
                let mut value = guard.clone();
                for u in ids(&k.uses(pc)) {
                    value.extend(&from[u]);
                }
                if k.effects(pc).contains(Effects::MEMORY_READ) {
                    value.push(now);
                }
                for d in ids(&k.defs(pc)) {
                    if taken {
                        from[d].clone_from(&value);
                    } else {
                        // Not written, but that depends on the guard.
                        from[d].extend(&guard);
                    }
                    from[d].sort_unstable();
                    from[d].dedup();
                }
                let next = match k.flow(pc) {
                    Flow::Branch { target } if taken => target,
                    Flow::Exit if taken => break,
                    _ => pc.next().unwrap(),
                };
                if next <= pc {
                    // Where this activation of the loop of target `next`
                    // began: the first visit since a lower PC ran.
                    let low = trace.iter().rposition(|&q| q < next).map_or(0, |i| i + 1);
                    let start = low + trace[low..].iter().position(|&q| q == next).unwrap_or(trace.len() - low);
                    let polls = tested[start.min(tested.len())..].iter().flatten().any(|&r| r >= start);
                    if polls {
                        polled += 1;
                        assert!(s.watch(pc).is_some(), "seed {seed}: the walk {trace:?} polls at {pc:?} of {k:?}");
                    }
                }
                pc = next;
            }
        }
        // Both kinds occur, so the check is not empty.
        assert!(polled > 2_000 && counted > 5_000, "{polled} polls, {counted} counted loops");
    }
}
