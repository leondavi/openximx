<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<!-- SPDX-FileCopyrightText: David Leon -->

# OpenXIMX documentation

The documentation is split by what you want to do. The
[specification](../spec/README.md) is the normative definition of the ISA;
everything here explains it, shows how to use it, or describes the crate.

## Learn: a tutorial

- [Writing OpenXIMX kernels](guides/writing-ximx.md): a first kernel,
  divergence and the three execution modes, sub-group and work-group
  collectives, and the tools that keep kernels tidy.

## Do: how-to guides

- [Using the `openximx` crate](guides/using-the-crate.md): assemble and
  report errors, lint and format, find reconvergence points and divergent
  branches, encode and decode `.xbin`, and run the conformance suite
  against your own implementation.
- [Running and writing conformance tests](guides/conformance.md): run the
  suite, read its result, write a test, declare an implementation.

## Look up: reference

| Page | Contents |
|---|---|
| [Instruction reference](../spec/09-instructions/README.md) | one entry per instruction: syntax, operands, encoding, semantics, behaviour per mode; the [opcode map](../spec/09-instructions/opcode-map.md) |
| [Diagnostic codes](../spec/appendix-c-diagnostics.md) | every code with its explanation, an example and the fix |
| [Diagnostics, linter, formatter and tables](reference/tools.md) | the toolchain modules of the crate |
| [Static analyses](reference/analysis.md) | `CfgView`, reconvergence, divergence, liveness, the portability notes X301-X305, the `analyze-1` report |
| [The binary form](reference/binary-form.md) | `encode`, `decode`, the decoder's checks and their order, throughput |
| [Conformance test format](../conformance/FORMAT.md) | format 1 of the test and points files, the kinds, statuses and reports (normative) |
| [Binary encoding](../spec/08-binary-encoding.md) | the instruction word, the field encodings and the `.xbin` container |

## Understand: explanation

- [Execution modes](../spec/02-execution-modes.md): the three contract
  columns and the configurations that inherit them.
- [Tangled operations](../spec/11-tangled-operations.md): why a collective
  in divergent code gives the same result in every mode.
- [Placement and migration](../spec/15-placement-and-migration.md):
  hybrids, hints and what migration may and may not change.
- [DESIGN.md](../DESIGN.md): the architecture of the crate, the decisions
  behind the ISA, the hybrid research tool and its positioning against
  prior work.
