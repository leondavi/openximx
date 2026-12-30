// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Host cost of the analyses, in nanoseconds per instruction.
//!
//! A std-only harness (`harness = false`), so the crate keeps its
//! dev-dependencies light on the shared build host. Inputs:
//!
//! - the largest kernel of the crate's corpus `tests/corpus` (rodinia
//!   `lud_perimeter`, 440 instructions), or of the directories in
//!   `OPENXIMX_CORPUS` when set;
//! - synthetic kernels of 440 and 16,000 instructions: nested loops with
//!   lane-dependent exits, if/else blocks, loads, a spin loop and
//!   collectives, so every analysis has work to do.
//!
//! Run with `cargo bench --bench analysis`. Kernels are read by a generic
//! text reader that classifies operands by their spelling (`rN`, `pN`,
//! `%lane`), enough for timing but not a front end.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "timings and instruction counts far below the precision limits"
)]

use openximx::analysis::{Analysis, CfgView, Effects, Flow, Guard, ValueSet, ValueSource};
use openximx::ids::{Pc, PredId, RegId};
use openximx::lint::portability::{portability, PortabilityContext};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::hint::black_box;
use std::time::Instant;

struct Ins {
    flow: Flow,
    guard: Option<Guard>,
    defs: ValueSet,
    uses: ValueSet,
    source: ValueSource,
    effects: Effects,
}

struct TextKernel(Vec<Ins>);

impl CfgView for TextKernel {
    fn len(&self) -> usize {
        self.0.len()
    }
    fn flow(&self, pc: Pc) -> Flow {
        self.0[pc.index()].flow
    }
    fn guard(&self, pc: Pc) -> Option<Guard> {
        self.0[pc.index()].guard
    }
    fn defs(&self, pc: Pc) -> ValueSet {
        self.0[pc.index()].defs
    }
    fn uses(&self, pc: Pc) -> ValueSet {
        self.0[pc.index()].uses
    }
    fn value_source(&self, pc: Pc) -> ValueSource {
        self.0[pc.index()].source
    }
    fn effects(&self, pc: Pc) -> Effects {
        self.0[pc.index()].effects
    }
}

fn add_operand(set: &mut ValueSet, op: &str) {
    for tok in op.split(|c: char| !c.is_ascii_alphanumeric()) {
        if let Some(n) = tok.strip_prefix('r').and_then(|n| n.parse::<u8>().ok()).and_then(RegId::new) {
            set.regs.insert(n);
        } else if let Some(n) = tok.strip_prefix('p').and_then(|n| n.parse::<u8>().ok()).and_then(PredId::new) {
            set.preds.insert(n);
        }
    }
}

/// Reads one kernel's lines.
fn read(lines: &[&str]) -> TextKernel {
    let mut labels = BTreeMap::new();
    let mut body: Vec<(String, Option<String>)> = Vec::new();
    for raw in lines {
        let mut s = raw.split("//").next().unwrap_or("").trim();
        while let Some((l, rest)) = s.split_once(':').filter(|(l, _)| !l.is_empty() && !l.contains(' ')) {
            labels.insert(l.to_string(), body.len());
            s = rest.trim();
        }
        if !s.is_empty() && !s.starts_with('.') {
            body.push((s.to_string(), None));
        }
    }
    body.push(("exit".to_string(), None));
    let instrs = body
        .iter()
        .map(|(text, _)| {
            let (guard, s) = match text.strip_prefix('@') {
                Some(rest) => {
                    let (g, rest) = rest.split_once(' ').unwrap_or((rest, ""));
                    let negated = g.starts_with('!');
                    let pred = g.trim_start_matches(['!', 'p']).parse().ok().and_then(PredId::new);
                    (pred.map(|pred| Guard { pred, negated }), rest.trim())
                }
                None => (None, text.as_str()),
            };
            let (mn, ops) = s.split_once(char::is_whitespace).unwrap_or((s, ""));
            let base = mn.split('.').next().unwrap_or("");
            let ops: Vec<&str> = ops.split(',').map(str::trim).filter(|o| !o.is_empty()).collect();
            let flow = match base {
                "bra" => Flow::Branch { target: Pc(*labels.get(ops[0]).unwrap_or(&0) as u32) },
                "exit" | "ret" => Flow::Exit,
                _ => Flow::Next,
            };
            let no_dst = matches!(base, "st" | "red" | "bra" | "exit" | "bar" | "barrier" | "membar" | "fence" | "nop");
            let (mut defs, mut uses) = (ValueSet::EMPTY, ValueSet::EMPTY);
            for (k, op) in ops.iter().enumerate() {
                if k == 0 && !no_dst {
                    add_operand(&mut defs, op);
                } else if base != "bra" {
                    add_operand(&mut uses, op);
                }
            }
            let memory = mn.contains("global") || mn.contains("shared") || mn.contains("local");
            let effects = match base {
                "ld" if memory => Effects::MEMORY_READ,
                "atom" => Effects::MEMORY_READ | Effects::ATOMIC,
                "red" => Effects::ATOMIC,
                "shfl" | "vote" | "sgshuffle" | "sgvote" | "sgreduce" | "sgscan" => Effects::SG_COLLECTIVE,
                "wgreduce" | "wgscan" | "wgbcast" => Effects::WG_COLLECTIVE,
                "bar" | "barrier" => Effects::BARRIER,
                _ => Effects::NONE,
            };
            let lane_dependent = ["%tid", "%lid", "%gid", "%lane", "%laneid"].iter().any(|s| text.contains(s));
            let source = match base {
                "ld" if !memory => ValueSource::Uniform,
                "ld" | "atom" | "shfl" | "sgshuffle" | "sgscan" => ValueSource::Varying,
                "vote" | "sgvote" | "sgreduce" | "wgreduce" | "wgbcast" => ValueSource::Collective,
                _ if lane_dependent => ValueSource::Varying,
                _ => ValueSource::Operands,
            };
            Ins { flow, guard, defs, uses, source, effects }
        })
        .collect();
    TextKernel(instrs)
}

/// A synthetic kernel of about `n` instructions.
fn synthetic(n: usize) -> String {
    let mut s = String::from("ld.arg r0, [0]\nmov r1, %lane\nmov r2, 0\n");
    let mut i = 0;
    while s.lines().filter(|l| !l.ends_with(':')).count() < n {
        let _ = write!(
            s,
            "OUT{i}:\nmov r3, 0\nIN{i}:\nadd r3, r3, 1\nld.global.u32 r4, [r0]\nadd r2, r2, r4\ncmp.lt.u32 p0, r3, r1\n\
             @p0 bra IN{i}\ncmp.eq.u32 p1, r2, 7\n@p1 bra ELSE{i}\nadd r5, r2, 1\nsgreduce.add.u32 r6, r5\nbra JOIN{i}\n\
             ELSE{i}:\nadd r5, r2, 2\nbarrier.wait 0\nJOIN{i}:\nSPIN{i}:\natom.global.cas.b32 r7, [r0], 0, 1\n\
             cmp.ne.u32 p2, r7, 0\n@p2 bra SPIN{i}\nadd r8, r8, 1\ncmp.lt.u32 p3, r8, 4\n@p3 bra OUT{i}\n"
        );
        i += 1;
    }
    s
}

/// Median nanoseconds of `f` over `runs` runs.
fn time(runs: usize, mut f: impl FnMut()) -> f64 {
    let mut t: Vec<f64> = (0..runs)
        .map(|_| {
            let t0 = Instant::now();
            f();
            t0.elapsed().as_nanos() as f64
        })
        .collect();
    t.sort_by(f64::total_cmp);
    t[t.len() / 2]
}

fn bench(name: &str, k: &TextKernel) {
    let n = k.len() as f64;
    let runs = if k.len() > 2000 { 21 } else { 201 };
    let per = |ns: f64| ns / n;
    let all = time(runs, || {
        black_box(Analysis::new(black_box(k)));
    });
    let a = Analysis::new(k);
    let lint = time(runs, || {
        black_box(portability(k, &a, &PortabilityContext::new()));
    });
    let cfg = time(runs, || {
        black_box(openximx::analysis::Cfg::new(black_box(k)));
    });
    let reconv = time(runs, || {
        black_box(openximx::analysis::PostDominators::new(a.cfg()));
    });
    let loops = time(runs, || {
        black_box(openximx::analysis::LoopForest::new(a.cfg()));
    });
    let div = time(runs, || {
        black_box(openximx::analysis::Divergence::new(k, a.cfg(), a.reconv()));
    });
    let spin = time(runs, || {
        black_box(openximx::analysis::SpinLoops::new(k));
    });
    let live = time(runs, || {
        black_box(openximx::analysis::Liveness::new(k, a.cfg()));
    });
    println!(
        "{name:<28} {:>6} instrs | ns/instr: all {:>6.1}  cfg {:>5.1}  reconv {:>5.1}  loops {:>5.1}  divergence {:>6.1}  \
         spin {:>5.1}  liveness {:>5.1}  lint {:>5.1}",
        k.len(),
        per(all),
        per(cfg),
        per(reconv),
        per(loops),
        per(div),
        per(spin),
        per(live),
        per(lint)
    );
}

fn main() {
    let dirs = std::env::var("OPENXIMX_CORPUS")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus").to_string());
    {
        let mut best: Option<(usize, String, TextKernel)> = None;
        let mut stack: Vec<std::path::PathBuf> = dirs.split(':').map(Into::into).collect();
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if !p.extension().is_some_and(|x| x == "simt" || x == "ximx") {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap_or_default();
                let lines: Vec<&str> = text.lines().collect();
                let starts: Vec<usize> = lines
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| l.trim_start().starts_with(".kernel"))
                    .map(|(i, _)| i)
                    .collect();
                for (j, &s) in starts.iter().enumerate() {
                    let e = starts.get(j + 1).copied().unwrap_or(lines.len());
                    let k = read(&lines[s..e]);
                    if best.as_ref().is_none_or(|(n, ..)| k.len() > *n) {
                        let name = lines[s].trim().trim_start_matches(".kernel").trim().to_string();
                        best = Some((k.len(), name, k));
                    }
                }
            }
        }
        if let Some((_, name, k)) = best {
            bench(&format!("corpus: {name}"), &k);
        }
    }
    for n in [440, 16_000] {
        let text = synthetic(n);
        let lines: Vec<&str> = text.lines().collect();
        bench("synthetic", &read(&lines));
    }
}
