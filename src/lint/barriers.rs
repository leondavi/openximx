// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! X303: barriers in divergent regions whose arrivals may be non-uniform
//! (spec chapter 12, rules B-4a to B-4c).
//!
//! B-4a defines the arrivals of one SG in one phase when no program order
//! separates them: the iteration counts of their common loops are equal,
//! and they are at one instruction, or neither is reachable from the other
//! in the same iteration. Which arrivals share a phase is known only when
//! the kernel runs, so the note says *may*. A barrier without a note is
//! defined by B-4a, as far as the lanes of one SG go; one with a note can
//! be defined too, for example when a path that the analysis sees is never
//! taken.
//!
//! **Method.** Take each divergent branch and two lanes that it sends to
//! different sides, and follow the two phase by phase. Each lane goes on
//! until it arrives at a barrier or WG collective, comes to the branch's
//! gathering point ([`crate::analysis::Divergence::gathering_point`]),
//! begins the next iteration of a loop around the branch, or exits. Then:
//!
//! - both arrive: the two arrivals must be at one barrier and uniform, and
//!   both lanes go on from there;
//! - one arrives, and the other does not: that is defined for a barrier
//!   without a count if the other lane then exits without any arrival, as a
//!   phase needs only the live threads (B-4a);
//! - neither arrives: they meet, or one of them is ahead by an iteration or
//!   has left the loop. Then the barriers that the lane behind still comes
//!   to are judged like the case before.
//!
//! Every pair of lanes is separated by some divergent branch, so this covers
//! nested branches. Complexity: O(b (n + e + a² (n + e))) for b divergent
//! branches with at most a barriers and WG collectives in the region of one.

use std::collections::BTreeSet;

use crate::analysis::sets::PcSet;
use crate::analysis::{Analysis, CfgView, Effects, LoopId};
use crate::ids::Pc;

/// Where a lane's way from one arrival to the next ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stop {
    /// It arrives at the barrier or WG collective here.
    At(Pc),
    /// It comes to the gathering point.
    Gather(Pc),
    /// It begins the next iteration of the loop with this head.
    Round(Pc),
    /// It exits.
    Exit,
}

/// The barriers in divergent regions whose arrivals may be non-uniform,
/// each with the reason, in no particular order.
pub(super) fn doubtful_barriers<V: CfgView + ?Sized>(view: &V, analysis: &Analysis) -> Vec<(Pc, String)> {
    let div = analysis.divergence();
    let mut lint = Lint {
        view,
        analysis,
        seen: PcSet::new(analysis.cfg().len()),
        noted: PcSet::new(analysis.cfg().len()),
        notes: Vec::new(),
    };
    if analysis.cfg().pcs().any(|pc| view.effects(pc).is_barrier() && div.in_divergent_region(pc)) {
        for b in div.divergent_branches() {
            lint.branch(b);
        }
    }
    lint.notes
}

struct Lint<'a, V: ?Sized> {
    view: &'a V,
    analysis: &'a Analysis,
    /// The instructions of the search at hand.
    seen: PcSet,
    /// The barriers in `notes`.
    noted: PcSet,
    notes: Vec<(Pc, String)>,
}

impl<V: CfgView + ?Sized> Lint<'_, V> {
    /// Follows two lanes from the two sides of the divergent branch `b`.
    fn branch(&mut self, b: Pc) {
        let gather = self.analysis.divergence().gathering_point(b);
        let &[left, right] = self.analysis.cfg().succ_of(b.0) else { return };
        let mut done = BTreeSet::new();
        let mut open = Vec::new();
        let (left, right) = (self.stops(b, &[(b.0, left)], gather), self.stops(b, &[(b.0, right)], gather));
        push_pairs(&mut open, &mut done, &left, &right);
        while let Some((x, y)) = open.pop() {
            match (x, y) {
                (Stop::At(p), Stop::At(q)) => {
                    if let Some(reason) = self.non_uniform(b, p, q) {
                        self.note(b, p, &reason(q));
                        self.note(b, q, &reason(p));
                    } else {
                        let (p, q) = (self.next_stops(b, p, gather), self.next_stops(b, q, gather));
                        push_pairs(&mut open, &mut done, &p, &q);
                    }
                }
                (Stop::At(p), other) | (other, Stop::At(p)) => self.alone(b, p, other),
                (x, y) if x == y => {}
                (x, y) => {
                    self.ahead(b, x, y, gather);
                    self.ahead(b, y, x, gather);
                }
            }
        }
    }

    /// One lane arrives at `p`; the other comes to `other` without arriving.
    fn alone(&mut self, b: Pc, p: Pc, other: Stop) {
        if self.view.barrier_is_counted(p) {
            self.note(b, p, "a lane can go on without arriving, and the barrier counts threads");
        } else if self.arrives_from(other) {
            self.note(b, p, "a lane can go on without arriving and arrive at a barrier later");
        }
    }

    /// Notes the barriers that a lane at `behind` can still come to before
    /// it is where the other lane, at `ahead`, is already.
    fn ahead(&mut self, b: Pc, behind: Stop, ahead: Stop, gather: Option<Pc>) {
        let Stop::Round(head) = behind else { return };
        let stop = |pc: Pc| Some(pc) == gather || ahead == Stop::Round(pc);
        self.search(&[head.0], stop, |_, _| true);
        let barriers: Vec<Pc> =
            self.seen.iter().filter(|&pc| self.view.effects(pc).is_barrier() && !stop(pc)).collect();
        for p in barriers {
            self.alone(b, p, ahead);
        }
    }

    /// Why the arrivals of two lanes at `p` and `q`, reached from `b` in the
    /// same iteration of the loops around `b`, are not uniform (B-4c), as a
    /// function of the other lane's instruction; `None` if they are.
    fn non_uniform(&mut self, b: Pc, p: Pc, q: Pc) -> Option<fn(Pc) -> String> {
        let barrier = |pc: Pc| self.view.effects(pc).contains(Effects::BARRIER);
        let one_phase = p == q || barrier(p) && barrier(q) && self.view.barrier_id(p) == self.view.barrier_id(q);
        if !one_phase {
            return Some(|other| format!("the other side of the branch can wait at another sync point, at PC {other}"));
        }
        let loops = self.analysis.loops();
        if loops.enclosing(p).any(|l| self.in_loop(q, l) && !self.in_loop(b, l)) {
            return Some(|_| "the lanes can arrive in different iterations of a loop inside the region".to_string());
        }
        if p != q && (self.reaches(p, q) || self.reaches(q, p)) {
            return Some(|other| format!("one path runs through both this barrier and the one at PC {other}"));
        }
        None
    }

    /// True if `q` is reachable from `p` in the same iteration (R10.7a):
    /// without a feedback edge to the head of a loop that contains both.
    fn reaches(&mut self, p: Pc, q: Pc) -> bool {
        let loops = self.analysis.loops();
        let common: Vec<LoopId> = loops.enclosing(p).filter(|&l| self.in_loop(q, l)).collect();
        let same_iteration =
            |u, x| !(loops.is_back_edge(u, x) && loops.innermost(x).is_some_and(|l| common.contains(&l)));
        self.search(&[p.0], |_| false, same_iteration);
        self.seen.contains(q)
    }

    /// Where the way of a lane after its arrival at `p` can end.
    fn next_stops(&mut self, b: Pc, p: Pc, gather: Option<Pc>) -> Vec<Stop> {
        let edges: Vec<(u32, u32)> = self.analysis.cfg().succ_of(p.0).iter().map(|&x| (p.0, x)).collect();
        self.stops(b, &edges, gather)
    }

    /// Where the way of a lane over one of `edges` can end.
    fn stops(&mut self, b: Pc, edges: &[(u32, u32)], gather: Option<Pc>) -> Vec<Stop> {
        let (cfg, loops) = (self.analysis.cfg(), self.analysis.loops());
        let mut out = BTreeSet::new();
        let mut edges = edges.to_vec();
        self.seen.clear();
        while let Some((u, x)) = edges.pop() {
            if x == cfg.exit_ix() {
                out.insert(Stop::Exit);
                continue;
            }
            let at = Pc(x);
            if Some(at) == gather {
                out.insert(Stop::Gather(at));
            } else if loops.is_back_edge(Pc(u), at) && loops.innermost(at).is_some_and(|l| self.in_loop(b, l)) {
                out.insert(Stop::Round(at));
            } else if self.is_arrival(at) {
                out.insert(Stop::At(at));
            } else if self.seen.insert(at) {
                edges.extend(cfg.succ_of(x).iter().map(|&y| (x, y)));
            }
        }
        out.into_iter().collect()
    }

    /// True if a lane at `from` can still arrive at a barrier or WG
    /// collective.
    fn arrives_from(&mut self, from: Stop) -> bool {
        match from {
            Stop::Exit => false,
            Stop::At(pc) | Stop::Gather(pc) | Stop::Round(pc) => {
                self.search(&[pc.0], |_| false, |_, _| true);
                self.is_arrival(pc) || self.seen.iter().any(|x| self.is_arrival(x))
            }
        }
    }

    /// Collects in `seen` the instructions reachable from `roots` over one
    /// or more edges that `follow` accepts, not going on behind one that
    /// `stop` accepts.
    fn search(&mut self, roots: &[u32], stop: impl Fn(Pc) -> bool, follow: impl Fn(Pc, Pc) -> bool) {
        let cfg = self.analysis.cfg();
        self.seen.clear();
        let mut stack = roots.to_vec();
        while let Some(u) = stack.pop() {
            for &x in cfg.succ_of(u) {
                if x != cfg.exit_ix() && follow(Pc(u), Pc(x)) && self.seen.insert(Pc(x)) && !stop(Pc(x)) {
                    stack.push(x);
                }
            }
        }
    }

    fn is_arrival(&self, pc: Pc) -> bool {
        let fx = self.view.effects(pc);
        fx.is_barrier() || fx.intersects(Effects::WG_COLLECTIVE)
    }

    fn in_loop(&self, pc: Pc, l: LoopId) -> bool {
        let loops = self.analysis.loops();
        loops.wto_index(pc).is_some_and(|at| loops.get(l).wto_range().contains(&at))
    }

    /// Notes the barrier at `x` once.
    fn note(&mut self, b: Pc, x: Pc, reason: &str) {
        if self.view.effects(x).is_barrier() && self.noted.insert(x) {
            let msg = format!(
                "lanes that the branch at PC {b} separates may arrive here non-uniformly (rule B-4b): {reason}"
            );
            self.notes.push((x, msg));
        }
    }
}

/// Adds the pairs of `left` and `right` that are not in `done`.
fn push_pairs(open: &mut Vec<(Stop, Stop)>, done: &mut BTreeSet<(Stop, Stop)>, left: &[Stop], right: &[Stop]) {
    for &x in left {
        for &y in right {
            if done.insert((x.min(y), x.max(y))) {
                open.push((x, y));
            }
        }
    }
}
