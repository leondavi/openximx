<!--
SPDX-FileCopyrightText: 2026 David Leon
SPDX-License-Identifier: GPL-3.0-or-later
-->
# Binary-form conformance tests (`kind = "encoding"`)

These tests pin spec chapter 8: the instruction word, the container and the decoder's validation
order. `tests/encoding_conformance.rs` runs them; every code E801-E817 has at least one case.

| File | Cases |
|---|---|
| `examples.toml` | the worked examples of §8.10, word for word and byte for byte, and a plain-register `xop` source (kind 6) |
| `layouts.toml` | one instruction per SUB layout, MEM class, operand kind, vector count source and `cvt` class |
| `limits.toml` | `r254`, `p7`, 64-register vectors, the 255-entry pool and its 256th literal (E817), 128 extension units, branch offsets to the first and last instruction, kernel-table limits |
| `reject.toml` | every illegal, reserved and non-canonical encoding, by code, in the order of R8.36 |
| `stage_b.toml` | one IR rule V-1..V-22 of chapter 6 §6.6 per case, broken in a binary and reported with the text form's code (R8.24) |

## Format

Format 1 of the conformance suite, with one test file holding several cases. The top level has
`format = 1`, `id`, `title`, `spec` (the anchors the file covers), `since` and `[expect] kind =
"encoding"`. Each `[[case]]` has an `id` and its own `spec` anchors, an optional `note`, and:

- **the module**: `kernel` (instruction lines of a kernel `t` in a `.ximx 0.1` file; lines ending in
  `:` are labels), or `module` (a whole file), optionally followed by `repeat = { line, from, to }`
  (the line once for each `i` in `from..to`, with `{i}` replaced);
- **an expected encoding** of instruction `pc` (default 0): `words` (`w0`..`w3`), `bytes` (the 16
  bytes in file order), `pool` (the kernel's literal pool) or `pool_len`;
- **or a change** to the encoded file, applied in this order: `set_word` (the four words of
  instruction `pc`), `patch` (`{ pc, word, lo, width, value }`: bits `[lo + width - 1 : lo]` of word
  `w<word>`), `bytes_patch` (`{ at, size, value }` bytes of the file, of a `section = "KIND"`'s
  contents, or of an `entry = "KIND"` of the section table), `truncate` (a length), `append` (hex
  bytes); then `fix_file_size` rewrites the header's `file_size`, and the CRC is recomputed unless
  `keep_crc`;
- **the outcome**: `code` (the decoder's first diagnostic), or none (the file decodes; unchanged files
  and `canonical` ones must also re-encode to the same bytes); `canonical = true` decodes with
  `--check-canonical`; `refuse` is the encoder's code (E817).

Values are integers or `"0x..."` strings; a four-letter string is a section kind's tag.

Every word and patch position is derived from the layout tables of §8.2.2 and §8.8.2-§8.8.5 alone;
each file's header comment gives the derivation.
