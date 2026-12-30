# 0. Front matter

| | |
|---|---|
| Title | The OpenXIMX Instruction Set Architecture, version 0.1.0 |
| Status | First version, for simpipe v0.2.0 |
| Licence | GPL-3.0-or-later |
| Repository | https://github.com/leondavi/openximx |
| Citing | `CITATION.cff` in the repository |

## 0.1 Status

This is release 0.1.0 of the OpenXIMX specification. It defines ISA version 0.1. While the major version is 0, a later minor version may change any rule (chapter 16, R16.2a). Chapter 9, appendix C, the opcode map of chapter 8 (§8.3.1) and the format-class and type-set tables of chapter 6 (§6.5, §6.6) are generated from the toolchain's tables (`src/tables/`, `src/diag/catalogue/`) by `cargo run --bin gen-spec`; a note headed **Generated** marks each, and `tests/spec_in_sync.rs` fails if the committed text differs from the generator's output.

## 0.2 Key words

The key words MUST, MUST NOT, REQUIRED, SHALL, SHALL NOT, SHOULD, SHOULD NOT, RECOMMENDED, NOT RECOMMENDED, MAY and OPTIONAL are to be interpreted as described in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals. They state requirements on programs (kernels) or on implementations (assemblers, decoders, simulators, hardware). Lower-case "must", "may" and "should" are ordinary English.

## 0.3 Normative and informative text

- **Normative:** numbered rules (R*c*.*n*, V-*n* and the named rules such as C1, B-4a, A3), tables marked normative or introduced by a rule, the grammar (chapter 7), the encoding (chapter 8), and the pseudocode of chapters 9 and 11.
- **Informative:** notes (marked "Note (informative)"), rationale, examples, figures, the comparisons with other ISAs, and every statement about simpipe, its timing, energy or presets.
- An example that conflicts with a normative rule is a defect in the example.

**R0.1** {#front-anchors} Every normative rule carries an anchor of the form `{#prefix-name}`, and `spec/anchors.txt` lists every anchor with its chapter. Conformance tests cite rules by anchor (chapter 17, R17.3).

## 0.4 Outcome classes

Every rule that constrains behaviour states the class of its outcome. Appendix A tags every case with one of them.

| Class | Tag | Meaning |
|---|---|---|
| defined | D | The result is fully specified, identical in every column and configuration. |
| implementation-defined | ID | The implementation chooses, within stated bounds, documents its choice and keeps it fixed; it is queryable where stated. |
| erroneous | E | The program is invalid; the assembler, decoder or launch stops with the stated diagnostic (always reported). |
| undefined | UB | No result is promised, within stated bounds (for example bounded data races, chapter 13); an implementation SHOULD detect the case where the rule says so. |

There is no "column-defined" class: where columns may differ, they differ only in timing and forward progress (chapter 2, R2.4; chapter 14).

## 0.5 Conformance targets

Chapter 17, R17.1 defines what it means for an implementation or a toolchain to conform.

## 0.6 Notation

### 0.6.1 Numbers and bit fields

- Hexadecimal numbers are written `0x…`, binary `0b…`. `2^n` is two to the power *n*.
- `x[hi:lo]` is the bit field of `x` from bit `hi` down to bit `lo`, inclusive; bit 0 is the least significant. `x[i]` is bit *i*. A field is an unsigned integer unless the text says otherwise.
- `sext32(x)` reads a 32-bit pattern as a two's-complement integer; `zext32(x)` reads it as an unsigned integer. For a narrower pattern, `sext(x, n)` and `zext(x, n)` extend an `n`-bit pattern to 32 bits.
- `bits32(f)` is the binary32 pattern of the real or special value `f` after rounding (chapter 5); `f32(x)` is the value of the binary32 pattern `x`.
- Integer arithmetic in pseudocode is exact (unbounded) unless an operator says otherwise: `+w`, `−w`, `×w` wrap modulo 2^32; `sat_T(v)` clamps `v` to the range of type T.

### 0.6.2 Sets, kinds and masks

- `{a, b}` is a set, `|S|` its size, `∈` membership, `∪` and `∩` union and intersection.
- A lane mask is a set of lanes, written as a bit mask with lane *i* at bit *i*.
- Operand kinds are written R (register), P (predicate), P! (predicate, possibly negated), S (special register), L (literal), M (memory), V (vector), C (channel); a slot's signature is a set of kinds (chapter 6 §6.2).

### 0.6.3 Pseudocode

Chapter 9's semantics and chapter 11's results use a small, untyped pseudocode:

```text
for each l in P:            # iterate over a set of lanes in ascending order
    d[l] = a[l] +w b[l]     # d, a, b: the operand of slot D, S0, S1 as seen by lane l
if c: x else: y             # conditional;  c ? x : y  is the expression form
case m of  k1: e1  k2: e2   # selection
fold(op, [x1, …, xn])       # ((x1 op x2) op …) op xn, left to right; fold(op, []) = identity(op, T)
```

Names used throughout:

| Name | Meaning |
|---|---|
| `l`, `k` | lane numbers within the SG (`%lane`) |
| `P` | the participants of the current dynamic instance (chapter 11, R11.2); for a non-tangled instruction, the lanes of the issuing group whose guard is true |
| `guard(l)` | the value of the instruction's guard for lane `l` (true when unguarded) |
| `a`, `b`, `c`, `e` | the values of sources S0, S1, S2, S3 |
| `d` | the destination D |
| `T` | the instruction's type; `T2` its second type |
| `mem_T[addr]` | the value of type T at byte address `addr` in the instruction's space (chapter 4), read or written as the memory model allows (chapter 13) |
| `identity(op, T)` | the identity of a reduction operation (chapter 11, R11.7) |

Every source of every lane of the instance is read before any destination is written. A guard-false lane writes nothing (chapter 6, R6.4).

### 0.6.4 Text-form examples

Assembly is shown in `ximx` code blocks. A number before an instruction (`12  add.u32 …`) is its pc and is not part of the text form.

## 0.7 Document versioning

A release of the specification is numbered `MAJOR.MINOR.PATCH`. `MAJOR.MINOR` is the ISA version it defines (chapter 16). A patch release corrects or clarifies the text and changes neither which modules are valid nor what they mean. Each release lists its changes in appendix E.

## 0.8 Reading guide

| Reader | Chapters |
|---|---|
| Kernel authors | 1, 3-7, 9-14 |
| Toolchain authors (assemblers, compilers, decoders) | 5-9, 16, appendices C and D |
| Implementers of a simulator or hardware | all, especially 2, 8, 10-15, 17 |
| Researchers using the hybrid tool | 2, 14, 15, and simpipe's guide |

Defined terms are in [vocabulary.md](vocabulary.md); every cited source is in [references.md](references.md).
