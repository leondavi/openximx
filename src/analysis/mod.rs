// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The normative static analyses of OpenXIMX, over an abstract view of a
//! kernel's control flow.
//!
//! Every analysis in this module (the CFG with its exit rules, immediate
//! post-dominators, the loop nesting forest and weak topological order,
//! divergence, spin loops, liveness) is written against the [`CfgView`]
//! trait, not against [`crate::ir::Kernel`]. That lets one implementation
//! serve `.ximx` modules from this crate and, through simpipe's adapter
//! (`ximx/cfg_view.rs`), `.simt` and OpenCL kernels that never pass through
//! the OpenXIMX IR (DESIGN.md section 3.2, rules 3 and 4).
//!
//! This file defines the trait, the successor rule of spec R10.1 that
//! every analysis shares, and [`Analysis`], the bundle of every result for
//! one kernel. The analyses themselves live in the submodules:
//!
//! | Module | Contents | Algorithm and complexity (n instructions, e edges, R registers) | Spec |
//! |---|---|---|---|
//! | `cfg` ([`Cfg`]) | instruction-level CFG, compact adjacency, virtual exit | O(n) | 10.1 |
//! | `reconv` ([`PostDominators`], [`ipdom`]) | immediate post-dominators, reconvergence points | Lengauer-Tarjan, O(e log n) | 10.2 |
//! | [`loops`] | loop nesting forest, weak topological order | Bourdoncle's recursive SCC decomposition, O(d (n + e)) for loop depth d | 10.3 |
//! | [`divergence`] | uniformity, divergent regions, divergent branches | forward data flow with sync dependence, O((n + e) R/64 (h + b k + b d)) | 11 |
//! | `spin` ([`SpinLoops`]) | memory-polling loop classification | closure, then forward data flow in the loops it leaves, O(l (n + e)) for l backward branches | 14 |
//! | [`liveness`] | backward register liveness | backward data flow, O((n + e) R/64 h) | 15 |
//! | [`report`] | the `analyze-1` JSON report | O(n + b n) | 17 |
//!
//! Supporting modules: [`sets`] (bit sets of registers, predicates and
//! PCs, the lattice elements) and [`facts`] (the per-instruction facts a
//! view reports and their normative classification table).
//!
//! # Example
//!
//! ```
//! use openximx::analysis::{Analysis, CfgView, Effects, Flow, Guard, ValueSet, ValueSource};
//! use openximx::ids::{Pc, PredId, RegId};
//!
//! /// `@p0 bra 2; add r1, r1, 1; nop; exit`.
//! struct K;
//! impl CfgView for K {
//!     fn len(&self) -> usize { 4 }
//!     fn flow(&self, pc: Pc) -> Flow {
//!         match pc.0 { 0 => Flow::Branch { target: Pc(2) }, 3 => Flow::Exit, _ => Flow::Next }
//!     }
//!     fn guard(&self, pc: Pc) -> Option<Guard> {
//!         (pc.0 == 0).then(|| Guard { pred: PredId::new(0).unwrap(), negated: false })
//!     }
//!     fn defs(&self, pc: Pc) -> ValueSet {
//!         let mut v = ValueSet::EMPTY;
//!         if pc.0 == 1 { v.regs.insert(RegId::new(1).unwrap()); }
//!         v
//!     }
//!     fn uses(&self, pc: Pc) -> ValueSet { self.defs(pc) }
//!     fn value_source(&self, _: Pc) -> ValueSource { ValueSource::Operands }
//!     fn effects(&self, _: Pc) -> Effects { Effects::NONE }
//! }
//!
//! let a = Analysis::new(&K);
//! assert_eq!(a.reconv().reconvergence(Pc(0)), Some(Pc(2)));
//! // Registers are undefined at thread start (spec R4.2), so varying;
//! // predicates start false, so `p0` and the branch are uniform.
//! assert!(a.divergence().is_uniform_branch(Pc(0)));
//! assert!(!a.divergence().is_uniform(Pc(1)));
//! ```

// `cfg`, `reconv` and `spin` are reached through the re-exports below.
// `loops`, `divergence`, `liveness` and `report` stay public modules
// because DESIGN.md section 3.4 names them in simpipe's import list;
// `facts` and `sets` hold the vocabulary of `CfgView`.
mod cfg;
pub mod divergence;
pub mod facts;
mod ir_view;
pub mod liveness;
pub mod loops;
mod reconv;
pub mod report;
pub mod sets;
mod spin;

#[cfg(test)]
pub(crate) mod test_view;

pub use cfg::{Cfg, MAX_INSTRS};
pub use divergence::Divergence;
pub use facts::{Effects, ValueSource};
pub use liveness::Liveness;
pub use loops::{Loop, LoopForest, LoopId};
pub use reconv::{ipdom, PostDominators};
pub use report::{Report, ReportSource};
pub use sets::{PcSet, PredSet, RegSet, ValueSet};
pub use spin::{spin_loops, SpinLoops, Watch, SPIN_BUDGET};

use crate::ids::Pc;

/// How an instruction transfers control, as far as the CFG needs to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Flow {
    /// Continues with the next instruction (every instruction that is not
    /// a branch or an exit).
    Next,
    /// A `bra` to `target`.
    Branch {
        /// The branch target.
        target: Pc,
    },
    /// An `exit`.
    Exit,
}

/// A guard `@p` or `@!p` on an instruction (spec section 6.3), defined by
/// the IR and re-exported here for implementors of [`CfgView`].
pub use crate::ir::Guard;

/// A node of the instruction-level CFG: an instruction or the virtual exit
/// node that every unguarded `exit` and the last instruction lead to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Node {
    /// The instruction at this PC.
    Instr(Pc),
    /// The virtual exit node (spec R10.1, R10.2).
    Exit,
}

/// The successors of one CFG node: at most two, in the order of spec R10.1
/// (`{#cf-R10.1}`: the fall-through first, then the branch target), with
/// no allocation. The order is normative: the loop nesting forest is
/// computed by a depth-first walk in this order (R10.6). Not `Copy`,
/// since copying an iterator silently restarts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Successors {
    nodes: [Option<Node>; 2],
    next: usize,
}

impl Successors {
    fn one(a: Node) -> Self {
        Successors { nodes: [Some(a), None], next: 0 }
    }

    fn two(a: Node, b: Node) -> Self {
        Successors { nodes: [Some(a), Some(b)], next: 0 }
    }
}

impl Iterator for Successors {
    type Item = Node;

    fn next(&mut self) -> Option<Node> {
        let node = self.nodes.get(self.next).copied().flatten();
        self.next += 1;
        node
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.nodes.iter().skip(self.next).flatten().count();
        (left, Some(left))
    }
}

impl ExactSizeIterator for Successors {}

/// A read-only view of one kernel's instructions, as the analyses need it.
///
/// Implementors answer per-PC queries; the CFG edges follow from them by
/// [`CfgView::successors`], which implements spec R10.1 once for every
/// implementor. PCs passed to the methods are always below
/// [`CfgView::len`]; an implementation MAY panic on a PC out of range, so
/// callers check first.
///
/// Besides control flow, a view reports each instruction's data-flow facts
/// ([`CfgView::defs`], [`CfgView::uses`], [`CfgView::value_source`],
/// [`CfgView::effects`]) following the normative table of [`facts`]; the
/// divergence, liveness and spin-loop analyses and the portability lint
/// read nothing else. The last three methods have defaults for views that
/// lack the information (a `.simt` kernel has no `.uni` assertions).
pub trait CfgView {
    /// The number of instructions; their PCs are `0..len()`.
    fn len(&self) -> usize;

    /// True if the kernel has no instruction.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How the instruction at `pc` transfers control.
    fn flow(&self, pc: Pc) -> Flow;

    /// The guard of the instruction at `pc`, if it has one.
    fn guard(&self, pc: Pc) -> Option<Guard>;

    /// True if the instruction at `pc` is guarded.
    fn is_guarded(&self, pc: Pc) -> bool {
        self.guard(pc).is_some()
    }

    /// True if the instruction at `pc` is a conditional branch: a guarded
    /// `bra`. Only these have a reconvergence point (spec R10.2).
    fn is_cond_branch(&self, pc: Pc) -> bool {
        matches!(self.flow(pc), Flow::Branch { .. }) && self.is_guarded(pc)
    }

    /// The registers and predicates the instruction at `pc` writes: every
    /// element of a vector destination, and both destinations of
    /// `chan.tryrecv`. A guarded instruction reports the values it writes
    /// when its guard is true.
    fn defs(&self, pc: Pc) -> ValueSet;

    /// The registers and predicates the instruction at `pc` reads, address
    /// base registers and vector elements included, its guard excluded
    /// (that is [`CfgView::guard`]).
    fn uses(&self, pc: Pc) -> ValueSet;

    /// Where the value the instruction at `pc` writes comes from (the table
    /// in [`facts`]).
    fn value_source(&self, pc: Pc) -> ValueSource;

    /// What the instruction at `pc` does that the analyses look for (the
    /// table in [`facts`]).
    fn effects(&self, pc: Pc) -> Effects;

    /// The barrier id of a `barrier.wait` or `barrier.arrive` at `pc`
    /// (spec V-10: a literal 0-15); `None` for any other instruction, and
    /// by default.
    fn barrier_id(&self, _pc: Pc) -> Option<u8> {
        None
    }

    /// True if the barrier at `pc` has a thread count (`barrier.wait id, n`;
    /// lint X303). False for any other instruction, and by default.
    fn barrier_is_counted(&self, _pc: Pc) -> bool {
        false
    }

    /// The immediate lane index, lane delta or XOR mask of an `sgshuffle`
    /// at `pc`, if it is a literal; `None` otherwise and by default (lint
    /// X304).
    fn lane_immediate(&self, _pc: Pc) -> Option<u32> {
        None
    }

    /// True if the instruction at `pc` is a `bra.uni`, which asserts that
    /// the branch is uniform (lint X305; a checked assertion, never
    /// semantics). False by default.
    fn asserts_uniform(&self, _pc: Pc) -> bool {
        false
    }

    /// The successors of the instruction at `pc` under spec R10.1:
    ///
    /// - every instruction falls through to the next one, and the last one
    ///   to the virtual exit;
    /// - an unguarded `bra` has only its target edge, a guarded one its
    ///   fall-through and then its target, except that (E1) a guarded `bra`
    ///   whose target is an unguarded `exit` has only its fall-through;
    /// - (E2) a guarded `exit` has only its fall-through, an unguarded one
    ///   only the virtual exit.
    ///
    /// A branch target at or past [`CfgView::len`] is treated as the
    /// virtual exit; the front ends reject such targets, so this only
    /// keeps a malformed view from indexing out of range.
    fn successors(&self, pc: Pc) -> Successors {
        let len = self.len();
        let node = |p: Pc| if p.index() < len { Node::Instr(p) } else { Node::Exit };
        let fall = pc.next().map_or(Node::Exit, node);
        let guarded = self.is_guarded(pc);
        match self.flow(pc) {
            Flow::Next => Successors::one(fall),
            Flow::Exit if guarded => Successors::one(fall),
            Flow::Exit => Successors::one(Node::Exit),
            Flow::Branch { target } if !guarded => Successors::one(node(target)),
            Flow::Branch { target } => {
                let to_unguarded_exit =
                    target.index() < len && self.flow(target) == Flow::Exit && !self.is_guarded(target);
                if to_unguarded_exit {
                    Successors::one(fall)
                } else {
                    Successors::two(fall, node(target))
                }
            }
        }
    }
}

/// Every analysis of one kernel, computed together.
///
/// The CFG is built once and shared; the order of computation is the
/// order of dependence (post-dominators, then loops, divergence, spin
/// loops and liveness). Complexity: the sum of the parts (module table
/// above).
#[derive(Clone, Debug)]
pub struct Analysis {
    cfg: Cfg,
    reconv: PostDominators,
    loops: LoopForest,
    divergence: Divergence,
    spin: SpinLoops,
    liveness: Liveness,
}

impl Analysis {
    /// Runs every analysis on `view`.
    ///
    /// # Panics
    ///
    /// As [`Cfg::new`]: only for a view with 2^32 - 1 or more
    /// instructions, which no front end produces.
    #[must_use]
    pub fn new<V: CfgView + ?Sized>(view: &V) -> Analysis {
        let cfg = Cfg::new(view);
        let reconv = PostDominators::new(&cfg);
        let loops = LoopForest::new(&cfg);
        let divergence = Divergence::with_loops(view, &cfg, &reconv, &loops);
        let spin = SpinLoops::new(view);
        let liveness = Liveness::new(view, &cfg);
        Analysis { cfg, reconv, loops, divergence, spin, liveness }
    }

    /// The instruction-level CFG.
    #[must_use]
    pub const fn cfg(&self) -> &Cfg {
        &self.cfg
    }

    /// The post-dominators and reconvergence points.
    #[must_use]
    pub const fn reconv(&self) -> &PostDominators {
        &self.reconv
    }

    /// The loop nesting forest and weak topological order.
    #[must_use]
    pub const fn loops(&self) -> &LoopForest {
        &self.loops
    }

    /// The divergence facts.
    #[must_use]
    pub const fn divergence(&self) -> &Divergence {
        &self.divergence
    }

    /// The memory-polling loops.
    #[must_use]
    pub const fn spin(&self) -> &SpinLoops {
        &self.spin
    }

    /// The live registers and predicates.
    #[must_use]
    pub const fn liveness(&self) -> &Liveness {
        &self.liveness
    }
}

#[cfg(test)]
mod tests {
    use super::test_view::{TestKernel, T};
    use super::*;

    fn succ(v: &TestKernel, pc: u32) -> Vec<Node> {
        v.successors(Pc(pc)).collect()
    }

    #[test]
    fn successor_rules_of_r10_1() {
        use Node::{Exit, Instr};
        let v = TestKernel::new([
            T::bra(4).guard(0), // 0: guarded bra to an unguarded exit (E1)
            T::bra(3).guard(0), // 1: guarded bra
            T::exit().guard(0), // 2: guarded exit (E2)
            T::bra(1),          // 3: unguarded bra
            T::exit(),          // 4: unguarded exit
            T::op(),            // 5: the last falls to the exit
        ]);
        assert_eq!(succ(&v, 0), [Instr(Pc(1))]);
        assert_eq!(succ(&v, 1), [Instr(Pc(2)), Instr(Pc(3))], "fall-through first");
        assert_eq!(succ(&v, 2), [Instr(Pc(3))]);
        assert_eq!(succ(&v, 3), [Instr(Pc(1))]);
        assert_eq!(succ(&v, 4), [Exit]);
        assert_eq!(succ(&v, 5), [Exit]);
        assert_eq!(v.successors(Pc(1)).len(), 2);
        assert!(v.is_cond_branch(Pc(1)));
        assert!(!v.is_cond_branch(Pc(3)));
    }

    #[test]
    fn the_bundle_holds_every_analysis() {
        let k = TestKernel::new([T::op().def(0), T::bra(0).guard(0), T::exit()]);
        let a = Analysis::new(&k);
        assert_eq!(a.cfg().len(), 3);
        assert_eq!(a.reconv().reconvergence(Pc(1)), Some(Pc(2)));
        assert_eq!(a.loops().len(), 1);
        assert!(a.divergence().is_uniform_branch(Pc(1)));
        assert!(a.spin().is_empty());
        assert!(a.liveness().live_in(Pc(1)).preds.contains(test_view::pred(0)));
    }
}
