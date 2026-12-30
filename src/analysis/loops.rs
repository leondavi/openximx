// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Loop nesting forest and weak topological order of the CFG (spec section
//! 10.3, rule R10.6).
//!
//! A *weak topological order* (WTO) is a well-parenthesised permutation of
//! the nodes, for example `0 (1 2 (3 4) 5) 6`, in which every parenthesised
//! *component* starts with its *head*, and every edge `u -> v` either goes
//! forward (`v` after `u`) or goes to the head of a component that contains
//! `u` (a back edge). The components are the loops; their nesting is the
//! loop nesting forest. R10.6 uses them to count a thread's iterations of
//! each enclosing loop, and a dynamic instance of a collective is identified
//! by its PC and those counts (R11.1; DESIGN.md section 4.3).
//!
//! **Algorithm.** Bourdoncle's hierarchical decomposition: the strongly
//! connected components of the CFG, in topological order, are the top
//! level; each non-trivial component (more than one node, or a self-loop)
//! becomes a loop whose head is the component's first node in depth-first
//! order, and the component minus its head is decomposed again, the same
//! way. The result is a WTO (Bourdoncle 1993). It handles irreducible
//! loops: a loop with several entries has one head, the entry the search
//! met first. Each level runs Tarjan's SCC
//! algorithm iteratively, so deep nesting or long kernels cannot overflow
//! the stack. Complexity: O(d (n + e)) time for loop depth d, n
//! instructions and e edges; O(n) memory.
//!
//! The searches start at the entry, then at any instruction not yet
//! visited in PC order, so unreachable code also gets a WTO position; the
//! order stays topological over every edge, so unreachable code that flows
//! into reachable code comes before it. The virtual exit is not part of
//! the order. Searches visit successors in R10.1 order (fall-through
//! first, then the target), as R10.6 (`{#cf-R10.6}`) requires, so the
//! result is the normative one and deterministic.
//!
//! References: F. Bourdoncle, "Efficient chaotic iteration strategies with
//! widenings", in *Formal Methods in Programming and Their Applications*,
//! LNCS 735, Springer, 1993, pp. 128-141, doi:10.1007/BFb0039704.
//! R. E. Tarjan, "Depth-First Search and Linear Graph Algorithms", *SIAM
//! Journal on Computing* 1(2), 1972, pp. 146-160, doi:10.1137/0201010.

use super::cfg::{to_u32, Cfg};
use crate::ids::Pc;
use std::fmt;

/// "No value" in the index arrays.
const NONE: u32 = u32::MAX;

/// The index of a loop in a [`LoopForest`]: loops are numbered in the WTO
/// order of their heads, so an outer loop has a smaller id than the loops
/// it contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LoopId(u32);

impl LoopId {
    /// The id as an index into [`LoopForest::loops`].
    #[inline]
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

impl fmt::Display for LoopId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "L{}", self.0)
    }
}

/// One loop: a component of the weak topological order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loop {
    header: Pc,
    parent: Option<LoopId>,
    depth: u32,
    start: u32,
    end: u32,
}

impl Loop {
    /// The loop's head (R10.6: the iteration count increases each time a
    /// thread executes it again).
    #[must_use]
    pub const fn header(&self) -> Pc {
        self.header
    }

    /// The innermost loop that contains this one, if any.
    #[must_use]
    pub const fn parent(&self) -> Option<LoopId> {
        self.parent
    }

    /// The number of loops that contain this one, itself included (1 for
    /// an outermost loop).
    #[must_use]
    pub const fn depth(&self) -> u32 {
        self.depth
    }

    /// The loop's WTO positions: its head at `start`, its body up to
    /// `end` (exclusive). Components are contiguous in a WTO.
    #[must_use]
    pub const fn wto_range(&self) -> std::ops::Range<u32> {
        self.start..self.end
    }
}

/// The loop nesting forest and weak topological order of a [`Cfg`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoopForest {
    /// The PCs in WTO order.
    order: Vec<Pc>,
    /// The WTO position of each PC.
    position: Vec<u32>,
    /// The innermost loop of each PC ([`NONE`] for none).
    innermost: Vec<u32>,
    /// The loops, in WTO order of their heads.
    loops: Vec<Loop>,
}

impl LoopForest {
    /// The loop nesting forest and WTO of `cfg`.
    #[must_use]
    pub fn new(cfg: &Cfg) -> LoopForest {
        Decomposer::new(cfg).run()
    }

    /// The number of loops.
    #[must_use]
    pub fn len(&self) -> usize {
        self.loops.len()
    }

    /// True if the CFG has no loop.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.loops.is_empty()
    }

    /// The loops, indexed by [`LoopId::index`].
    #[must_use]
    pub fn loops(&self) -> &[Loop] {
        &self.loops
    }

    /// The loop `id`.
    ///
    /// # Panics
    ///
    /// If `id` is not a loop of this forest (ids come only from it).
    #[must_use]
    pub fn get(&self, id: LoopId) -> &Loop {
        &self.loops[id.index()]
    }

    /// The PCs in weak topological order.
    #[must_use]
    pub fn wto(&self) -> &[Pc] {
        &self.order
    }

    /// The WTO position of `pc`; `None` if `pc` is out of range.
    #[must_use]
    pub fn wto_index(&self, pc: Pc) -> Option<u32> {
        self.position.get(pc.index()).copied()
    }

    /// The innermost loop containing `pc`, if any.
    #[must_use]
    pub fn innermost(&self, pc: Pc) -> Option<LoopId> {
        self.innermost.get(pc.index()).copied().filter(|&l| l != NONE).map(LoopId)
    }

    /// The loops containing `pc`, innermost first. Allocation-free.
    pub fn enclosing(&self, pc: Pc) -> impl Iterator<Item = LoopId> + '_ {
        std::iter::successors(self.innermost(pc), |&l| self.get(l).parent)
    }

    /// The number of loops containing `pc`.
    #[must_use]
    pub fn depth(&self, pc: Pc) -> u32 {
        self.innermost(pc).map_or(0, |l| self.get(l).depth)
    }

    /// True if `pc` is the head of a loop.
    #[must_use]
    pub fn is_header(&self, pc: Pc) -> bool {
        self.innermost(pc).is_some_and(|l| self.get(l).header == pc)
    }

    /// True if the edge `from -> to` is a back edge of the WTO: `to` is the
    /// head of a loop that contains `from`.
    #[must_use]
    pub fn is_back_edge(&self, from: Pc, to: Pc) -> bool {
        if !self.is_header(to) {
            return false;
        }
        match (self.innermost(to), self.wto_index(from)) {
            (Some(l), Some(at)) => self.get(l).wto_range().contains(&at),
            _ => false,
        }
    }
}

/// One element of a component's sequence during the decomposition.
#[derive(Clone, Copy, Debug)]
enum Elem {
    /// A node that is in no loop of this level.
    Node(u32),
    /// A nested loop, by its index in `Decomposer::comps`.
    Comp(u32),
}

/// A loop found by the decomposition: its head and its body's sequence.
#[derive(Debug)]
struct Comp {
    head: u32,
    body: Vec<Elem>,
}

/// The state of Bourdoncle's decomposition (an explicit work list instead
/// of recursion).
struct Decomposer<'a> {
    cfg: &'a Cfg,
    /// The task whose subgraph a node belongs to ([`NONE`]: none yet).
    scope: Vec<u32>,
    /// Tarjan's numbering, reset per task for the task's nodes.
    index: Vec<u32>,
    low: Vec<u32>,
    /// The position of a node on Tarjan's stack ([`NONE`]: not on it).
    stack_at: Vec<u32>,
    comps: Vec<Comp>,
}

impl<'a> Decomposer<'a> {
    fn new(cfg: &'a Cfg) -> Self {
        let n = cfg.len();
        Decomposer {
            cfg,
            scope: vec![NONE; n],
            index: vec![NONE; n],
            low: vec![0; n],
            stack_at: vec![NONE; n],
            comps: Vec::new(),
        }
    }

    fn run(mut self) -> LoopForest {
        let n = self.cfg.len();
        // The top level: every instruction, roots the entry then PC order.
        let all: Vec<u32> = (0..n).map(to_u32).collect();
        let top = self.decompose_level(&all, None, NONE);
        // Decompose every loop's body (head removed), outer loops first.
        let mut next = 0;
        while next < self.comps.len() {
            let head = self.comps[next].head;
            let members = std::mem::take(&mut self.comps[next].body);
            let members: Vec<u32> =
                members.iter().filter_map(|e| if let Elem::Node(v) = *e { Some(v) } else { None }).collect();
            let task = to_u32(next);
            let body = self.decompose_level(&members, Some(head), task);
            self.comps[next].body = body;
            next += 1;
        }
        self.flatten(&top, n)
    }

    /// Decomposes the subgraph induced by `members` (a loop body without
    /// its head, or every node) into its SCCs in topological order. New
    /// loops are appended to `comps` with their members as a flat list
    /// of nodes, to be decomposed later. `head`, when given, supplies the
    /// search roots: its successors in the subgraph, in R10.1 order.
    fn decompose_level(&mut self, members: &[u32], head: Option<u32>, task: u32) -> Vec<Elem> {
        let task = if head.is_none() { NONE - 1 } else { task };
        for &v in members {
            self.scope[v as usize] = task;
            self.index[v as usize] = NONE;
            self.stack_at[v as usize] = NONE;
        }
        let mut counter = 0u32;
        let mut stack: Vec<u32> = Vec::new();
        let mut call: Vec<(u32, usize)> = Vec::new();
        let mut sccs_rev: Vec<Elem> = Vec::new();
        let roots: Vec<u32> = match head {
            Some(h) => self.cfg.succ_of(h).iter().copied().chain(members.iter().copied()).collect(),
            None => members.to_vec(),
        };
        for root in roots {
            if self.scope.get(root as usize) != Some(&task) || self.index[root as usize] != NONE {
                continue;
            }
            self.visit(root, task, &mut counter, &mut stack, &mut call, &mut sccs_rev);
        }
        sccs_rev.reverse();
        sccs_rev
    }

    /// Tarjan's algorithm from `root`, iteratively; finished SCCs are
    /// pushed to `out` in reverse topological order.
    fn visit(
        &mut self,
        root: u32,
        task: u32,
        counter: &mut u32,
        stack: &mut Vec<u32>,
        call: &mut Vec<(u32, usize)>,
        out: &mut Vec<Elem>,
    ) {
        let open = |d: &mut Self, v: u32, counter: &mut u32, stack: &mut Vec<u32>| {
            d.index[v as usize] = *counter;
            d.low[v as usize] = *counter;
            *counter += 1;
            d.stack_at[v as usize] = to_u32(stack.len());
            stack.push(v);
        };
        open(self, root, counter, stack);
        call.push((root, 0));
        while let Some(&mut (v, ref mut i)) = call.last_mut() {
            let succ = self.cfg.succ_of(v);
            if let Some(&w) = succ.get(*i) {
                *i += 1;
                if self.scope.get(w as usize) != Some(&task) {
                    continue; // the virtual exit, a removed head, or outside
                }
                if self.index[w as usize] == NONE {
                    open(self, w, counter, stack);
                    call.push((w, 0));
                } else if self.stack_at[w as usize] != NONE {
                    self.low[v as usize] = self.low[v as usize].min(self.index[w as usize]);
                }
                continue;
            }
            call.pop();
            if let Some(&(parent, _)) = call.last() {
                self.low[parent as usize] = self.low[parent as usize].min(self.low[v as usize]);
            }
            if self.low[v as usize] != self.index[v as usize] {
                continue;
            }
            // v is the root of an SCC: the first node of it the search met.
            let at = self.stack_at[v as usize] as usize;
            let self_loop = self.cfg.succ_of(v).contains(&v);
            if stack.len() - at == 1 && !self_loop {
                out.push(Elem::Node(v));
            } else {
                let body = stack[at + 1..].iter().map(|&x| Elem::Node(x)).collect();
                out.push(Elem::Comp(to_u32(self.comps.len())));
                self.comps.push(Comp { head: v, body });
            }
            for &x in &stack[at..] {
                self.stack_at[x as usize] = NONE;
            }
            stack.truncate(at);
        }
    }

    /// Lays out the nested sequences as one WTO and numbers the loops in
    /// the order of their heads.
    fn flatten(self, top: &[Elem], n: usize) -> LoopForest {
        let mut forest = LoopForest {
            order: Vec::with_capacity(n),
            position: vec![0; n],
            innermost: vec![NONE; n],
            loops: Vec::new(),
        };
        // comp index -> loop id, assigned when the head is placed.
        let mut work: Vec<(&[Elem], usize, u32)> = vec![(top, 0, NONE)];
        let mut open_loops: Vec<u32> = Vec::new();
        while let Some(&mut (seq, ref mut i, loop_id)) = work.last_mut() {
            let Some(&elem) = seq.get(*i) else {
                if loop_id != NONE {
                    let end = to_u32(forest.order.len());
                    forest.loops[loop_id as usize].end = end;
                    open_loops.pop();
                }
                work.pop();
                continue;
            };
            *i += 1;
            let at = to_u32(forest.order.len());
            let inner = open_loops.last().copied().unwrap_or(NONE);
            match elem {
                Elem::Node(v) => {
                    forest.order.push(Pc(v));
                    forest.position[v as usize] = at;
                    forest.innermost[v as usize] = inner;
                }
                Elem::Comp(c) => {
                    let comp = &self.comps[c as usize];
                    let id = to_u32(forest.loops.len());
                    let parent = (inner != NONE).then_some(LoopId(inner));
                    let depth = parent.map_or(1, |p| forest.loops[p.index()].depth + 1);
                    forest.loops.push(Loop { header: Pc(comp.head), parent, depth, start: at, end: at });
                    forest.order.push(Pc(comp.head));
                    forest.position[comp.head as usize] = at;
                    forest.innermost[comp.head as usize] = id;
                    open_loops.push(id);
                    work.push((&comp.body, 0, id));
                }
            }
        }
        forest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::test_view::{TestKernel, T};

    fn forest(instrs: Vec<T>) -> LoopForest {
        LoopForest::new(&Cfg::new(&TestKernel::new(instrs)))
    }

    fn pcs(v: &[u32]) -> Vec<Pc> {
        v.iter().map(|&p| Pc(p)).collect()
    }

    #[test]
    fn straight_line_code_has_no_loop() {
        let f = forest(vec![T::op(), T::op(), T::exit()]);
        assert!(f.is_empty());
        assert_eq!(f.wto(), pcs(&[0, 1, 2]));
        assert_eq!(f.depth(Pc(1)), 0);
    }

    #[test]
    fn self_loop_is_a_loop() {
        // 0: op; 1: @p0 bra 1; 2: exit
        let f = forest(vec![T::op(), T::bra(1).guard(0), T::exit()]);
        assert_eq!(f.len(), 1);
        assert_eq!(f.loops()[0].header(), Pc(1));
        assert_eq!(f.loops()[0].wto_range(), 1..2);
        assert!(f.is_back_edge(Pc(1), Pc(1)));
        assert_eq!(f.innermost(Pc(2)), None);
    }

    #[test]
    fn nested_loops() {
        // 0: op; 1: op (outer head); 2: op (inner head); 3: @p0 bra 2;
        // 4: @p1 bra 1; 5: exit
        let f = forest(vec![T::op(), T::op(), T::op(), T::bra(2).guard(0), T::bra(1).guard(1), T::exit()]);
        assert_eq!(f.wto(), pcs(&[0, 1, 2, 3, 4, 5]));
        assert_eq!(f.len(), 2);
        let (outer, inner) = (LoopId(0), LoopId(1));
        assert_eq!(f.get(outer).header(), Pc(1));
        assert_eq!(f.get(inner).header(), Pc(2));
        assert_eq!(f.get(inner).parent(), Some(outer));
        assert_eq!(f.get(outer).wto_range(), 1..5);
        assert_eq!(f.get(inner).wto_range(), 2..4);
        assert_eq!(f.enclosing(Pc(3)).collect::<Vec<_>>(), [inner, outer]);
        assert_eq!(f.depth(Pc(3)), 2);
        assert_eq!(f.depth(Pc(4)), 1);
        assert!(f.is_back_edge(Pc(3), Pc(2)));
        assert!(f.is_back_edge(Pc(4), Pc(1)));
        assert!(!f.is_back_edge(Pc(1), Pc(2)));
        assert!(f.is_header(Pc(1)) && !f.is_header(Pc(3)));
    }

    #[test]
    fn loop_with_two_exits() {
        // 0: op (head); 1: @p0 bra 4 (exit A); 2: @p1 bra 5 (exit B);
        // 3: bra 0; 4: op; 5: exit
        let f = forest(vec![T::op(), T::bra(4).guard(0), T::bra(5).guard(1), T::bra(0), T::op(), T::exit()]);
        assert_eq!(f.len(), 1);
        let l = f.get(LoopId(0));
        assert_eq!(l.header(), Pc(0));
        for pc in 0..4 {
            assert_eq!(f.innermost(Pc(pc)), Some(LoopId(0)), "pc {pc}");
        }
        assert_eq!(f.innermost(Pc(4)), None);
        assert_eq!(f.innermost(Pc(5)), None);
        assert!(f.is_back_edge(Pc(3), Pc(0)));
    }

    #[test]
    fn irreducible_loop_gets_one_head() {
        // 0: @p0 bra 2; 1: op (entry A); 2: op (entry B); 3: @p1 bra 1; 4: exit
        // The cycle 1 -> 2 -> 3 -> 1 is entered at 1 and at 2. The search
        // takes the fall-through first (R10.6), so it meets 1 first: 1 is
        // the head, and a lane entering at 2 starts at iteration 0 there.
        let f = forest(vec![T::bra(2).guard(0), T::op(), T::op(), T::bra(1).guard(1), T::exit()]);
        assert_eq!(f.len(), 1);
        let l = f.get(LoopId(0));
        assert_eq!(l.header(), Pc(1));
        assert_eq!(f.wto(), pcs(&[0, 1, 2, 3, 4]));
        assert!(f.is_back_edge(Pc(3), Pc(1)));
        assert!(!f.is_back_edge(Pc(0), Pc(2)), "0 -> 2 enters the loop forward");
        assert_eq!(f.innermost(Pc(2)), Some(LoopId(0)));
    }

    #[test]
    fn unreachable_code_keeps_the_order_topological() {
        // 0: bra 2; 1: op (unreachable, flows into 2); 2: exit. The WTO
        // property holds for every edge, so 1 comes before 2.
        let f = forest(vec![T::bra(2), T::op(), T::exit()]);
        assert_eq!(f.wto(), pcs(&[1, 0, 2]));
        assert_eq!(f.wto_index(Pc(1)), Some(0));
    }
}
