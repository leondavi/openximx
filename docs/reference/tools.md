<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<!-- SPDX-FileCopyrightText: David Leon -->

# Diagnostics, linter, formatter and tables

This page is the reference for four modules of the `openximx` crate:
`openximx::diag` (codes, catalogue, renderings), `openximx::lint` (the
linter), `openximx::fmt` (the formatter) and `openximx::tables` (the
instruction tables and the rest of the vocabulary). The design is in
DESIGN.md §3.3; the codes are those of spec appendix C and section 17.5.

## Diagnostics

A `Diagnostic` carries a stable code (`E103`), a severity that the code's
letter gives (E error, W warning, N and X note), a message, the byte span
and line of the text at fault, an optional label under the caret ("did you
mean `mov`?") and a help line. The front end builds each diagnostic where it
detects the problem, so the code and the span are exact; nothing classifies
messages after the fact.

`openximx::diag::explain(code)` returns the catalogue entry of a code: when
it is reported (`assemble`, `lint`, `launch` or `run`), what it means, the
fix, and an example that produces it together with the fixed source. For
launch and run-time codes, which the crate defines but an implementation
emits, the example also names the launch that shows the problem. The
integration test `tests/diagnostics.rs` runs every assemble-time and lint
example and checks the code and the message; `tests/analysis_portability.rs`
does the same for X301-X305.

Three renderings read positions from the span through the `SourceFile`'s
line index:

| Rendering | Function | Form |
|---|---|---|
| human | `diag::render(d, file, Style::Human { color })` | heading, location, source line, carets with the label, help |
| short | `diag::render(d, file, Style::Short)` | `file:line:col: error[E103]: message (label)` for editors |
| JSON | `diag::render_json(diags, file)` | an array of objects: `file`, `code`, `severity`, `message`, `line`, `col`, `start`, `end`, `label`, `help` |

Colour is the caller's choice; a command-line tool turns it off when the
`NO_COLOR` environment variable is set.

Suggestions come from the tables (instructions, directives, special
registers, models) or from the names the file defines (labels, channels):
the closest candidate by optimal string alignment distance, where swapping
two neighbouring characters counts as one edit (Damerau 1964), within one
edit for words of up to 3 characters, two up to 7 and three beyond.

## Linter

`lint::lint(&module, &source_map, &options)` reads the IR and the source map
that `assemble` returned; it never reads the source text. `lint::check(file,
options)` assembles and lints in one call and merges the front end's
warnings.

| Code | Finds | Reported by |
|---|---|---|
| W101 | instructions no path from the entry reaches (the implicit `exit` is never counted) | linter |
| W102, W103 | a register or predicate read before it is written on some path | linter |
| W104 | local memory accessed by a kernel without `.local` | linter |
| W105, W106 | a trailing comma; a `#` comment that starts inside an operand | front end |
| W108 | an unknown `.hint` key, dropped | front end |
| N201 | an older spelling of appendix D (strict) | linter |
| N202 | a label that no `bra` and no `.hint` names (strict) | linter |
| X301-X305 | mode-portability notes (on request) | linter, from `openximx::analysis` |

W102 and W103 use the "definitely assigned" forward data flow (Aho et al.
2006, section 9.2) extended for predication: a write under `@p0` counts only
for later reads under `@p0` until `p0` changes, and writes under `@p0` and
`@!p0` together count for every lane. Reachability for W101 follows
execution, so a guarded `bra` to an `exit` keeps both edges.

N202 and N201 read what the front end recorded: which labels a `bra` or
`.hint` named, and every older spelling it mapped. So `@p0 bra.uni L` uses
`L`, and in `M: bra L` the label `L` is used and `M` is not, however the
line is spaced.

## Formatter

`fmt::format(file, &options)` lays a file out in the style of the canonical
text: top-level directives at column 0, everything else indented by four
spaces, labels on their own lines, canonical spacing of operands, the
mnemonic in lower case, trailing commas dropped, trailing comments aligned
at column 32 (or two spaces after the longest code of their group), runs of
blank lines shrunk to one. Every comment is kept. With
`FormatOptions::default().primary(true)` it also rewrites older spellings
(`setp`, `%tid.x`, `.regs`, `.cta`) to the primary ones.

The formatter assembles its input and its output and refuses to return text
whose module differs; it is idempotent. `tests/format.rs` checks both on the
whole corpus.

## Tables

Each instruction entry of `openximx::tables` holds what the front end needs
(modifier groups, types, operand signature, text order of the operands) and
what the reference shows: its section and its written forms, each with a
syntax line, a summary, an example and its functional unit. The 60 entries
have 62 forms: `ld` also has `ld.arg`, and `exit` the older spelling `ret`.
`tables::sreg`, `tables::directive` and `tables::spelling` hold the special
registers, the directives and the older spellings. `tables::reference()`
gathers everything, the diagnostic catalogue included, and
`tables::render::reference_json` prints it as the JSON simpipe's guide
renders. `tests/tables.rs` assembles every form's example and checks its
unit, and checks every older spelling against its primary one.

### Reference columns and the generated specification

Each entry also carries the columns of the per-instruction template of the
specification (`spec/README.md`), kept crate-private: its encoding (major
opcode, SUB layout and codes, MEM class, RND and VN fields, vector count
source: the data the decode table of the binary form is built from), its
contract class and mode exceptions, its operand and modifier tables, its
semantics as pseudocode in the notation of spec chapter 0, its memory and
synchronization effects, the appendix A cases it raises, its pipeline and
energy classes, its version and capability, and an example kernel body.
The simpipe numbers of each pipeline and energy class (latency, issue cost,
configuration keys, energy-table entry) are informative and come from the
data file `spec/data/simpipe-timing.json`, format 1, which
`tables::timing::Timing` reads and checks against the classes.

`cargo run --bin gen-spec` writes everything generated from these:

| Output | Content |
|---|---|
| `spec/09-instructions/` | the introduction with the pseudocode helpers, one page per reference section with one entry per instruction, and the opcode map |
| `spec/08-binary-encoding.md` §8.3.1 | the normative opcode map (a marked region) |
| `spec/08-binary-encoding.md` §8.3.2-§8.8.6 | the code tables of the binary form: SUB layouts, TY, RND, MEM bits, orders and classes, operand kinds, special-register codes, section kinds, the kernel-table entry and the hint keys (eleven marked regions) |
| `spec/06-instruction-formats.md` §6.5, §6.6 | the format classes and the type sets (marked regions) |
| `spec/appendix-c-diagnostics.md` | every diagnostic code with its severity, stage, explanation, fix and example |

`cargo run --bin gen-spec -- --check` changes nothing and exits 1 if a file
is stale. `tests/spec_in_sync.rs` fails if a committed file differs from
the generator's output, if chapter 9 holds a file the generator does not
write, if chapter 8's map names other instructions than the tables, if an
example does not assemble, or if appendix C misses a code; the crate's
`tables::consistency` tests fail if an entry lacks a column, if its operand
or modifier rows disagree with its binding data, if its encoding columns
disagree with its groups and signature, or if it cites an anchor that
`spec/anchors.txt` does not list.

## References

1. A. V. Aho, M. S. Lam, R. Sethi, J. D. Ullman. *Compilers: Principles,
   Techniques, and Tools*, 2nd edition. Addison-Wesley, 2006. Section 9.2,
   data-flow analysis.
2. F. J. Damerau. "A technique for computer detection and correction of
   spelling errors". *Communications of the ACM* 7(3):171-176, 1964.
   <https://doi.org/10.1145/363958.363994>
