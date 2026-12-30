// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The introduction of spec chapter 9: its pages, the instructions on each,
//! how to read an entry, and the helper functions of the pseudocode.

use super::super::Section;
use super::{entry_anchor, page_file, section_entries, GENERATED_NOTE};
use std::fmt::Write as _;

/// How to read an entry, and the notation beyond chapter 0 §0.6.3.
const READING: &str = "\
Every entry has the sections of the template in [../README.md](../README.md#the-per-instruction-reference-template), \
in this order: Syntax, Operands, Types, Modifiers, Encoding, Semantics, Modes, Memory and sync, Exceptions, Unit, \
Energy, Since, Example. The data come from one source, the instruction tables of the openximx crate (`src/tables/`): \
the same entries drive the text front end, the validator, the encoder and decoder, and these pages. The Unit and \
Energy sections are informative; their numbers are simpipe's (`spec/data/simpipe-timing.json`).

The Encoding section gives the instruction's fields in the 128-bit word of chapter 8 §8.2.2: the major opcode OPC, \
the SUB layout and its codes (§8.3.2), the TY codes of the allowed types (§8.4.1), whether RND and VN are fields \
(§8.4.2, §8.4.4), the MEM class (§8.4.5), the operand signature as the kind codes each slot accepts (§8.5.2), what \
the literal word LIT holds (§8.5.3, §8.6) and where vector counts come from (§8.5.4). The opcode map of all \
instructions is [opcode-map.md](opcode-map.md), identical to chapter 8 §8.3.1.

Each example is the body of a kernel: `tests/spec_in_sync.rs` assembles every one as

```ximx
.ximx 0.1
.program examples
.role main kernel=example threads=32
.channel jobs depth=16
.end
.kernel example
<the example>
```

(the program block gives the channel pages their channel `jobs`). The tests also pass every \
example through the binary form.";

/// The helpers the semantics use besides chapter 0 §0.6.3.
const NOTATION: &str = "\
| Helper | Meaning |
|---|---|
| `P` | the participants: the guard-true threads of the issuing group; for a tangled instruction, of its dynamic instance (chapter 11) |
| `d[l]`, `a[l]` | an operand of lane `l`; for a vector operand, `d[l][i]` is its register `i` |
| `int(x)` | `x` read as an integer by `T`'s signedness: `sext32(x)` for `s32`, `zext32(x)` for `u32` and `b32` |
| `F(x)` | `x` read as a value of `T`'s floating-point format |
| `R(v)` | the real or special value `v` rounded to `T`'s format, to nearest with ties to even; a NaN result is the canonical NaN (R5.6, R5.7) |
| packed types | for `f16x2` and `bf16x2` an expression in `F` and `R` is evaluated for element 0 (bits [15:0]) and element 1 (bits [31:16]) independently, and the two results are packed (R5.7) |
| `w32(v)` | `v mod 2^32`, as a 32-bit pattern |
| `ext_T(x)` | the low bits of `x` that `T` holds, sign- or zero-extended to 32 bits by `T`'s signedness (identity for 32-bit types) |
| `x[hi:lo]` | a bit field (chapter 0 §0.6.1); `x[i]` one bit |
| `mem_T[addr]` | the value of type `T` at byte address `addr` of the instruction's space |
| `trunc(v)` | `v` rounded toward zero to an integer |
| `isnan(v)` | true for a NaN |
| `size(T)` | the width of `T` in memory, in bytes (R5.1) |
| `base(l)` | the value of a memory operand's base register in lane `l`; 0 without a base register |
| `min`, `max`, `floor`, `sqrt` | the exact mathematical functions |
| `sext32`, `zext32`, `sext`, `zext`, `bits32`, `f32`, `fold`, `identity` | as chapter 0 §0.6 defines them |

Other helpers are defined in the entry that uses them, in the paragraph after its pseudocode.";

/// Who the participants of a sub-group collective are (chapter 11).
const PARTICIPANTS: &str = "\
For the sub-group collectives (`sgvote`, `sgshuffle`, `sgreduce`, `sgscan`, `tmac`), `P` is the participants of the \
dynamic instance: the live threads of one logical SG that reach the instruction with equal iteration counts of \
every enclosing loop, whatever branches they took (R11.1, `tangled-C1`), and whose guard is true (R11.2, `tangled-C0`). Every participant reads its sources before any \
destination of the instance is written. The instance completes when every live thread of the SG has \
arrived at it or cannot join it; a thread in a later iteration, or one that cannot reach it in this iteration, never \
delays it (R11.3, `tangled-C6`). The \
result depends only on the participants and their operands, in every column (R11.4, `tangled-C2`).";

/// The chapter's README.
pub(super) fn readme() -> String {
    let mut out = String::from(GENERATED_NOTE);
    out.push_str("\n# 9. Instruction reference\n\n");
    out.push_str(
        "This chapter is **generated** from the instruction tables of the openximx crate by `cargo run --bin \
         gen-spec`. Do not edit its pages by hand: `tests/spec_in_sync.rs` fails if they differ from the \
         generator's output, if an entry lacks its types, semantics, contract class or encoding, or if an example \
         does not assemble.\n\n",
    );
    out.push_str("## Pages\n\n| Page | Instructions |\n|---|---|\n");
    for (i, &section) in Section::ALL.iter().enumerate() {
        let file = page_file(section);
        let names: Vec<String> =
            section_entries(section).map(|e| format!("[`{}`]({file}.md#{})", e.name, entry_anchor(e))).collect();
        let _ = writeln!(out, "| [9.{} {}]({file}.md) | {} |", i + 1, section.title(), names.join(", "));
    }
    out.push_str("| [Opcode map](opcode-map.md) | every major opcode (chapter 8 §8.3.1) |\n\n");
    let _ = write!(
        out,
        "## Reading an entry\n\n{READING}\n\n## Notation\n\n{NOTATION}\n\n## Participants of a collective\n\n{PARTICIPANTS}\n"
    );
    out
}
