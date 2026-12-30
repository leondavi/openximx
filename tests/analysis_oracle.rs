// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The control-flow analyses against brute-force oracles that follow the
//! definitions directly, on thousands of random CFGs (both exit rules
//! included) and on the kernel corpus:
//!
//! - immediate post-dominators (spec R10.1, R10.2): every node's, from the
//!   post-dominator sets computed by exhaustive path search;
//! - the weak topological order and loop forest (R10.6): the WTO property
//!   for every edge and a well-nested forest;
//! - liveness: a value is live where some path reads it before an
//!   unguarded write.
//!
//! The corpus is the crate's `tests/corpus`, assembled by its front end.

#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test code: a panic is a test failure")]
#![allow(clippy::cast_possible_truncation, reason = "test kernels have a few dozen instructions, so PCs fit u32")]

use openximx::analysis::{
    ipdom, Analysis, Cfg, CfgView, Effects, Flow, Guard, Liveness, LoopForest, Node, PostDominators, ValueSet,
    ValueSource,
};
use openximx::ids::{Pc, PredId, RegId};
use proptest::prelude::*;
use proptest::test_runner::RngSeed;

/// One instruction of a random kernel.
#[derive(Clone, Debug)]
struct I {
    flow: Flow,
    guard: Option<u8>,
    defs: ValueSet,
    uses: ValueSet,
}

/// A random kernel: control flow plus a few registers for liveness.
#[derive(Clone, Debug)]
struct K(Vec<I>);

impl CfgView for K {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn flow(&self, pc: Pc) -> Flow {
        self.0[pc.index()].flow
    }
    fn guard(&self, pc: Pc) -> Option<Guard> {
        self.0[pc.index()].guard.and_then(PredId::new).map(|pred| Guard { pred, negated: false })
    }
    fn defs(&self, pc: Pc) -> ValueSet {
        self.0[pc.index()].defs
    }
    fn uses(&self, pc: Pc) -> ValueSet {
        self.0[pc.index()].uses
    }
    fn value_source(&self, _: Pc) -> ValueSource {
        ValueSource::Operands
    }
    fn effects(&self, _: Pc) -> Effects {
        Effects::NONE
    }
}

/// What a generated instruction does; branch targets are fractions of the
/// kernel length, fixed up once the length is known.
#[derive(Clone, Debug)]
enum Gen {
    Op,
    Bra {
        at: u8,
        guarded: bool,
    },
    /// A guarded `bra` to an unguarded `exit` (rule E1), when there is one.
    BraToExit,
    Exit {
        guarded: bool,
    },
}

fn gen_instr() -> impl Strategy<Value = (Gen, u8, u8, u8)> {
    let kind = prop_oneof![
        8 => Just(Gen::Op),
        4 => any::<u8>().prop_map(|at| Gen::Bra { at, guarded: true }),
        1 => any::<u8>().prop_map(|at| Gen::Bra { at, guarded: false }),
        1 => Just(Gen::BraToExit),
        1 => Just(Gen::Exit { guarded: true }),
        1 => Just(Gen::Exit { guarded: false }),
    ];
    // Then: the predicate of a guard, a register written, a register read.
    (kind, 0..2u8, 0..6u8, 0..6u8)
}

fn reg(n: u8) -> RegId {
    RegId::new(n).unwrap()
}

fn kernel(raw: &[(Gen, u8, u8, u8)]) -> K {
    let n = raw.len();
    let exit_pc = raw.iter().position(|(g, ..)| matches!(g, Gen::Exit { guarded: false }));
    let instrs = raw
        .iter()
        .enumerate()
        .map(|(i, (g, p, d, u))| {
            let (flow, guarded) = match *g {
                Gen::Op => (Flow::Next, false),
                Gen::Bra { at, guarded } => (Flow::Branch { target: Pc((usize::from(at) * n / 256) as u32) }, guarded),
                Gen::BraToExit => match exit_pc {
                    Some(t) => (Flow::Branch { target: Pc(t as u32) }, true),
                    None => (Flow::Next, false),
                },
                Gen::Exit { guarded } => (Flow::Exit, guarded),
            };
            let mut defs = ValueSet::EMPTY;
            let mut uses = ValueSet::EMPTY;
            // Registers 0-3 are written or read; 4 and 5 mean "none".
            if *d < 4 && flow == Flow::Next {
                defs.regs.insert(reg(*d));
            }
            if *u < 4 {
                uses.regs.insert(reg(*u));
            }
            // Some writes are guarded (they do not kill), as are branches.
            let guard = (guarded || (i % 3 == 0 && !defs.is_empty())).then_some(*p);
            I { flow, guard, defs, uses }
        })
        .collect();
    K(instrs)
}

/// R10.1, written out again from the spec (not through the trait), so the
/// oracle also checks the trait's successor rule. Node `n` is the exit.
fn succs(k: &K, i: usize) -> Vec<usize> {
    succs_restored(k, i, &[])
}

/// The successors of node `i` in the graph G2 of spec R10.2a: the R10.1
/// successors, plus the exit edge E1 or E2 drops at `i` when `restore[i]`.
fn succs_restored(k: &K, i: usize, restore: &[bool]) -> Vec<usize> {
    let n = k.0.len();
    let mut out = succs_r10_1(k, i);
    if restore.get(i).copied().unwrap_or(false) {
        let to = match k.0[i].flow {
            Flow::Exit => n,
            Flow::Branch { target } => target.index(),
            _ => unreachable!("only exit sites are restored"),
        };
        if !out.contains(&to) {
            out.push(to);
        }
    }
    out
}

/// True if E1 or E2 drops an exit edge at `i`: a guarded `exit`, or a
/// guarded `bra` to an unguarded `exit`.
fn is_exit_site(k: &K, i: usize) -> bool {
    let n = k.0.len();
    let ins = &k.0[i];
    ins.guard.is_some()
        && match ins.flow {
            Flow::Exit => true,
            Flow::Branch { target } => {
                target.index() < n && k.0[target.index()].flow == Flow::Exit && k.0[target.index()].guard.is_none()
            }
            _ => false,
        }
}

fn succs_r10_1(k: &K, i: usize) -> Vec<usize> {
    let n = k.0.len();
    let fall = i + 1; // n when i is the last: the virtual exit
    let ins = &k.0[i];
    let unguarded_exit = |t: usize| t < n && k.0[t].flow == Flow::Exit && k.0[t].guard.is_none();
    match ins.flow {
        Flow::Next => vec![fall],
        Flow::Exit if ins.guard.is_some() => vec![fall],
        Flow::Exit => vec![n],
        Flow::Branch { target } if ins.guard.is_none() => vec![target.index().min(n)],
        Flow::Branch { target } if unguarded_exit(target.index()) => vec![fall],
        Flow::Branch { target } => vec![fall, target.index().min(n)],
        _ => unreachable!("the generator makes no other flow"),
    }
}

/// True if node `i` reaches the exit without passing `d`.
fn reaches_exit_avoiding(k: &K, i: usize, d: usize) -> bool {
    reaches_exit_avoiding_in(k, i, d, &[])
}

/// As [`reaches_exit_avoiding`], in the graph G2 of `restore`.
fn reaches_exit_avoiding_in(k: &K, i: usize, d: usize, restore: &[bool]) -> bool {
    let n = k.0.len();
    let mut seen = vec![false; n + 1];
    let mut stack = vec![i];
    while let Some(x) = stack.pop() {
        if x == d || seen[x] {
            continue;
        }
        if x == n {
            return true;
        }
        seen[x] = true;
        stack.extend(succs_restored(k, x, restore));
    }
    false
}

/// Every node's immediate post-dominator by the definition: `None` when
/// the node cannot reach the exit.
fn oracle_ipdom(k: &K) -> Vec<Option<Node>> {
    oracle_ipdom_in(k, &[])
}

/// The reconvergence point of every node by R10.2 and R10.2a, from the
/// definitions: the immediate post-dominator in the CFG when the node
/// reaches the exit there, else in G2 (the CFG plus the dropped exit edge
/// of every exit site that cannot reach the exit); `None` for the virtual
/// exit and for no path in either graph.
fn oracle_reconvergence(k: &K) -> Vec<Option<Pc>> {
    let n = k.0.len();
    let g1 = oracle_ipdom(k);
    let reaches = |i: usize| reaches_exit_avoiding(k, i, usize::MAX);
    let restore: Vec<bool> = (0..n).map(|i| is_exit_site(k, i) && !reaches(i)).collect();
    let g2 = oracle_ipdom_in(k, &restore);
    let instr = |d: Option<Node>| match d {
        Some(Node::Instr(p)) => Some(p),
        _ => None,
    };
    (0..n).map(|i| if reaches(i) { instr(g1[i]) } else { instr(g2[i]) }).collect()
}

/// [`oracle_ipdom`] in the graph G2 of `restore`.
fn oracle_ipdom_in(k: &K, restore: &[bool]) -> Vec<Option<Node>> {
    let reaches_exit_avoiding = |k: &K, i: usize, d: usize| reaches_exit_avoiding_in(k, i, d, restore);
    let n = k.0.len();
    let node = |d: usize| if d == n { Node::Exit } else { Node::Instr(Pc(d as u32)) };
    // pdom[i]: the nodes on every path from i to the exit, i included.
    let pdom: Vec<Vec<bool>> = (0..=n)
        .map(|i| {
            if i < n && !reaches_exit_avoiding(k, i, usize::MAX) {
                return vec![false; n + 1];
            }
            (0..=n).map(|d| d == i || !reaches_exit_avoiding(k, i, d)).collect()
        })
        .collect();
    (0..n)
        .map(|i| {
            if !pdom[i][n] {
                return None;
            }
            // The closest strict post-dominator d: its own post-dominators
            // are exactly i's strict ones.
            (0..=n)
                .filter(|&d| d != i && pdom[i][d])
                .find(|&d| (0..=n).all(|e| pdom[d][e] == (e != i && pdom[i][e])))
                .map(node)
        })
        .collect()
}

fn oracle_live(k: &K, i: usize, r: RegId) -> bool {
    let n = k.0.len();
    let mut seen = vec![false; n + 1];
    let mut stack = vec![i];
    while let Some(x) = stack.pop() {
        if x == n || seen[x] {
            continue;
        }
        seen[x] = true;
        let ins = &k.0[x];
        if ins.uses.regs.contains(r) {
            return true;
        }
        if ins.guard.is_none() && ins.defs.regs.contains(r) {
            continue;
        }
        stack.extend(succs(k, x));
    }
    false
}

fn check_wto(k: &K, f: &LoopForest) {
    let n = k.0.len();
    let mut seen = vec![false; n];
    for (at, pc) in f.wto().iter().enumerate() {
        assert!(!seen[pc.index()], "{pc} twice in the WTO");
        seen[pc.index()] = true;
        assert_eq!(f.wto_index(*pc), Some(at as u32));
    }
    assert!(seen.iter().all(|&s| s), "every PC is in the WTO");
    for (id, l) in f.loops().iter().enumerate() {
        let r = l.wto_range();
        assert_eq!(f.wto()[r.start as usize], l.header(), "a loop starts with its head");
        if let Some(p) = l.parent() {
            let pr = f.get(p).wto_range();
            assert!(pr.start < r.start && r.end <= pr.end, "loop {id} nests in its parent");
            assert_eq!(l.depth(), f.get(p).depth() + 1);
        }
    }
    for pc in (0..n).map(|i| Pc(i as u32)) {
        // The innermost loop of a PC is the smallest range holding it.
        let at = f.wto_index(pc).unwrap();
        let smallest = f.loops().iter().enumerate().rfind(|(_, l)| l.wto_range().contains(&at));
        assert_eq!(
            f.innermost(pc).map(openximx::analysis::LoopId::index),
            smallest.map(|(id, _)| id),
            "innermost loop of {pc}"
        );
        for s in succs(k, pc.index()).into_iter().filter(|&s| s < n) {
            let to = Pc(s as u32);
            let forward = f.wto_index(to).unwrap() > at;
            assert!(forward || f.is_back_edge(pc, to), "edge {pc} -> {to} is neither forward nor a back edge");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 4000,
        rng_seed: RngSeed::Fixed(0x0A11_A5E5_04AC_0001),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn ipdom_matches_the_definition(raw in prop::collection::vec(gen_instr(), 1..40)) {
        let k = kernel(&raw);
        let pd = PostDominators::new(&Cfg::new(&k));
        let want = oracle_ipdom(&k);
        for (i, w) in want.iter().enumerate() {
            let pc = Pc(i as u32);
            prop_assert_eq!(&pd.ipdom(pc), w, "ipdom of {} in {:?}", pc, k);
            let cfg_succ: Vec<usize> = k.successors(pc).map(|s| match s { Node::Instr(p) => p.index(), Node::Exit => k.0.len() }).collect();
            prop_assert_eq!(cfg_succ, succs(&k, i), "R10.1 successors of {}", pc);
        }
        let per_branch = ipdom(&k);
        let reconv = oracle_reconvergence(&k);
        for (i, r) in per_branch.iter().enumerate() {
            let pc = Pc(i as u32);
            let want = if k.is_cond_branch(pc) { reconv[i] } else { None };
            prop_assert_eq!(*r, want, "reconvergence of {} in {:?}", pc, k);
            prop_assert_eq!(pd.reconvergence(pc), reconv[i], "reconvergence of {} in {:?}", pc, k);
        }
    }

    #[test]
    fn wto_and_loop_forest_are_well_formed(raw in prop::collection::vec(gen_instr(), 1..40)) {
        let k = kernel(&raw);
        check_wto(&k, Analysis::new(&k).loops());
    }

    #[test]
    fn liveness_matches_the_definition(raw in prop::collection::vec(gen_instr(), 1..30)) {
        let k = kernel(&raw);
        let live = Liveness::new(&k, &Cfg::new(&k));
        for i in 0..k.0.len() {
            for r in (0..4).map(reg) {
                prop_assert_eq!(live.live_in(Pc(i as u32)).regs.contains(r), oracle_live(&k, i, r), "{} at {}", r, i);
            }
        }
    }
}

/// The exit rules are exercised: the generator makes E1 and E2 sites.
#[test]
fn the_generator_exercises_both_exit_rules() {
    let raw = [
        (Gen::BraToExit, 0, 9, 9),
        (Gen::Exit { guarded: true }, 0, 9, 9),
        (Gen::Op, 0, 9, 9),
        (Gen::Exit { guarded: false }, 0, 9, 9),
    ];
    let k = kernel(&raw);
    assert_eq!(succs(&k, 0), [1], "E1: only the fall-through");
    assert_eq!(succs(&k, 1), [2], "E2: only the fall-through");
    assert_eq!(oracle_ipdom(&k)[0], Some(Node::Instr(Pc(1))));
    assert_eq!(PostDominators::new(&Cfg::new(&k)).ipdom(Pc(0)), Some(Node::Instr(Pc(1))));
}

/// R10.2a is exercised: a loop whose only way out is a guarded `exit`.
/// 0: @p exit (E2: no edge to the exit); 1: @p bra 3; 2: bra 4; 3: op;
/// 4: bra 0. Nothing reaches the exit in the CFG; in G2 the branch at 1
/// rejoins at 4.
#[test]
fn the_oracle_restores_the_exit_edge_of_an_exit_only_loop() {
    let raw = [
        (Gen::Exit { guarded: true }, 0, 9, 9),
        (Gen::Bra { at: 154, guarded: true }, 1, 9, 9),
        (Gen::Bra { at: 205, guarded: false }, 0, 9, 9),
        (Gen::Op, 0, 9, 9),
        (Gen::Bra { at: 0, guarded: false }, 0, 9, 9),
    ];
    let k = kernel(&raw);
    assert_eq!((succs(&k, 1), succs(&k, 2), succs(&k, 4)), (vec![2, 3], vec![4], vec![0]));
    assert!(oracle_ipdom(&k).iter().all(Option::is_none), "no node reaches the exit in the CFG");
    let want = oracle_reconvergence(&k);
    assert_eq!(want[1], Some(Pc(4)));
    assert_eq!(ipdom(&k)[1], Some(Pc(4)));
    assert_eq!(PostDominators::new(&Cfg::new(&k)).reconvergence(Pc(1)), want[1]);
}

/// The oracle's copy of any view's control flow and data flow.
fn copy(view: &impl CfgView) -> K {
    K((0..view.len() as u32)
        .map(Pc)
        .map(|pc| I {
            flow: view.flow(pc),
            guard: view.guard(pc).map(|g| g.pred.get()),
            defs: view.defs(pc),
            uses: view.uses(pc),
        })
        .collect())
}

/// IPDOM, the WTO and liveness on every kernel of the crate's corpus
/// (`tests/corpus`: simpipe's bundled kernels and the 36 OpenCL kernels'
/// text), assembled by the crate's front end, against the oracles. The
/// whole analysis and the portability lint run on each kernel too.
#[test]
fn analyses_on_the_corpus() {
    let mut files = Vec::new();
    let mut stack = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus"))];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "simt" || x == "ximx") {
                files.push(p);
            }
        }
    }
    files.sort();
    let (mut kernels, mut branches, mut no_exit, mut divergent) = (0, 0, 0, 0);
    let mut spins = 0;
    let mut notes = std::collections::BTreeMap::<String, usize>::new();
    for f in &files {
        let text = std::fs::read_to_string(f).unwrap();
        let asm = openximx::assemble(
            &openximx::SourceFile::new(f.display().to_string(), text),
            &openximx::AsmOptions::default(),
        )
        .unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        for kernel in asm.module.kernels() {
            let k = copy(kernel);
            let a = Analysis::new(kernel);
            let want = oracle_ipdom(&k);
            for (i, w) in want.iter().enumerate() {
                let pc = Pc(i as u32);
                assert_eq!(&a.reconv().ipdom(pc), w, "{}: kernel {}, pc {i}", f.display(), kernel.name());
                if kernel.is_cond_branch(pc) {
                    branches += 1;
                    no_exit += usize::from(w.is_none() && !a.reconv().reaches_exit(pc));
                    divergent += usize::from(a.divergence().is_divergent_branch(pc));
                }
                for r in (0..=254).filter_map(RegId::new) {
                    if k.0.iter().any(|ins| ins.uses.regs.contains(r)) {
                        assert_eq!(
                            a.liveness().live_in(pc).regs.contains(r),
                            oracle_live(&k, i, r),
                            "{}: {r} at {i}",
                            f.display()
                        );
                    }
                }
            }
            check_wto(&k, a.loops());
            spins += a.spin().branches().len();
            let ctx = openximx::lint::PortabilityContext::for_kernel(kernel);
            for n in openximx::lint::portability(kernel, &a, &ctx) {
                *notes.entry(n.code().to_string()).or_default() += 1;
            }
            kernels += 1;
        }
    }
    eprintln!(
        "corpus: {} files, {kernels} kernels, {branches} conditional branches ({divergent} divergent, {no_exit} cannot reach the exit), {spins} jumps back of spin loops, portability notes {notes:?}",
        files.len()
    );
    assert_eq!((files.len(), kernels), (65, 71), "the corpus of tests/corpus/README.md");
    assert_eq!(no_exit, 0, "simpipe's compute_reconvergence differs from R10.2 only for such branches");
    // Loops whose control depends on a value they load: a flag poll, and
    // bounds, neighbours or keys read from memory. The loops that only
    // count, whatever their registers held before, are not among them.
    assert_eq!(spins, 37);
    // X302: message_passing, rodinia BFS_1 and parboil gen_hists (twice,
    // .simt and OpenCL text, for the last two); X301: sg_shuffle_reduce,
    // whose shuffle offset derives from %lid - %lane (uniform per SG, but
    // the lattice has no affine values).
    assert_eq!(notes.get("X302"), Some(&5));
    assert_eq!(notes.get("X301"), Some(&1));
}
