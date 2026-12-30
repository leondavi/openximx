<!--
SPDX-License-Identifier: GPL-3.0-or-later
SPDX-FileCopyrightText: David Leon
-->

# Contributing to OpenXIMX

Contributions are welcome under the project's licence, GPL-3.0-or-later
([LICENSE](LICENSE)). This file is the quality standard every change is
reviewed against, the checks to run before a change is merged, the commit
rules, and a walk-through of adding an instruction. The
[documentation index](docs/README.md) lists the guides and reference pages.

The standard in one sentence: "make sure the
implementation of OpenXIMX is top quality, the code the design the docs
everything should be documented well, high quality, efficient code, split
into files with reasonable names, excellent coding conventions."

## Structure and naming

- One concept per module. Split a file when it passes about 600 lines or
  holds two concerns. No grab-bag `utils.rs`, `misc.rs` or `helpers.rs`.
- File and module names say what is inside (`lexer.rs`, `diag/codes.rs`,
  `analysis/reconv.rs`). The layout follows `DESIGN.md` section 3.3; a change
  that departs from it gives the reason in its commit message
  ([DESIGN.md](DESIGN.md)).
- `src/lib.rs` is a short, documented table of contents.
- The public API is small and deliberate (`DESIGN.md` section 3.4). Everything
  else is `pub(crate)` or private. Types with invariants have private fields
  and are made by constructors or builders that check them: in this crate an
  `ir::Instr` or `ir::Kernel` exists only if it passed the validator.

## Rust conventions

- `cargo fmt` (the repository's `rustfmt.toml`) and
  `cargo clippy --all-targets -- -D warnings`. Pedantic lints are worth
  reading; an `allow` is local and says why.
- Rust API Guidelines naming: `UpperCamelCase` types, `snake_case` functions,
  `SCREAMING_SNAKE_CASE` constants, `as_`/`to_`/`into_` conversions, builders
  for more than three optional parameters.
- Errors are typed, carry a stable diagnostic code (spec appendix C) and a
  byte span at the error site. Nothing reachable from input panics: library
  code never calls `unwrap` or `expect` (denied in `lib.rs`), and indexing is
  guarded. Tests may unwrap.
- No `unsafe` (forbidden in `lib.rs`).
- Types carry meaning: newtypes for ids, PCs, registers and masks (`ids.rs`),
  enums instead of booleans or strings for modes, `#[non_exhaustive]` on
  public enums that will grow.
- No magic numbers: named constants with a doc comment giving their source
  (a spec section, a paper or a measurement).
- Deterministic output: nothing observable depends on hash-map iteration.

## Efficiency

- Every algorithm states its complexity in its doc. Nothing worse than
  O(n log n) in the size of the input without a documented reason.
- Hot paths allocate nothing in the steady state. The front end lexes each
  line once and resolves labels through an index; no pass re-parses text.
- Changes to simulator paths (in simpipe) record host cost before and after.

## Documentation

- Every module starts with a `//!` doc saying what it does, how it fits the
  architecture, and which `DESIGN.md` or spec section it implements. Cite
  spec rules by anchor (`{#text-canonical}`) or by their current number.
- Every public item has a `///` doc: what, when, errors, panics if any, and an
  example for the main entry points. Doctests run in `cargo test`.
- Code based on a paper or a specification cites it in the module doc with a
  full reference (authors, title, venue, year, DOI or URL), checked against
  the source, and the same reference goes in the docs page. Anything that
  could not be checked is marked UNVERIFIED.
- Comments explain why, not what. No commented-out code. A TODO names the
  issue that tracks it.
- Normative spec text uses MUST, SHOULD and MAY in their BCP 14 meaning, and
  every rule has a conformance test that cites its anchor.
- Every new diagnostic code has a catalogue entry with an example and a fix.

## Tests

- Unit tests sit next to the code; integration tests live in `tests/`, and
  conformance tests in `conformance/`.
- Every bug fix comes with a regression test that fails without the fix.
- `tests/corpus_roundtrip.rs` must stay green: every corpus file assembles,
  `assemble(to_text(m))` gives `m` back, `to_text` is idempotent, and every
  instruction's text re-assembles alone.

## Checks before a change is merged

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                                   # unit, integration and doc tests, the toolchain conformance cases
RUSTDOCFLAGS=-Dwarnings cargo doc --no-deps
cargo run --bin gen-spec -- --check          # the generated parts of the specification are up to date
make -C spec check                           # anchors, rule numbers, cross-references (Python 3)
python3 conformance/tools/check_anchors.py   # every conformance test cites anchors that exist (Python 3.11+)
```

`cargo test` also runs `tests/readme.rs`, which assembles, lints, formats
and round-trips every `.ximx` example of the README and of the guides in
[`docs/guides/`](docs/guides/), and checks their relative links; the Rust
examples of the README and of the crate guide run as doctests. A
review checks the list above before a change is merged.

### The generated specification

Chapter 9, appendix C, the opcode map and code tables of chapter 8 and the
format-class and type-set tables of chapter 6 are generated from the
crate's instruction tables and diagnostic catalogue. After a change to
`src/tables/` or `src/diag/`, regenerate them and commit the result:

```sh
cargo run --bin gen-spec        # rewrite every generated file that changed
make -C spec anchors            # regenerate spec/anchors.txt after adding or renaming a rule
make -C spec figures            # regenerate the figures from their sources (Graphviz, Python 3)
```

`tests/spec_in_sync.rs` fails if a committed page differs from the
generator's output, and `make -C spec check` fails on a stale
`anchors.txt`, a duplicate anchor or rule number, a reference to an
undefined anchor, rule or section, a missing example file, or a MUST
without an anchor ([spec/README.md](spec/README.md)).

### The conformance suite

Every normative rule has a conformance test that cites its anchor. The
crate's runner judges the toolchain cases (`static`, `diagnostic`,
`encoding` and refusals at the assemble stage) by itself:

```sh
cargo test --test conformance_static     # the toolchain cases of conformance/
cargo test --test encoding_conformance   # the binary-form cases of conformance/encoding/
cargo test --test conform_runner         # the runner itself
```

The execution cases need an implementation: with simpipe, `simpipe ximx
conform` runs every test at every point of
`conformance/points/simpipe.toml`. [Running and writing conformance
tests](docs/guides/conformance.md) explains the statuses, how to write a
test and how to declare an implementation;
[FORMAT.md](conformance/FORMAT.md) is the normative test format.

## Commits

- Small, logical and technical, one concern each. The message is imperative
  and specific, in the form `Area: what changed and why`.
- Commits are authored by the contributor. They carry no `Co-Authored-By`
  trailer and do not mention the tools used to write them.
- Commit each completed step; never leave large work uncommitted.
- Every source file starts with its SPDX header:

  ```rust
  // SPDX-License-Identifier: GPL-3.0-or-later
  // SPDX-FileCopyrightText: David Leon
  ```

  Files that cannot carry a comment are covered by `REUSE.toml` (REUSE 3.3),
  and licence texts live in `LICENSES/`.

## How to add an instruction

Take a new instruction `foo.<mode>.T d, a, b` as the example. Each step names
the file it touches.

1. **Specification first.** Add the instruction to the opcode map and its
   SUB layout (`spec/08-binary-encoding.md`), its modifier group if new
   (`spec/06-instruction-formats.md` section 6.4), its signature and type
   set (section 6.5 and the type table of 6.6), any new validity rule with an
   anchor (section 6.6), and its semantics (chapter 9). A new opcode or
   modifier value needs a new minor ISA version, as does any change to what a valid
   module means while the major version is 0 (spec chapter 16).
2. **Opcode.** Add a variant to `ir::Opcode` (`src/ir/opcode.rs`) carrying
   its sub-fields, and extend `mnemonic`, `class` and `unit`. New sub-field
   types go in `src/ir/types.rs`, declared with the `spelled!` macro so their
   text spellings live in one place.
3. **Table entry.** Add an `InstrInfo` to the group file in `src/tables/`
   (`alu.rs`, `memory.rs`, ...): its fixed mnemonic, modifier groups, type
   suffixes, type set, default type and operand signature. The tables are
   the single source of truth: the parser, the validator, the encoder and
   the generated reference all read them. `tables::tests` checks that every
   opcode has an entry.
4. **Parsing.** Map the entry and its bound modifiers to the opcode in
   `opcode` (`src/syntax/parser.rs`). A new modifier group needs a `Group`
   (`src/tables/mod.rs`), a `ModValue` case, `group_value` and
   `group_spellings`. Older spellings go in `MNEMONIC_ALIASES` or
   `MODIFIER_ALIASES`. If a source slot reads immediates with a type other
   than the instruction's, extend `ir::validate::imm_type`.
5. **Validity.** Implement every rule the spec gives the instruction in
   `src/ir/validate.rs`, with the rule's code, so the text front end and the
   binary decoder report it identically. Add a unit test per rule there.
6. **Canonical text.** Print the sub-fields in `mnemonic` (`src/emit.rs`) in
   the modifier order of spec section 7.6, defaults omitted as it says.
7. **Binary form.** Extend the encoder and decoder (`src/encoding/`) and the
   decode table, and add encoding conformance tests.
8. **Tests and docs.** A parser test (`src/syntax/parser.rs`), a regression or
   example kernel that the round-trip test covers, conformance tests citing
   the new anchors, and, for simpipe, the lowering in `ximx/lower.rs`
   (one exhaustive `match` arm, so a missing case fails to compile).
