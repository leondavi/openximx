// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! X301-X305 mode-portability notes, from the divergence analysis
//! (DESIGN.md section 4.3).
//!
//! These are notes, not warnings: each marks code that is correct
//! OpenXIMX but may behave differently, or not at all, on another ISA, in
//! another configuration, or under a mode whose progress guarantee is
//! weaker. They are "possible" findings, a family apart from the
//! "certain" W1xx problems:
//!
//! | Code | Fires on | Why it matters |
//! |---|---|---|
//! | X301 | a collective (SG or WG) in a divergent region | OpenXIMX defines it (rule C1, R11.1-R11.8), but SPIR-V, OpenCL and CUDA require uniform control flow for sub-group and work-group functions (spec section 11.6) |
//! | X302 | a spin loop with a varying exit that polls memory, in a kernel without `.progress sg` that admits a configuration with no forward progress inside an SG | under SIMT the lanes that hold what the others wait for may never run (spec R14.5 item 3, `{#prog-portable}`; ElTantawy and Aamodt, MICRO 2016) |
//! | X303 | a barrier in a divergent region at which lanes of an SG may arrive non-uniformly (B-4c) | B-4b: the outcome is undefined; `sync_check = count` counts it, `strict` stops the launch (DESIGN.md section 5.2) |
//! | X304 | an `sgshuffle` lane immediate at or above the smallest configured `%sgsize` | it names a lane that does not exist at that width, so the caller gets its own value (R11.4) |
//! | X305 | `bra.uni` on a branch the analysis cannot prove uniform | `.uni` is a checked assertion, never semantics |
//!
//! A kernel admits a configuration with no progress inside an SG when it
//! declares no `.model` or lists SIMT, SIMD, SISD or DualFlow (whose class
//! is SIMT's when splitting is off), per spec R14.6 (`{#prog-effective-class}`).
//!
//! Each code's catalogue entry, with an example that triggers it and the
//! fix, is in the diagnostic catalogue ([`crate::diag::explain`]); a test
//! analyses every example and checks that it gives its code.
//!
//! Complexity: O(n) for X301, X304 and X305; O(s (n + e)) for X302 with s
//! spin loops; for X303 see the module `barriers`.

use crate::analysis::{Analysis, CfgView};
use crate::diag::{codes, Code, Diagnostic};
use crate::ids::Pc;
use crate::ir::{Kernel, Model, Progress};

/// The SG width X304 assumes when the caller does not say: the width of
/// simpipe's default GPU presets (`warp_size = 32`). Pass the smallest
/// width of the configurations a kernel targets with
/// [`PortabilityContext::with_min_sg_size`].
pub const DEFAULT_MIN_SG_SIZE: u32 = 32;

/// What the notes need to know beyond the code: the kernel's declarations
/// and the configurations it targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortabilityContext {
    min_sg_size: u32,
    progress_sg: bool,
    admits_no_sg_progress: bool,
}

impl Default for PortabilityContext {
    fn default() -> Self {
        PortabilityContext::new()
    }
}

impl PortabilityContext {
    /// A kernel with no declarations, targeting SGs of
    /// [`DEFAULT_MIN_SG_SIZE`] lanes or more.
    #[must_use]
    pub const fn new() -> PortabilityContext {
        PortabilityContext { min_sg_size: DEFAULT_MIN_SG_SIZE, progress_sg: false, admits_no_sg_progress: true }
    }

    /// The context of `kernel`'s declarations (`.progress`, `.model`).
    #[must_use]
    pub fn for_kernel(kernel: &Kernel) -> PortabilityContext {
        let meta = kernel.meta();
        let weak = [Model::Simt, Model::Simd, Model::Sisd, Model::Dualflow];
        PortabilityContext {
            progress_sg: meta.progress == Progress::Sg,
            admits_no_sg_progress: meta.models.is_any() || weak.iter().any(|&m| meta.models.contains(m)),
            ..PortabilityContext::new()
        }
    }

    /// The same context, targeting SGs of at least `lanes` lanes (X304).
    #[must_use]
    pub const fn with_min_sg_size(mut self, lanes: u32) -> PortabilityContext {
        self.min_sg_size = lanes;
        self
    }

    /// The same context, with or without `.progress sg` (X302).
    #[must_use]
    pub const fn with_progress_sg(mut self, declared: bool) -> PortabilityContext {
        self.progress_sg = declared;
        self
    }

    /// The same context, admitting a configuration with no progress
    /// inside an SG or not (X302).
    #[must_use]
    pub const fn with_admits_no_sg_progress(mut self, admits: bool) -> PortabilityContext {
        self.admits_no_sg_progress = admits;
        self
    }
}

/// One portability note: a diagnostic of code X301-X305 for the
/// instruction at a PC. The caller locates it in the source
/// (`Diagnostic::at`) from its source map.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortabilityNote {
    pc: Pc,
    diagnostic: Diagnostic,
}

impl PortabilityNote {
    /// The PC of the instruction the note is about.
    #[must_use]
    pub const fn pc(&self) -> Pc {
        self.pc
    }

    /// The note's code.
    #[must_use]
    pub const fn code(&self) -> Code {
        self.diagnostic.code()
    }

    /// The diagnostic, without a source location.
    #[must_use]
    pub const fn diagnostic(&self) -> &Diagnostic {
        &self.diagnostic
    }

    /// The diagnostic, to be located by the caller.
    #[must_use]
    pub fn into_diagnostic(self) -> Diagnostic {
        self.diagnostic
    }
}

/// The portability notes of one kernel, ordered by PC and then code.
#[must_use]
pub fn portability<V: CfgView + ?Sized>(
    view: &V,
    analysis: &Analysis,
    ctx: &PortabilityContext,
) -> Vec<PortabilityNote> {
    let div = analysis.divergence();
    let mut notes = Vec::new();
    for pc in analysis.cfg().pcs() {
        let fx = view.effects(pc);
        if fx.is_collective() && div.in_divergent_region(pc) {
            let what = if fx.intersects(crate::analysis::Effects::WG_COLLECTIVE) {
                "a WG collective in a divergent region: OpenXIMX requires every live thread of the WG to reach it \
                 here (R11.8), and other ISAs require uniform control flow"
            } else {
                "an SG collective in a divergent region: defined in every OpenXIMX mode (rule C1), but SPIR-V, \
                 OpenCL and CUDA require uniform control flow"
            };
            notes.push(note(pc, codes::X301, what.to_string()));
        }
        if let Some(lane) = view.lane_immediate(pc) {
            if lane >= ctx.min_sg_size {
                let msg = format!(
                    "shuffle lane immediate {lane} is not below the smallest targeted SG width {}; there the \
                     caller receives its own value (R11.4)",
                    ctx.min_sg_size
                );
                notes.push(note(pc, codes::X304, msg));
            }
        }
        if view.asserts_uniform(pc) && div.has_varying_guard(pc) {
            notes.push(note(pc, codes::X305, "`.uni` asserts a uniform branch, but its guard may vary".to_string()));
        }
    }
    if ctx.admits_no_sg_progress && !ctx.progress_sg {
        for &b in analysis.spin().branches() {
            // simpipe's classification takes every backward `bra` as a
            // loop; compiled code also jumps backwards to shared tails
            // (`bra BB4` from an edge block). Only a back edge of the WTO
            // closes a loop.
            let closes_loop = match view.flow(b) {
                crate::analysis::Flow::Branch { target } => analysis.loops().is_back_edge(b, target),
                _ => false,
            };
            // An exit that polls memory (flow-sensitively) and differs
            // between lanes: the lanes that leave may hold what the others
            // wait for.
            let polling = if closes_loop { analysis.spin().polling_exits(view, b) } else { Vec::new() };
            if polling.iter().any(|&x| div.has_varying_guard(x)) {
                let msg = "a spin loop whose exit polls memory and varies between lanes: without `.progress sg` it \
                           may livelock in a configuration with no progress inside an SG (SIMT)";
                notes.push(note(b, codes::X302, msg.to_string()));
            }
        }
    }
    for (pc, reason) in super::barriers::doubtful_barriers(view, analysis) {
        notes.push(note(pc, codes::X303, reason));
    }
    notes.sort_by_key(|n| (n.pc, n.code()));
    notes
}

fn note(pc: Pc, code: Code, message: String) -> PortabilityNote {
    PortabilityNote { pc, diagnostic: Diagnostic::note(code, message) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::test_view::{TestKernel, T};
    use crate::analysis::ValueSource;

    fn notes(instrs: Vec<T>) -> Vec<(Pc, &'static str, String)> {
        let k = TestKernel::new(instrs);
        let a = Analysis::new(&k);
        portability(&k, &a, &PortabilityContext::new())
            .into_iter()
            .map(|n| (n.pc(), n.code().as_str(), n.diagnostic().message().to_string()))
            .collect()
    }

    /// `r0 = %lane; p0 = r0 < 4; @p0 bra <target>` followed by `rest`.
    fn divergent(target: u32, rest: Vec<T>) -> Vec<T> {
        let mut v = vec![T::op().def(0).src(ValueSource::Varying), T::op().def_p(0).use_r(0), T::bra(target).guard(0)];
        v.extend(rest);
        v
    }

    /// No PC gets the note.
    const NONE: [u32; 0] = [];

    fn barrier(id: u8) -> T {
        T::op().barrier(id)
    }

    /// The PCs that get X303.
    fn x303(k: Vec<T>) -> Vec<u32> {
        let n = notes(k);
        assert!(n.iter().all(|x| x.1 == "X303" && x.2.contains("may")), "{n:?}");
        n.iter().map(|x| x.0 .0).collect()
    }

    #[test]
    fn barriers_on_both_sides_of_an_if_else_are_rule_b4a() {
        // 3: barrier 0; 4: bra 6; 5: barrier 0; 6: barrier 0; 7: exit
        assert_eq!(x303(divergent(5, vec![barrier(0), T::bra(6), barrier(0), barrier(0), T::exit()])), NONE);
        // Two phases on each side.
        let k = vec![barrier(0), barrier(1), T::bra(8), barrier(0), barrier(1), barrier(0), T::exit()];
        assert_eq!(x303(divergent(6, k)), NONE);
        // Different ids on the two sides.
        assert_eq!(x303(divergent(5, vec![barrier(0), T::bra(6), barrier(1), T::op(), T::exit()])), [3, 5]);
    }

    #[test]
    fn barriers_on_both_sides_of_a_branch_without_reconvergence_point() {
        // 3: barrier 0; 4: exit; 5: barrier 0; 6: exit
        assert_eq!(x303(divergent(5, vec![barrier(0), T::exit(), barrier(0), T::exit()])), NONE);
        // The other side exits: the phase needs only the live threads.
        assert_eq!(x303(divergent(5, vec![barrier(0), T::exit(), T::op(), T::exit()])), NONE);
        assert_eq!(x303(divergent(5, vec![barrier(0).counted(), T::exit(), T::op(), T::exit()])), [3]);
    }

    #[test]
    fn barrier_on_one_side_only() {
        // 3: barrier 0; 4: nop (join); 5: exit
        assert_eq!(x303(divergent(4, vec![barrier(0), T::op(), T::exit()])), NONE);
        assert_eq!(x303(divergent(4, vec![barrier(0).counted(), T::op(), T::exit()])), [3]);
        // 3: barrier 0; 4: barrier 0 (join); 5: exit
        let n = notes(divergent(4, vec![barrier(0), barrier(0), T::exit()]));
        assert_eq!(n.len(), 1);
        assert_eq!((n[0].0, n[0].1), (Pc(3), "X303"));
        assert!(n[0].2.contains("branch at PC 2"), "{}", n[0].2);
        assert!(n[0].2.contains("without arriving and arrive at a barrier later"), "{}", n[0].2);
        // A WG collective behind the join needs the waiting lanes too.
        let wg = T::op().def(1).src(ValueSource::Collective).fx(crate::analysis::Effects::WG_COLLECTIVE);
        assert_eq!(x303(divergent(4, vec![barrier(0), wg, T::exit()])), [3]);
    }

    #[test]
    fn barriers_in_nested_branches() {
        // 3: @p0 bra 6; 4: barrier 0 or nop; 5: bra 9; 6: barrier 0;
        // 7: bra 9; 8: barrier 0; 9: barrier 0; 10: exit
        let nest = |first| {
            let k =
                vec![T::bra(6).guard(0), first, T::bra(9), barrier(0), T::bra(9), barrier(0), barrier(0), T::exit()];
            x303(divergent(8, k))
        };
        assert_eq!(nest(barrier(0)), NONE, "each way arrives once before the join");
        assert_eq!(nest(T::op()), [6, 8]);
    }

    #[test]
    fn barrier_in_a_loop() {
        // 3: barrier 0; 4: @p1 bra 3 (p1 uniform); 5: bra 7; 6: barrier 0;
        // 7: nop or barrier 0; 8: exit
        let k = |last| divergent(6, vec![barrier(0), T::bra(3).guard(1), T::bra(7), barrier(0), last, T::exit()]);
        assert_eq!(x303(k(T::op())), NONE, "the lanes that arrive once exit");
        assert_eq!(x303(k(barrier(0))), [3], "the first phase, of 3 and 6, is uniform");
        // 0: lane; 1: p0; 2: barrier 0; 3: @p0 bra 2; 4: nop or barrier 0;
        // 5: exit: the trip counts differ.
        let k = |last| {
            let lane = T::op().def(0).src(ValueSource::Varying);
            vec![lane, T::op().def_p(0).use_r(0), barrier(0), T::bra(2).guard(0), last, T::exit()]
        };
        assert_eq!(x303(k(T::op())), NONE);
        assert_eq!(x303(k(barrier(0))), [2]);
    }

    /// Spec section 11.7, derivation 3: lanes that arrive and leave a loop.
    #[test]
    fn barrier_in_the_body_of_a_break() {
        // 0: lane; 1: p0; 2: @p0 bra 6; 3: barrier 0; 4: @p7 bra 1 or nop;
        // 5: exit; 6: barrier 0; 7: bra 1
        let k = |back: T| {
            let lane = T::op().def(0).src(ValueSource::Varying);
            let cmp = T::op().def_p(0).use_r(0);
            vec![lane, cmp, T::bra(6).guard(0), barrier(0), back, T::exit(), barrier(0), T::bra(1)]
        };
        assert_eq!(x303(k(T::bra(1).guard(7))), NONE);
        // Outside the loop, 3 is where all lanes come in the end.
        assert_eq!(x303(k(T::op())), [6]);
    }

    #[test]
    fn barrier_behind_a_continue() {
        // 0: lane; 1: p0; 2: @p0 bra 1; 3: barrier 0; 4: @p1 bra 1; 5: exit
        let k = vec![
            T::op().def(0).src(ValueSource::Varying),
            T::op().def_p(0).use_r(0),
            T::bra(1).guard(0),
            barrier(0),
            T::bra(1).guard(1),
            T::exit(),
        ];
        assert_eq!(x303(k), [3]);
    }

    #[test]
    fn collectives_and_lane_immediates_and_uni() {
        // 3: sgreduce (in the region); 4: nop; 5: exit
        let coll = T::op().def(1).use_r(0).src(ValueSource::Collective).fx(crate::analysis::Effects::SG_COLLECTIVE);
        let n = notes(divergent(4, vec![coll, T::op(), T::exit()]));
        assert_eq!(n.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>(), [(Pc(3), "X301")]);
    }

    #[test]
    fn context_builders() {
        let ctx =
            PortabilityContext::default().with_min_sg_size(8).with_progress_sg(true).with_admits_no_sg_progress(false);
        assert_eq!(ctx, PortabilityContext { min_sg_size: 8, progress_sg: true, admits_no_sg_progress: false });
    }
}
