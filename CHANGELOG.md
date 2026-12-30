<!--
SPDX-License-Identifier: GPL-3.0-or-later
SPDX-FileCopyrightText: David Leon
-->

# Changelog

All notable changes to OpenXIMX, its specification and its toolchain crate are
recorded here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the crate follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
The specification and the crate share one version. Its first two numbers are the
ISA version that a file declares (`.ximx 0.1`); spec chapter 16 defines it.

## Unreleased

OpenXIMX 0.1.0, the first version of the ISA, for simpipe v0.2.0. While the major
version is 0, a new minor version may change the language, and an implementation
reads files of its own version only (spec R16.2a): it refuses a `.ximx` file of
another version with E601 and a `.xbin` file with E803.

### The specification (`spec/`)

- Eighteen chapters and five appendices. Every normative rule has a stable anchor
  (`spec/anchors.txt`), and every example kernel is a tested file.
- **One contract, three execution modes**: SIMT (a reconvergence stack), ITS (one
  program counter per lane) and MIMD (one scalar context per thread). SISD, SIMD
  and the DualFlow hybrid are configurations that inherit a mode.
- **Collectives in divergent code** (R11.1). Two lanes of a sub-group execute an
  instruction together, as one *dynamic instance*, when they have gone round every
  loop that encloses it equally often. Which branches they took does not matter.
  - A collective in the body of a `break` lies outside the loop, so lanes that
    leave in different iterations execute it together. Section 11.7, derivation 3,
    shows how a front end keeps such a body in the loop.
  - A reconvergence stack at immediate post-dominators does not give these
    instances for every kernel. Section 10.6 describes an ordered stack that does.
  - An instance waits for every lane that can still join it, and executes once.
- **Reconvergence** (chapter 10): the immediate post-dominator in an
  instruction-level control-flow graph with two exit rules, also for loops whose
  only ways out are early exits (R10.2a).
- **Barriers** (chapter 12). The arrivals of a sub-group are defined when they are
  uniform, for example a barrier on both sides of an `if` (B-4a, B-4c). Other
  arrivals are undefined, and detectors report those they recognise.
- **The memory model** (chapter 13): scoped release consistency with `.relaxed`
  loads and stores, cumulative releases and sequentially consistent fences.
- **Forward progress** (chapter 14): a progress class for every mode, `.progress sg`
  for kernels that need progress between the lanes of a sub-group, checked at
  launch (E603), and the livelock report.
- **Placement** (chapter 15): the hints `bra.thin` and `bra.wide`, which never
  change a result, and the rules of migration between modes.
- **The binary form `.xbin`** (chapter 8): fixed 128-bit instruction words with
  exactly one encoding each, in a checked container. The container has its own
  version, 1.0.
- The instruction reference (chapter 9), the encoding tables and the diagnostic
  codes (appendix C) are generated from the crate's tables.
- MIMD programs with roles and channels, `sgsync` and `mbar.*` are reserved for
  later versions.

### The `openximx` crate

- `assemble`: the `.ximx` front end, with a code, a byte span and a help text for
  every error, "did you mean" suggestions and a source map. Older spellings of
  simpipe's kernels are accepted and give the same IR (appendix D).
- `ir`: the OpenXIMX IR. Its builders run the validity rules V-1 to V-22, which the
  text and binary forms share. `ir::Version::reads` holds the version rule.
- `to_text` and `instr_texts`: the canonical text, which assembles back to the same
  module.
- `encode` and `decode`: the binary form. Decoding is O(file size) on any input.
- `diag`: the catalogue of codes, each with an explanation, an example and the fix,
  and renderers for the terminal, for editors and as JSON.
- `lint` and `fmt`: the linter (W and N codes), the portability notes X301 to X305,
  and the formatter, which keeps comments.
- `analysis`: the normative analyses behind the trait `CfgView`: control flow and
  reconvergence, loop nesting, divergence with gathering points, spin loops and
  liveness, and the `analyze-1` report.
- `tables`: the instruction tables, with `gen-spec`, which generates the reference
  parts of the specification.
- `conform`: the conformance runner. It judges the suite on any implementation that
  provides a `Target`, and reports as text, JSON and JUnit.
- The dependencies are `serde`, `serde_json` and `toml`.

### The conformance suite (`conformance/`)

- 224 tests and 167 binary-form cases in a written format
  (`conformance/FORMAT.md`), each citing the rules it checks. They cover the
  contract, control flow, collectives, text and binary forms, numerics,
  memory-model litmus tests, barriers, progress, declarations and undefined
  behaviour.
- The points that simpipe declares: SIMT, ITS, MIMD, SISD, SIMD and three DualFlow
  configurations.

### Documentation

- A tutorial, guides to the crate and to the conformance suite, and reference pages
  for the tools, the analyses and the binary form (`docs/`).
- `DESIGN.md` explains the architecture and the reasons for the main choices.
