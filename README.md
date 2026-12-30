<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo/openximx-logo-on-dark.svg">
    <img alt="OpenXIMX" src="assets/logo/openximx-logo-on-light.svg" width="420">
  </picture>
</p>

<p align="center">
  <strong>An open ISA and simulator for studying SIMT/ITS/MIMD hybrids with thread migration.</strong>
</p>

<p align="center">
  <a href="LICENSE"><img alt="Licence: GPL-3.0-or-later" src="https://img.shields.io/badge/licence-GPL--3.0--or--later-12A03E"></a>
  <a href="spec/README.md"><img alt="ISA: OpenXIMX 0.1" src="https://img.shields.io/badge/ISA-OpenXIMX%200.1-0E8030"></a>
  <a href="Cargo.toml"><img alt="Rust 1.87 or later" src="https://img.shields.io/badge/rust-1.87%2B-5B6577"></a>
</p>

<p align="center">
  <a href="spec/README.md">Specification</a> ·
  <a href="spec/09-instructions/README.md">Instruction reference</a> ·
  <a href="spec/08-binary-encoding.md">Binary encoding</a> ·
  <a href="DESIGN.md">Design</a> ·
  <a href="docs/README.md">Documentation</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

---

## What and why

OpenXIMX is an open GPU instruction set with its own assembly language,
`.ximx`, and a binary form, `.xbin`. It differs from other GPU ISAs by
treating SIMT, ITS and MIMD as selectable execution modes of one ISA: a
kernel is written once, per thread, and the same kernel runs in every mode
under a written contract that says which results must agree. That turns
hybrid placement, the question of where and when work runs in which mode,
into parameters that can be swept and compared. The simulator is
[simpipe](https://github.com/leondavi/simpipe), which runs OpenXIMX kernels
on its SIMT, ITS, MIMD and hybrid GPU models.

Hybrid SIMT/MIMD machines have been studied before, each as a single
design. OpenXIMX adds an open, configurable model in which the SIMT:MIMD
ratio, the migration cost and the divergence policy are parameters of one
simulator, with the same binary at every point, so placement studies are
reproducible and comparable. It does not claim the first hybrid, the first
spatial mix or the first dynamic migration; [DESIGN.md §1](DESIGN.md#1-positioning)
names the prior work.

## Three modes, one contract

| Mode | Execution |
|---|---|
| **SIMT** | One program counter per sub-group and a reconvergence stack: divergent paths run one after the other and join where they meet. |
| **ITS** | One program counter per lane: lanes at the same PC issue together and reconverge at the same points; progress is yield-based, so one lane may wait on another. |
| **MIMD** | One scalar context per thread: the sub-group is logical, so `%lane`, `%sgsize` and sub-group collectives keep their meaning. |
| **DualFlow** | The hybrid: a SIMT core with scalar contexts beside it. Divergent lanes split off to run as scalar threads and merge back; the SIMT:MIMD ratio, the migration cost and the divergence policy are configuration knobs. |

DualFlow, SIMD and SISD are configurations: each inherits one of the three
columns and must pass that column's conformance tests, so placement never
changes a correct result. Collectives in divergent code give the same
result in every mode, by one rule of dynamic instances
([chapter 11](spec/11-tangled-operations.md)). The contract is
[chapter 2](spec/02-execution-modes.md); placement and migration are
[chapter 15](spec/15-placement-and-migration.md).

## A first kernel

Each thread doubles an even element and triples an odd one, a branch that
diverges inside the sub-group, and then every thread receives the sum over
its sub-group:

```ximx
.ximx 0.1
// Each thread doubles an even element and triples an odd one (a divergent
// branch), then every thread receives the sum over its sub-group.
.kernel mix_sum
    .params buffer, buffer
    ld.arg.u32 r0, [0]          // in
    ld.arg.u32 r1, [1]          // out
    mov.u32 r2, %gid.x
    shl.u32 r2, r2, 2           // byte offset of element i
    add.u32 r3, r0, r2
    ld.global.u32 r4, [r3]      // x = in[i]
    and.u32 r5, r4, 1
    cmp.eq.u32 p0, r5, 0
    @p0 bra EVEN
    mul.u32 r4, r4, 3           // odd: 3x
    bra JOIN
EVEN:
    shl.u32 r4, r4, 1           // even: 2x
JOIN:
    sgreduce.add.u32 r6, r4     // reconverged: sum over the sub-group
    add.u32 r3, r1, r2
    st.global.u32 [r3], r6
    exit
```

Under simpipe, `-m all` runs it in all three modes and compares them:

```sh
simpipe gpu mix_sum.ximx --block 32 --buffer u32:32:iota --buffer u32:32:zero -m all
```

The comparison ends with `buffers after the launch: identical under every
model`. Every element of the output holds 1248, which is
2·(0+2+…+30) + 3·(1+3+…+31), while the cycles, the issue slots and the SIMD
efficiency differ from mode to mode. The test `tests/readme.rs` assembles
this kernel, lints it, and checks its canonical text and its round trip
through the binary form.

## Features

- **Specification** ([spec/](spec/README.md)): eighteen chapters and five
  appendices, written to the standard of published ISA manuals. Normative
  rules carry stable anchors, nine figures show the modes, the instruction
  word, the container, reconvergence and DualFlow, and every example kernel
  is a file that a test assembles.
- **Per-instruction reference** ([chapter 9](spec/09-instructions/README.md)):
  every instruction in one template (syntax, operands, types, modifiers,
  encoding, semantics in pseudocode, per-mode behaviour, memory ordering,
  exceptions, unit, energy, example), and the [opcode map](spec/09-instructions/opcode-map.md).
  It is generated from the crate's instruction tables, and a test fails if
  the committed pages differ.
- **Binary form** ([chapter 8](spec/08-binary-encoding.md),
  [crate reference](docs/reference/binary-form.md)): fixed 128-bit
  little-endian instruction words with every operand field at a fixed
  position, exactly one valid encoding per instruction, and the `.xbin`
  container with a section table and a CRC-32. The decoder checks every
  byte in a fixed order and then runs the validator the text front end
  uses, in time and memory linear in the file size.
- **Toolchain** ([reference](docs/reference/tools.md)): the `.ximx` front
  end, whose diagnostics carry a stable code, an exact span and a "did you
  mean" suggestion; a canonical text emitter whose output re-assembles to
  the same module; a formatter that keeps comments; a linter; the
  instruction tables and their JSON rendering.
- **Analyses and portability lints** ([reference](docs/reference/analysis.md)):
  the control-flow graph with its two exit rules, reconvergence points, loop
  nesting, divergence, spin loops and liveness, written once against a trait
  that simpipe implements too; the mode-portability notes X301-X305; a JSON
  report.
- **Conformance suite** ([conformance/](conformance/README.md)): 224 tests
  of the contract, the text form, numerics, memory litmus tests, barriers,
  progress and undefined behaviour, each citing the rules it checks, and 166
  cases of the binary form, in a written format
  ([FORMAT.md](conformance/FORMAT.md)). The implementation-neutral runner
  `openximx::conform` checks the toolchain kinds by itself and drives any
  simulator that implements its `Target` trait over that simulator's
  configuration points, with human, JSON and JUnit reports.
- **Hybrid research tool** (in simpipe): the DualFlow model and its knobs,
  spatial and temporal placement, `simpipe gpu sweep` over presets,
  configuration keys and modes, and fair energy and area accounting
  ([DESIGN.md §6](DESIGN.md#6-the-hybrid-research-tool)).

## Repository layout

| Path | Contents |
|---|---|
| [`spec/`](spec/README.md) | the ISA specification: chapters 0-17, appendices A-E, figures, the generated chapter 9 |
| [`src/`](src/lib.rs) | the `openximx` crate: front end, IR and validator, emitter, binary form, diagnostics, formatter, linter, tables, analyses |
| [`src/bin/gen-spec.rs`](src/bin/gen-spec.rs) | writes chapter 9, appendix C and the generated tables of chapters 6 and 8 |
| [`conformance/`](conformance/README.md) | the conformance suite |
| [`tests/`](tests/) | integration tests: round trips, the corpus, the binary form, diagnostics, analyses, the specification kept in sync |
| [`examples/spec/`](examples/spec/) | every example kernel of the specification |
| [`docs/`](docs/README.md) | the tutorial, the how-to guides and the reference pages for the binary form, the tools and the analyses |
| [`benches/`](benches/) | encoder, decoder and analysis benchmarks |
| [`assets/logo/`](assets/logo/README.md) | the logo and how to use it |

## Getting started

### Build and test the crate

OpenXIMX needs Rust 1.87 or later. Its only dependencies are `serde`,
`serde_json` and `toml`.

```sh
git clone https://github.com/leondavi/openximx
cd openximx
cargo build
cargo test                            # unit, integration and doc tests
cargo run --bin gen-spec -- --check   # the generated specification is up to date
make -C spec check                    # anchors and cross-references (needs Python 3)
cargo bench --bench encode_decode     # encoder and decoder throughput
```

### Use it from Rust

```toml
[dependencies]
openximx = { git = "https://github.com/leondavi/openximx" }
```

```rust
use openximx::diag::{self, Style};
use openximx::{assemble, decode, encode, to_text, AsmOptions, DecodeOptions, SourceFile};

fn main() -> Result<(), openximx::Error> {
    let src = SourceFile::new(
        "scale.ximx",
        ".ximx 0.1
.kernel scale
    .params buffer
    ld.arg.u32 r0, [0]
    mov.u32 r1, %gid.x
    shl.u32 r1, r1, 2
    add.u32 r0, r0, r1
    ld.global.f32 r2, [r0]
    mul.f32 r2, r2, 2.0
    st.global.f32 [r0], r2
    exit
",
    );

    // Text to IR, through the front end and the shared validator.
    let module = assemble(&src, &AsmOptions::default())?.module;

    // The canonical text re-assembles to the same module (source lines aside).
    let text = SourceFile::new("scale.ximx", to_text(&module));
    assert!(assemble(&text, &AsmOptions::default())?.module.eq_except_lines(&module));

    // IR to the binary form and back; only the canonical encoding is accepted.
    let bytes = encode(&module)?;
    let back = decode(&bytes, DecodeOptions::new().check_canonical(true))?;
    assert_eq!(back, module);

    // Errors carry a stable code, a span and a suggestion.
    let typo = SourceFile::new("typo.ximx", ".ximx 0.1\n.kernel k\n    mvo r1, 2\n");
    let err = assemble(&typo, &AsmOptions::default()).unwrap_err();
    let line = diag::render(err.first(), &typo, Style::Short);
    assert!(line.contains("E103"));
    println!("{line}");
    Ok(())
}
```

`cargo test` compiles and runs this example as a doctest. The public API is
listed in [DESIGN.md §3.4](DESIGN.md#34-public-api-surface-of-the-crate).

### Use it with simpipe

simpipe brings OpenXIMX in as a git submodule at `openximx/` and fetches it
when it builds. The OpenXIMX commands need simpipe v0.2.0, which is
not released yet:

```sh
simpipe ximx check kernel.ximx         # assemble and lint: codes, carets, suggestions
simpipe ximx check --format json kernel.ximx
simpipe ximx fmt --write kernel.ximx   # the canonical layout, comments kept
simpipe ximx explain E103              # what a code means, an example and the fix
simpipe ximx disasm --source kernel.ximx
simpipe gpu kernel.ximx -m its         # one mode: sisd, simt, its, mimd or dualflow
simpipe gpu kernel.ximx -m all         # SIMT, ITS and MIMD, compared
```

A sweep runs a kernel at every point of presets, configuration values and
modes, one CSV row per point:

```sh
simpipe gpu sweep mix_sum.ximx --block 32 --buffer u32:32:iota --buffer u32:32:zero \
    -m simt,its,mimd -s warp_size=16,32 --csv sweep.csv
```

## Documentation

Start with the [documentation index](docs/README.md). To learn the
language, follow the tutorial [Writing OpenXIMX kernels](docs/guides/writing-ximx.md);
to use the toolchain from Rust, [Using the crate](docs/guides/using-the-crate.md);
to test an implementation, [Running and writing conformance tests](docs/guides/conformance.md).

| Document | Contents |
|---|---|
| [Specification](spec/README.md) | the normative ISA: modes, program model, state, types, formats, text and binary forms, control flow, collectives, synchronization, memory model, progress, placement, versions, conformance |
| [Instruction reference](spec/09-instructions/README.md) | one entry per instruction, and the [opcode map](spec/09-instructions/opcode-map.md) |
| [Binary encoding](spec/08-binary-encoding.md) | the instruction word, field encodings, illegal encodings, the `.xbin` container, decode pseudocode |
| [The binary form in the crate](docs/reference/binary-form.md) | `encode`, `decode`, guarantees, the decoder's checks and their order, throughput |
| [Diagnostics, linter, formatter, tables](docs/reference/tools.md) | the toolchain modules |
| [Analyses](docs/reference/analysis.md) | `CfgView`, reconvergence, divergence, liveness, the portability notes |
| [Diagnostic codes](spec/appendix-c-diagnostics.md) | every code with its explanation, an example and the fix |
| [DESIGN.md](DESIGN.md) | architecture, the three-mode contract, the hybrid tool, the binary form, design choices |
| [CONTRIBUTING.md](CONTRIBUTING.md) | the quality standard, commit rules, adding an instruction |
| [Conformance](conformance/README.md) | the suite's directories and conventions; [FORMAT.md](conformance/FORMAT.md) gives the test format and how to run the suite |
| [CHANGELOG.md](CHANGELOG.md) | changes per release |

## Status

The current version is 0.1.0, the first one, for simpipe v0.2.0. While the
major version is 0, a new minor version may change the language: a `.ximx` or
`.xbin` file is read only by implementations of its own version
([chapter 16](spec/16-versions-and-capabilities.md)).

**OpenXIMX 0.1.0, in this repository:**

- the full specification: eighteen chapters and five appendices, with the
  three-mode contract, the memory model, forward progress, placement and
  migration, the binary form and conformance;
- the `openximx` crate: the `.ximx` front end, the IR and its validator,
  the canonical emitter, the binary encoder and decoder, diagnostics with
  their catalogue, the formatter, the linter, the instruction tables, the
  normative analyses and the portability notes;
- the instruction reference and the other generated chapters, kept in
  step with the tables by a test;
- the conformance suite (224 tests and 167 binary-form cases) and its
  implementation-neutral runner. `cargo test` runs every static,
  diagnostic and binary-form case through the runner and passes every
  conformance kernel through `.xbin` and back;
- the documentation: a tutorial, how-to guides and reference pages.

**In simpipe v0.2.0**, which is not released yet: OpenXIMX kernels, as `.ximx` text or `.xbin`
binaries, run under SIMT, ITS, MIMD, SISD, SIMD and DualFlow. DualFlow splits
divergent lanes off to its scalar contexts and merges them back, with
configurable split and merge costs and divergence policies, one of which
follows the kernel's placement hints. `.relaxed` accesses and cumulative
releases follow the memory model of chapter 13, and a kernel that declares
`.progress sg` is refused (E603) by a configuration that cannot give it
that progress. Collectives follow the dynamic-instance rule in every mode,
detectors report livelocks and undefined barrier arrivals that they recognise, and `simpipe ximx
conform` runs the conformance suite at every point.

The [changelog](CHANGELOG.md) records what each change added.

## Citing

If you use OpenXIMX in your research, please cite it with the metadata in
[CITATION.cff](CITATION.cff); GitHub shows it under "Cite this repository".

## Licence

OpenXIMX is free software: you can redistribute it and/or modify it under
the terms of the GNU General Public License as published by the Free
Software Foundation, either version 3 of the License, or (at your option)
any later version. See [LICENSE](LICENSE). Licensing metadata is in the
[REUSE](REUSE.toml) format; the test corpus includes third-party kernels
under their own licences ([LICENSES/](LICENSES/)).
