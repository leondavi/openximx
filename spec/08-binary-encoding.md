# 8. Binary encoding

| | |
|---|---|
| Status | Normative, OpenXIMX 0.1. |
| Implemented by | `src/encoding/`; tables generated from `src/tables/`. |
| Conformance | `conformance/encoding/`. |

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT and MAY are to be interpreted as described in BCP 14 (RFC 2119, RFC 8174) when, and only when, they appear in all capitals. Rules are numbered R8.*n* and carry an anchor (`{#enc-…}`) that conformance tests cite; `spec/anchors.txt` lists them.

## 8.1 Overview

OpenXIMX has two exact forms of a module: the text form (`.ximx`, chapter 7), which is the primary interchange format, and the binary form (`.xbin`), defined here. Both denote the same IR (chapter 6). The IR holds no spelling: no mnemonic string, no modifier order and no alias survives parsing, and the canonical text is synthesised from the IR (chapter 7 §7.6). Equality of modules below means equality of IR values.

**R8.1** {#enc-roundtrip} For every valid module `m` that is encodable in container 1.0 (§8.8.8 lists the one exclusion: programs, roles and channels), `decode(encode(m)) = m`, including labels, source lines and placement hints when the optional sections that carry them are present. Module equality here excludes uniformity assertions (`.uni`, R8.2a).

**R8.2** {#enc-unique} Every instruction has exactly one encoding (§8.6). A decoder MUST reject every other bit pattern.

**R8.2a** {#enc-uni-excluded} *Container 1.0.* A uniformity assertion (`bra.uni` and the other `.uni` spellings, which a toolchain MAY record as linter input for X305) is not part of an instruction, has no encoding, and is not part of module equality in container 1.0: encoding drops it. The BRA layout's UNI bit stays reserved (E812). Reason: the assertion is semantics-neutral and its checked meaning (which instructions may carry it, and what a violation does) is not specified in 1.0; assigning the bit now would freeze an unreviewed design, while a later minor version can assign the reserved bit without moving any field.

**R8.3** {#enc-same-validation} A decoded module MUST pass the same IR validation as a module assembled from text (chapter 6 §6.6, rules V-1 to V-22), and a violation of a V-rule MUST be reported with the same diagnostic code. The binary form therefore admits exactly the modules the text form admits, within §8.8.8.

Input that is malformed before an IR value exists gets form-specific codes: lexical, syntax and binding errors (E1xx, E201-E206) in text; E801-E816 in binary. A few conditions can be written in both forms and are caught at that early stage, so their codes differ by design:

| Condition | Text | Binary |
|---|---|---|
| register `r255` | E201 | E812 |
| more than 128 extension-unit names in a kernel | E503 | E808 |
| more than 2^24 instructions in a kernel, or more than 65,535 kernels | E507 | E808 |
| a `region` hint that does not name a `bra` | E105 | E808 |
| a wrong operand kind in a slot | E104, E201-E205 | E813 |
| a kernel name that is not a name of chapter 7 (R7.3 item 3) | E105 | E808 |
| a `bra` to a label that names no instruction (after the final `exit` or `bra`) | E403 | E815 |
| an extension-unit name longer than 16 bytes | E503 | E808 |
| extension units not first used in index order, or a unit never used (V-19, R8.30) | E503 | E808 |

**R8.4** {#enc-no-timing} The encoding carries no timing. An implementation MUST give a module the same results and statistics whether it was loaded from text or from binary.

A `.xbin` file is a container (§8.8) holding one or more kernels. Each kernel's code is a sequence of 128-bit instruction words (§8.2). Decoding happens in two stages: **stage A** (this chapter) turns bits into an IR value or rejects them with an E8xx code; **stage B** (chapter 6 §6.6, shared with the text front end) checks the IR value's cross-field rules and reports E2xx-E5xx codes.

**Notation.** Chapter 0 §0.6 defines the notation. In short: bit fields are written `name[hi:lo]` with bit 0 the least significant; `w0`..`w3` are the four 32-bit words of an instruction, in increasing address order; hexadecimal values are written `0x…`; `sext32(x)` reads a 32-bit pattern as a two's-complement integer.

**Generated tables.** The opcode map (§8.3.1) and the code tables of §8.3.2, §8.4.1, §8.4.2, §8.4.5, §8.5.2, §8.8.4, §8.8.5 and §8.8.6 sit between `gen:` markers: `cargo run --bin gen-spec` writes them from the instruction tables and container constants of the openximx crate (`src/tables/encoding.rs`, `src/tables/field_codes.rs`, `src/encoding/`), which the encoder and decoder read, and `tests/spec_in_sync.rs` fails if the committed text differs.

## 8.2 Instruction word

### 8.2.1 Size, alignment and byte order

**R8.5** {#enc-word-size} An instruction is 16 bytes: four 32-bit words `w0`, `w1`, `w2`, `w3`, each stored little-endian, `w0` at the lowest address. Instruction `i` of a kernel starts at byte `16·i` of the kernel's code range, and the code section is 16-byte aligned (§8.8.4).

There is one instruction size. Decoding needs no length decoding, and instruction `i` is located in O(1).

Rationale (informative): the fixed size leaves room for five operand slots, a full type and modifier set and one inline 32-bit literal without a variable-length scheme. NVIDIA GPUs since Volta are reported to use one 128-bit word per instruction (Jia et al. 2018; comparison only, nothing here is derived from it).

### 8.2.2 Layout

Figure F3 (`figures/f3-word.svg`, from `figures/f3-word.dot`) draws the same layout.

```
w0:  31 30 | 29 28 | 27 26 25 | 24 | 23 | 22 21 20 | 19 18 17 16 | 15 ......... 8 | 7 .......... 0
       R0  |  VN   |    GP    | GN | G  |   RND    |     TY      |      SUB       |      OPC

w1:  31 | 30 ........... 23 | 22 21 20 | 19 18 17 | 16 15 14 | 13 12 11 | 10 9 8 | 7 ...... 0
     R1 |       F_S3        |   K_S3   |   K_S2   |   K_S1   |   K_S0   |  K_D   |    MEM

w2:  31 ......... 24 | 23 ......... 16 | 15 .......... 8 | 7 ........... 0
          F_S2       |      F_S1       |      F_S0       |      F_D

w3:  31 .............................................................. 0
                                   LIT
```

| Field | Word, bits | Width | Meaning | Section |
|---|---|---|---|---|
| OPC | w0[7:0] | 8 | major opcode | §8.3 |
| SUB | w0[15:8] | 8 | function: sub-opcode and modifiers, layout per major opcode | §8.3.2 |
| TY | w0[19:16] | 4 | instruction type (destination type of `cvt`, accumulator type of `dot4` and `tmac`) | §8.4.1 |
| RND | w0[22:20] | 3 | rounding mode (`cvt` only) | §8.4.2 |
| G | w0[23] | 1 | 1: the instruction is guarded | §8.4.3 |
| GN | w0[24] | 1 | 1: the guard is negated (`@!p`) | §8.4.3 |
| GP | w0[27:25] | 3 | guard predicate index | §8.4.3 |
| VN | w0[29:28] | 2 | vector width of `ld` and `st` | §8.4.4 |
| R0 | w0[31:30] | 2 | reserved, 0 (R8.22); held for a cache-operation extension (§8.12) | §8.7 |
| MEM | w1[7:0] | 8 | memory order, scope and cache flags | §8.4.5 |
| K_D, K_S0..K_S3 | w1[10:8], [13:11], [16:14], [19:17], [22:20] | 3 each | operand kinds of the slots D, S0, S1, S2, S3 | §8.5 |
| F_S3 | w1[30:23] | 8 | operand field of slot S3 | §8.5 |
| R1 | w1[31] | 1 | reserved, 0 (R8.22) | §8.7 |
| F_D, F_S0, F_S1, F_S2 | w2[7:0], [15:8], [23:16], [31:24] | 8 each | operand fields of slots D, S0, S1, S2 | §8.5 |
| LIT | w3[31:0] | 32 | inline literal: an immediate, a memory offset, a branch offset, or the vector counts of `tmac` and `xop` | §8.5.3, §8.5.4 |

Design rules this layout follows (informative):

- Every operand field is at the same position in every instruction, and the four most-used fields are byte-aligned in `w2`. Keeping register specifiers at fixed positions in all formats to simplify decoding is the RISC-V rationale (RISC-V unprivileged ISA, base integer ISA, "Base Instruction Formats").
- No field crosses a 32-bit word boundary.
- The all-zero word and the all-ones word are illegal (§8.7), as in RISC-V, which makes "any length of instruction containing all zero bits" illegal "as this quickly traps erroneous jumps into zeroed memory regions" and also reserves the all-ones encoding.

## 8.3 Opcodes

### 8.3.1 Major opcode map

The map is normative, except its unit column, which is informative (see the notes below the table).

> **Generated.** The table between the markers below is generated from the instruction tables of the openximx crate (`src/tables/`, the encoding columns of every `InstrInfo`: major opcode, class, SUB layout, MEM class, RND and VN fields and vector count source) by `cargo run --bin gen-spec`; `tests/spec_in_sync.rs` fails if the committed text differs. Chapter 9 gives the same columns per instruction, and [09-instructions/opcode-map.md](09-instructions/opcode-map.md) repeats the table with links.

<!-- gen:opcode-map begin -->
| OPC | Mnemonic | Class | Unit (informative) | SUB layout (§8.3.2) |
|---|---|---|---|---|
| 0x00 | — | illegal | — | — |
| 0x01 | `mov` | ALU | alu | 0 |
| 0x02 | `sel` | ALU | alu | 0 |
| 0x03 | `cvt` | ALU | alu | SRCTY |
| 0x04 | `add` | ALU | alu | 0 |
| 0x05 | `sub` | ALU | alu | 0 |
| 0x06 | `mul` | ALU | alu | HI |
| 0x07 | `mad` | ALU | alu | 0 |
| 0x08 | `fma` | ALU | alu | 0 |
| 0x09 | `div` | ALU | sfu | 0 |
| 0x0A | `rem` | ALU | sfu | 0 |
| 0x0B | `neg` | ALU | alu | 0 |
| 0x0C | `abs` | ALU | alu | 0 |
| 0x0D | `min` | ALU | alu | 0 |
| 0x0E | `max` | ALU | alu | 0 |
| 0x0F | — | reserved | — | — |
| 0x10 | `and` | ALU | alu | 0 |
| 0x11 | `or` | ALU | alu | 0 |
| 0x12 | `xor` | ALU | alu | 0 |
| 0x13 | `not` | ALU | alu | 0 |
| 0x14 | `shl` | ALU | alu | 0 |
| 0x15 | `shr` | ALU | alu | 0 |
| 0x16 | `popcount` | ALU | alu | 0 |
| 0x17 | `clz` | ALU | alu | 0 |
| 0x18 | `bitrev` | ALU | alu | 0 |
| 0x19 | `bfe` | ALU | alu | 0 |
| 0x1A | `bfi` | ALU | alu | 0 |
| 0x1B | `perm` | ALU | alu | 0 |
| 0x1C | `dot4` | ALU | alu | SRCTY |
| 0x1D-0x1E | — | reserved | — | — |
| 0x1F | `cmp` | ALU | alu | CMP |
| 0x20 | `rcp` | SFU | sfu | 0 |
| 0x21 | `sqrt` | SFU | sfu | 0 |
| 0x22 | `rsqrt` | SFU | sfu | 0 |
| 0x23 | `sin` | SFU | sfu | 0 |
| 0x24 | `cos` | SFU | sfu | 0 |
| 0x25 | `exp2` | SFU | sfu | 0 |
| 0x26 | `log2` | SFU | sfu | 0 |
| 0x27-0x2F | — | reserved | — | — |
| 0x30 | `ld` | memory | ldst | SPACE |
| 0x31 | `st` | memory | ldst | SPACE |
| 0x32 | `atom` | memory | ldst | ATOM |
| 0x33 | `atom.noret` | memory | ldst | ATOM |
| 0x34 | `fence` | memory | ctrl | 0 |
| 0x35-0x3F | — | reserved | — | — |
| 0x40 | `bra` | control | ctrl | BRA |
| 0x41 | `exit` | control | ctrl | 0 |
| 0x42 | `nop` | control | ctrl | 0 |
| 0x43-0x47 | — | reserved | — | — |
| 0x48 | `barrier.wait` | sync | ctrl | BAR |
| 0x49 | `barrier.arrive` | sync | ctrl | BAR |
| 0x4A | `grid.sync` | sync | ctrl | 0 |
| 0x4B-0x4F | — | reserved (planned: `mbar.*`) | — | — |
| 0x50 | `wgreduce` | WG tangled | ctrl | REDOP |
| 0x51 | `wgscan` | WG tangled | ctrl | SCAN |
| 0x52 | `wgbcast` | WG tangled | ctrl | 0 |
| 0x53-0x57 | — | reserved | — | — |
| 0x58 | `sgvote` | SG tangled | alu | VOTE |
| 0x59 | `sgshuffle` | SG tangled | alu | SHFL |
| 0x5A | `sgreduce` | SG tangled | alu | REDOP |
| 0x5B | `sgscan` | SG tangled | alu | SCAN |
| 0x5C | `tmac` | SG tangled | matrix | TILE |
| 0x5D-0x5F | — | reserved (planned: `sgsync` at 0x5D) | — | — |
| 0x60-0x64 | — | reserved in container 1.0 (planned: `chan.send`, `chan.recv`, `chan.trysend`, `chan.tryrecv`, `chan.count`, in this order; §8.8.8) | — | — |
| 0x65-0x7F | — | reserved for future standard opcodes | — | — |
| 0x80-0xFF | `xop` | extension unit | custom | XOP |
<!-- gen:opcode-map end -->

Notes:

- The "SUB layout" column is the instruction's encoding format. Its operand format class (which operand kinds each slot takes) is given per mnemonic in chapter 6 §6.5.
- `ld.arg` is `ld` with SPACE = arg. `ret` is an older spelling of `exit`. Neither has an opcode of its own.
- The unit column is informative here; chapter 9 gives each instruction's unit, pipeline class and default latency under simpipe's presets.
- **Extension space.** OPC 0x80 to 0xFF encode `xop`, the instruction of implementation-defined extension units. `OPC − 0x80` is the extension name index into the kernel's extension-name table (`XOPS`, §8.8.4), and SUB is the function code. Future standard opcodes never use this range. Reserving a block of major opcodes for custom extensions that standard extensions avoid follows RISC-V's custom-0 to custom-3 major opcodes (RISC-V unprivileged ISA, "RV32/64G Instruction Set Listings").

**R8.6** {#enc-opc-reserved} A decoder MUST reject a reserved or illegal OPC with E810.

### 8.3.2 SUB layouts

**R8.7** {#enc-sub-layout} SUB is interpreted by the layout the opcode map names. A field of the layout that holds a reserved code is E812. A SUB bit outside every field of the layout MUST be 0 (E816). A field whose only OpenXIMX 0.1 value is 0 (the UNI field of the BRA layout) is a field: a 1 there is a reserved code, E812.

<!-- gen:sub-layouts begin -->
| Layout | SUB bits | Values | Notes |
|---|---|---|---|
| 0 | — | SUB is 0 | |
| HI | [0] HI | 0 `mul`, 1 `mul.hi` | |
| SRCTY | [3:0] second type | TY codes (§8.4.1) | `cvt`: the source type (TY holds the destination). `dot4`: the input type (TY holds the accumulator). Allowed pairs: chapter 6 §6.6 rules V-2 and V-3 |
| CMP | [3:0] comparison | 0 `eq`, 1 `ne`, 2 `lt`, 3 `le`, 4 `gt`, 5 `ge`, 6 `equ`, 7 `neu`, 8 `ltu`, 9 `leu`, 10 `gtu`, 11 `geu`, 12 `num`, 13 `nan`; 14-15 reserved | 6-13 need a float TY (V-16) |
| SPACE | [1:0] space | 0 `global`, 1 `local`, 2 `arg`; 3 reserved | `st` takes `global` and `local` only (V-6) |
| ATOM | [2:0] operation; [5:4] space | operation: 0 `add`, 1 `min`, 2 `max`, 3 `exch`, 4 `cas`, 5 `and`, 6 `or`, 7 `xor`; space: 0 `global`, 1 `local`; 2-3 reserved | `atom.noret` takes no `exch` and no `cas` (V-14) |
| REDOP | [2:0] operation | 0 `add`, 1 `min`, 2 `max`; 3-7 reserved | The codes are ATOM's, so a later version can add `and`, `or` and `xor` at 5-7 without renumbering |
| SCAN | [2:0] operation; [3] EXCL | operation: 0 `add`, 1 `min`, 2 `max`; 3-7 reserved; EXCL: 0 inclusive (the default, `.incl`), 1 exclusive (`.excl`) | |
| VOTE | [1:0] mode | 0 `any`, 1 `all`, 2 `ballot`; 3 reserved | |
| SHFL | [1:0] mode | 0 `idx`, 1 `up`, 2 `down`, 3 `xor` | |
| TILE | [0] shape; [4:1] input type | shape: 0 `m8n8k8`, 1 `m16n16k16`; input type: TY codes (§8.4.1) | TY holds the accumulator type; allowed pairs: V-3 |
| BAR | [0] FENCE | 0 no memory fence, 1 the barrier is also a fence at the scope in MEM.SCOPE | with FENCE = 0, MEM is 0; with FENCE = 1, MEM holds only a scope (§8.4.5) |
| BRA | [0] UNI | 0 the only value in OpenXIMX 0.1; 1 reserved | held for a checked uniformity assertion `bra.uni` (§8.12); `.uni` is not encoded (R8.2a) |
| XOP | [7:0] function | 0-255 | |
<!-- gen:sub-layouts end -->

## 8.4 Type and modifier fields

### 8.4.1 TY: instruction type

<!-- gen:ty-codes begin -->
| Code | Type | Code | Type |
|---|---|---|---|
| 0 | `u32` | 8 | `f16` |
| 1 | `s32` | 9 | `bf16` |
| 2 | `f32` | 10 | `f16x2` |
| 3 | `b32` | 11 | `bf16x2` |
| 4 | `u8` | 12 | `b64` (only `sgvote.ballot`) |
| 5 | `s8` | 13-15 | reserved |
| 6 | `u16` | | |
| 7 | `s16` | | |
<!-- gen:ty-codes end -->

**R8.8** {#enc-ty} TY 13-15 is E812. An instruction whose text form has no type suffix carries its default type from its table entry (`u32`, except `f32` for `fma` and the SFU instructions and `b32` for `sgvote.ballot`), and an instruction that takes no type suffix at all (`bra`, `exit`, `nop`, `fence`, `barrier.wait`, `barrier.arrive`, `grid.sync`, `sgvote.any`, `sgvote.all`, `xop`) carries TY 0. Which types an instruction allows is an IR rule (chapter 6 §6.6, V-1), checked in stage B with E301.

### 8.4.2 RND: rounding mode

RND gives a rounding **direction**. Only `cvt` has a rounding field; whether the rounding is to an integral value or to the destination format follows from the conversion class.

<!-- gen:rnd-codes begin -->
| Code | Direction |
|---|---|
| 0 | none: the conversion does not round |
| 1 | RZ, toward zero |
| 2 | RN, to nearest, ties to even |
| 3 | RM, toward −∞ |
| 4 | RP, toward +∞ |
| 5-7 | reserved |
<!-- gen:rnd-codes end -->

**R8.9** {#enc-rnd} On `cvt`, RND 5-7 is E812. On every other instruction RND MUST be 0 (E816).

**R8.10** {#enc-rnd-cvt} The allowed RND values of `cvt` and their canonical spelling depend on the conversion class (TY = destination, SUB.SRCTY = source). The class table is normative and is shared with chapter 5 §5.6 and rule V-2:

| Class | Destination ← source | Allowed RND | Text without a rounding modifier | Canonical spelling | Meaning |
|---|---|---|---|---|---|
| int → int | integer ← integer | 0 | 0 | — | no rounding: truncate or extend by the destination type (chapter 5) |
| int → float | `f32` ← integer | 2 | 2 | `.rn` | round to the nearest binary32 value |
| float → int | integer ← `f32` | 1-4 | 1 | `.rzi`, `.rni`, `.rmi`, `.rpi` | round to an integral value in the direction, then saturate; NaN converts to 0 |
| float → float, same format | `f32` ← `f32` | 0-4 | 0 | none, or `.rzi`, `.rni`, `.rmi`, `.rpi` | 0: the value is copied; 1-4: round to an integral value in the direction |
| widen | `f32` ← `f16`, `bf16` | 0 | 0 | — | exact |
| narrow | `f16`, `bf16`, `f16x2`, `bf16x2` ← `f32` | 1-4 | 2 | `.rz`, `.rn`, `.rm`, `.rp` | round to the 16-bit format |

Any other pair is E301 (V-2). A RND value outside the class's set is E302 (V-2). Accepted text spellings that map onto these values (for example `.rn` meaning RN on a float → int conversion, and the no-effect `.rz`, `.rn`, `.rm`, `.rp` on a same-format float conversion) are listed in chapter 7 §7.4.

Note (informative): in simpipe's `.simt` assembler a float → int conversion without a modifier and an int → float conversion without a modifier store "no rounding mode", which simpipe executes as RZ and RN respectively. OpenXIMX stores the direction explicitly, so the canonical text shows it and the encoding is unique.

### 8.4.3 Guard

**R8.11** {#enc-guard} With G = 0 the instruction is unguarded, and GN and GP MUST be 0 (E816). With G = 1 the instruction executes for a thread only if predicate `p[GP]` is true (GN = 0) or false (GN = 1); its text form is `@p<GP>` or `@!p<GP>`. Whether an instruction may be guarded is an IR rule (V-17: barriers and `grid.sync` may not, E404).

GP has 3 bits because the architecture has 8 predicates, `p0`-`p7` (chapter 4).

### 8.4.4 VN: vector width

**R8.12** {#enc-vn} VN gives the number of consecutive registers an `ld` or `st` moves: 0 one, 1 two (`.v2`), 2 four (`.v4`); 3 is E812. On every other instruction VN MUST be 0 (E816). The data slot (D of `ld`, S1 of `st`) is a vector (kind 6) of 2^VN registers when VN ≠ 0, and a scalar operand when VN = 0 (D of `ld`: a register; S1 of `st`: a register, special register or literal); a mismatch is E104 in stage B (V-5).

Vector counts of other instructions come from §8.5.4.

### 8.4.5 MEM: memory flags

<!-- gen:mem-bits begin -->
| Bit | Name | Text | Meaning |
|---|---|---|---|
| 0 | ACQ | `.acquire` | acquire ordering |
| 1 | REL | `.release` | release ordering |
| 2 | L2 | `.cg` | cache at the L2 only (a hint; it never makes an access strong) |
| 4:3 | SCOPE | `.dev` / `.sg` / `.wg` / `.sys` | 0 `dev`, 1 `sg`, 2 `wg`, 3 `sys` |
| 5 | SC | `.sc` | sequentially consistent |
| 6 | — | — | reserved, 0 (E812, R8.13) |
| 7 | RLX | `.relaxed` | strong, unordered (chapter 13) |
<!-- gen:mem-bits end -->

The order bits ACQ, REL, SC and RLX together encode one IR memory order:

<!-- gen:mem-orders begin -->
| IR order | ACQ | REL | SC | RLX |
|---|---|---|---|---|
| none (a weak access; for atomics: relaxed, see R8.14) | 0 | 0 | 0 | 0 |
| relaxed | 0 | 0 | 0 | 1 |
| acquire | 1 | 0 | 0 | 0 |
| release | 0 | 1 | 0 | 0 |
| acq_rel | 1 | 1 | 0 | 0 |
| sc | 1 | 1 | 1 | 0 |
<!-- gen:mem-orders end -->

**R8.13** {#enc-mem-classes} Each opcode has one MEM class, which says which MEM fields the instruction has. Order bits that match no row of the table above, and MEM bit 6, are E812. A MEM field that the instruction does not have MUST be 0 (E816). Which orders, scopes and cache hints an instruction allows among the fields it has is an IR rule (V-7, V-8; E302), so that text and binary report it with the same code:

<!-- gen:mem-classes begin -->
| MEM class | Instructions | Order field | SCOPE field | L2 field |
|---|---|---|---|---|
| none | every instruction not listed below | — (0) | — (0) | — (0) |
| load | `ld` | yes | yes; 0 = `dev`, the default | yes |
| store | `st` | yes | yes; 0 = `dev`, the default | — (0) |
| atomic | `atom`, `atom.noret` | yes; all order bits 0 means relaxed | yes; 0 = `dev`, the default | — (0) |
| fence | `fence` | yes | yes; 0 = `dev`, the default | — (0) |
| barrier | `barrier.wait`, `barrier.arrive` | — (0) | yes when SUB.FENCE = 1; else — (0) | — (0) |
<!-- gen:mem-classes end -->

**R8.14** {#enc-mem-atomic-relaxed} An atomic is always strong and its default order is relaxed, so `atom` and `atom.noret` encode the relaxed order with all order bits 0; RLX = 1 on them is E816. A bare `fence` is `fence.sc` (chapter 13) and encodes ACQ = REL = SC = 1. The default scope `dev` and an explicit `.dev` are the same IR value and both encode SCOPE = 0.

For example, `st.global.acquire` decodes to an IR value and stage B rejects it with E302 (V-7), as the text front end does; a scope on a weak `ld` is likewise E302 in both forms. The L2 bit on an `ld` whose space is not `global` is also E302 (V-7); it can arise only in a binary, because the text front end drops `.cg` everywhere except on `ld.global` (chapter 7, table 7.4-B), so its IR never carries the hint elsewhere.

## 8.5 Operands

### 8.5.1 Slots

An instruction has five operand slots: D (destination) and S0-S3 (sources). They map one-to-one onto the IR's `dst` and `srcs[0..3]` (chapter 6). Each table entry gives, per slot, the set of kinds it accepts: its **operand signature**. A slot that may be absent has kind 0 (none) in its set.

**R8.15** {#enc-signature} A slot whose kind is not in the instruction's signature is E813. A slot of kind 0 MUST have field 0 (E816).

### 8.5.2 Kinds and fields

<!-- gen:operand-kinds begin -->
| Kind | Name | Field (8 bits) | Text |
|---|---|---|---|
| 0 | none | 0 | — |
| 1 | register | 0-254: `r0`-`r254`; 255 is E812 | `r5` |
| 2 | predicate | [2:0] index, [3] negated, [7:4] 0 (E812 otherwise) | `p1`, `!p1` |
| 3 | special register | a code from the table below; any other code is E812 | `%lane` |
| 4 | literal | 0xFF: the inline literal LIT; 0x00-0xFE: entry 0-254 of the kernel's literal pool (E814 if past the pool) | `42`, `1.5`, `0f7fc00001` |
| 5 | memory | base register 0-254, or 0xFF for no base register; the offset is LIT (§8.5.3) | `[r2+16]`, `[1024]` |
| 6 | vector | first register 0-254 (255 is E812); the count comes from §8.5.4 | `{r4, r5, r6, r7}`, `{r4..r7}` |
| 7 | — | reserved for a resource index (a channel, a token barrier or another per-kernel resource, defined per table entry by a later version); E812 in container 1.0 | — |
<!-- gen:operand-kinds end -->

Special-register codes:

<!-- gen:sreg-codes begin -->
| Code | Register | Code | Register |
|---|---|---|---|
| 0x00-0x02 | `%lid.x`, `.y`, `.z` | 0x20 | `%lane` |
| 0x04-0x06 | `%wgsize.x`, `.y`, `.z` | 0x21 | `%sgid` |
| 0x08-0x0A | `%wgid.x`, `.y`, `.z` | 0x22 | `%sgsize` |
| 0x0C-0x0E | `%nwg.x`, `.y`, `.z` | 0x23 | `%cuid` |
| 0x10-0x12 | `%gid.x`, `.y`, `.z` | 0x24 | `%clock` |
| | | 0x28-0x2A | reserved in container 1.0 (planned: `%role`, `%rlid`, `%rsize`; §8.8.8) |
<!-- gen:sreg-codes end -->

Every code not listed is reserved.

The register field has 8 bits because the architecture has at most 255 general registers per thread, `r0`-`r254` (chapter 4, R4.1); the value 255 is kept free to mean "no base register" in a memory operand.

### 8.5.3 Literals, offsets and branch targets

**R8.16** {#enc-lit-raw} A literal is a raw 32-bit pattern. A decoder MUST NOT extend, round or canonicalise it. The text front end applies chapter 5's immediate rules at assembly time (§5.7): an integer immediate for a type narrower than 32 bits must fit that type and is stored sign- or zero-extended by the type's signedness; an `f32` immediate is stored as its binary32 pattern; an `f16` or `bf16` immediate is rounded to nearest even and stored as its 16-bit pattern in bits [15:0] with bits [31:16] zero, and for `f16x2` and `bf16x2` the pattern is replicated into both halves. NaN payloads, signalling NaNs and −0.0 therefore survive every round trip bit for bit.

**R8.17** {#enc-mem-offset} The offset of a memory operand is LIT, read as `sext32(LIT)`. The address is `(base + sext32(LIT)) mod 2^32`, or `sext32(LIT) mod 2^32` with no base: address arithmetic wraps in the 32-bit address space (chapter 4). For `ld.arg` the memory operand has no base register and LIT is the **parameter index**, not an address (chapter 3 §3.3; V-9).

**R8.18** {#enc-branch} `bra` has no operands. Its target is `pc + sext32(LIT)`, in instruction words relative to the branch itself, computed without overflow (for example in 64-bit arithmetic). The target MUST satisfy `0 ≤ target < code_count` of the branch's kernel (E815). The reconvergence point is not encoded; a decoder computes it (chapter 10).

**R8.19** {#enc-one-literal} LIT holds at most one value. Which value takes it is fixed by §8.6, rule 4. Further literals come from the kernel's literal pool (up to 255 entries, `LITS`, §8.8.4). An instruction whose LIT is not used MUST have LIT = 0 (E816).

Restricting an instruction to one literal dword, with several operands allowed to refer to the same literal, is the convention of AMD's GPU ISAs as documented for the LLVM AMDGPU assembler ("An instruction may use only one literal, but several operands may refer to the same literal"); OpenXIMX adds the pool for the rare instructions that need more.

### 8.5.4 Vector counts

A vector operand (kind 6) names `count` consecutive registers starting at its field. Each table entry states where the count comes from (`CountSource` in the tables):

| Instructions | Vector slots | Count source |
|---|---|---|
| `ld` with VN ≠ 0 | D | 2^VN (§8.4.4) |
| `st` with VN ≠ 0 | S1 | 2^VN |
| `sgvote.ballot` | D, when it is a vector | 2, implied (low word first, chapter 4 R4.3); a vector destination needs TY = `b64` (V-15) |
| `tmac` | D, S0, S1, S2 | LIT bytes |
| `xop` | D, S0, and S1, S2 when present | LIT bytes |

**R8.20** {#enc-vector-count} For the "LIT bytes" source, byte *s* of LIT (`LIT[8s+7:8s]`) holds `count − 1` of the vector in slot *s*, with *s* = 0 for D, 1 for S0, 2 for S1 and 3 for S2. The byte of an absent slot is 0. A count above 64 is E812. For every vector, `first + count − 1 ≤ 254` (E812). `tmac` and `xop` take no literal operands, so LIT is free for the counts.

Rationale (informative): the register count of a `tmac` fragment depends on `%sgsize`, a launch-time value (appendix B), and `xop` vectors have any length from 1 to 64, so neither can be implied by the opcode.

## 8.6 Canonical form

**R8.21** {#enc-canonical} An encoder MUST produce the canonical encoding below, and a decoder MUST reject any other pattern with E816, or with the more specific code where §8.7 gives one:

1. Reserved bits (R0, R1, MEM bit 6) are 0.
2. Every field the instruction does not use is 0: SUB bits outside the layout, RND except on `cvt`, VN except on `ld` and `st`, MEM bits outside the instruction's MEM class (R8.13), GN and GP when G = 0, the field of every kind-0 slot, and LIT when unused.
3. The IR holds no spelling (chapter 6 §6.1). Older mnemonic and modifier spellings, the no-op legacy modifiers (`.lo`, `.sync` except in `grid.sync`, `.pred`, and `.uni`, which a toolchain may keep only as linter input outside module equality, R8.2a) and the ignored hardware modifiers (`.rn` except on `cvt`, `.approx`, `.nc`, `.ca`, and `.cg` except on `ld.global`) are dropped when the text is parsed (chapter 7 §7.4) and leave no trace in the IR. Defaults are IR values with one encoding each: the default type (R8.8), the default scope `dev` (SCOPE = 0), the relaxed order of atomics (R8.14), inclusive scans (EXCL = 0) and the default rounding of each `cvt` class (R8.10).
4. **Literal placement.** If the instruction has a memory operand, its offset takes LIT (offset 0 included). Otherwise, unless LIT holds vector counts (§8.5.4), the first literal operand in slot order D, S0, S1, S2, S3 takes LIT (field 0xFF). Every further literal operand takes a pool entry, except that a literal operand whose 32-bit value equals LIT (whatever LIT holds, a memory offset included) MUST reference LIT (field 0xFF). The pool entries of a kernel are distinct values in the order of their first use (instruction order, then slot order).
5. `bra` encodes its target by R8.18.

Consequence: `encode(decode(w)) = w` for every accepted word, and the encoding is a function of the IR.

## 8.7 Illegal and reserved encodings

**R8.22** {#enc-stage-a-codes} Stage A MUST reject the conditions below with the given diagnostic (appendix C). Within one instruction it checks fields in the order of the pseudocode of §8.9.2 and reports the first failure; the table groups the conditions by code, not by order:

| Condition | Code |
|---|---|
| OPC is 0x00 or reserved (this makes the all-zero word illegal) | E810 |
| R0 or R1 is non-zero (this makes the all-ones word illegal) | E811 |
| a field the instruction uses holds a reserved code: TY 13-15; RND 5-7 on `cvt`; VN 3; a reserved code in a SUB field (for example SPACE 3, REDOP 3-7, VOTE 3, CMP 14-15, an ATOM space of `arg`, BRA UNI = 1); a MEM value whose order bits match no IR order, or MEM bit 6; operand kind 7; register 255 in a register or vector field; predicate bits [7:4]; an unassigned special-register code; a vector count above 64 or past `r254` | E812 |
| a slot's kind is not in the instruction's signature | E813 |
| a reference past its table: a literal-pool index ≥ `lit_count`, or an extension name index `OPC − 0x80` ≥ `xop_count` | E814 |
| a branch target outside the kernel | E815 |
| any other departure from §8.6: a non-zero unused field or bit (including a MEM field the instruction does not have, R8.13), a non-canonical literal placement or pool order, RLX on an atomic | E816 |

**R8.23** {#enc-reserved} Reserved values are reserved for future versions of this specification. A future minor version MAY give a reserved value a meaning; an implementation of an earlier version MUST still reject it.

**R8.24** {#enc-stage-b} A word that passes stage A denotes an IR instruction. Every decoded kernel MUST then pass the IR validation of chapter 6 §6.6 (stage B), which reports the same codes as for text: for example `sgreduce` with an `f16x2` type is E301 whether it came from text or from binary, and `ld.local.acquire` is E302.

## 8.8 The `.xbin` container

Figure F4 (`figures/f4-container.svg`, from `figures/f4-container.dot`) draws a canonical file.

### 8.8.1 Byte order and integers

**R8.25** {#enc-endian} Every multi-byte integer in a `.xbin` file is little-endian. There is no big-endian variant: a byte-swapped signature is E801, and the diagnostic notes that big-endian files are not supported.

SPIR-V instead detects the byte order from its magic number, 0x07230203 (SPIR-V 1.6 §2.3); OpenXIMX fixes one order to keep decoders simple.

### 8.8.2 File header (64 bytes, at offset 0)

| Offset | Size | Field | Value |
|---|---|---|---|
| 0 | 8 | signature | `89 58 42 49 4E 0D 0A 1A` (`\x89XBIN\r\n\x1a`) |
| 8 | 2 | `container_major` | 1 |
| 10 | 2 | `container_minor` | 0 |
| 12 | 1 | `isa_major` | the module's `.ximx` version, major |
| 13 | 1 | `isa_minor` | minor |
| 14 | 2 | `flags` | 0 (reserved) |
| 16 | 4 | `section_count` | number of section-table entries, 3 to 64 |
| 20 | 4 | `crc32` | CRC-32 of the whole file, computed with these 4 bytes set to 0 |
| 24 | 8 | `file_size` | the file's length in bytes |
| 32 | 8 | `section_table_offset` | 8-byte aligned; 64 in canonical files |
| 40 | 24 | reserved | 0 |

The signature follows the design of PNG's signature (PNG Third Edition §5.2): a first byte with the high bit set catches 7-bit transfers, `\r\n` catches line-ending conversion, and `0x1A` stops a text display. The CRC-32 is the one PNG specifies (§5.5: ISO 3309 / ITU-T V.42, reflected polynomial 0xEDB88320, initial value and final XOR 0xFFFFFFFF).

### 8.8.3 Section table

`section_count` entries of 24 bytes at `section_table_offset`:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | `kind`: four ASCII bytes, in file order (for example `53 54 52 53` for `STRS`) |
| 4 | 4 | `flags`: bit 0 REQUIRED; bits 1-31 reserved, 0 |
| 8 | 8 | `offset`: from the start of the file; 8-byte aligned (16 for `CODE`) |
| 16 | 8 | `size`: in bytes |

**R8.26** {#enc-sections} Sections MUST lie within `file_size`, MUST NOT overlap each other, the header or the section table, and each kind appears at most once. Padding between sections is zero. A section's size MUST be a multiple of its entry size.

**R8.27** {#enc-required-flag} A decoder MUST reject a section kind it does not know if its REQUIRED flag is set (E807), and MUST ignore an unknown section whose REQUIRED flag is clear. A known section MUST carry the REQUIRED value given in §8.8.4 (E806).

This is PNG's critical and ancillary chunk rule (PNG Third Edition §5.4), which lets later minor versions add optional information without breaking older readers. The section table resembles ELF's section header table in shape but is not derived from it.

### 8.8.4 Section kinds

<!-- gen:section-kinds begin -->
| Kind | REQUIRED | Entry size | Content |
|---|---|---|---|
| `STRS` | 1 | — | strings, UTF-8, each terminated by one NUL; byte 0 is NUL, so offset 0 is the empty string |
| `KERN` | 1 | 96 | the kernel table (§8.8.5) |
| `CODE` | 1 | 16 | instruction words of every kernel, concatenated; 16-byte aligned |
| `LITS` | 1 if present | 4 | literal pools, 32-bit values |
| `PRMS` | 1 if present | 4 | parameter kinds: 0 buffer, 1 scalar, 2 int, 3 float; other values E808. The count form `.params N` declares no kinds and has no encoding (chapter 7, table 7.4-B) |
| `XOPS` | 1 if present | 4 | extension-unit names: string offsets into `STRS` |
| `SYMS` | 0 | 8 | labels: `{ u32 name, u32 pc }` |
| `LINE` | 0 | 8 | source lines: `{ u32 pc, u32 line }` |
| `HINT` | 0 | 8 | placement hints: `{ u32 pc, u16 key, u16 value }` (§8.8.6) |
<!-- gen:section-kinds end -->

**R8.28** {#enc-mandatory-sections} `STRS`, `KERN` and `CODE` MUST be present (E806).

The kinds `PROG` and `CHNS` are held for programs, roles and channels (§8.8.8). An OpenXIMX 0.1 decoder does not know them, so it rejects them by R8.27 when they are REQUIRED.

### 8.8.5 Kernel table entry (96 bytes)

<!-- gen:kernel-entry begin -->
| Offset | Field | Meaning |
|---|---|---|
| 0 | `name` | offset into `STRS`; a name of chapter 7 (R7.3 item 3); unique in the file |
| 4 | `flags` | 0 (reserved) |
| 8, 12 | `code_first`, `code_count` | range of instruction words in `CODE` (count ≥ 1) |
| 16, 20 | `lit_first`, `lit_count` | range in `LITS` (count ≤ 255) |
| 24, 28 | `sym_first`, `sym_count` | range in `SYMS` |
| 32, 36 | `param_first`, `param_count` | range in `PRMS` |
| 40, 44 | `xop_first`, `xop_count` | range in `XOPS` (count ≤ 128) |
| 48, 52 | `line_first`, `line_count` | range in `LINE` |
| 56, 60 | `hint_first`, `hint_count` | range in `HINT` |
| 64 | `regs_used` | the `.reg` value, 1-255; 0 = no `.reg` directive (the text form refuses `.reg 0`, chapter 7 §7.5) |
| 68 | `local_bytes` | the `.local` value: local (shared) memory per WG, in bytes |
| 72 | `models` | the `.model` set: bit 0 `simt`, 1 `its`, 2 `mimd`, 3 `dualflow`, 4 `simd`, 5 `sisd`; bits 6-31 reserved, 0; 0 = no `.model` |
| 76 | `progress` | 0 none, 1 `.progress sg`; other values reserved |
| 80 | reserved | 16 bytes, 0 |
<!-- gen:kernel-entry end -->

**R8.29** {#enc-kernel-entry} All fields are u32. A range whose count is 0 MUST have first = 0. Ranges MUST lie within their section. A range into an absent optional section MUST have count 0. For each per-kernel section (`CODE`, `LITS`, `SYMS`, `PRMS`, `XOPS`, `LINE` and `HINT`), the counts of all kernels' ranges into it MUST sum to at most the section's entry count, so kernel ranges cannot overlap their way past the file's size. Reserved fields and bits MUST be 0. A kernel's name MUST be a name of chapter 7 (R7.3 item 3). Every violation is E808.

**R8.30** {#enc-kernel-content} Per-kernel content rules (E808):

- `SYMS`: entries in the order the labels are defined in the source, which is non-decreasing in pc; `pc ≤ code_count` (a label at `pc = code_count` stands after the final instruction, chapter 7 R7.2); names non-empty and unique within the kernel.
- `XOPS`: the names of one kernel's range are distinct, each at most 16 bytes, and first used in index order: the first `xop` that uses unit *i* + 1 comes after the first `xop` that uses unit *i* (the text front end numbers units in that order, so the encoding of a module is unique).
- `CODE`: the kernel's last instruction is an unguarded `exit` or an unguarded `bra`. This is the IR rule V-22 (chapter 6 §6.6), checked in stage B with its code; the text form guarantees it by R7.2.
- `LINE`: when present, the first entry has pc 0; pcs strictly increase and are `< code_count`; an entry's line applies to its pc and every later pc up to the next entry. A canonical encoder writes an entry at pc 0 and at every pc whose line differs from the previous instruction's line, and writes no `LINE` range at all for a kernel whose instructions all have line 0 (no source lines known).
- `HINT`: entries sorted by (pc, key), at most one per (pc, key); the rules per key are in §8.8.6.
- The `.ximx` version in the header applies to every kernel.

Note (informative): the `.model` list is a set: its meaning ("needs a progress class at least as strong as the weakest listed model's", chapter 3 R3.8) does not depend on the order in which models are written, so the IR keeps a set and the canonical text lists models in bit order. `.model any` means the same as no `.model` and is dropped when parsed (chapter 7).

### 8.8.6 Placement hints

Hints are semantics-neutral (chapter 15, R15.1), so a decoder that does not understand a hint loses nothing that affects results.

<!-- gen:hint-keys begin -->
| Key | Name | pc must name | Values |
|---|---|---|---|
| 0 | — | — | reserved |
| 1 | `region` | a `bra` (a hint on an unguarded `bra` has no effect but is kept, as in text) | 1 `thin` (`bra.thin`, `.hint L region=thin`), 2 `wide` |
| 2-0x7FFF | — | — | reserved for future standard hints |
| 0x8000-0xFFFF | — | — | implementation-defined hints; no text spelling in OpenXIMX 0.1 (chapter 7, R7.7) |
<!-- gen:hint-keys end -->

**R8.31** {#enc-hint-unknown} A decoder MUST ignore a `HINT` entry with an unknown key. For a known key it MUST first check the key's pc rule (E808 when it fails), whatever the value; an entry whose value is unknown for its key is then ignored. Ignored entries are dropped from the IR, so a file that contains one is not canonical.

### 8.8.7 Canonical container

**R8.32** {#enc-container-canonical} An encoder MUST write:

- the section table at offset 64;
- sections in the order `STRS`, `KERN`, `CODE`, `LITS`, `PRMS`, `XOPS`, `SYMS`, `LINE`, `HINT`, omitting empty optional ones, each at the next aligned offset;
- strings deduplicated, in first-use order: first the names of all kernels, in kernel order; then, for each kernel in kernel order, its extension-unit names in index order followed by its label names in `SYMS` order;
- kernels in source order, and every kernel's ranges contiguous and in kernel order.

**R8.33** {#enc-accept-noncanonical} Decoders MUST accept any container that satisfies §8.8.2-§8.8.6, canonical or not. `encode(decode(b)) = b` holds for canonical files. The toolchain offers `--check-canonical`, which additionally rejects a container that is valid but not canonical (any departure from R8.32, or from the canonical `LINE` rule of R8.30) with E816.

### 8.8.8 What container 1.0 does not encode

**R8.34** {#enc-no-programs} MIMD programs, roles and channels are not encodable in container 1.0: the `.program`, `.role` and `.channel` directives, the `chan.*` instructions, the special registers `%role`, `%rlid` and `%rsize`, and operand kind 7. An encoder MUST refuse a module that contains any of them with E817, naming the construct. Their opcodes (0x60-0x64), special-register codes (0x28-0x2A) and section kinds (`PROG`, `CHNS`) are held for them.

Reason: programs, roles and channels are a planned feature. No OpenXIMX 0.1 implementation runs them (simpipe reports E703), and their semantics (chapter 12 §12.8) are not yet specified. A binary layout defined now would freeze an unreviewed design and could not be tested against an implementation. Holding the codes keeps the layout of every other instruction stable; a later container minor version adds a REQUIRED `PROG` section, which 1.0 decoders reject cleanly by R8.27, and an ISA minor version assigns the held codes.

### 8.8.9 Limits

| Limit | Value | Kind | Enforced by | Reason |
|---|---|---|---|---|
| general registers per thread | 255 (`r0`-`r254`) | architectural (chapter 4, R4.1) | text: `r255` is E201, `.reg` above 255 is E105; binary: E812, E808 | 8-bit field; 255 means "no base" |
| predicates | 8 | architectural (R4.4) | text: E202; binary: 3-bit fields | |
| vector length | 64 registers | architectural | text: E201; binary: E812 | matches the widest SG |
| extension-unit names per kernel | 128 | architectural | text: E503; binary: E808 | OPC 0x80-0xFF |
| instructions per kernel | 2^24 | architectural | text: E507; binary: E808 | bounds decoder memory; branch offsets reach ±2^31 |
| kernels per file | 65,535 | architectural | text: E507; binary: E808 | a kernel index fits in 16 bits for tools, and the kernel table stays under 6.3 MiB |
| literal pool entries per kernel | 255 | container | encoder: E817; binary: E808 | field values 0x00-0xFE |
| sections per file | 64 | container | binary: E806 | |

**R8.35** {#enc-limits} The text front end MUST enforce every architectural limit with the code given, so a module that assembles from text is within them. A module that exceeds only a container limit is valid text but is not encodable: the encoder refuses it with E817. Implementations MAY impose a lower limit on file size (simpipe: 256 MiB, E804).

Note (informative): the text front end applies the same limits, so every module that it accepts can be encoded; §8.14 lists the front-end rules that follow from this chapter.

## 8.9 Decoding

### 8.9.1 Validation order

**R8.36** {#enc-decode-order} A decoder MUST check, in this order, and stop at the first failure. Each step is completed for every kernel (and every instruction) before the next step starts, so the reported code does not depend on the order of kernels in the file:

1. Length ≥ 64 and ≤ the implementation's limit (E804); then the signature (E801). A file shorter than 64 bytes is therefore E804 whatever its first bytes are.
2. `container_major` is supported (E802); any `container_minor` is accepted (R8.39a); `isa_major.isa_minor` is a version the decoder reads (E803; R16.2, R16.2a).
3. `file_size` equals the length (E804).
4. CRC-32 (E805). The CRC is checked before any structure is interpreted, so a corrupted section table is reported as corruption, not as a malformed table.
5. Reserved header bytes and flags are 0; the section table lies within the file; entries are valid, aligned, non-overlapping and multiples of their entry size (E806). An empty section (size 0) needs only an aligned offset that is at most `file_size`.
6. Unknown REQUIRED sections (E807); missing mandatory sections and wrong REQUIRED flags on known sections (E806).
7. Kernel table entries: ranges, range-count sums, limits, names, extension-unit names of at most 16 bytes, reserved fields (E808); referenced strings: in range, NUL-terminated, valid UTF-8 (E809). Bytes of `STRS` that no entry references are not checked.
8. Per instruction, stage A (§8.9.2; E810-E816).
9. Per kernel: branch targets (E815); literal and extension references (E814); symbol, line and hint rules (E808).
10. Per kernel, stage B: the IR validation of chapter 6 §6.6, with the text form's codes.

**R8.37** {#enc-bounded} Every count is checked against its section's size before anything is allocated, so a decoder allocates O(`file_size`) memory and runs in O(`file_size`) time. No input makes a conforming decoder panic, loop or allocate more. Two rules of the container make this achievable, and a decoder MUST check both (E808): the per-section sum of kernel range counts of R8.29, which keeps the total work over all kernels linear; and a bound on string copies: the bytes of all names the decoded module holds (kernel, extension-unit and label names, each counted once per reference) MUST total at most 16 × `file_size`, so repeated references to one long string cannot make decoding quadratic.

### 8.9.2 Instruction decode (stage A)

`DECODE` is a 256-entry table indexed by OPC, generated from `src/tables/`. Each entry holds the opcode, the SUB layout, whether the instruction has a rounding field and a vector-width field, its MEM class, the operand signature (an allowed-kinds bit mask per slot) and its vector count source. Decoding one instruction is O(1) and allocation-free:

```text
decode_instr(w0, w1, w2, w3, pc, kernel) -> Result<Instr, Diag>:
    opc   = w0[7:0]
    entry = DECODE[opc]                         # None for 0x00, reserved values and 0x60-0x64
    if entry is None:                      return E810(pc, opc)
    if w0[31:30] != 0 or w1[31] != 0:      return E811(pc)

    sub = w0[15:8];  ty = w0[19:16];  rnd = w0[22:20]
    g   = w0[23];    gn = w0[24];     gp  = w0[27:25]
    vn  = w0[29:28]; mem = w1[7:0]

    fields = entry.sub_layout.decode(sub)?     # E812 reserved code; E816 bit outside the layout
    if ty > 12:                            return E812(pc, "TY")
    if entry.has_rnd:  if rnd > 4:         return E812(pc, "RND")
    elif rnd != 0:                         return E816(pc, "RND")
    if entry.has_vn:   if vn == 3:         return E812(pc, "VN")
    elif vn != 0:                          return E816(pc, "VN")
    order, scope, l2 = entry.mem_class.decode(mem, fields)?   # R8.13: E812 or E816
    if g == 0 and (gn != 0 or gp != 0):    return E816(pc, "guard")

    kinds = [w1[10:8], w1[13:11], w1[16:14], w1[19:17], w1[22:20]]
    vals  = [w2[7:0],  w2[15:8],  w2[23:16], w2[31:24], w1[30:23]]
    lit_used = false
    for s in 0..5:
        k = kinds[s]
        if k == 7:                         return E812(pc, s, "kind 7")   # reserved kind, before the signature
        if k not in entry.signature[s]:    return E813(pc, s, k)
        if k == NONE and vals[s] != 0:     return E816(pc, s)
        count = entry.count_source.count(s, vn, ty, w3)          # §8.5.4; None if not a vector
        operand[s] = decode_operand(k, vals[s], count)?          # §8.5.2; E812. A pool index is kept as is: its range is step 9 (E814)
        lit_used |= (k == MEMORY) or (k == LITERAL and vals[s] == 0xFF)
    if entry.count_source == LIT_BYTES:    lit_used = true; check unused count bytes are 0 else E816
    if entry.is_branch:                    target = pc + sext32(w3); lit_used = true   # range: step 9
    if entry.is_xop:                       ext = opc - 0x80        # range: step 9 (E814)
    if not lit_used and w3 != 0:           return E816(pc, "LIT")
    canonical_literals(operand, kinds, vals, w3)?               # §8.6 rule 4; E816
    return Instr::from_fields(entry.opcode, fields, ty, rnd, guard(g, gn, gp),
                              order, scope, l2, vn, operand, target, ext)
```

`decode_operand` maps a kind and field to an IR operand using §8.5.2. The literal-placement check of §8.6 rule 4 runs in one pass over the slots. Everything that needs the whole kernel is checked once per kernel in step 9 of R8.36: branch targets (E815), pool indices below `lit_count` and extension indices below `xop_count` (E814), and the pool's first-use order (E816). Because step 8 runs over every instruction before step 9, a stage-A error anywhere in the file is reported before an out-of-range reference.

### 8.9.3 Encoding

Encoding is the inverse, driven by the same table entry: the encoder writes OPC and SUB, TY, RND, the guard, VN, MEM, the slots in order, then LIT (a literal, a memory offset, vector counts or a branch offset). **R8.38** {#enc-e817} An IR module that cannot be encoded MUST be refused with E817, naming the instruction or construct and the limit: a 256th distinct pool literal in one kernel, a construct of §8.8.8, or a module whose ISA version is newer than the encoder's. Every other valid module encodes.

## 8.10 Worked examples

Each example gives the text, the field values, the four words and the 16 bytes in file order. The conformance suite contains each as a test (`conformance/encoding/examples.toml`). The values were computed with an independent hand encoder, `spec/tools/enc-examples.py`, which uses only the layout of §8.2.2.

**1. `add.s32 r3, r1, r2`**

OPC 0x04, TY 1 (`s32`); D = register 3, S0 = register 1, S1 = register 2.
`w0 = 0x00010004`, `w1 = 0x00004900` (K_D = 1, K_S0 = 1, K_S1 = 1), `w2 = 0x00020103`, `w3 = 0`.
Bytes: `04 00 01 00  00 49 00 00  03 01 02 00  00 00 00 00`.

**2. `@!p1 ld.global.acquire.wg.u32 r5, [r2+16]`**

OPC 0x30, SUB 0 (global), TY 0 (`u32`), G = 1, GN = 1, GP = 1; MEM = ACQ | SCOPE(wg) = 0x01 | (2 << 3) = 0x11; D = register 5, S0 = memory with base r2; LIT = 16.
`w0 = 0x03800030`, `w1 = 0x00002911` (K_D = 1, K_S0 = 5), `w2 = 0x00000205`, `w3 = 0x00000010`.
Bytes: `30 00 80 03  11 29 00 00  05 02 00 00  10 00 00 00`.

**3. `bra LOOP` at pc 10 with `LOOP` at pc 4, and `@p0 bra LOOP` at the same place**

OPC 0x40, SUB 0 (BRA, UNI reserved), no operands, LIT = 4 − 10 = −6 = 0xFFFFFFFA.
Unguarded: `w0 = 0x00000040`, `w1 = 0`, `w2 = 0`, `w3 = 0xFFFFFFFA`. Guarded by `p0`: `w0 = 0x00800040`.
Bytes (unguarded): `40 00 00 00  00 00 00 00  00 00 00 00  FA FF FF FF`.

**4. `fma.f32 r0, r1, 2.0, 3.0`** (the kernel's literal pool is empty before this instruction)

`fma.rn.f32 r0, r1, 2.0, 3.0` assembles to the same IR: `.rn` on an instruction other than `cvt` is dropped when parsed (§8.6 rule 3), and the canonical text is `fma.f32`.
OPC 0x08, TY 2 (`f32`), RND 0; D = register 0, S0 = register 1, S1 = literal (the first literal, inline: field 0xFF, LIT = 0x40000000), S2 = literal (pool entry 0 = 0x40400000, field 0x00).
`w0 = 0x00020008`, `w1 = 0x00090900` (K_D = 1, K_S0 = 1, K_S1 = 4, K_S2 = 4), `w2 = 0x00FF0100`, `w3 = 0x40000000`. Pool: `[0x40400000]`.
Bytes: `08 00 02 00  00 09 09 00  00 01 FF 00  00 00 00 40`.

**5. The all-zero and all-ones words.** `00…00` has OPC 0x00: E810. `FF…FF` has OPC 0xFF, a legal `xop` opcode, and R0 ≠ 0: E811 (R0 is checked before the extension index).

**6. `cvt.rni.s32.f32 r2, r1`** (float → int, round to nearest integer)

OPC 0x03, SUB = SRCTY `f32` = 2, TY 1 (`s32`), RND 2 (RN; the class gives the spelling `.rni`); D = register 2, S0 = register 1. `cvt.rn.s32.f32` assembles to the same IR.
`w0 = 0x00210203`, `w1 = 0x00000900`, `w2 = 0x00000102`, `w3 = 0`.
Bytes: `03 02 21 00  00 09 00 00  02 01 00 00  00 00 00 00`.

**7. `sgvote.ballot.b64 {r4, r5}, p1`**

OPC 0x58, SUB = VOTE ballot = 2, TY 12 (`b64`); D = vector at r4 with the implied count 2, S0 = predicate 1.
`w0 = 0x000C0258`, `w1 = 0x00001600` (K_D = 6, K_S0 = 2), `w2 = 0x00000104`, `w3 = 0`.
Bytes: `58 02 0C 00  00 16 00 00  04 01 00 00  00 00 00 00`.

**8. `tmac.m8n8k8.f32.f16 {r8..r9}, {r0}, {r1}, {r8..r9}`** (fragment counts for `%sgsize` = 32, appendix B; the one-register vectors may also be written `r0` and `r1`, chapter 7 R7.4, and the canonical text is as shown; a complete kernel is `examples/spec/08-tmac-m8n8k8.ximx`)

OPC 0x5C, SUB = shape 0 | (input type `f16` = 8) << 1 = 0x10, TY 2 (`f32`); D = vector r8, S0 = vector r0, S1 = vector r1, S2 = vector r8; LIT bytes = counts − 1: D 1, S0 0, S1 0, S2 1.
`w0 = 0x0002105C`, `w1 = 0x000DB600` (K_D = K_S0 = K_S1 = K_S2 = 6), `w2 = 0x08010008`, `w3 = 0x01000001`.
Bytes: `5C 10 02 00  00 B6 0D 00  08 00 01 08  01 00 00 01`.
With `.bf16` inputs SUB is 0x12 and `w0 = 0x0002125C`, so the two forms no longer collide.

**9. `barrier.wait.dev 1`**

OPC 0x48, SUB = BAR FENCE = 1, MEM = SCOPE(dev) = 0; S0 = literal 1 (inline).
`w0 = 0x00000148`, `w1 = 0x00002000` (K_S0 = 4), `w2 = 0x0000FF00`, `w3 = 0x00000001`.
Bytes: `48 01 00 00  00 20 00 00  00 FF 00 00  01 00 00 00`.

**10. `st.global.v4.f32 [r8-4], {r4, r5, r6, r7}`**

OPC 0x31, SUB 0 (global), TY 2, VN 2 (four registers); D none, S0 = memory with base r8, S1 = vector r4 (count 2^VN = 4); LIT = −4.
`w0 = 0x20020031`, `w1 = 0x0001A800` (K_S0 = 5, K_S1 = 6), `w2 = 0x00040800`, `w3 = 0xFFFFFFFC`.
Bytes: `31 00 02 20  00 A8 01 00  00 08 04 00  FC FF FF FF`.

The conformance tests also cover one instruction of every SUB layout and MEM class, every operand kind and count source, the register and predicate maxima (`r254`, `p7`), the pool limit, branch offsets at the kernel's first and last instruction, every E81x condition, the canonical-form violations of §8.6, and one stage-B rule per V-rule of chapter 6 §6.6 decoded from binary.

## 8.11 Versioning and compatibility

- `container_major` changes only for an incompatible container change; `container_minor` for additions (new optional sections, and new REQUIRED sections that older decoders correctly reject).
- `isa_major.isa_minor` is the module's `.ximx` version. New opcodes, SUB values, types, kinds, MEM bits or special registers appear only with a new minor ISA version, and, from version 1.0 on, only in previously reserved values (§8.12).
- The container's version is a separate number. Container 1.0 fixes the framing of a file: the header, the section table and the layout of the sections. The instruction words inside belong to the ISA version.
- **R8.39** {#enc-isa-minor} A decoder MUST reject a file with a newer minor ISA version, and while the major version is 0 a file with any other minor version (R16.2a), up front (E803) rather than fail on its first new instruction. The text form follows the same policy (chapter 16, R16.2 and R16.2a), so text and binary accept the same versions.
- **R8.39a** {#enc-container-minor} A decoder MUST accept a file with any `container_minor` under a `container_major` it supports. Forward compatibility comes from the section rule R8.27: sections a newer minor version adds are ignored when optional and rejected with E807 when REQUIRED, so an older decoder either reads the file fully or refuses it cleanly. (The ISA version is different: a newer `isa_minor` is refused, R8.39.)
- The extension range OPC 0x80-0xFF is stable: an implementation's extension units never collide with future standard opcodes.

## 8.12 Space reserved for extensions

**R8.40** {#enc-reserved-space} Every reserved value below MUST be rejected by an OpenXIMX 0.1 decoder (R8.22). The table records what each is held for, so that planned features fit without moving a field.

| Space | Free in 0.1 | Held for |
|---|---|---|
| OPC 0x0F, 0x1D-0x1E, 0x27-0x2F, 0x35-0x3F, 0x43-0x47, 0x53-0x57, 0x5E-0x5F, 0x65-0x7F | 62 opcodes | future standard instructions |
| OPC 0x4B-0x4F, 0x5D, 0x60-0x64 | 11 opcodes | `mbar.*`, `sgsync`, `chan.*` (§8.8.8) |
| R0 = w0[31:30] | 2 bits | a cache-operation field (for example `.ca`/`.cs`-like policies), or an extension of MEM |
| R1 = w1[31] | 1 bit | an extension of the operand kinds (a 4th kind bit for slot D) |
| MEM bit 6 | 1 bit | a new ordering or memory attribute |
| TY 13-15 | 3 codes | `u64`, `s64`, `f64` pairs or other types |
| RND 5-7 | 3 codes | further rounding modes (for example stochastic rounding) |
| VN 3 | 1 code | `.v8` |
| operand kind 7 | 1 kind | a resource index: channels, token barriers, other per-kernel resources |
| special-register codes 0x03, 0x07, 0x0B, 0x0F, 0x13-0x1F, 0x25-0x27, 0x2B-0xFF | most of 256 | new built-ins; 0x28-0x2A for programs |
| `bra` SUB[0] (BRA layout) | 1 bit | the checked uniformity assertion `bra.uni`; in 0.1 `.uni` is a dropped legacy modifier |
| SUB codes: REDOP 3-7, VOTE 3, CMP 14-15, SPACE 3 | | `and`/`or`/`xor` reductions, further vote modes and comparisons, further spaces |
| `HINT` keys 2-0x7FFF, 0x8000-0xFFFF | | hints outside branches (for example DualFlow merge or loop hints), and implementation-defined hints |
| section kinds | any unused four-letter kind | optional sections (ignored by older decoders when not REQUIRED) |

## 8.13 Comparison with published encodings

| Encoding | What OpenXIMX takes | What differs |
|---|---|---|
| RISC-V (unprivileged ISA manual) | illegal all-zero and all-ones encodings; register specifiers at fixed positions in every format; a block of major opcodes reserved for custom extensions | fixed 128-bit words instead of 32-bit words with a length encoding; no immediate fields scattered across the word, because the 32-bit literal has its own word |
| SPIR-V binary form (§2.3) | a magic-number signature and version words at the head of a module; unknown required content is rejected | sections with explicit sizes instead of one instruction stream; fixed-size instructions instead of a word count per instruction; a fixed byte order |
| AMD GPU ISAs (as documented for the LLVM AMDGPU assembler) | one 32-bit literal per instruction, shared by several operands | a literal pool for the rare second literal; the literal is always present in the word instead of being an extra dword |
| PNG (Third Edition) | the file signature design, required (critical) and optional (ancillary) sections, the CRC-32 | — |
| NVIDIA PTX | — (PTX is a virtual ISA with no binary form; its `0f` hexadecimal float notation is used by the text form, chapter 7) | — |
| NVIDIA SASS | — (undocumented by the vendor; reported to use 128-bit words since Volta, Jia et al. 2018; comparison only) | — |

## 8.14 Front-end requirements implied by this chapter (informative)

The rules above and in chapters 5-7 that they cite put requirements on the text front end. Each is a normative rule elsewhere; they are listed here together:

1. The IR stores no mnemonic string; the canonical text is synthesised from IR fields in the fixed modifier order of chapter 7 §7.6.
2. The ignored modifiers `.rn` (except on `cvt`), `.approx`, `.nc`, `.ca` and `.cg` (except on `ld.global`) are dropped at parse, like the legacy no-ops.
3. `cvt` stores an explicit rounding direction per class (R8.10): float → int without a modifier is RZ; int → float is RN; same-format `.rz .rn .rm .rp` are dropped.
4. `.relaxed` on `atom` and `atom.noret` is dropped: it is their default order.
5. `.model` is stored as a set, printed in bit order; `.model any` is dropped.
6. Labels keep their source order.
7. `r255` is E201; `.reg` above 255 is E105; more than 128 extension-unit names in a kernel is E503; more than 2^24 instructions in a kernel or more than 65,535 kernels in a file is E507.
8. An integer immediate for a narrower integer type must fit that type (E204).
9. A file with another minor `.ximx` version is refused with E601, as one with another major version is (chapter 16 R16.2a).
10. The scan modifiers are spelled `.incl` and `.excl`.
11. The input type of `dot4` and `tmac` is an IR field.
12. `sgreduce`, `sgscan`, `wgreduce` and `wgscan` take only `add`, `min` and `max`.
13. `sgvote.any` and `sgvote.all` take no type suffix; the type of `sgvote.ballot` is `b32` (the default) or `b64` (V-15).
14. `.reg 0` is E105; `.params N` is dropped; `.hint LABEL region=…` is the same IR as `bra.thin`/`bra.wide`, and other `.hint` keys are dropped with W108 (chapter 7 §7.5, R7.7).
15. A hexadecimal bit pattern for an `f16` or `bf16` immediate must fit in 16 bits (E204), and a narrow-integer immediate must fit its type in stage B too (V-21).

## 8.15 References

1. A. Waterman, K. Asanović, et al. (eds.), *The RISC-V Instruction Set Manual, Volume I: Unprivileged Architecture*, sources `src/unpriv/intro.adoc` (instruction-length encoding; all-zero and all-ones illegal encodings), `src/unpriv/rv32.adoc` (register specifiers at the same position in all formats) and `src/unpriv/rv-32-64g.adoc` (major opcode map; custom-0 to custom-3). https://github.com/riscv/riscv-isa-manual, branch main, fetched 2026-12-28.
2. Khronos Group, *SPIR-V Specification* 1.6 (unified), §2.3 Physical Layout of a SPIR-V Module and Instruction. https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html, fetched 2026-12-28.
3. W3C, *Portable Network Graphics (PNG) Specification (Third Edition)*, §5.2, §5.4, §5.5. https://www.w3.org/TR/png-3/, fetched 2026-12-28.
4. LLVM Project, *Syntax of AMDGPU Instruction Operands*, entry "literal". https://llvm.org/docs/AMDGPUOperandSyntax.html, fetched 2026-12-28. AMD's *RDNA3 Instruction Set Architecture Reference Guide* (2023) could not be fetched: UNVERIFIED at the vendor's site.
5. NVIDIA, *Parallel Thread Execution ISA*, version 9.5, §4.5.2 Floating-Point Constants. https://docs.nvidia.com/cuda/parallel-thread-execution/index.html, fetched 2026-12-28.
6. Z. Jia, M. Maggioni, B. Staiger, D. P. Scarpazza, "Dissecting the NVIDIA Volta GPU Architecture via Microbenchmarking", arXiv:1804.06826, 2018. Fetched 2026-12-28. Comparison only.
7. S. Bradner, "Key words for use in RFCs to Indicate Requirement Levels", RFC 2119, 1997; B. Leiba, "Ambiguity of Uppercase vs Lowercase in RFC 2119 Key Words", RFC 8174, 2017 (BCP 14). https://www.rfc-editor.org/rfc/rfc8174.
