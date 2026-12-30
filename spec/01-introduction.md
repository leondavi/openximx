# 1. Introduction

## 1.1 What OpenXIMX is

OpenXIMX is an open GPU instruction set with one written contract for three execution modes: SIMT (one program counter per sub-group and a reconvergence stack), ITS (one program counter per lane) and MIMD (one scalar context per thread). A kernel is written once, per thread, in one text form (`.ximx`) or one binary form (`.xbin`), and runs unchanged in every mode; the mode is chosen by the implementation's configuration.

The author's positioning statement:

> "OpenXIMX would differ by treating SIMT, ITS and MIMD as selectable execution modes of one ISA, and by studying hybrid placement."

The reference implementation is simpipe, a cycle-level simulator that runs every mode and the hybrid DualFlow configuration in one engine. The ISA, this specification, the toolchain and the conformance suite live in the openximx repository; execution, timing and energy belong to implementations.

## 1.2 Goals

1. **One ISA, selectable modes.** The same binary runs in SIMT, ITS and MIMD. Instructions, the memory model and the results of tangled operations are the same in every mode (chapters 9, 11 and 13).
2. **Defined semantics per mode where modes may differ.** Modes differ only in timing and forward progress, and chapter 14 defines each mode's progress class.
3. **A research tool for hybrid placement.** A hybrid configuration inherits a column and must pass that column's conformance tests, so a placement study never changes a correct result (chapters 2 and 15).
4. **Exact interchange.** A text form and a binary form that round-trip exactly (chapters 7 and 8).
5. **Teachability.** Diagnostics with stable codes, a formatter, a linter and an instruction reference generated from one source of truth (chapter 9, appendix C).

## 1.3 Non-goals

- Vendor compatibility. Vendor documents (PTX, SASS, AMD ISAs) are used for comparison only.
- Graphics state, textures and ray tracing.
- MISD execution.
- Timing. No rule of this specification depends on cycles; simpipe's timing model is informative.

## 1.4 Relation to other specifications

OpenXIMX borrows vocabulary and rules where a published specification already defines them, and says so at each use:

| Source | What OpenXIMX takes |
|---|---|
| SPIR-V 1.6 | invocations, dynamic instances, tangled instructions (chapter 11); the idea of a magic-number signature (chapter 8) |
| PTX ISA 9.5 | the scoped memory model's morally-strong and causality-order definitions (chapter 13); barrier phase rules (chapter 12); the `0f` float notation (chapter 7) |
| RISC-V unprivileged ISA | fixed register-specifier positions, illegal all-zero and all-ones words, a custom opcode block (chapter 8); the separation of normative text and commentary |
| C++ [intro.progress]; Sorensen et al. | forward-progress classes and occupancy-bound execution (chapter 14) |
| HRF (Hower et al.), HSA, LLVM AMDGPU | scope races and scope inclusion (chapter 13) |
| PNG | the container's signature, critical and ancillary sections, CRC-32 (chapter 8) |

## 1.5 Relation to simpipe's `.simt` language

simpipe's own GPU assembly language (`.simt`) stays as it is, alongside OpenXIMX ("both, not a rename"). Both front ends lower to simpipe's engine IR. Appendix D lists the differences and the older spellings that the OpenXIMX front end accepts.

## 1.6 A first kernel (informative)

```ximx
.ximx 0.1
.kernel saxpy
.params buffer, buffer, buffer, float
    ld.arg.u32 r0, [0]              // a
    ld.arg.u32 r1, [1]              // b
    ld.arg.u32 r2, [2]              // out
    ld.arg.f32 r3, [3]              // s
    mov.u32 r4, %gid.x
    shl.u32 r4, r4, 2               // byte offset of element i
    add.u32 r5, r0, r4
    ld.global.f32 r6, [r5]          // a[i]
    add.u32 r5, r1, r4
    ld.global.f32 r7, [r5]          // b[i]
    fma.f32 r8, r6, r3, r7          // a[i] * s + b[i], one rounding
    add.u32 r5, r2, r4
    st.global.f32 [r5], r8
    exit
```

Each thread computes one element. The kernel declares four parameters (chapter 3 §3.3), reads them with `ld.arg`, forms its element's address from `%gid.x` (chapter 4 §4.3), and uses plain loads and stores, which need no ordering because no two threads touch the same element (chapter 13). The file is `examples/spec/01-first-kernel.ximx`.

## 1.7 How to read this specification

Chapter 0 defines the notation and the outcome classes; [vocabulary.md](vocabulary.md) defines terms. Reading paths:

- **Kernel authors:** [3](03-program-model.md), [4](04-architectural-state.md), [5](05-types-and-numerics.md), [6](06-instruction-formats.md), [7](07-text-format.md), [9](09-instructions/README.md), [10](10-control-flow.md)-[14](14-forward-progress.md).
- **Toolchain authors:** [5](05-types-and-numerics.md)-[9](09-instructions/README.md), [16](16-versions-and-capabilities.md), appendices [C](appendix-c-diagnostics.md) and [D](appendix-d-legacy-simt.md).
- **Simulator and hardware implementers:** everything, especially [2](02-execution-modes.md), [8](08-binary-encoding.md), [10](10-control-flow.md)-[15](15-placement-and-migration.md), [17](17-conformance.md).
- **Researchers using the hybrid tool:** [2](02-execution-modes.md), [14](14-forward-progress.md), [15](15-placement-and-migration.md), and simpipe's guide.
