# 6. Instruction formats

This chapter defines the IR that both forms of a module denote: the text form (chapter 7) and the binary form (chapter 8). It gives the fields of an instruction, the operand kinds, the operand signatures in general form, and the validity rules every instruction must satisfy whichever form it came from. Chapter 9 gives each instruction's own signature, types and semantics; it is generated from the same tables (`src/tables/`).

Rules are numbered R6.*n* or V-*n* and carry an anchor (`{#fmt-…}`) listed in `spec/anchors.txt`.

## 6.1 The instruction

**R6.1** {#fmt-instr-fields} An instruction is the tuple of the following fields. Nothing else is part of an instruction's identity; in particular the IR holds no mnemonic string, no modifier order and no record of which accepted spelling was used.

| Field | Values | Present on |
|---|---|---|
| opcode | one of the opcodes of chapter 8 §8.3.1 | every instruction |
| sub-fields | the values of the opcode's SUB layout (chapter 8 §8.3.2): space, operation, comparison, mode, shape, `hi`, `excl`, `fence`, extension function | per opcode |
| type | one of the 13 types (chapter 5 §5.1) | every instruction (a default where the text has none) |
| second type | the source type of `cvt`, the input type of `dot4` and `tmac` | `cvt`, `dot4`, `tmac` |
| rounding | none, RZ, RN, RM, RP (chapter 5 §5.6) | `cvt` |
| guard | none, or (predicate `p0`-`p7`, negated) | every guardable instruction (V-17) |
| memory order | none, relaxed, acquire, release, acq_rel, sc | `ld`, `st`, `atom`, `atom.noret`, `fence` |
| scope | `sg`, `wg`, `dev`, `sys` | `ld`, `st`, `atom`, `atom.noret`, `fence`; fenced barriers |
| cache hint | L2-only (`.cg`) | `ld` (V-7 restricts it to space `global`) |
| vector width | 1, 2, 4 | `ld`, `st` |
| operands | five slots: D, S0, S1, S2, S3 (§6.2) | every instruction |
| target | an instruction index of the same kernel | `bra` |
| extension index | an index into the kernel's extension-unit names | `xop` |

A kernel is a sequence of instructions plus its declarations (parameters, `.reg`, `.local`, `.model`, `.progress`), its labels, its placement hints and, optionally, a source line per instruction (chapter 3, chapter 7). Labels, hints and source lines are not part of any instruction's identity; hints are semantics-neutral (chapter 15, R15.2).

**R6.2** {#fmt-defaults} A field that the text form leaves out takes its default, and the default is an ordinary IR value: there is no separate "unspecified" state. The defaults are: type `u32` (`f32` for `fma` and the SFU instructions, `b32` for `sgvote.ballot`); scope `dev`; memory order none for `ld` and `st`, relaxed for `atom` and `atom.noret`, sc for `fence`; inclusive scans; vector width 1; the default rounding of each `cvt` class (chapter 5 §5.6).

## 6.2 Operand slots and kinds

**R6.3** {#fmt-slots} Every instruction has five operand slots. D is the destination slot; S0-S3 are source slots. A slot that an instruction does not use holds the kind *none*.

| Kind | Name | Denotes | Text (chapter 7) |
|---|---|---|---|
| none | — | the slot is empty | — |
| R | register | general register `r0`-`r254` (chapter 4) | `r5` |
| P | predicate | predicate `p0`-`p7`, optionally negated where the signature says so (written P!) | `p1`, `!p1` |
| S | special register | a built-in value (chapter 4 §4.3) | `%gid.x` |
| L | literal | a 32-bit immediate pattern (chapter 5 §5.7) | `42`, `-1.5`, `0f7fc00001` |
| M | memory reference | an optional base register plus a signed 32-bit offset; for `ld.arg` a parameter index | `[r2+16]`, `[1024]`, `[0]` |
| V | register vector | `count` consecutive registers, 1 ≤ count ≤ 64, the last ≤ `r254` | `{r4, r5, r6, r7}`, `{r4..r7}` |
| C | channel | a channel of a MIMD program (not encodable in container 1.0) | a channel name |

**Value** below abbreviates the kinds {R, S, L}: a source that may be a register, a special register or an immediate.

`chan.tryrecv` writes two destinations; its predicate destination is held in S1 (an exception recorded in its table entry).

## 6.3 Guards

**R6.4** {#fmt-guard} An instruction with the guard (`p`, negated) executes for a thread only if `p` is true (not negated) or false (negated). A thread for which the guard is false executes nothing: no register, predicate or memory location changes, and no exception occurs. For a tangled instruction the thread is a non-participant (chapter 11, R11.2); a guard-false thread still belongs to the instruction's dynamic instance.

Barriers and `grid.sync` cannot be guarded (V-17): every thread that reaches a barrier takes part in it.

## 6.4 Modifier groups

A modifier is a dot-separated word after the base mnemonic. Each instruction accepts the groups its table entry lists, at most one value per group. The text form accepts modifiers in any order; the canonical text prints them in the order of chapter 7 §7.6.

| Group | Values | Instructions | IR field |
|---|---|---|---|
| space | `global` `local` `arg` | `ld`, `st` (not `arg`), `atom`, `atom.noret` (not `arg`) | sub-field space |
| operation | `add` `min` `max` `exch` `cas` `and` `or` `xor` | `atom`; `atom.noret` (not `exch`, `cas`) | sub-field operation |
| reduction | `add` `min` `max` | `sgreduce`, `sgscan`, `wgreduce`, `wgscan` | sub-field operation |
| scan kind | `incl` `excl` | `sgscan`, `wgscan` | sub-field `excl` |
| comparison | `eq` `ne` `lt` `le` `gt` `ge` `equ` `neu` `ltu` `leu` `gtu` `geu` `num` `nan` | `cmp` | sub-field comparison |
| vote mode | `any` `all` `ballot` | `sgvote` | sub-field mode |
| shuffle mode | `idx` `up` `down` `xor` | `sgshuffle` | sub-field mode |
| shape | `m8n8k8` `m16n16k16` | `tmac` | sub-field shape |
| high half | `hi` | `mul` | sub-field `hi` |
| order | `relaxed` `acquire` `release` `acq_rel` `sc` | `ld`, `st`, `atom`, `atom.noret`, `fence` (V-7) | memory order |
| scope | `sg` `wg` `dev` `sys` | ordered accesses, atomics, fences; barriers (`wg` `dev` `sys`, V-8) | scope (and, on a barrier, sub-field `fence`) |
| cache | `cg` | `ld.global` | cache hint |
| vector | `v2` `v4` | `ld`, `st` (V-5) | vector width |
| rounding | `rz` `rn` `rm` `rp` `rzi` `rni` `rmi` `rpi` | `cvt` (chapter 5 §5.6) | rounding |
| extension | `<unit>` and an optional function number | `xop` | extension index, sub-field function |
| hint | `thin` `wide` | `bra` (semantics-neutral, chapter 15) | the kernel's hint table, not the instruction |
| type | chapter 5 §5.1; one, or two for `cvt`, `dot4`, `tmac` | per V-1 | type, second type |

Older spellings of modifiers, the legacy no-op modifiers and the ignored hardware modifiers are listed in chapter 7 §7.4; they are accepted and dropped at parse.

## 6.5 Format classes and operand signatures

An instruction's **operand signature** gives, per slot, the set of kinds the slot accepts. A format class is a family of instructions with the same signature. The per-instruction signature is part of each table entry and is printed in chapter 9 and used by the decoder (chapter 8 §8.9.2).

> **Generated.** The table between the markers below is generated from the instruction tables (`src/tables/`: each entry's `signature: [KindSet; 5]` and the literal-word use its encoding implies) by `cargo run --bin gen-spec`; `tests/spec_in_sync.rs` fails if the committed text differs. Instructions with the same signature and literal-word use share a row, in the order of the opcode map. "value" is {R, S, L}; sub-field refinements (`ld.arg`, `sgvote.ballot`) are in each instruction's chapter 9 entry.

<!-- gen:format-classes begin -->
| Instructions | D | S0 | S1 | S2 | S3 | Literal word (chapter 8) |
|---|---|---|---|---|---|---|
| `mov`, `neg`, `abs`, `not`, `popcount`, `clz`, `bitrev`, `rcp`, `sqrt`, `rsqrt`, `sin`, `cos`, `exp2`, `log2`, `wgreduce`, `wgscan`, `sgreduce`, `sgscan` | R | value | — | — | — | first literal |
| `sel` | R | value | value | P! | — | first literal |
| `cvt` | R | value | value or none | — | — | first literal |
| `add`, `sub`, `mul`, `div`, `rem`, `min`, `max`, `and`, `or`, `xor`, `shl`, `shr`, `wgbcast` | R | value | value | — | — | first literal |
| `mad`, `fma`, `bfe`, `perm`, `dot4` | R | value | value | value | — | first literal |
| `bfi` | R | value | value | value | value | first literal |
| `cmp` | P | value | value | — | — | first literal |
| `ld` | R or V | M | — | — | — | memory offset |
| `st` | — | M | value or V | — | — | memory offset |
| `atom` | R | M | value | value or none | — | memory offset |
| `atom.noret` | — | M | value | — | — | memory offset |
| `fence`, `exit`, `nop`, `grid.sync` | — | — | — | — | — | unused |
| `bra` | — | — | — | — | — | branch offset |
| `barrier.wait`, `barrier.arrive` | — | L or none | L or none | — | — | first literal |
| `sgvote` | R or P or V | P! | — | — | — | unused |
| `sgshuffle` | R | R | value | value or none | — | first literal |
| `tmac` | V | V | V | V | — | vector counts |
| `xop` | V | V | V or none | V or none | — | vector counts |
| `chan.send` | — | C | value | — | — | not encodable in container 1.0 |
| `chan.recv`, `chan.count` | R | C | — | — | — | not encodable in container 1.0 |
| `chan.trysend` | P | C | value | — | — | not encodable in container 1.0 |
| `chan.tryrecv` | R | C | P | — | — | not encodable in container 1.0 |
<!-- gen:format-classes end -->

## 6.6 Validity rules

These rules apply to the IR, after the text has been parsed and bound (chapter 7 §7.4, step 6) or after a binary word has been decoded (chapter 8 §8.9, stage B). One shared validator checks them, and a violation has the same diagnostic code whichever form the module came from (chapter 8, R8.3). The codes are those of appendix C.

**R6.5** {#fmt-validator} An implementation MUST reject a module that breaks any rule V-1 to V-22, with the code the rule gives. The outcome class of every violation is *erroneous* (appendix A): the module is not valid and is not run.

| Rule | Anchor | Statement | Code |
|---|---|---|---|
| V-1 | {#fmt-V-1} | The type is in the instruction's type set (table below). | E301 |
| V-2 | {#fmt-V-2} | `cvt`: (type, second type) is a pair of one conversion class of chapter 5 §5.6 (E301), and the rounding is in that class's allowed set (E302). | E301, E302 |
| V-3 | {#fmt-V-3} | `dot4`: (type, input type) is (`s32`, `s8`) or (`u32`, `u8`). `tmac`: (`f32`, `f16`), (`f32`, `bf16`), (`s32`, `s8`) or (`s32`, `u8`). | E301 |
| V-4 | {#fmt-V-4} | An atomic with type `f32` has the operation `add` or `exch` (`atom`), or `add` (`atom.noret`). | E301 |
| V-5 | {#fmt-V-5} | A vector width of 2 or 4 appears only on `ld` and `st` with space `global` or `local` (E302) and with a 4-byte type: `u32`, `s32`, `f32`, `b32`, `f16x2`, `bf16x2` (E301). The data operand (D of `ld`, S1 of `st`) is a vector of exactly that many registers, and is not a vector when the width is 1 (E104). | E301, E302, E104 |
| V-6 | {#fmt-V-6} | `st` has space `global` or `local`. | E302 |
| V-7 | {#fmt-V-7} | Memory orders: `ld` takes none, `relaxed` or `acquire`, and an order other than none only with space `global`; `st` takes none, `relaxed` or `release`, likewise only with `global`; `atom` takes `relaxed`, `acquire`, `release`, `acq_rel` or `sc`; `atom.noret` takes `relaxed` or `release` (reductions form no acquire pattern, as in PTX); `fence` takes `acquire`, `release`, `acq_rel` or `sc`. A scope other than the default on `ld` or `st` requires an order other than none. The cache hint appears only on `ld` with space `global` (the text front end drops `.cg` elsewhere, table 7.4-B, so only a binary can break this part). | E302 |
| V-8 | {#fmt-V-8} | A barrier's fence scope is `wg`, `dev` or `sys`. | E302 |
| V-9 | {#fmt-V-9} | `ld.arg`: the memory operand has no base register (E205), and its index is at least 0 and, when the kernel declares `.params`, less than the number of declared parameters (E502). | E205, E502 |
| V-10 | {#fmt-V-10} | A barrier id is a literal 0-15; a barrier thread count is a literal 1-4096. | E206 |
| V-11 | {#fmt-V-11} | A literal shuffle segment width is a power of two, 1 to 64. | E206 |
| V-12 | {#fmt-V-12} | A predicate destination (`cmp`, `sgvote.any`, `sgvote.all`, `chan.trysend`, `chan.tryrecv`) is not negated. | E202 |
| V-13 | {#fmt-V-13} | Operand presence: `atom` has S2 if and only if its operation is `cas`; `cvt` has S1 if and only if its type is `f16x2` or `bf16x2`; a barrier has S1 only together with S0; `xop` has S2 only together with S1. | E104 |
| V-14 | {#fmt-V-14} | `atom.noret` does not use `exch` or `cas`. | E302 |
| V-15 | {#fmt-V-15} | `sgvote.any` and `sgvote.all` have type `u32` (the default; the text form takes no type suffix). `sgvote.ballot` has type `b32` with a register destination, or `b64` with a destination vector of 2 registers. | E301 |
| V-16 | {#fmt-V-16} | The comparisons `equ`, `neu`, `ltu`, `leu`, `gtu`, `geu`, `num` and `nan` need type `f32`. | E301 |
| V-17 | {#fmt-V-17} | `barrier.wait`, `barrier.arrive` and `grid.sync` are unguarded. | E404 |
| V-18 | {#fmt-V-18} | When the kernel declares `.reg N`, every register it names (vectors included) is below `rN`. | E501 |
| V-19 | {#fmt-V-19} | An extension-unit name is 1-16 characters of lower-case letters, digits and `_`, starting with a letter; a kernel names at most 128 units, and its units are first used in index order 0..n−1, each at least once (R8.30). | E503 |
| V-20 | {#fmt-V-20} | A kernel has at least one instruction (E504) and at most 2^24; a file has at most 65,535 kernels (E507). | E504, E507 |
| V-21 | {#fmt-V-21} | A literal operand fits the type its slot reads (chapter 5, R5.11): for `u8`, `s8`, `u16` and `s16`, the 32-bit pattern is the zero-extension (unsigned) or sign-extension (signed) of a value in the type's range; for `f16` and `bf16`, bits [31:16] are zero. In OpenXIMX 0.1 this concerns S1 of `st` with a narrow type, and S0 and S1 of `cvt` with a narrow source type. | E204 |
| V-22 | {#fmt-V-22} | A kernel's last instruction is an unguarded `exit` or an unguarded `bra`. The text front end guarantees it by appending an `exit` (chapter 7, R7.2); a module built in code or decoded from binary is checked. | E508 |

Type sets for V-1 ("16-bit packed" is `f16x2`, `bf16x2`; "narrow" is `u8`, `s8`, `u16`, `s16`, `f16`, `bf16`):

> **Generated.** The table between the markers below is generated from each entry's `types: TySet`, `default_ty` and number of type suffixes, with the V-rules its chapter 9 entry cites as refining the set, by `cargo run --bin gen-spec`; `tests/spec_in_sync.rs` fails if the committed text differs.

<!-- gen:type-sets begin -->
| Instructions | Allowed types | Default | Refined by |
|---|---|---|---|
| `mov`, `sel`, `add`, `sub`, `mul`, `neg`, `abs`, `min`, `max` | `u32` `s32` `f32` `b32` 16-bit packed | `u32` | — |
| `cvt` | `u32` `s32` `f32` `b32` 16-bit packed narrow | none: two types are required | V-2, V-13 |
| `mad`, `div`, `cmp`, `atom`, `atom.noret`, `wgbcast`, `sgshuffle` | `u32` `s32` `f32` `b32` | `u32` | V-16, V-4 |
| `fma` | `f32` 16-bit packed | `f32` | — |
| `rem`, `and`, `or`, `xor`, `not`, `shl`, `shr`, `popcount`, `clz`, `bitrev`, `bfi`, `perm` | `u32` `s32` `b32` | `u32` | — |
| `bfe` | `u32` `s32` | `u32` | — |
| `dot4` | `u32` `s32` | none: two types are required | V-3 |
| `rcp`, `sqrt`, `rsqrt`, `sin`, `cos`, `exp2`, `log2` | `f32` | `f32` | — |
| `ld`, `st` | `u32` `s32` `f32` `b32` 16-bit packed narrow | `u32` | V-5, V-21 |
| `fence`, `bra`, `exit`, `nop`, `barrier.wait`, `barrier.arrive`, `grid.sync`, `xop`, `chan.send`, `chan.recv`, `chan.trysend`, `chan.tryrecv`, `chan.count` | `u32` | none: no type suffix; the IR type is `u32` | — |
| `wgreduce`, `wgscan`, `sgreduce`, `sgscan` | `u32` `s32` `f32` | `u32` | — |
| `sgvote` | `u32` `b32` `b64` | `u32` | V-15 |
| `tmac` | `s32` `f32` | none: two types are required | V-3 |
<!-- gen:type-sets end -->

Rationale (informative): per-field masks in a decode table cannot express these cross-field rules, so a binary that broke one (for example `sgreduce.and`) could reach an engine although the text front end refuses it. The rules are therefore written once, as IR rules, for every present and future form of the ISA.

Note (informative): rules that need launch-time values are not validity rules: a `ballot.b32` at `%sgsize` > 32 (E604), `tmac` under MIMD (E603), and `tmac` fragment counts that do not match `%sgsize` (appendix B) are checked at launch.
