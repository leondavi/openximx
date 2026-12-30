// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Immediate post-dominators: the reconvergence point of each conditional
//! branch (spec section 10.2, rules R10.2 and R10.2a).
//!
//! A node `d` post-dominates `v` when every path from `v` to the virtual
//! exit passes through `d`; the immediate post-dominator is the closest
//! strict one. R10.2 makes the reconvergence point of a conditional branch
//! its immediate post-dominator in the CFG of R10.1 ([`super::cfg`]), or
//! *none* when that is the virtual exit. Reconvergence at the immediate
//! post-dominator is the scheme of W. W. L. Fung, I. Sham, G. Yuan,
//! T. M. Aamodt, "Dynamic Warp Formation and Scheduling for Efficient GPU
//! Control Flow", *MICRO-40*, 2007, pp. 407-420, doi:10.1109/MICRO.2007.30.
//!
//! Rules: R10.1 (`{#cf-R10.1}`), R10.2 (`{#cf-R10.2}`), R10.2a
//! (`{#cf-R10.2a}`), R10.3 (`{#cf-R10.3}`: "computed exactly as the rules
//! say", pinned by this module and its brute-force oracle). Paths that
//! never reach the virtual exit do not count.
//!
//! **Nodes that cannot reach the exit (R10.2a).** With the exit rules E1
//! and E2 a loop whose only ways out are early returns (a guarded `exit`,
//! or a guarded `bra` to an unguarded `exit`) has no edge to the virtual
//! exit, so post-dominance is vacuous for its nodes and [`PostDominators::ipdom`]
//! gives them none. For such a branch [`PostDominators::reconvergence`]
//! uses the graph G2: the CFG plus the dropped exit edge of every exit
//! site that cannot reach the virtual exit. That is plain IPDOM exactly
//! where the exit rules leave no post-dominator, so the lanes of a
//! data-divergent branch in the loop rejoin each iteration (simpipe
//! implements the same rule). A branch that reaches the exit in the CFG
//! keeps its answer there; a branch that reaches it in neither graph (a
//! loop with no way out) has none.
//!
//! **Algorithm.** Dominators of the reverse CFG rooted at the virtual exit,
//! by the simple version of Lengauer and Tarjan's algorithm (semidominators
//! with path compression, no balancing): O(e log n) time and O(n) memory
//! for n nodes and e edges. The depth-first search and the path
//! compression are iterative, so a kernel of 2^24 instructions cannot
//! overflow the stack; every buffer is allocated once.
//!
//! T. Lengauer, R. E. Tarjan, "A Fast Algorithm for Finding Dominators in
//! a Flowgraph", *ACM Transactions on Programming Languages and Systems*
//! 1(1), 1979, pp. 121-141, doi:10.1145/357062.357071.

use super::cfg::{to_u32, Cfg};
use super::{CfgView, Node};
use crate::ids::Pc;

/// "No node": not reached by the reverse depth-first search, or the root.
const NONE: u32 = u32::MAX;

/// The immediate post-dominator of every node of a [`Cfg`], and the
/// reconvergence point of every conditional branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostDominators {
    /// `ipdom[v]` for node index `v`; [`NONE`] for the virtual exit and for
    /// nodes that cannot reach it.
    ipdom: Vec<u32>,
    /// The immediate post-dominators in the graph G2 of R10.2a, when some
    /// exit edge is restored; read only for nodes that cannot reach the
    /// virtual exit in the CFG.
    restored: Option<Vec<u32>>,
    /// The number of instructions (node `len` is the virtual exit).
    len: u32,
}

impl PostDominators {
    /// The post-dominators of `cfg`, and in the graph G2 of spec R10.2a
    /// when the exit rules leave a node with no path to the virtual exit.
    #[must_use]
    pub fn new(cfg: &Cfg) -> PostDominators {
        let ipdom = lengauer_tarjan(cfg);
        let len = cfg.exit_ix();
        // R10.2a: restore the dropped exit edge of every exit site that
        // cannot reach the virtual exit.
        let restore: Vec<(u32, u32)> =
            cfg.dropped_exit_edges().iter().copied().filter(|&(from, _)| ipdom[from as usize] == NONE).collect();
        let restored = (!restore.is_empty()).then(|| lengauer_tarjan(&cfg.with_edges(&restore)));
        PostDominators { ipdom, restored, len }
    }

    /// The immediate post-dominator of the instruction at `pc`: an
    /// instruction or the virtual exit; `None` if `pc` cannot reach the
    /// virtual exit or is out of range.
    #[must_use]
    pub fn ipdom(&self, pc: Pc) -> Option<Node> {
        if pc.0 >= self.len {
            return None;
        }
        match self.ipdom[pc.index()] {
            NONE => None,
            d if d == self.len => Some(Node::Exit),
            d => Some(Node::Instr(Pc(d))),
        }
    }

    /// The reconvergence point of the conditional branch at `pc` (R10.2,
    /// R10.2a): its immediate post-dominator when that is an instruction;
    /// for a branch that cannot reach the virtual exit, its immediate
    /// post-dominator in the graph G2 of R10.2a. `None` for *none*: the
    /// virtual exit, or no path to it in either graph.
    ///
    /// For an instruction that is not a conditional branch this is
    /// computed the same way; [`CfgView::is_cond_branch`] tells the cases
    /// apart.
    #[must_use]
    pub fn reconvergence(&self, pc: Pc) -> Option<Pc> {
        if pc.0 >= self.len {
            return None;
        }
        let d = match (self.ipdom[pc.index()], &self.restored) {
            (NONE, Some(g2)) => g2[pc.index()],
            (d, _) => d,
        };
        (d < self.len).then_some(Pc(d))
    }

    /// True if `pc` has a path to the virtual exit.
    #[must_use]
    pub fn reaches_exit(&self, pc: Pc) -> bool {
        pc.0 < self.len && self.ipdom[pc.index()] != NONE
    }

    /// True if `v` has a path to the virtual exit in the graph that gives
    /// the reconvergence point of `b`: the CFG if `b` has one there, G2 of
    /// spec R10.2a if not. A lane at a `v` without one never comes to that
    /// point.
    pub(crate) fn leads_on(&self, b: Pc, v: Pc) -> bool {
        match (&self.restored, self.reaches_exit(b)) {
            (Some(g2), false) => g2[v.index()] != NONE,
            _ => self.reaches_exit(v),
        }
    }

    /// True if `d` post-dominates `v` (every node post-dominates itself;
    /// nothing post-dominates a node that cannot reach the exit). Walks the
    /// post-dominator tree: O(depth).
    #[must_use]
    pub fn post_dominates(&self, d: Node, v: Node) -> bool {
        let ix = |n: Node| match n {
            Node::Instr(Pc(p)) if p < self.len => p,
            _ => self.len,
        };
        let (d, mut x) = (ix(d), ix(v));
        if x != self.len && self.ipdom[x as usize] == NONE {
            return false;
        }
        loop {
            if x == d {
                return true;
            }
            if x == self.len {
                return false;
            }
            x = self.ipdom[x as usize];
        }
    }
}

/// The reconvergence point of every conditional branch of `view` (spec
/// R10.2, R10.2a); `None` for *none* and for every other instruction. This is the
/// per-PC vector that simpipe's `reconv` field holds, for the differential
/// test of DESIGN.md section 3.2 rule 3.
///
/// # Panics
///
/// As [`Cfg::new`].
#[must_use]
pub fn ipdom<V: CfgView + ?Sized>(view: &V) -> Vec<Option<Pc>> {
    let cfg = Cfg::new(view);
    let pd = PostDominators::new(&cfg);
    cfg.pcs().map(|pc| if view.is_cond_branch(pc) { pd.reconvergence(pc) } else { None }).collect()
}

/// Immediate dominators of the reverse of `cfg`, rooted at the virtual
/// exit: the immediate post-dominators of `cfg` (Lengauer-Tarjan, simple
/// version).
#[allow(
    clippy::many_single_char_names,
    reason = "the names n, v, w, u and i are the paper's, so the code can be checked against its figures"
)]
fn lengauer_tarjan(cfg: &Cfg) -> Vec<u32> {
    let n = cfg.node_count();
    let root = cfg.exit_ix();
    // Depth-first numbering of the reverse graph, whose successors are the
    // CFG's predecessors. `dfnum[v]` is 1-based; 0 means not reached.
    let mut dfnum = vec![0u32; n];
    let mut vertex = Vec::with_capacity(n); // vertex[i - 1] has dfnum i
    let mut parent = vec![NONE; n];
    let mut stack: Vec<(u32, usize)> = Vec::with_capacity(n);
    dfnum[root as usize] = 1;
    vertex.push(root);
    stack.push((root, 0));
    while let Some(top) = stack.last_mut() {
        let (v, i) = *top;
        if let Some(&w) = cfg.pred_of(v).get(i) {
            top.1 += 1;
            if dfnum[w as usize] == 0 {
                vertex.push(w);
                dfnum[w as usize] = to_u32(vertex.len());
                parent[w as usize] = v;
                stack.push((w, 0));
            }
        } else {
            stack.pop();
        }
    }

    // semi[v]: the dfnum of v's semidominator. `ancestor` and `label` are
    // the path-compressed forest of the paper.
    let mut semi = dfnum.clone();
    let mut label: Vec<u32> = (0..n).map(to_u32).collect();
    let mut ancestor = vec![NONE; n];
    let mut idom = vec![NONE; n];
    // Buckets as intrusive singly linked lists: a head per node, a next
    // link per node (a node is in at most one bucket).
    let mut bucket_head = vec![NONE; n];
    let mut bucket_next = vec![NONE; n];
    let mut path = Vec::new();

    for i in (1..vertex.len()).rev() {
        let w = vertex[i];
        let p = parent[w as usize];
        // The reverse graph's predecessors of w are its CFG successors.
        for &v in cfg.succ_of(w) {
            if dfnum[v as usize] != 0 {
                let u = eval(v, &mut ancestor, &mut label, &semi, &mut path);
                semi[w as usize] = semi[w as usize].min(semi[u as usize]);
            }
        }
        let s = vertex[semi[w as usize] as usize - 1];
        bucket_next[w as usize] = bucket_head[s as usize];
        bucket_head[s as usize] = w;
        ancestor[w as usize] = p; // link(p, w)
        let mut v = std::mem::replace(&mut bucket_head[p as usize], NONE);
        while v != NONE {
            let u = eval(v, &mut ancestor, &mut label, &semi, &mut path);
            idom[v as usize] = if semi[u as usize] < semi[v as usize] { u } else { p };
            v = bucket_next[v as usize];
        }
    }
    for &w in vertex.iter().skip(1) {
        if idom[w as usize] != vertex[semi[w as usize] as usize - 1] {
            idom[w as usize] = idom[idom[w as usize] as usize];
        }
    }
    idom
}

/// The node of least semidominator on the forest path from `v` up to its
/// root (excluded), compressing the path on the way, iteratively.
fn eval(v: u32, ancestor: &mut [u32], label: &mut [u32], semi: &[u32], path: &mut Vec<u32>) -> u32 {
    if ancestor[v as usize] == NONE {
        return v;
    }
    // The nodes whose ancestor is not a root, nearest first.
    path.clear();
    let mut x = v;
    while ancestor[ancestor[x as usize] as usize] != NONE {
        path.push(x);
        x = ancestor[x as usize];
    }
    // Compress from the top of the path down.
    for &x in path.iter().rev() {
        let a = ancestor[x as usize];
        if semi[label[a as usize] as usize] < semi[label[x as usize] as usize] {
            label[x as usize] = label[a as usize];
        }
        ancestor[x as usize] = ancestor[a as usize];
    }
    label[v as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::test_view::{TestKernel, T};

    fn pd(k: &TestKernel) -> PostDominators {
        PostDominators::new(&Cfg::new(k))
    }

    #[test]
    fn if_else_reconverges_at_the_join() {
        // 0: @p0 bra 3; 1: op; 2: bra 4; 3: op; 4: op (join); 5: exit
        let k = TestKernel::new([T::bra(3).guard(0), T::op(), T::bra(4), T::op(), T::op(), T::exit()]);
        let p = pd(&k);
        assert_eq!(p.reconvergence(Pc(0)), Some(Pc(4)));
        assert_eq!(p.ipdom(Pc(5)), Some(Node::Exit));
        assert!(p.post_dominates(Node::Instr(Pc(4)), Node::Instr(Pc(1))));
        assert!(!p.post_dominates(Node::Instr(Pc(3)), Node::Instr(Pc(0))));
        assert!(p.post_dominates(Node::Exit, Node::Instr(Pc(0))));
        assert_eq!(ipdom(&k), [Some(Pc(4)), None, None, None, None, None]);
    }

    #[test]
    fn exit_rules_shape_the_reconvergence_point() {
        // E1: 0: @p0 bra 4 (to an unguarded exit) has only its fall-through,
        // so it reconverges at 1. E2: 2: @p0 exit does not hide 1's join at 3.
        let k = TestKernel::new([T::bra(4).guard(0), T::bra(3).guard(1), T::exit().guard(0), T::op(), T::exit()]);
        let p = pd(&k);
        assert_eq!(p.reconvergence(Pc(0)), Some(Pc(1)));
        assert_eq!(p.reconvergence(Pc(1)), Some(Pc(3)));
    }

    #[test]
    fn a_loop_with_only_early_returns_reconverges_by_r10_2a() {
        // 0: @p0 bra 3 (to an exit: E1); 1: @p1 bra 0; 2: bra 0; 3: exit.
        // No node reaches the exit in the CFG, so no node has a
        // post-dominator; restoring 0 -> 3 (R10.2a) makes 0 the join of 1.
        let k = TestKernel::new([T::bra(3).guard(0), T::bra(0).guard(1), T::bra(0), T::exit()]);
        let p = pd(&k);
        assert!(!p.reaches_exit(Pc(1)));
        assert_eq!(p.ipdom(Pc(1)), None);
        assert!(!p.post_dominates(Node::Instr(Pc(2)), Node::Instr(Pc(1))));
        assert_eq!(p.reconvergence(Pc(1)), Some(Pc(0)));
        assert_eq!(p.reconvergence(Pc(0)), Some(Pc(3)));
        assert_eq!(ipdom(&k), [Some(Pc(3)), Some(Pc(0)), None, None]);
    }

    #[test]
    fn a_loop_with_no_way_out_has_no_reconvergence_point() {
        // 0: @p0 bra 2; 1: op; 2: bra 0: nothing reaches the exit in
        // either graph (there is no exit site to restore).
        let k = TestKernel::new([T::bra(2).guard(0), T::op(), T::bra(0)]);
        assert_eq!(pd(&k).reconvergence(Pc(0)), None);
    }

    /// The reconvergence point of each conditional branch of a kernel
    /// assembled from text.
    fn reconv_of(src: &str) -> Vec<(u32, Option<u32>)> {
        let m = crate::assemble(&crate::SourceFile::new("t.ximx", src), &crate::AsmOptions::default()).unwrap().module;
        let k = &m.kernels()[0];
        ipdom(k)
            .iter()
            .zip((0u32..).map(Pc))
            .filter(|&(_, pc)| k.is_cond_branch(pc))
            .map(|(r, pc)| (pc.0, r.map(|p| p.0)))
            .collect()
    }

    /// The loop's only way out is `@p0 exit` (E2) or `@p0 bra END` to an
    /// unguarded `exit` (E1): the data-divergent `@p1 bra A` reconverges
    /// at J (pc 10) every iteration (R10.2a), not never.
    #[test]
    fn a_divergent_branch_in_a_loop_left_only_by_an_early_exit_reconverges() {
        let body = "    and r3, r1, 1\n    cmp.eq.u32 p1, r3, 0\n    @p1 bra A\n    add r4, r4, 1\n    bra J\nA:\n    \
                    add r4, r4, 2\nJ:\n    add r2, r2, 1\n    bra L\n";
        let head = ".kernel v\n    mov r1, %lane\n    mov r2, 0\nL:\n    cmp.ge.u32 p0, r2, 4\n";
        let exit = format!("{head}    @p0 exit\n{body}");
        assert_eq!(reconv_of(&exit), [(6, Some(10))]);
        let bra_end = format!("{head}    @p0 bra END\n{body}END:\n    exit\n");
        // The exit branch itself is restored too: in G2 its paths meet at
        // END (pc 12), the `exit` every lane leaves by.
        assert_eq!(reconv_of(&bra_end), [(3, Some(12)), (6, Some(10))]);
    }

    /// A branch outside such a loop that leads into it keeps its answer in
    /// the CFG: its lanes leave by exiting, so it reconverges at pc 3.
    #[test]
    fn a_branch_into_an_exit_only_loop_keeps_its_cfg_answer() {
        let src =
            ".kernel v\n    mov r1, %lane\n    cmp.lt.u32 p2, r1, 4\n    @p2 bra LOOP\n    add r5, r5, 1\n    exit\n\
                   LOOP:\n    cmp.ge.u32 p0, r2, 4\n    @p0 exit\n    add r2, r2, 1\n    bra LOOP\n";
        assert_eq!(reconv_of(src), [(2, Some(3))]);
    }

    #[test]
    fn branch_whose_paths_meet_only_at_the_exit_has_none() {
        // 0: @p0 bra 2; 1: exit; 2: op (falls to the exit).
        let k = TestKernel::new([T::bra(2).guard(0), T::exit(), T::op()]);
        assert_eq!(pd(&k).ipdom(Pc(0)), Some(Node::Exit));
        assert_eq!(pd(&k).reconvergence(Pc(0)), None);
    }
}
