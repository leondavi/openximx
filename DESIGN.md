# OpenXIMX design

| | |
|---|---|
| Describes | OpenXIMX 0.1: the ISA, its specification, the toolchain crate, the binary form, the conformance suite, and how the simulator [simpipe](https://github.com/leondavi/simpipe) runs it. |
| Status | Informative. The normative text is the [specification](spec/README.md); where the two differ, the specification is right. |

This document explains how OpenXIMX is built and why. It is for readers who want the reasons behind the specification, and for contributors who need to know where something belongs.

## Contents

1. [Positioning](#1-positioning)
2. [Principles](#2-principles)
3. [Architecture](#3-architecture)
4. [The three-mode contract](#4-the-three-mode-contract)
5. [Memory, synchronization and progress](#5-memory-synchronization-and-progress)
6. [The hybrid research tool](#6-the-hybrid-research-tool)
7. [The binary form](#7-the-binary-form)
8. [Design choices](#8-design-choices)
9. [How the parts are kept consistent](#9-how-the-parts-are-kept-consistent)
10. [Limits of this version](#10-limits-of-this-version)
11. [References](#11-references)

---

## 1. Positioning

OpenXIMX is one GPU ISA whose execution mode is a choice of the machine, not of the program. SIMT, ITS and MIMD are modes of the same ISA, and hybrids of them are configurations of one simulator, so the question of where and when work should run in which mode can be measured.

- **One ISA, one binary, modes chosen by configuration.** A kernel is written once, per thread. The configuration selects how threads share issue slots. Instructions, memory hierarchy and statistics are the same in every mode.
- **A written contract makes "same results" precise.** Three columns, SIMT, ITS and MIMD, each have defined semantics (section 4). Every other configuration (SIMD, SISD, DualFlow) inherits a column and must pass that column's conformance tests.
- **Placement is the subject of study.** The SIMT:MIMD ratio (within a core and across cores), the migration cost and the divergence policy are parameters of one simulator (section 6).

Hybrid SIMT/MIMD machines have been studied as single designs: partitionable SIMD/MIMD systems (PASM [1]), multi-path and variable-width warps [2, 3], and an RTL coupling of SIMT and scalar cores [4] built on Vortex [5]. OpenXIMX contributes an open, configurable model in which the ratio, the migration cost and the divergence policy are parameters, and in which the same binary runs at every point under a written contract, so that placement studies can be reproduced and compared. It does not claim the first hybrid, the first spatial mix or the first dynamic migration.

---

## 2. Principles

- **Results do not depend on the mode.** Collectives give the same values in every mode, also in divergent code. Modes differ in timing and in forward progress, and nowhere else.
- **Undefined behaviour is listed, and reported where it can be recognised.** Appendix A of the specification lists every case that is not defined. Some cases go unreported: data races, and some undefined barrier arrivals ([section 10](#10-limits-of-this-version)).
- **One source of truth.** Encodings, signatures, the opcode map and the instruction reference come from one set of tables in the crate.
- **The definition does not depend on the simulator.** The specification, the toolchain and the conformance suite need no simpipe. Another implementation can take part by providing a target for the conformance runner.
- **OpenXIMX stands beside `.simt`.** simpipe's older `.simt` language and its assembler are unchanged. OpenXIMX has its own front end, and both lower to the same engine representation.

---

## 3. Architecture

### 3.1 Two repositories, one responsibility each

| Repository | Owns | Does not own |
|---|---|---|
| **openximx** (crate `openximx`, no simpipe dependency) | The specification; the `.ximx` front end (lexer, parser, diagnostics); the IR (OXIR); the binary encoder and decoder; the canonical text emitter; formatter; linter; the instruction tables; the normative analyses (CFG, reconvergence, loop nesting, divergence, spin loops, liveness); the conformance suite and its implementation-neutral runner; examples; guides. | Execution, timing, energy, scheduling, statistics, sweeps. |
| **simpipe** | The engine and every execution mode (SIMT, ITS, MIMD, DualFlow; SIMD and SISD as configurations); lowering from OXIR to the engine's kernels; the `.simt` assembler; the OpenCL and SPIR-V translator; the conformance target; the hybrid parameters, accounting and sweeps; command line, Python and user interface. | The ISA definition. |

The specification can be checked without simpipe: every `static`, `diagnostic` and `encoding` conformance test runs inside the crate.

### 3.2 Front ends, IR and lowering

```
                 openximx crate                                   simpipe
 .ximx text ──► syntax::{lexer,parser} ──┐
                                         ├──► ir::Module ──► ximx::lower ──► gpu::Kernel ──► engine
 .xbin bytes ─► encoding::decode ────────┘     │   ▲                         ▲       (SIMT / ITS /
                                               │   │                         │        MIMD / DualFlow)
                emit::to_text ◄────────────────┘   │                         │
                encoding::encode ◄─────────────────┘                         │
 .simt text ─────────────────────────────────────────────────── gpu::asm ────┤
 .cl / .spv ─────────────────────────────────────────────────── gpu::spirv ──┘
                                                                     │
                              ximx::annotate (every path) ◄──────────┘
                              uses openximx::analysis via ximx::cfg_view
```

Rules:

1. **One engine representation.** `gpu::Kernel` and `gpu::Instr` are the superset that every front end lowers to. OXIR is the ISA's own IR, in the crate; `ximx::lower` is one exhaustive `match` per OXIR enum. A feature that the engine lacks is refused with an error, never approximated.
2. **The `.simt` front end is separate and unchanged.** No OpenXIMX rule changes what a `.simt` file means.
3. **Reconvergence is held together by a differential test.** simpipe keeps its own function, because the `.simt` path depends on it. The crate holds the normative computation with the two exit rules (spec chapter 10) and a brute-force oracle. A test compares the two on every kernel of the corpus.
4. **Annotation is shared.** After any front end has assembled a kernel, `ximx::annotate` attaches the analysis results that the engine needs (loop nesting and weak topological order for dynamic instances, divergence, spin loops, liveness). It runs `openximx::analysis` through an implementation of the trait `CfgView`. This adds metadata to `.simt` kernels without changing the language or its listings.
5. **Hints are a side table.** `bra.thin` and `bra.wide` (section 6.4) are stored beside the instructions, keyed by PC, in both representations. Comparing two kernels ignores them, and nothing functional reads them.

### 3.3 Module and file layout: the openximx repository

```
openximx/
├── spec/             the normative specification (spec/README.md); figures/ and tools/ hold its generators
├── conformance/      the tests (.ximx + .toml), FORMAT.md, points/, schema/
├── docs/             guides/ (tutorial and how-to), reference/ (tools, analyses, binary form)
├── examples/spec/    every example kernel of the specification; a test assembles each one
├── assets/logo/      the logo and its exports
├── src/
│   ├── lib.rs        the crate's table of contents, ISA_VERSION, FORMAT_VERSION
│   ├── error.rs      Error (a list of diagnostics) and Result
│   ├── span.rs       source files, byte spans, the map from instructions to source
│   ├── ids.rs        newtypes: Pc, RegId, PredId, ChanId, LitIndex, KernelId, LaneMask
│   ├── ir/           OXIR: modules, kernels, instructions, operands, types, hints; validate/ holds the
│   │                 validity rules V-1 to V-22 that text and binary share
│   ├── syntax/       the .ximx front end: lexer, literals, directives, modifiers, operand binding, parser
│   ├── tables/       the instruction tables: signatures, encodings, contract classes, reference text;
│   │                 render/ generates chapter 9, the opcode map and appendix C from them
│   ├── encoding/     the .xbin form: instruction word, decode table, container, encoder, decoder
│   ├── emit.rs       the canonical text emitter
│   ├── half.rs       binary16 and bfloat16 conversion for immediates
│   ├── fmt.rs        the formatter: layout only, comments kept
│   ├── lint/         the linter: reachability, definite assignment, style, hints, portability notes
│   ├── diag/         diagnostics, their codes, the catalogue behind `explain`, renderers, suggestions
│   ├── analysis/     CFG, reconvergence, loops, divergence, spin loops, liveness, the analyze-1 report
│   ├── conform/      the conformance runner: test format, points, sweeps, judging, reports
│   ├── trace.rs      reserved for the vocabulary of mode events in traces
│   └── bin/          gen-spec, which regenerates the generated parts of the specification
├── tests/            round trips, fuzzing, diagnostics, analysis oracles, the static conformance cases,
│                     and the check that generated text matches the tables
└── benches/          encoder and decoder throughput
```

Every module starts with a documentation comment that says what it does and which section of the specification it implements. Files are split by concern and stay short enough to read in one sitting.

The library depends on `serde`, `serde_json` and `toml` only: JSON reports and the conformance files. `proptest` is a development dependency.

### 3.4 Public API surface of the crate

The public API is small. Everything else is `pub(crate)`, and public enums that may grow are `#[non_exhaustive]`.

```rust
pub const ISA_VERSION: Version;            // 0.1
pub const FORMAT_VERSION: Version;         // the .xbin container, 1.0
pub use error::{Error, Result};
pub use span::{LineCol, SourceFile, SourceMap, Span};
pub use syntax::{assemble, AsmOptions, Assembly};    // Assembly carries the warnings
pub use emit::{instr_texts, to_text};                // instr_texts: one line per PC, for listings
pub use encoding::{decode, encode, DecodeOptions};
pub mod ids;                               // Pc, RegId, PredId, ChanId, LitIndex, KernelId, LaneMask
pub mod ir;                                // Module, Kernel, Instr, Opcode, Operand, Ty, Version, ...
pub mod diag;                              // Diagnostic, Severity, render, render_json, explain
pub mod fmt;                               // format(&SourceFile, &FormatOptions)
pub mod lint;                              // lint, check, portability
pub mod tables;                            // reference(), lookup(), entries()
pub mod analysis;                          // CfgView, ipdom, loops, divergence, spin_loops, liveness, report
pub mod conform;                           // load, run, Target, Point, Outcome, Report
pub mod trace;                             // mode events (reserved)
```

Some items are public because a user outside the crate needs them:

- `diag::{codes, Code, Stage, CodeInfo, Example, catalogue}`: the codes that tools match on, and the catalogue that `simpipe ximx explain` prints.
- `lint::{check, LintOptions}` and `lint::portability::{PortabilityContext, PortabilityNote}`: a whole check in one call, and the context that the X3xx notes need.
- `fmt::FormatOptions`: the option that rewrites older spellings to the primary ones.
- `tables::{entries, lookup, info, InstrInfo, Form, Section, sreg, directive, spelling, render, timing}`: the data from which instruction references and editor grammars are made. The encoding, contract and semantics columns stay private; their published form is chapter 9 of the specification.
- `SourceMap::{instr, labels, kernel}`: where a kernel, an instruction or a label came from.

### 3.5 The simulator's side

| Part of simpipe | What it does for OpenXIMX |
|---|---|
| `simpipe-core/src/ximx/` | loads `.ximx` and `.xbin`, lowers OXIR, implements `CfgView`, attaches the analysis results, provides the conformance target |
| `simpipe-core/src/gpu/` | the engine: the modes, dynamic instances, barriers with their detectors, the livelock detector, energy and area accounting, sweeps |
| `simpipe-core/src/gpu/sm/dualflow/` | the hybrid mode: split state, policy, merging, migration cost, scalar issue, statistics |
| `simpipe ximx` | checking, formatting, assembling, disassembling and analysing kernels, and running the conformance suite |
| `simpipe gpu sweep`, `simpipe.gpu.sweep()` | parameter sweeps from the command line and from Python |

### 3.6 How simpipe obtains the crate

Every way of building or installing simpipe obtains OpenXIMX without a manual step. One commit is pinned, and two mechanisms use it:

1. **A Cargo git dependency, pinned by revision.** Cargo fetches it on every build and install, so a plain `git clone` without submodules builds.
2. **A submodule at `openximx/`, at the same commit,** for people who edit both repositories together, for the documentation build and for browsing.
3. **A pin check** in simpipe fails if the submodule and the Cargo revision differ.
4. **Local editing** uses Cargo's `[patch]` from a configuration file that git ignores; a script in simpipe turns it on and off. No release build depends on it.
5. **The conformance files** are read from the crate's own directory (`openximx::conform::suite_dir()`), which exists in Cargo's checkout and in the submodule, so the suite runs with either.
6. simpipe's workspace excludes the directory `openximx`, and this crate declares an empty workspace of its own, so neither is taken for a member of the other.

---

## 4. The three-mode contract

Normative text: chapters [2](spec/02-execution-modes.md), [10](spec/10-control-flow.md), [11](spec/11-tangled-operations.md) and [14](spec/14-forward-progress.md), and [appendix A](spec/appendix-a-undefined.md).

### 4.1 Columns and configurations

| Column | Definition |
|---|---|
| **SIMT** | One PC per sub-group (SG) and a reconvergence stack. Divergent paths run one after another; the order is implementation-defined. |
| **ITS** | One PC per lane. Lanes at the same PC are issued together; lanes wait for each other at reconvergence points; progress is yield-based. |
| **MIMD** | One scalar context per thread. The SG is logical: `%lane` and `%sgsize` keep their meaning, and SG collectives are a rendezvous of the logical SG. |

SIMD, SISD and DualFlow are **configurations** that inherit a column. SIMD and DualFlow without splitting inherit SIMT. DualFlow with splitting inherits ITS. DualFlow with every lane scalar, and SISD, inherit MIMD; SISD has weakly parallel progress. A configuration must pass every conformance test of its column except those on progress. That is what makes the hybrid tool trustworthy: placement never changes a correct result.

### 4.2 Control flow and reconvergence

- The CFG is at instruction level and has two exit rules. A guarded `bra` to an unguarded `exit` has only its fall-through edge, and a guarded `exit` has only its fall-through edge. Without them, one lane's early exit would remove the reconvergence point of every branch before it.
- The **reconvergence point** of a conditional branch is its immediate post-dominator in that CFG, or none. It says where SIMT and ITS may hold lanes. It does not say which lanes execute a collective together (section 4.3).
- Divergence never changes a value except through collectives.

### 4.3 Dynamic instances and collectives

Two live threads of one SG execute the same dynamic instance of a collective if and only if they reach it with equal iteration counts of every loop that encloses it (spec R11.1).

This is in substance the maximal converged-with relation of LLVM's *Convergence And Uniformity* [6], and it gives the dynamic instances of SPIR-V [7] a definition that can be computed. Iterations are counted by the feedback edges of a weak topological order of the CFG [8], so the rule also covers irreducible loops.

- **Which branch a thread took does not matter.** A rule that also compared branches would split threads after a `break`, `continue` or `return` inside an `if`, and after `a || b`, where the source keeps them together.
- **An ordinary reconvergence stack does not compute the rule.** It fails already for a `continue`. Section 10.6 of the specification shows the cases and gives an ordered stack that always computes it.
- **Participants** are the threads of the instance whose guard is true. The others receive nothing.
- **Values are fixed.** `sgshuffle` returns the source lane's value if that lane participates, and the caller's own value otherwise. Ballot bit *i* is lane *i*. `sgreduce` and `sgscan` combine in ascending lane order, one lane after another for `.f32`, so that floating-point results are identical in every mode.
- **Completion.** An instance fires when every live thread that can still join it has arrived or exited. A thread can still join if its iteration counts over the common loops are lexicographically less, or are equal and the CFG leads to the instruction without a new iteration of those loops. Threads that already have their result can therefore go on, and a sibling that spins on that result ends in ITS and MIMD.
- `tmac` is the one exception between modes: it needs lanes that execute together, so MIMD refuses it at launch.

### 4.4 Declarations and the launch check

- `.progress sg` declares that a kernel needs independent progress between the threads of one SG, for example for a lock between lanes. A `.model` list is also accepted and means a progress class at least as strong as the weakest mode it lists.
- The launch check looks at the mode and at the configuration. DualFlow without splitting has the progress of SIMT, so `.progress sg` is refused there with E603.

### 4.5 What is not defined

Almost everything is defined, including integer division by zero, saturating conversions and shuffles from a lane that does not participate. **Erroneous**, so the launch stops: a barrier count that is not a multiple of `%sgsize` or exceeds the work-group, a 32-bit ballot in an SG of more than 32 lanes, `tmac` in MIMD or SISD. **Implementation-defined:** `%sgsize` (1 to 64), registers per thread, local memory size. **Undefined:** non-uniform barrier arrivals, most of which detectors can report, and data races, whose effects are bounded (section 5.1).

---

## 5. Memory, synchronization and progress

Normative text: chapters [12](spec/12-synchronization.md), [13](spec/13-memory-model.md), [14](spec/14-forward-progress.md) and [15](spec/15-placement-and-migration.md); terms in the [vocabulary](spec/vocabulary.md).

### 5.1 Memory model

- **Scoped release consistency**, with cumulative causality as in PTX [9, 10] and scope inclusion as in the heterogeneous-race-free models [11, 12]. The scopes `.sg ⊂ .wg ⊂ .dev ⊂ .sys` are logical and never name a core or a mode.
- Plain `ld` and `st` are weak. Strong are `.relaxed`, `.acquire` and `.release` accesses, atomics, fences, barriers and launch boundaries. `.cg` is a cache hint and orders nothing.
- The axioms are coherence, atomicity of read-modify-writes, no load buffering (`po ∪ rf` is acyclic, which is stronger than PTX), one total order of the `.sc` fences, causality, and eventual visibility of strong writes within their scope.
- **Races are bounded.** A racing read returns some value that was written to that location. A race-free program has only sequentially consistent results, and the same set of allowed results in every mode.
- **The model has no mode parameter.** Moving a thread between modes is not a synchronization event.

### 5.2 Barriers and synchronization

- Barriers are per thread. An arrival is a release and a completed wait is an acquire, each at the scope of its own instruction; a bare barrier has scope `.wg`. Work-group collectives order memory like a bare barrier. SG collectives order nothing.
- **Uniform arrivals are defined in every mode** (B-4a). The arrivals of an SG are uniform when they have equal iteration counts and no arrival can be reached from another one in the same iteration. A barrier on both sides of an `if` is the usual case.
- **Every other arrival of an SG is undefined** (B-4b), and detectors report the cases they recognise. `sync_check = count`, the default, counts them and warns once per launch; `strict` stops the launch; `off` does neither.
- A deadlock, a barrier that can never fill, and a second arrival of one thread in the same phase are reported as errors.

### 5.3 Forward progress

| Level | SIMT, SIMD | ITS, DualFlow with splitting | MIMD | SISD, MIMD with the `serial` policy |
|---|---|---|---|---|
| inside an SG | none | yield-based | concurrent | weakly parallel |
| between the SGs of a work-group | concurrent while resident | same | same | same |
| between work-groups | bound by occupancy; a cooperative launch makes all resident | same | same | same |

DualFlow gives the progress of ITS only while it can split, which needs a free scalar context (R14.10). Published work on GPU progress models [13, 14] discusses such classes.

A livelock is erroneous. simpipe stops a launch when, for a configurable number of cycles, no thread has made progress and every running thread spins on state that does not change.

### 5.4 Migration

A split or a merge orders nothing, is no arrival and unblocks nobody. Which SG, work-group, barrier phase and pending collective a thread belongs to is a property of the thread and does not change. Its outstanding accesses move with it. If a migration changes the coherence domain, it acts as a fence of that thread at the smallest scope that covers both places, and its cycles count as migration cost. Threads stay in their home SG in this version, which keeps barrier counting by SG exact.

---

## 6. The hybrid research tool

simpipe's hybrid mode is called DualFlow. A sub-group runs as SIMT, and lanes that diverge can be split off to scalar contexts and merged back. The parameters below are configuration keys of simpipe. They are not part of the ISA, and none of them changes a correct result.

### 6.1 Namespace

`exec_model = "dualflow"` with the table `[gpu.dualflow]` configures one core. `gpu.cu_modes`, and `model` and `cus` of a launch in a plan, place work across cores and over time.

### 6.2 The SIMT:MIMD ratio

| Key | Values (default) | Meaning |
|---|---|---|
| `dualflow.scalar_issue` | 0..=16 (2) | scalar issues per scheduler per cycle, after the SIMT issue; 0 is pure SIMT |
| `dualflow.scalar_alus` | 0..=16 (0 = `scalar_issue`) | one-lane ALUs per scheduler |
| `dualflow.scalar_contexts` | 0..=4096 (0 = `warp_size`) | scalar contexts per scheduler |
| `dualflow.lane_budget` | `extra`, `carved` (`extra`) | `carved` takes the scalar ALUs out of the SIMT lanes, for comparisons with equal lanes |
| `gpu.cu_modes` | such as `"simt:12,mimd:4"` | groups of cores with a mode each: spatial placement |
| `model`, `cus` of a launch | a mode; a group or range of cores | temporal and spatial placement; one mode per launch |

### 6.3 The migration cost

| Key | Values (default) | Meaning |
|---|---|---|
| `dualflow.split_cycles`, `merge_cycles` | 0..=1000 (2, 1) | front-end redirect |
| `dualflow.state` | `home_lane`, `copy` (`home_lane`) | with `copy`, a split or merge also costs ⌈(4·R_live + 1) / `migrate_bytes_per_cycle`⌉ cycles, where R_live is the number of live registers |
| `dualflow.migrate_bytes_per_cycle` | 1..=1024 (16) | used with `copy` |
| `dualflow.drain` | `carry`, `wait` (`carry`) | loads in flight move with the lanes, or the first scalar issue waits for them |

Splits, merges and copied bytes also have an energy cost, in the GPU's energy table.

### 6.4 The divergence policy, and merging

| Key | Values (default) | Meaning |
|---|---|---|
| `dualflow.policy` | see below (`threshold`) | who decides to split |
| `dualflow.split_lanes` | 0..=`warp_size` (0 = `scalar_issue`) | split a group of at most this many lanes |
| `dualflow.loop_split_lanes`, `loop_backedges`, `max_depth` | | further triggers, for long loops and deep nesting |
| `dualflow.static_fraction`, `static_select`, `seed` | | which threads run scalar under `static` |
| `dualflow.merge` | `ipdom`, `eager`, `never` (`ipdom`) | merge at the reconvergence point; also when the PCs meet; never |
| `dualflow.min_residency` | cycles (0) | how long a split lane stays scalar at least |

| Policy | Behaviour |
|---|---|
| `threshold` | splits groups that are small enough |
| `static` | a fixed share of threads runs scalar from dispatch, as in the loosely coupled design of [4] |
| `oracle` | decides from the per-branch profile of an earlier SIMT run; a reference, not an upper bound, since a threshold tuned to one kernel can beat it |
| `hinted` | follows `bra.thin` and `bra.wide`; other branches use `threshold` unless the analysis proves them uniform |
| `never` | the same as `scalar_issue = 0`: identical to SIMT |
| `always` | splits at dispatch and never merges, which is close to MIMD |

Collectives and barriers follow sections 4.3 and 5.2: the SIMT group and the scalar lanes of an SG are members of one instance, and a collective never forces lanes at different PCs to merge.

**Placement hints** never change a result (spec chapter 15). An implementation may ignore them, and conformance tests check that results do not depend on them.

### 6.5 Fair accounting

Comparing modes is only useful if each one pays for what it uses.

- SIMT and scalar issues are priced separately, and front-end leakage grows with the number of issue units.
- Splits, merges and migrated bytes cost energy.
- An area table in relative units allows comparisons at equal lanes, equal issue width and equal area, after the iso-area method of Lee et al. [15]. simpipe's default areas are estimates, not measurements, so a study should check how sensitive its results are to them.

### 6.6 Sweeps

`simpipe gpu sweep` and `simpipe.gpu.sweep()` run a kernel or a plan over any set of keys, write one row per point and launch, and can check that every point gives the same buffers. Speedups are summarised with the geometric mean [16]. simpipe's `examples/gpu/hybrid/study1` is a worked study: the same binaries in several modes, over the ratio, the migration cost and the policy.

### 6.7 What the hybrid mode must satisfy

These checks are numbered so that tests can cite them. The numbers are not those of the memory model's axioms in spec chapter 13.

| Check | Statement |
|---|---|
| A1 | `policy = never` and `scalar_issue = 0` are identical to SIMT, bit for bit. |
| A2 | With every lane scalar, the results are those of MIMD. |
| A3 | A branch whose paths have A and B instructions, with *k* lanes on the split path and *s* scalar issues per cycle, costs about max(A, ⌈k/s⌉·B) cycles plus the split and the merge. |
| A4 | `if (lane < 4) sgreduce` completes with SIMT's result while lanes are split. |
| A5 | A lock between the lanes of one SG completes when splitting is on and a scalar context is free. |
| A6 | Buffers are identical under all policies, with hints honoured, ignored or removed. |
| A7 | The statistics add up: issues, lanes, splits, merges and migration cost agree with each other. |
| A8 | Merging memory accesses keeps the order of loads and stores of one SG to one address. |
| A9 | A barrier completes exactly once when lanes are split. |
| A10 | `static` with a fraction of 0 is identical to `never`; `oracle` is compared with `threshold`. |
| A11 | `lane_budget = carved` lowers the SIMT ALU throughput by the lanes it takes. |
| A12 | Results are deterministic and do not depend on the number of host threads. |

---

## 7. The binary form

Normative text: [chapter 8](spec/08-binary-encoding.md). Text is the primary interchange form, and the binary form `.xbin` is a second, exact one.

- **Fixed 128-bit instruction words**, four little-endian 32-bit words. Every operand field sits at the same position in every instruction, which keeps decoding simple, as RISC-V does for its register fields [17].
- **Fields:** major opcode, function code, type, rounding direction, guard, vector width, memory flags, five operand slots (a kind and an 8-bit value each) and one inline 32-bit literal.
- **Literals** are raw 32-bit patterns, so NaN payloads and -0.0 survive. An instruction holds one inline; more come from a pool per kernel of up to 255 entries.
- **Registers** are r0 to r254, and predicates p0 to p7. The text form has the same limits.
- **Branches** hold a signed offset in instruction words. Reconvergence points are not encoded; the reader computes them with the normative analysis.
- **One validator, two forms.** The decoder first turns bits into IR values or rejects them. Then the validator that the text front end uses checks the result and reports the same codes. The IR holds no spelling, so the round trip is equality of the IR.
- **Exactly one encoding.** Reserved and unused bits must be zero, decoders reject every other word, and the all-zero and all-ones words are illegal. So `encode(decode(w)) = w`.
- **The container** has a signature in the style of PNG [18], versions, a section table with required and optional sections, a CRC-32 that is checked before any structure is read, a kernel table and a string table. A decoder checks every count and offset against the file size before it allocates memory.
- **Timing does not depend on the encoding.** A `.xbin` kernel and its `.ximx` source give identical results and statistics in simpipe.
- **Room to grow** is reserved explicitly: opcodes, type codes, an operand kind and flag bits (chapter 8, section 8.12).

For comparison: PTX is a virtual ISA without a binary form. NVIDIA does not document its machine encoding; microbenchmarks found one 128-bit word per instruction in Volta [19]. AMD GPUs also allow one literal per instruction [20].

---

## 8. Design choices

### 8.1 The split threshold is a number of lanes

`split_lanes` is a lane count and not a share of the warp. Take a branch whose wide path has A instructions and whose thin path has B, with *k* lanes on the thin path and *s* scalar issues per cycle. On a single warp, splitting is faster than SIMT when max(A, ⌈k/s⌉·B) + split + merge < A + B. With *k* ≤ *s* and A ≥ B the thin path is hidden behind the wide one, so the default threshold is *s*. A share would silently change its meaning with the warp size.

### 8.2 SISD and SIMD are configurations

The contract has three columns. SISD is MIMD with a serial thread policy, and SIMD is SIMT with static divergence costs and a scalar unit driven by the divergence analysis. Users still select them by name. As columns, they would have added rules and tests without distinct semantics.

### 8.3 One namespace for hybrids

All parameters of the hybrid core are in `[gpu.dualflow]`, and placement across cores is in `gpu.cu_modes` and the launch plan. A second namespace for loosely coupled designs would have doubled validation and documentation. Such a design is a point of the same space, with `policy = static`.

### 8.4 Divergent collectives are defined, most divergent barriers are not

A collective needs only the threads of one SG, and each mode can wait for exactly those that can still arrive. So its value can be the same everywhere. A barrier counts threads across the work-group. A SIMT machine cannot let one lane pass a reconvergence point ahead of its siblings, so a general per-thread barrier would exclude such machines. OpenXIMX therefore defines the uniform cases, which include the common `if`/`else`, and provides detectors for the rest.

### 8.5 The crate defines, the simulator executes

The crate holds everything that defines or processes the ISA without running it. simpipe holds everything that executes, times, measures or sweeps. Another simulator, or hardware, can use the crate and the suite as they are.

### 8.6 A pinned dependency and a submodule

A submodule alone would break a plain clone and an installation from a source package. A Cargo dependency alone would make it hard to edit both repositories together. simpipe uses both, at one commit, with a check (section 3.6).

### 8.7 Hints are written as modifiers and stored outside the instruction

`bra.thin` is easy to read where the branch is. But a hint does not change what the instruction means, so it is not part of the instruction in the IR. Two kernels that differ only in hints are equal, and in a `.xbin` file the hints are an optional section that a reader may skip.

### 8.8 Progress requirements are declared

A kernel with a lock between lanes ends in ITS and can hang in SIMT. A list of mode names cannot express that for a hybrid, whose progress depends on its configuration. `.progress sg` states the requirement itself, and an implementation can check it before the launch.

### 8.9 A 32-bit ballot is refused for wide sub-groups

In an SG of more than 32 lanes, `sgvote.ballot.b32` would drop votes silently. OpenXIMX refuses it at launch and offers `.b64`.

---

## 9. How the parts are kept consistent

- The opcode map, the instruction reference, the tables of chapters 6 and 8, appendix C and the decode table are generated from `src/tables/` and `src/diag/`. A test fails if the committed text differs.
- Every conformance test cites the rules it checks. A tool verifies that each cited anchor exists and lists the rules that no test cites.
- Every example kernel of the specification and the guides is assembled by a test.
- Expectations in the conformance suite are derived by hand from the specification, never copied from an implementation's output.
- The analyses are compared with brute-force oracles on small control-flow graphs.
- [CONTRIBUTING.md](CONTRIBUTING.md) lists the checks to run and explains how to add an instruction.

---

## 10. Limits of this version

- Programs, roles and channels have a syntax and reserved opcodes, but no complete semantics. They cannot be launched and have no binary form.
- `sgsync`, collectives with a member mask, and token barriers (`mbar.*`) are reserved, not defined.
- One launch runs in one mode, and threads do not migrate between sub-groups.
- The barrier detectors do not recognise every undefined arrival. For example, lanes of one SG that wait at two different barrier ids are reported in SIMT, but not in ITS and MIMD.
- There is no detector for data races, and no machine-readable form of the memory model.
- MISD is not covered.
- simpipe's fetch model does not depend on the size of the binary form.
- While the major version is 0, a new minor version may change the language (spec R16.2a).

---

## 11. References

[spec/references.md](spec/references.md) lists every source of the specification and says how each was verified. This document cites:

1. H. J. Siegel, L. J. Siegel, F. C. Kemmerer, P. T. Mueller, H. E. Smalley, S. D. Smith, "PASM: A Partitionable SIMD/MIMD System for Image Processing and Pattern Recognition", *IEEE Transactions on Computers* C-30(12), 1981, pp. 934-947. doi:10.1109/TC.1981.1675732.
2. A. ElTantawy, J. W. Ma, M. O'Connor, T. M. Aamodt, "A Scalable Multi-Path Microarchitecture for Efficient GPU Control Flow", HPCA 2014, pp. 248-259. doi:10.1109/HPCA.2014.6835936.
3. T. G. Rogers, D. R. Johnson, M. O'Connor, S. W. Keckler, "A Variable Warp Size Architecture", ISCA 2015, pp. 489-501. doi:10.1145/2749469.2750410.
4. S. Chetput et al., "Integrating RISC-V SIMT and Scalar Cores: Loosely to Tightly Coupled", in *High Performance Computing. ISC High Performance 2024 International Workshops*, LNCS, Springer, 2024, pp. 339-353. doi:10.1007/978-3-031-73716-9_24.
5. B. Tine, K. P. Yalamarthy, F. Elsabbagh, H. Kim, "Vortex: Extending the RISC-V ISA for GPGPU and 3D-Graphics", MICRO 2021, pp. 754-766. doi:10.1145/3466752.3480128.
6. LLVM Project, *Convergence And Uniformity*. https://llvm.org/docs/ConvergenceAndUniformity.html.
7. Khronos Group, *SPIR-V Specification*, version 1.6 (unified), section 2.2. https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html.
8. F. Bourdoncle, "Efficient chaotic iteration strategies with widenings", in *Formal Methods in Programming and Their Applications*, LNCS 735, Springer, 1993. doi:10.1007/BFb0039704.
9. NVIDIA, *Parallel Thread Execution ISA*, version 9.5, section 8. https://docs.nvidia.com/cuda/parallel-thread-execution/index.html.
10. D. Lustig, S. Sahasrabuddhe, O. Giroux, "A Formal Analysis of the NVIDIA PTX Memory Consistency Model", ASPLOS 2019, pp. 257-270. doi:10.1145/3297858.3304043.
11. D. R. Hower, B. A. Hechtman, B. M. Beckmann, B. R. Gaster, M. D. Hill, S. K. Reinhardt, D. A. Wood, "Heterogeneous-Race-Free Memory Models", ASPLOS 2014, pp. 427-440. doi:10.1145/2541940.2541981.
12. B. R. Gaster, D. Hower, L. Howes, "HRF-Relaxed: Adapting HRF to the Complexities of Industrial Heterogeneous Memory Models", *ACM TACO* 12(1), 2015. doi:10.1145/2701618.
13. T. Sorensen, H. Evrard, A. F. Donaldson, "GPU Schedulers: How Fair Is Fair Enough?", CONCUR 2018, LIPIcs 118, 23:1-23:17. doi:10.4230/LIPIcs.CONCUR.2018.23.
14. T. Sorensen, L. F. Salvador, H. Raval, H. Evrard, J. Wickerson, M. Martonosi, A. F. Donaldson, "Specifying and Testing GPU Workgroup Progress Models", *Proc. ACM Program. Lang.* 5(OOPSLA), 2021. doi:10.1145/3485508.
15. Y. Lee, R. Avizienis, A. Bishara, R. Xia, D. Lockhart, C. Batten, K. Asanović, "Exploring the Tradeoffs between Programmability and Efficiency in Data-Parallel Accelerators", ISCA 2011, pp. 129-140. doi:10.1145/2000064.2000080.
16. P. J. Fleming, J. J. Wallace, "How Not to Lie with Statistics: The Correct Way to Summarize Benchmark Results", *Communications of the ACM*, 1986, pp. 218-221. doi:10.1145/5666.5673.
17. A. Waterman, K. Asanović, et al. (eds.), *The RISC-V Instruction Set Manual, Volume I: Unprivileged Architecture*. https://github.com/riscv/riscv-isa-manual.
18. W3C, *Portable Network Graphics (PNG) Specification (Third Edition)*, sections 5.2 to 5.5. https://www.w3.org/TR/png-3/.
19. Z. Jia, M. Maggioni, B. Staiger, D. P. Scarpazza, "Dissecting the NVIDIA Volta GPU Architecture via Microbenchmarking", arXiv:1804.06826, 2018.
20. LLVM Project, *Syntax of AMDGPU Instruction Operands*, entry "literal". https://llvm.org/docs/AMDGPUOperandSyntax.html.
