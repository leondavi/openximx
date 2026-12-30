// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The instruction-level CFG with the exit rules E1 and E2 and the virtual
//! exit node, as a compact adjacency (spec section 10.1, rule R10.1).
//!
//! [`Cfg::new`] asks the view for every instruction's successors once
//! ([`super::CfgView::successors`], which implements R10.1) and stores the
//! edges in compressed sparse rows, forwards and backwards. Every other
//! analysis walks these slices, so no query allocates.
//!
//! Nodes are numbered `0..=len`: node `i < len` is the instruction at
//! `Pc(i)`, node `len` the virtual exit. The entry is node 0. A guarded
//! `bra` to the next instruction has one edge, not two.
//!
//! Complexity: O(n) time and memory for n instructions (every node has at
//! most two successors).

use super::{CfgView, Flow, Node};
use crate::ids::Pc;

/// The most instructions a [`Cfg`] accepts, 2^30: far above the 2^24 of
/// spec V-20, and low enough that every node, edge and position count of
/// the analyses fits a `u32` (at most two edges per node).
pub const MAX_INSTRS: usize = 1 << 30;

/// `n` as a `u32`. Every count the analyses convert is bounded by
/// [`MAX_INSTRS`] times two, so the conversion is exact; it saturates
/// rather than panics should that ever not hold.
#[inline]
pub(crate) fn to_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The instruction-level CFG of one kernel (spec R10.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cfg {
    /// The number of instructions; node `len` is the virtual exit.
    len: u32,
    /// `succ[succ_at[v]..succ_at[v + 1]]` are the successors of node `v`.
    succ_at: Vec<u32>,
    succ: Vec<u32>,
    /// `pred[pred_at[v]..pred_at[v + 1]]` are the predecessors of node `v`,
    /// in ascending order.
    pred_at: Vec<u32>,
    pred: Vec<u32>,
    /// The exit edges that the exit rules drop, `(from, to)` in ascending
    /// `from` order: `(i, len)` for a guarded `exit` at `i` (E2), and
    /// `(b, t)` for a guarded `bra` at `b` to the unguarded `exit` at `t`
    /// (E1). Post-dominance restores some of them (spec R10.2a).
    dropped: Vec<(u32, u32)>,
}

impl Cfg {
    /// The CFG of `view`.
    ///
    /// # Panics
    ///
    /// If the view has more than [`MAX_INSTRS`] instructions. The text and
    /// binary front ends limit a kernel to 2^24 instructions (spec V-20),
    /// so such a view is not a kernel.
    #[must_use]
    pub fn new<V: CfgView + ?Sized>(view: &V) -> Cfg {
        assert!(view.len() <= MAX_INSTRS, "a CFG has at most 2^30 instructions; spec V-20 allows 2^24");
        let len = to_u32(view.len());
        let nodes = len as usize + 1;
        let mut succ_at = Vec::with_capacity(nodes + 1);
        let mut succ = Vec::with_capacity(nodes * 2);
        let mut dropped = Vec::new();
        succ_at.push(0);
        for pc in 0..len {
            if let Some(to) = dropped_exit_edge(view, Pc(pc)) {
                dropped.push((pc, Self::index_of(to, len)));
            }
            let mut last = None;
            for s in view.successors(Pc(pc)) {
                let ix = Self::index_of(s, len);
                if last != Some(ix) {
                    succ.push(ix);
                    last = Some(ix);
                }
            }
            succ_at.push(to_u32(succ.len()));
        }
        succ_at.push(to_u32(succ.len())); // the virtual exit has no successor
        let (pred_at, pred) = Self::transpose(&succ_at, &succ, nodes);
        Cfg { len, succ_at, succ, pred_at, pred, dropped }
    }

    /// The exit edges the exit rules E1 and E2 drop, `(from, to)` as node
    /// indices, in ascending `from` order.
    pub(crate) fn dropped_exit_edges(&self) -> &[(u32, u32)] {
        &self.dropped
    }

    /// This CFG with the edges `extra` added (each `(from, to)`, a dropped
    /// exit edge, so `from` has one successor here and two after): the
    /// graph G2 of spec R10.2a. O(n).
    pub(crate) fn with_edges(&self, extra: &[(u32, u32)]) -> Cfg {
        let nodes = self.node_count();
        let mut succ_at = Vec::with_capacity(nodes + 1);
        let mut succ = Vec::with_capacity(self.succ.len() + extra.len());
        succ_at.push(0);
        let mut more = extra.iter().peekable();
        for v in 0..to_u32(nodes) {
            succ.extend_from_slice(self.succ_of(v));
            while let Some(&&(from, to)) = more.peek() {
                if from != v {
                    break;
                }
                if !self.succ_of(v).contains(&to) {
                    succ.push(to);
                }
                more.next();
            }
            succ_at.push(to_u32(succ.len()));
        }
        let (pred_at, pred) = Self::transpose(&succ_at, &succ, nodes);
        Cfg { len: self.len, succ_at, succ, pred_at, pred, dropped: Vec::new() }
    }

    /// The number of instructions (the virtual exit not counted).
    #[inline]
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// True if the kernel has no instruction.
    #[inline]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The successors of `node`, in the order of R10.1 (fall-through
    /// first, then the branch target).
    pub fn successors(&self, node: Node) -> impl Iterator<Item = Node> + '_ {
        self.succ_of(self.ix(node)).iter().map(|&s| self.node(s))
    }

    /// The predecessors of `node`, in ascending PC order.
    pub fn predecessors(&self, node: Node) -> impl Iterator<Item = Node> + '_ {
        self.pred_of(self.ix(node)).iter().map(|&p| self.node(p))
    }

    /// The PCs of the instructions, in order.
    pub fn pcs(&self) -> impl Iterator<Item = Pc> + Clone {
        (0..self.len).map(Pc)
    }

    /// The node index of the virtual exit (`len`).
    #[inline]
    pub(crate) const fn exit_ix(&self) -> u32 {
        self.len
    }

    /// The number of nodes, the virtual exit included.
    #[inline]
    pub(crate) const fn node_count(&self) -> usize {
        self.len as usize + 1
    }

    /// The successor indices of node index `v`.
    #[inline]
    pub(crate) fn succ_of(&self, v: u32) -> &[u32] {
        let v = v as usize;
        &self.succ[self.succ_at[v] as usize..self.succ_at[v + 1] as usize]
    }

    /// The predecessor indices of node index `v`.
    #[inline]
    pub(crate) fn pred_of(&self, v: u32) -> &[u32] {
        let v = v as usize;
        &self.pred[self.pred_at[v] as usize..self.pred_at[v + 1] as usize]
    }

    /// The node of index `v`.
    #[inline]
    pub(crate) const fn node(&self, v: u32) -> Node {
        if v >= self.len {
            Node::Exit
        } else {
            Node::Instr(Pc(v))
        }
    }

    /// The index of `node`; a PC at or past `len` is the virtual exit.
    #[inline]
    pub(crate) const fn ix(&self, node: Node) -> u32 {
        Self::index_of(node, self.len)
    }

    /// The reverse postorder of the nodes reachable from the entry, by an
    /// iterative depth-first search that visits successors in R10.1 order.
    /// The virtual exit is included when reachable.
    pub(crate) fn reverse_postorder(&self) -> Vec<u32> {
        let mut order = Vec::with_capacity(self.node_count());
        if self.is_empty() {
            return order;
        }
        let mut seen = vec![false; self.node_count()];
        let mut stack: Vec<(u32, usize)> = vec![(0, 0)];
        seen[0] = true;
        while let Some(top) = stack.last_mut() {
            let (v, i) = *top;
            if let Some(&s) = self.succ_of(v).get(i) {
                top.1 += 1;
                if !seen[s as usize] {
                    seen[s as usize] = true;
                    stack.push((s, 0));
                }
            } else {
                order.push(v);
                stack.pop();
            }
        }
        order.reverse();
        order
    }

    const fn index_of(node: Node, len: u32) -> u32 {
        match node {
            Node::Instr(Pc(p)) if p < len => p,
            _ => len,
        }
    }

    /// The predecessor rows of the edge rows `succ_at`/`succ`.
    fn transpose(succ_at: &[u32], succ: &[u32], nodes: usize) -> (Vec<u32>, Vec<u32>) {
        let mut pred_at = vec![0u32; nodes + 1];
        for &s in succ {
            pred_at[s as usize + 1] += 1;
        }
        for v in 0..nodes {
            pred_at[v + 1] += pred_at[v];
        }
        let mut fill = pred_at.clone();
        let mut pred = vec![0u32; succ.len()];
        for v in 0..nodes {
            for &s in &succ[succ_at[v] as usize..succ_at[v + 1] as usize] {
                let at = &mut fill[s as usize];
                pred[*at as usize] = to_u32(v);
                *at += 1;
            }
        }
        (pred_at, pred)
    }
}

/// The edge that rule E1 or E2 of spec R10.1 drops at `pc`, if any: the
/// virtual exit for a guarded `exit`, the target for a guarded `bra` whose
/// target is an unguarded `exit`.
fn dropped_exit_edge<V: CfgView + ?Sized>(view: &V, pc: Pc) -> Option<Node> {
    if !view.is_guarded(pc) {
        return None;
    }
    match view.flow(pc) {
        Flow::Exit => Some(Node::Exit),
        Flow::Branch { target }
            if target.index() < view.len() && view.flow(target) == Flow::Exit && !view.is_guarded(target) =>
        {
            Some(Node::Instr(target))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::test_view::{TestKernel, T};

    #[test]
    fn adjacency_follows_r10_1_and_merges_duplicate_edges() {
        let k = TestKernel::new([
            T::bra(1).guard(0), // 0: guarded bra to the next: one edge
            T::bra(3).guard(0), // 1
            T::exit(),          // 2
            T::op(),            // 3: last, falls to the exit
        ]);
        let g = Cfg::new(&k);
        assert_eq!(g.len(), 4);
        let succ = |p: u32| g.successors(Node::Instr(Pc(p))).collect::<Vec<_>>();
        assert_eq!(succ(0), [Node::Instr(Pc(1))]);
        assert_eq!(succ(1), [Node::Instr(Pc(2)), Node::Instr(Pc(3))]);
        assert_eq!(succ(2), [Node::Exit]);
        assert_eq!(succ(3), [Node::Exit]);
        assert_eq!(g.successors(Node::Exit).count(), 0);
        assert_eq!(g.predecessors(Node::Exit).collect::<Vec<_>>(), [Node::Instr(Pc(2)), Node::Instr(Pc(3))]);
        assert_eq!(g.predecessors(Node::Instr(Pc(3))).collect::<Vec<_>>(), [Node::Instr(Pc(1))]);
        assert_eq!(g.reverse_postorder(), [0, 1, 3, 2, 4]);
    }

    #[test]
    fn empty_kernel() {
        let g = Cfg::new(&TestKernel::new([]));
        assert!(g.is_empty());
        assert_eq!(g.node_count(), 1);
        assert!(g.reverse_postorder().is_empty());
    }
}
