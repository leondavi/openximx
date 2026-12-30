// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The divergence analysis against a lane interpreter that forms the
//! dynamic instances of R11.1: kernels run on an 8-lane SG, and every claim
//! the analysis makes is checked on every instance. The kernels are all
//! those with up to four basic blocks, and random ones.
//!
//! The interpreter keeps the lanes in slots: one slot per PC, in weak
//! topological order, and one behind the body of each loop for the lanes
//! that go on to its next iteration. It always runs the first occupied
//! slot. So the lanes that reach a PC with equal iteration counts are
//! together when it runs, which no reconvergence stack ensures (spec
//! section 10.6).
//!
//! - `uniform` at a PC: every lane of the instance holds the same value in
//!   each register or predicate the instruction writes (guard-false lanes
//!   included); for an instruction that writes nothing, its operands and
//!   guard are the same in every lane;
//! - a register or predicate not in `varying_before` a PC: every lane of
//!   the instance holds the same value in it;
//! - not `divergent_region`: the instance has every live lane of the SG;
//! - a uniform branch: every lane of the instance goes the same way.
//!
//! The analysis may be conservative, never wrong: no false `uniform`.
//! A few kernels at the end fix how precise it is.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]
#![allow(clippy::cast_possible_truncation, reason = "test kernels have a few dozen instructions, so PCs fit u32")]

use std::collections::BTreeMap;

use openximx::analysis::{Analysis, CfgView, Effects, Flow, Guard, LoopForest, ValueSet, ValueSource};
use openximx::ids::{Pc, PredId, RegId};
use proptest::prelude::*;
use proptest::test_runner::RngSeed;

const LANES: usize = 8;
const REGS: u8 = 6;
const PREDS: u8 = 3;
/// Steps after which a run counts as not terminating and is discarded.
const MAX_STEPS: usize = 2000;
/// The fixed seed of the random kernels, so a run is reproducible.
const SEED: u64 = 0x0A11_A5E5_D1FE_0001;

#[derive(Clone, Copy, Debug)]
enum Op {
    MovImm(u8, u32),
    /// `mov d, %lane`.
    MovLane(u8),
    /// `mov d, %sgid`: uniform (one SG).
    MovSgid(u8),
    Add(u8, u8, u8),
    AddImm(u8, u8, u32),
    /// `cmp.lt p, a, b`.
    Cmp(u8, u8, u8),
    CmpImm(u8, u8, u32),
    /// `p = a & 1`.
    Odd(u8, u8),
    /// `sel d, a, b, p`.
    Sel(u8, u8, u8, u8),
    LdArg(u8, u32),
    /// `ld.global d, [a]`: a lane-dependent value.
    LdGlobal(u8, u8),
    /// A load whose value depends on the lane and on how often the lane has
    /// run one.
    Draw(u8),
    SgReduce(u8, u8),
    /// `sgvote.ballot d, p`.
    Ballot(u8, u8),
    /// `sgshuffle.idx d, a, lane`.
    Shuffle(u8, u8, u32),
    Bra(u32),
    Exit,
}

#[derive(Clone, Copy, Debug)]
struct I {
    op: Op,
    guard: Option<(u8, bool)>,
}

#[derive(Clone, Debug)]
struct K(Vec<I>);

fn r(n: u8) -> RegId {
    RegId::new(n).unwrap()
}

fn p(n: u8) -> PredId {
    PredId::new(n).unwrap()
}

impl CfgView for K {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn flow(&self, pc: Pc) -> Flow {
        match self.0[pc.index()].op {
            Op::Bra(t) => Flow::Branch { target: Pc(t) },
            Op::Exit => Flow::Exit,
            _ => Flow::Next,
        }
    }
    fn guard(&self, pc: Pc) -> Option<Guard> {
        self.0[pc.index()].guard.map(|(n, negated)| Guard { pred: p(n), negated })
    }
    fn defs(&self, pc: Pc) -> ValueSet {
        let mut v = ValueSet::EMPTY;
        match self.0[pc.index()].op {
            Op::MovImm(d, _)
            | Op::MovLane(d)
            | Op::MovSgid(d)
            | Op::Add(d, ..)
            | Op::AddImm(d, ..)
            | Op::Sel(d, ..)
            | Op::LdArg(d, _)
            | Op::LdGlobal(d, _)
            | Op::Draw(d)
            | Op::SgReduce(d, _)
            | Op::Ballot(d, _)
            | Op::Shuffle(d, ..) => {
                v.regs.insert(r(d));
            }
            Op::Cmp(d, ..) | Op::CmpImm(d, ..) | Op::Odd(d, _) => {
                v.preds.insert(p(d));
            }
            Op::Bra(_) | Op::Exit => {}
        }
        v
    }
    fn uses(&self, pc: Pc) -> ValueSet {
        let mut v = ValueSet::EMPTY;
        let mut reg = |n: u8| {
            v.regs.insert(r(n));
        };
        match self.0[pc.index()].op {
            Op::Add(_, a, b) | Op::Cmp(_, a, b) => {
                reg(a);
                reg(b);
            }
            Op::AddImm(_, a, _)
            | Op::CmpImm(_, a, _)
            | Op::Odd(_, a)
            | Op::LdGlobal(_, a)
            | Op::SgReduce(_, a)
            | Op::Shuffle(_, a, _) => reg(a),
            Op::Sel(_, a, b, q) => {
                reg(a);
                reg(b);
                v.preds.insert(p(q));
            }
            Op::Ballot(_, q) => {
                v.preds.insert(p(q));
            }
            _ => {}
        }
        v
    }
    fn value_source(&self, pc: Pc) -> ValueSource {
        match self.0[pc.index()].op {
            Op::MovLane(_) | Op::LdGlobal(..) | Op::Draw(_) | Op::Shuffle(..) => ValueSource::Varying,
            Op::LdArg(..) => ValueSource::Uniform,
            Op::SgReduce(..) | Op::Ballot(..) => ValueSource::Collective,
            _ => ValueSource::Operands,
        }
    }
    fn effects(&self, pc: Pc) -> Effects {
        match self.0[pc.index()].op {
            Op::LdGlobal(..) | Op::Draw(_) => Effects::MEMORY_READ,
            Op::SgReduce(..) | Op::Ballot(..) | Op::Shuffle(..) => Effects::SG_COLLECTIVE,
            _ => Effects::NONE,
        }
    }
}

/// The state of one SG.
struct Sg {
    regs: [[u32; REGS as usize]; LANES],
    preds: [[bool; PREDS as usize]; LANES],
    live: u32,
    /// The state of each lane's [`Op::Draw`].
    draws: [u32; LANES],
}

/// Where lanes wait: before a PC (its WTO position, 0, 0), or behind the
/// loops whose body ends at a position, the innermost first (the last
/// position in the body, 1, `u32::MAX` less the loop's depth).
type Slot = (u32, u32, u32);

/// The lanes that wait, by slot; for a slot behind a loop, the PC is the
/// loop's head.
struct Slots<'a> {
    loops: &'a LoopForest,
    len: u32,
    at: BTreeMap<Slot, (Pc, u32)>,
}

impl Slots<'_> {
    /// Lets the lanes `mask` go from `from` to `to`; lanes that fall off the
    /// end of the kernel leave (the virtual exit).
    fn go(&mut self, sg: &mut Sg, from: Option<Pc>, to: u32, mask: u32) {
        if to >= self.len {
            sg.live &= !mask;
            return;
        }
        let to = Pc(to);
        let slot = match (self.loops.innermost(to), from) {
            (Some(l), Some(from)) if self.loops.is_back_edge(from, to) => {
                let l = self.loops.get(l);
                (l.wto_range().end - 1, 1, u32::MAX - l.depth())
            }
            _ => (self.loops.wto_index(to).unwrap(), 0, 0),
        };
        if mask != 0 {
            self.at.entry(slot).or_insert((to, 0)).1 |= mask;
        }
    }

    /// The next instance to run.
    fn next(&mut self, sg: &mut Sg) -> Option<(Pc, u32)> {
        loop {
            let (slot, (pc, mask)) = self.at.pop_first()?;
            if slot.1 == 0 {
                return Some((pc, mask));
            }
            self.go(sg, None, pc.0, mask);
        }
    }
}

fn lanes(mask: u32) -> impl Iterator<Item = usize> {
    (0..LANES).filter(move |&l| mask >> l & 1 != 0)
}

/// Runs `k` instance by instance, checking `a`'s claims on each. `seed`
/// selects the values of [`Op::Draw`]. Returns `false` if the run did not
/// end within `max_steps`.
#[allow(
    clippy::too_many_lines,
    reason = "one interpreter loop: the slots, the checks and the control flow read best together"
)]
#[allow(
    clippy::many_single_char_names,
    reason = "interpreter state in the notation of the oracle: k kernel, a analysis, l lane, g guard mask"
)]
fn run_and_check(k: &K, a: &Analysis, seed: u32, max_steps: usize) -> Result<bool, TestCaseError> {
    let n = k.0.len() as u32;
    let full = (1u32 << LANES) - 1;
    let mut sg = Sg {
        regs: [[0; REGS as usize]; LANES],
        preds: [[false; PREDS as usize]; LANES],
        live: full,
        draws: std::array::from_fn(|l| seed.wrapping_mul(LANES as u32).wrapping_add(l as u32)),
    };
    for (l, regs) in sg.regs.iter_mut().enumerate() {
        for (i, v) in regs.iter_mut().enumerate() {
            *v = (l as u32 + 1).wrapping_mul(0x9e37_79b9) ^ (i as u32) << 7; // undefined: lane-dependent
        }
    }
    let mut slots = Slots { loops: a.loops(), len: n, at: BTreeMap::new() };
    slots.go(&mut sg, None, 0, full);
    let mut steps = 0;
    while let Some((at, mask)) = slots.next(&mut sg) {
        let pc = at.0;
        steps += 1;
        if steps > max_steps {
            return Ok(false);
        }
        let ins = k.0[pc as usize];
        let g: u32 = match ins.guard {
            None => mask,
            Some((q, neg)) => lanes(mask).filter(|&l| sg.preds[l][q as usize] != neg).fold(0, |m, l| m | 1 << l),
        };
        let div = a.divergence();
        if !div.in_divergent_region(at) {
            prop_assert_eq!(
                mask,
                sg.live,
                "pc {} is not in a divergent region but runs with a partial SG\n{:?}",
                pc,
                k
            );
        }
        let varying = div.varying_before(at).unwrap();
        let first = lanes(mask).next().unwrap();
        for i in (0..REGS).filter(|&i| !varying.regs.contains(r(i))) {
            let same = lanes(mask).all(|l| sg.regs[l][i as usize] == sg.regs[first][i as usize]);
            prop_assert!(same, "r{} differs before pc {} in lanes {:b}\n{:?}", i, pc, mask, k);
        }
        for i in (0..PREDS).filter(|&i| !varying.preds.contains(p(i))) {
            let same = lanes(mask).all(|l| sg.preds[l][i as usize] == sg.preds[first][i as usize]);
            prop_assert!(same, "p{} differs before pc {} in lanes {:b}\n{:?}", i, pc, mask, k);
        }
        let next = pc + 1;
        match ins.op {
            Op::Bra(t) => {
                if k.is_cond_branch(at) && div.is_uniform_branch(at) {
                    prop_assert!(
                        g == 0 || g == mask,
                        "uniform branch at {} splits {:b} into {:b}\n{:?}",
                        pc,
                        mask,
                        g,
                        k
                    );
                }
                let to_exit =
                    ins.guard.is_some() && matches!(k.0.get(t as usize), Some(I { op: Op::Exit, guard: None }));
                if to_exit {
                    // Rule E1: the lanes that take it leave, like a guarded exit.
                    sg.live &= !g;
                } else {
                    slots.go(&mut sg, Some(at), t, g);
                }
                slots.go(&mut sg, Some(at), next, mask & !g);
                continue;
            }
            Op::Exit => {
                sg.live &= !g;
                slots.go(&mut sg, Some(at), next, mask & !g);
                continue;
            }
            _ => {}
        }
        execute(&mut sg, ins.op, g);
        slots.go(&mut sg, Some(at), next, mask);
        // The claims about the values just written.
        let defs = k.defs(at);
        if div.is_uniform(at) && !defs.is_empty() {
            for l in lanes(mask) {
                for d in defs.regs.iter() {
                    let i = d.get() as usize;
                    prop_assert_eq!(
                        sg.regs[l][i],
                        sg.regs[first][i],
                        "r{} after pc {} differs in lane {}\n{:?}",
                        i,
                        pc,
                        l,
                        k
                    );
                }
                for d in defs.preds.iter() {
                    let i = d.get() as usize;
                    prop_assert_eq!(
                        sg.preds[l][i],
                        sg.preds[first][i],
                        "p{} after pc {} differs in lane {}\n{:?}",
                        i,
                        pc,
                        l,
                        k
                    );
                }
            }
        }
    }
    Ok(true)
}

/// Executes a non-control instruction for the guard-true lanes `g`.
#[allow(
    clippy::many_single_char_names,
    reason = "operand names of the oracle's instruction set: l lane, g guard mask, a/b sources, q predicate"
)]
fn execute(sg: &mut Sg, op: Op, g: u32) {
    let rd = |sg: &Sg, l: usize, a: u8| sg.regs[l][a as usize];
    // Collective results over the participants `g`.
    let sum: u32 =
        lanes(g).map(|l| if let Op::SgReduce(_, a) = op { rd(sg, l, a) } else { 0 }).fold(0, u32::wrapping_add);
    let ballot: u32 = match op {
        Op::Ballot(_, q) => lanes(g).filter(|&l| sg.preds[l][q as usize]).fold(0, |m, l| m | 1 << l),
        _ => 0,
    };
    let before = sg.regs;
    if let Op::Draw(_) = op {
        for l in lanes(g) {
            // A linear congruential generator, then a mix of its state.
            sg.draws[l] = sg.draws[l].wrapping_mul(0x915f_77f5).wrapping_add(0x9e37_79b9);
        }
    }
    for l in lanes(g) {
        let (dst, val) = match op {
            Op::MovImm(d, v) => (d, v),
            Op::MovLane(d) => (d, l as u32),
            Op::MovSgid(d) => (d, 3),
            Op::Add(d, a, b) => (d, rd(sg, l, a).wrapping_add(rd(sg, l, b))),
            Op::AddImm(d, a, v) => (d, rd(sg, l, a).wrapping_add(v)),
            Op::Sel(d, a, b, q) => (d, if sg.preds[l][q as usize] { rd(sg, l, a) } else { rd(sg, l, b) }),
            Op::LdArg(d, i) => (d, 0x1000 + i),
            Op::LdGlobal(d, a) => (d, rd(sg, l, a).wrapping_mul(31) ^ (l as u32 % 3)),
            Op::Draw(d) => (d, (sg.draws[l] ^ sg.draws[l] >> 15).wrapping_mul(0x85eb_ca6b) >> 24),
            Op::SgReduce(d, _) => (d, sum),
            Op::Ballot(d, _) => (d, ballot),
            Op::Shuffle(d, a, src) => {
                let src = src as usize;
                let from = if src < LANES && g >> src & 1 != 0 { src } else { l };
                (d, before[from][a as usize])
            }
            Op::Cmp(q, a, b) => {
                sg.preds[l][q as usize] = rd(sg, l, a) < rd(sg, l, b);
                continue;
            }
            Op::CmpImm(q, a, v) => {
                sg.preds[l][q as usize] = rd(sg, l, a) < v;
                continue;
            }
            Op::Odd(q, a) => {
                sg.preds[l][q as usize] = rd(sg, l, a) & 1 != 0;
                continue;
            }
            Op::Bra(_) | Op::Exit => unreachable!("control flow is handled by the caller"),
        };
        sg.regs[l][dst as usize] = val;
    }
}

fn gen_op(len: u32) -> impl Strategy<Value = Op> {
    let reg = 0..REGS;
    let prd = 0..PREDS;
    prop_oneof![
        3 => (reg.clone(), 0..4u32).prop_map(|(d, v)| Op::MovImm(d, v)),
        5 => reg.clone().prop_map(Op::MovLane),
        1 => reg.clone().prop_map(Op::MovSgid),
        3 => (reg.clone(), reg.clone(), reg.clone()).prop_map(|(d, a, b)| Op::Add(d, a, b)),
        2 => (reg.clone(), reg.clone(), 0..3u32).prop_map(|(d, a, v)| Op::AddImm(d, a, v)),
        3 => (prd.clone(), reg.clone(), reg.clone()).prop_map(|(d, a, b)| Op::Cmp(d, a, b)),
        3 => (prd.clone(), reg.clone(), 0..8u32).prop_map(|(d, a, v)| Op::CmpImm(d, a, v)),
        1 => (reg.clone(), reg.clone(), reg.clone(), prd.clone()).prop_map(|(d, a, b, q)| Op::Sel(d, a, b, q)),
        1 => (reg.clone(), 0..2u32).prop_map(|(d, i)| Op::LdArg(d, i)),
        1 => (reg.clone(), reg.clone()).prop_map(|(d, a)| Op::LdGlobal(d, a)),
        2 => (reg.clone(), reg.clone()).prop_map(|(d, a)| Op::SgReduce(d, a)),
        1 => (reg.clone(), prd.clone()).prop_map(|(d, q)| Op::Ballot(d, q)),
        1 => (reg.clone(), reg.clone(), 0..10u32).prop_map(|(d, a, s)| Op::Shuffle(d, a, s)),
        4 => (0..len).prop_map(Op::Bra),
        1 => Just(Op::Exit),
    ]
}

fn gen_kernel() -> impl Strategy<Value = K> {
    (2..28u32).prop_flat_map(|len| {
        let instr = (gen_op(len), prop::option::weighted(0.35, (0..PREDS, any::<bool>())))
            .prop_map(|(op, guard)| I { op, guard });
        prop::collection::vec(instr, len as usize).prop_map(K)
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 10000,
        max_global_rejects: 1_000_000,
        rng_seed: RngSeed::Fixed(SEED),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn no_false_uniform_in_random_kernels(k in gen_kernel()) {
        let a = Analysis::new(&k);
        let terminated = run_and_check(&k, &a, 0, MAX_STEPS)?;
        prop_assume!(terminated);
    }
}

/// How a basic block of [`blocks`] ends.
#[derive(Clone, Copy, Debug)]
enum End {
    Fall,
    Exit,
    Bra(usize),
    /// A branch each lane decides by itself, anew each time.
    Varying(usize),
    /// A branch that goes the other way each time the block runs.
    Alternate(usize),
}

/// A kernel of basic blocks. Block `i` counts its executions in `ri`, a
/// value that is uniform until lanes that ran the block a different number
/// of times meet.
fn blocks(ends: &[End]) -> K {
    const DRAWN: u8 = REGS - 1;
    let start = |t: usize| {
        let before = ends[..t].iter().map(|e| match e {
            End::Fall | End::Exit => 1,
            End::Bra(_) => 2,
            End::Varying(_) => 4,
            End::Alternate(_) => 3,
        });
        ends.len() as u32 + before.sum::<u32>()
    };
    let mut out: Vec<I> = (0..ends.len()).map(|i| I { op: Op::MovImm(i as u8, 0), guard: None }).collect();
    for (i, end) in ends.iter().enumerate() {
        let i = i as u8;
        let mut op = |op, guard| out.push(I { op, guard });
        if !matches!(end, End::Exit) {
            op(Op::AddImm(i, i, 1), None);
        }
        match *end {
            End::Fall => {}
            End::Exit => op(Op::Exit, None),
            End::Bra(t) => op(Op::Bra(start(t)), None),
            End::Varying(t) => {
                op(Op::Draw(DRAWN), None);
                op(Op::CmpImm(0, DRAWN, 128), None);
                op(Op::Bra(start(t)), Some((0, false)));
            }
            End::Alternate(t) => {
                op(Op::Odd(1, i), None);
                op(Op::Bra(start(t)), Some((1, false)));
            }
        }
    }
    K(out)
}

/// Checks every kernel of `n` blocks, with `seeds` runs each.
fn check_all_kernels_of(n: usize, seeds: u32) {
    let ends: Vec<End> = [End::Fall, End::Exit]
        .into_iter()
        .chain((0..n).flat_map(|t| [End::Bra(t), End::Varying(t), End::Alternate(t)]))
        .collect();
    for code in 0..ends.len().pow(n as u32) {
        let choice: Vec<End> = (0..n as u32).map(|i| ends[code / ends.len().pow(i) % ends.len()]).collect();
        let k = blocks(&choice);
        let a = Analysis::new(&k);
        for seed in 0..seeds {
            if let Err(e) = run_and_check(&k, &a, seed, 200) {
                panic!("{choice:?}, seed {seed}: {e}");
            }
        }
    }
}

/// Every control-flow graph of up to four blocks, reducible or not, with
/// each conditional branch divergent or uniform.
#[test]
fn no_false_uniform_in_any_small_kernel() {
    for n in 1..=4 {
        check_all_kernels_of(n, 4);
    }
}

/// Regression (interpreter): lanes that take a guarded `bra` to an
/// unguarded `exit` leave at once (rule E1); the `exit` does not run as a
/// path of its own with part of the SG.
#[test]
fn an_early_return_leaves_the_sg() {
    use Op::*;
    let k = K(vec![
        I { op: MovLane(0), guard: None },
        I { op: CmpImm(0, 0, 3), guard: None },
        I { op: Bra(5), guard: Some((0, false)) },
        I { op: SgReduce(1, 0), guard: None },
        I { op: MovImm(2, 1), guard: None },
        I { op: Exit, guard: None },
    ]);
    let a = Analysis::new(&k);
    assert!(a.divergence().is_divergent_branch(Pc(2)));
    assert!(!a.divergence().in_divergent_region(Pc(3)));
    assert!(a.divergence().is_uniform(Pc(3)));
    assert!(run_and_check(&k, &a, 0, MAX_STEPS).unwrap());
}

/// The precision of the analysis in a loop with a divergent `continue`.
#[test]
fn a_continue_separates_lanes_only_inside_its_loop() {
    // Block 1 is the loop's head, and some lanes go back to it at once;
    // the others count in block 2, which all of them leave together or not.
    let k = blocks(&[End::Fall, End::Varying(1), End::Alternate(1), End::Exit]);
    let a = Analysis::new(&k);
    let d = a.divergence();
    let uniform_before = |block: u32, reg: u8| {
        let pc = k.0.iter().position(|i| matches!(i.op, Op::AddImm(d, _, 1) if u32::from(d) == block)).unwrap();
        !d.varying_before(Pc(pc as u32)).unwrap().regs.contains(r(reg))
    };
    assert!(!uniform_before(1, 2), "lanes that skipped block 2 come back too");
    assert!(uniform_before(1, 1), "all lanes of an instance are in the same iteration");
    assert!(uniform_before(2, 1));
    assert!(!uniform_before(2, 2), "a lane may have skipped block 2 in an earlier iteration");
    // The loop runs with part of the SG; the code after it has all lanes.
    let exit = Pc(k.0.len() as u32 - 1);
    assert!((5..exit.0).all(|pc| d.in_divergent_region(Pc(pc))));
    assert!(!d.in_divergent_region(exit));
}

/// Lanes from both sides of a branch meet at a PC inside its region.
#[test]
fn sides_of_a_branch_meet_before_the_reconvergence_point() {
    // Lanes come to block 3 from block 1 and from block 2; the
    // reconvergence point is block 4.
    let k = blocks(&[End::Varying(2), End::Bra(3), End::Varying(4), End::Fall, End::Fall]);
    let a = Analysis::new(&k);
    let pc = k.0.iter().position(|i| matches!(i.op, Op::AddImm(3, _, 1))).unwrap();
    let varying = a.divergence().varying_before(Pc(pc as u32)).unwrap();
    assert!(varying.regs.contains(r(1)) && varying.regs.contains(r(2)));
    assert!(!varying.regs.contains(r(0)));
    assert!(a.divergence().in_divergent_region(Pc(pc as u32)));
}
