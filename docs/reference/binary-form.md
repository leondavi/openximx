<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<!-- SPDX-FileCopyrightText: David Leon -->

# The binary form: `encode`, `decode` and `.xbin`

This page is the reference for the crate's binary form, `openximx::encode`,
`openximx::decode`, `openximx::DecodeOptions` and `openximx::FORMAT_VERSION`
(module `src/encoding/`). The normative text is spec chapter
8; the design summary is DESIGN.md §7. Everything here is tested; the tests
are named at the end.

## Use

```rust
use openximx::{assemble, decode, encode, to_text, AsmOptions, DecodeOptions, SourceFile};

let src = SourceFile::new("k.ximx", ".ximx 0.1\n.kernel k\n    add.s32 r3, r1, 7\n    exit\n");
let module = assemble(&src, &AsmOptions::default())?.module;
let bytes = encode(&module)?;                                      // canonical .xbin
let back = decode(&bytes, DecodeOptions::new().check_canonical(true))?;
assert_eq!(to_text(&back), to_text(&module));
# Ok::<(), openximx::Error>(())
```

`DecodeOptions` has two settings:

| Setting | Default | Effect |
|---|---|---|
| `check_canonical(true)` | off | the file must also be byte for byte what `encode` writes for its module (spec R8.32); a valid file that is not is E816. This is `--check-canonical`. |
| `max_file_size(Some(n))` | `DEFAULT_MAX_FILE_SIZE`, 1 GiB | a file longer than `n` bytes is E804 (spec R8.35). 1 GiB admits a kernel at the 2^24-instruction limit; simpipe passes 256 MiB; `None` lifts the limit. |

## Guarantees

- **Round trip.** `decode(encode(m)) == m` for every module container 1.0 can
  hold (R8.1), labels, source lines and placement hints included. The `.uni`
  assertions of `Kernel::uniform_assertions` are linter input (X305): no
  section carries them, a decoded kernel has none, and kernel equality
  ignores them (R8.2a); the BRA layout's UNI bit stays reserved (E812).
- **One encoding per instruction.** The decoder rejects every bit pattern
  except the canonical one (R8.2, R8.21), so `encode(decode(b)) == b` for every
  canonical file.
- **One validator.** A decoded module passes the validator the text front end
  uses (spec §6.6, rules V-1 to V-21) and gets the same codes (R8.3, R8.24):
  `sgreduce.f16x2` is E301 whether it came from text or binary.
- **Refusals.** `encode` refuses with E817 a module with programs, roles or
  channels, a kernel that needs a 256th distinct pool literal, or a module of
  another ISA version than the crate's. Every other valid module encodes.

## What the decoder checks, and in which order

The decoder follows spec R8.36 and reports the first failure. Each step
finishes for the whole file before the next begins.

| Step | Checks | Codes |
|---|---|---|
| 1-4 | length, signature (with a note for a byte-swapped one), container and ISA versions, `file_size`, CRC-32 | E801-E805 |
| 5-6 | reserved header bytes, the section table: entries in the file, aligned, not overlapping, sizes a multiple of the entry, zero padding, unknown REQUIRED sections, mandatory sections and REQUIRED flags | E806, E807 |
| 7 | kernel entries: ranges, limits, reserved fields; names (identifiers, unique), parameter kinds, extension-unit names (unique); strings in `STRS`, NUL-terminated, UTF-8 | E808, E809 |
| 8 | every instruction word, in the order of the pseudocode of §8.9.2 | E810-E813, E816 |
| 9 | per kernel: branch targets; pool and extension-unit references; the pool's first-use order and distinct values; labels, lines and hints | E815, E814, E816, E808 |
| 10 | per kernel: the IR validator | E1xx-E5xx, as for text |

Two orderings inside stage A go beyond the pseudocode's letter: operand kind 7
is checked before the slot's signature, so it is E812 as table R8.22 lists it,
and a SUB field's reserved code (E812) is reported before a stray SUB bit
(E816).

## Bounded cost

Decoding is O(`file_size`) in time and memory, whatever the input (R8.37):
every count is checked against its section before anything is allocated, and
decoding a word allocates nothing. Two further bounds close the gaps the
per-range checks leave, both reported as E808:

- the ranges of all kernels into each per-kernel section (`CODE`, `LITS`,
  `PRMS`, `XOPS`, `SYMS`, `LINE` and `HINT`, R8.29) hold at most as many
  entries as the section, since overlapping ranges would
  make one entry be decoded once per kernel;
- the names copied out of `STRS` total at most 16 bytes per byte of file,
  since one long string referenced by many labels would otherwise be copied
  once per reference.

A canonical file is far inside both.

## Throughput

`cargo bench --bench encode_decode` (release build, Apple M-series host under
a load average of about 12 on 10 cores):

| Input | Encode | Decode | Decode, canonical check |
|---|---|---|---|
| the corpus, 71 kernels, 6,043 instructions | 38 ns/instruction | 193 ns/instruction | 231 ns/instruction |
| one kernel of 100,001 instructions | 29 ns/instruction | 153 ns/instruction (6.5 M/s, 157 MB/s) | 182 ns/instruction |

Decoding runs stage A twice per word (step 8 keeps only the 24 bytes step 9
needs, and step 10 decodes again) so that it never holds a decoded copy of the
whole file; on an idle host before that change decode measured 104 ns per
instruction. The rest of the decode time is mostly the IR validator (stage B),
which text assembly runs too.

## Single source of truth

Every opcode, SUB layout, MEM class, vector-count source, operand signature and
code value comes from the instruction tables: `src/tables/encoding.rs` (the
encoding columns and the SUB, TY, RND and SCOPE codes) and
`src/tables/field_codes.rs` (MEM bits, VN, special registers and the container
codes). The decode table `DECODE` is built from them in a const, so an
inconsistency stops the build. The opcode map of spec §8.3.1 and the Encoding
section of every chapter 9 page are generated from the same tables.

## Tests

| Test | What it shows |
|---|---|
| `tests/encoding_roundtrip.rs` | text -> IR -> binary -> IR -> text, `decode(encode(m)) == m` and `encode(decode(b)) == b` for the 65 corpus files (71 kernels, 28 third-party), every conformance `.ximx` that assembles, the 21 spec examples and the 60 chapter 9 examples |
| `tests/encoding_hand.rs` | the worked examples of §8.10 byte for byte, and a sample of every format hand-encoded from the layout table alone |
| `tests/encoding_conformance.rs` | the 167 cases of `conformance/encoding/`: every SUB layout, MEM class, operand kind and count source, the limits, every E801-E817, one V-rule per case from binary |
| `tests/encoding_fuzz.rs` | random valid modules round-trip; accepted words are canonical; random and mutated files never panic and stay fast (`OPENXIMX_FUZZ_CASES`, 10^6 in the acceptance run) |
| unit tests in `src/encoding/` | the word layout, the decode table against the tables, every stage-A check, the container frame, CRC-32 check values |

## References

- W3C, *Portable Network Graphics (PNG) Specification (Third Edition)*,
  section 5.5 "CRC algorithm" and Annex D, sample CRC implementation:
  the CRC-32 of the file header (spec section 8.8.2).
  <https://www.w3.org/TR/png-3/>
- M. E. Kounavis and F. L. Berry, "A Systematic Approach to Building High
  Performance Software-based CRC Generators", *Proceedings of the 10th IEEE
  Symposium on Computers and Communications (ISCC 2005)*, pp. 855-862, IEEE,
  2005. DOI [10.1109/ISCC.2005.18](https://doi.org/10.1109/ISCC.2005.18):
  the slicing-by-8 method `src/encoding/crc32.rs` uses to compute that CRC
  eight bytes at a time.
