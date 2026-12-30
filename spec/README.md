# The OpenXIMX specification

| | |
|---|---|
| Version | 0.1.0; defines ISA version 0.1 |
| Status | First version, for simpipe v0.2.0. Chapter 9, appendix C, the opcode map and code tables of chapter 8 and the format-class and type-set tables of chapter 6 are generated from the crate's tables by `cargo run --bin gen-spec`; `tests/spec_in_sync.rs` fails if they differ from the generator's output. |
| Licence | GPL-3.0-or-later ([LICENSE](../LICENSE)). |
| Citing | [CITATION.cff](../CITATION.cff) |

The specification is written to the standard of published ISA manuals (the RISC-V unprivileged manual, the PTX ISA, the SPIR-V specification). It is normative where it says so; notes, rationale and examples are informative. BCP 14 key words (RFC 2119, RFC 8174) are normative only in capitals.

## Chapters

| # | File | Content |
|---|---|---|
| 0 | [00-front-matter.md](00-front-matter.md) | status, versioning of this document, key words, normative and informative text, notation for pseudocode and bit fields |
| 1 | [01-introduction.md](01-introduction.md) | goals, positioning, non-goals, readers, relation to simpipe's `.simt` |
| 2 | [02-execution-modes.md](02-execution-modes.md) | the three contract columns SIMT, ITS, MIMD; configurations that inherit a column |
| 3 | [03-program-model.md](03-program-model.md) | grid, WG, SG, thread; logical SG in MIMD; launch, parameters (ABI), residency; `.model` and `.progress` |
| 4 | [04-architectural-state.md](04-architectural-state.md) | registers, predicates, special registers, per-thread / SG / WG / device state per mode, memory spaces, address size, alignment |
| 5 | [05-types-and-numerics.md](05-types-and-numerics.md) | integer and floating-point types, packed forms, rounding, NaN, denormals, conversions, immediate extension |
| 6 | [06-instruction-formats.md](06-instruction-formats.md) | the IR: instruction, operand kinds and order, guards, modifier groups, type suffixes, vector and packed operands |
| 7 | [07-text-format.md](07-text-format.md) | lexical rules, EBNF grammar, directives, decode rules (lexer, parser, operand binding, validation, in order), canonical text form and round trip |
| 8 | [08-binary-encoding.md](08-binary-encoding.md) | instruction word, opcode map, field encodings, literals, canonical form, illegal encodings, the `.xbin` container, decode pseudocode |
| 9 | [09-instructions/](09-instructions/README.md) | the per-instruction reference, **generated** from `src/tables/` |
| 10 | [10-control-flow.md](10-control-flow.md) | CFG, exit rules, reconvergence (IPDOM), convergence, worked CFGs |
| 11 | [11-tangled-operations.md](11-tangled-operations.md) | dynamic instances, participants, SG and WG collectives, results |
| 12 | [12-synchronization.md](12-synchronization.md) | barriers, split barriers, `grid.sync`, channels, the ordering each implies, diagnostics |
| 13 | [13-memory-model.md](13-memory-model.md) | scopes, orders, relations, axioms, races, litmus tests |
| 14 | [14-forward-progress.md](14-forward-progress.md) | progress classes per mode, residency, cooperative launch, declarations, livelock |
| 15 | [15-placement-and-migration.md](15-placement-and-migration.md) | placement hints, hybrid configurations, migration rules |
| 16 | [16-versions-and-capabilities.md](16-versions-and-capabilities.md) | `.ximx` versions, capabilities (`requires`), deprecation, stability promises |
| 17 | [17-conformance.md](17-conformance.md) | what conformance means, how to run the suite, columns and points |
| A | [appendix-a-undefined.md](appendix-a-undefined.md) | every defined, implementation-defined, erroneous and undefined case |
| B | [appendix-b-matrix-fragments.md](appendix-b-matrix-fragments.md) | `tmac` fragment layouts |
| C | [appendix-c-diagnostics.md](appendix-c-diagnostics.md) | every diagnostic code, **generated** from `src/diag/codes.rs` and `src/diag/catalogue/` |
| D | [appendix-d-legacy-simt.md](appendix-d-legacy-simt.md) | relation to simpipe's `.simt`; accepted older spellings |
| E | [appendix-e-changes.md](appendix-e-changes.md) | change log per version |
| — | [vocabulary.md](vocabulary.md) | defined terms |
| — | [references.md](references.md) | every cited source, verified |

## The per-instruction reference template

Every instruction page in chapter 9 has the same sections in the same order. The pages are generated from `src/tables/` by `cargo run --bin gen-spec`; `tests/spec_in_sync.rs` fails if a committed page differs from the generator's output or if a table entry lacks a required section.

```text
### <mnemonic> — <one-line summary>

Syntax          the text forms, with every modifier group in brackets
Operands        table: slot (D, S0..S3), role, allowed kinds, types
Types           the allowed type suffixes and the default
Modifiers       each group, its values and their meaning
Encoding        OPC, SUB layout and values, allowed TY / RND / VN / MEM, operand signature (chapter 8)
Semantics       pseudocode in the notation of chapter 0, per participating lane
Modes           contract class (Lane | SgTangled | WgTangled | Barrier | Grid | Channel | Memory | Extension)
                and the list of mode exceptions (empty for all but `tmac` under MIMD)
Memory and sync ordering and scope effects (chapter 13), or "none"
Exceptions      defined, implementation-defined, erroneous and undefined cases, linked to appendix A
Unit            functional unit and pipeline class; default latency and issue cost under simpipe's
                presets, with the config keys that change them (informative)
Energy          energy class and the simpipe energy-table entry (informative)
Since           the .ximx version that introduced it; capability, if any
Example         a kernel fragment that a test assembles, encodes, decodes and runs
```

## Figures

| Figure | Chapter | Content |
|---|---|---|
| F1 | 2 | the three columns and the configurations that inherit them |
| F2 | 4 | architectural state per thread, SG, WG and device, per mode |
| F3 | 8 | the 128-bit instruction word, field by field |
| F4 | 8 | the `.xbin` container: header, section table, sections |
| F5 | 10 | the eight worked CFGs with their reconvergence points, including both exit rules |
| F6 | 10 | the SIMT reconvergence stack over an if/else and a loop |
| F7 | 11 | dynamic instances in a loop with a divergent `if` |
| F8 | 13 | litmus shapes MP, SB, LB, IRIW, WRC, CoRR with their forbidden outcomes |
| F9 | 15 | a DualFlow split and merge on one SG, with migration costs |

Figures are SVG in `figures/`, generated from text sources committed next to them (Graphviz `.dot`, or a dependency-free Python script); `make -C spec/figures` regenerates all of them. F5 is computed from the worked kernels in `examples/spec/`.

## Anchors and tools

Every normative rule has an anchor (`{#prefix-name}`, chapter 0 R0.1). `anchors.txt` lists them and is generated by `python3 spec/tools/gen-anchors.py`, which also fails on a duplicate anchor or rule number, rule numbers out of document order, a reference to an undefined anchor, rule or section, a missing example or figure file, or a requirement keyword without an anchor. `make -C spec check` runs it in check mode for CI. `spec/tools/enc-examples.py` recomputes chapter 8's worked examples from the field layout alone.

## Examples

Every example kernel in the specification is a complete file in `examples/spec/<chapter>-<name>.ximx`, with its expected output in a header comment. `tests/encoding_roundtrip.rs` assembles each one and passes it through the binary form and back, and the behaviour each one shows is checked by the conformance tests that cite the same rules.
