<!--
SPDX-FileCopyrightText: 2026 David Leon
SPDX-License-Identifier: GPL-3.0-or-later
-->
# OpenXIMX conformance tests: format 1 and the runner

This document is normative for test files (spec chapter 17, R17.2). The runner that implements
it is the crate's `openximx::conform` module; an implementation plugs in through the trait
`conform::Target` and declares itself in a points file (§5). The words MUST, SHOULD and MAY are
used as in the specification.

Sources: the fields of the contract and memory-model tests (README "Conventions") and the
binary-form cases (`encoding/README.md`). Models: WebAssembly's `.wast` assertions [1], riscv-arch-test [2] and
RISCOF [3] (signature comparison), herd7 [4] and litmus [5] (allowed outcome sets).

## 1. Layout

A test is a pair `NAME.ximx` + `NAME.toml` with the same stem in the same directory. A `.toml`
with `[expect] kind = "encoding"` and no `.ximx` holds several binary-form cases (§3.9). The
directories `points/` (§5), `schema/` and `tools/` hold no tests. The runner visits files in sorted
path order. A `.ximx` without its `.toml`, or a test `.toml` without its `.ximx`, is a load error.

## 2. The test file

```toml
format   = 1
id       = "collectives.instance.loop_layout_before"   # unique, dotted, stable forever
title    = "Collective after a varying loop, laid out before the loop"
spec     = ["tangled-C1", "cf-R10.2"]   # anchors of spec/anchors.txt; at least one (R17.3)
since    = "0.1"                         # the ISA version the test needs (default 0.1)
requires = ["sg64"]                      # capabilities (spec R16.3); a missing one is SKIP
modes    = ["simt", "its", "mimd"]       # the columns it runs in (default: all three)
points   = ["df-split"]                  # only these points; a point the implementation lacks is SKIP
entry    = "k"                           # the kernel or program to launch (default: the first kernel)
tags     = ["ci"]                        # ci | nightly (§4)
xfail    = { its = "ISSUE-12", sisd = "ISSUE-15" }   # known bugs, by column or point name (§6)

[status]                                 # informative state on a named build
today    = "fail"                        # pass | fail | not-run
checked  = 2027-01-15
detail   = "what the build does"
waits_on = ["ISSUE-12", "ISSUE-15"]      # every xfail id MUST be listed here

[launch]
grid        = [1, 1, 1]                  # default [1, 1, 1]
block       = [32, 1, 1]                 # default [1, 1, 1]
cooperative = false

[[buffer]]                               # bound in .params order, with [[scalar]] (§2.3)
name  = "out"
type  = "u32"                            # u32 | s32 | f32 | u8 | f16
count = 32
init  = "zero"                           # zero | ones | iota | const:N | seed:N | file:NAME.bin

[[scalar]]
name  = "n"
value = 32                               # an integer or a float

[params]
sgsize = [8, 32, 64]                     # one value, or a list (a sweep); a value an implementation
                                         # does not provide is SKIP for that value, never FAIL
[sweep]
"scalar.n" = [0, 4, 8]                   # contract sweeps: scalar.NAME, launch.grid, launch.block

[impl.simpipe]                           # one implementation only; others ignore the table
set   = { max_cycles = 2000000 }
sweep = { memory_model = ["coherent", "relaxed"] }

[nightly.sweep]                          # replace [sweep] in the nightly profile
"scalar.n" = [0, 2, 4, 6, 8]
[nightly.impl.simpipe.sweep]             # replace [impl.simpipe.sweep] in the nightly profile
memory_model = ["coherent", "relaxed"]

[expect]
kind = "identical"                       # §3
out  = ["496*32"]                        # a buffer expectation (§2.2)
```

Every key is either understood or refused: a misspelt key is a load error, as is a value of the
wrong type or range, an unknown capability, column, tag, kind or stage, a repeated id, buffer,
scalar or point, an `xfail` id without a `[status]` whose `waits_on` lists it, or a buffer of
more than 16 MiB. `xfail` keys are columns, `toolchain` or point names; a key that names no column
or point of the implementation fails the run (§6).

### 2.1 Overrides

Sub-tables of `[expect]` override it field by field, in this order (later wins):

1. `[expect.<column>]` (`simt`, `its`, `mimd`);
2. `[expect.progress_class.<class>]` at a point that declares that progress class (§5);
3. `[expect.point.<name>]` at that point;
4. `[expect."sgsize=N"]`, then `[expect.<column>."sgsize=N"]`, for that `%sgsize`.

An override may change the kind (for example `simt` refused while the other columns are
`identical`); fields the resolved kind does not use are ignored. The runner resolves every
combination the test names when it loads, so a bad override is a load error.

### 2.2 Values

A buffer expectation is a TOML array of items: an integer, a float, a hex string `"0x7fffffff"`
(raw bits), or `"V*N"` (V repeated N times). Items concatenate to exactly `count` elements. In a
float buffer an integer or float item is a value (rounded to nearest) and a hex item is bits; a
float item in an integer buffer is an error, and a negative item in an unsigned buffer is written as
hex bits. Values compare bit-exactly; `compare = { out = "ulp:1" }` (f32) or
`compare = { out = "nan-any" }` relaxes that for a float buffer where the specification allows
it. Expectations are data, never code.

`seed:N` (N ≠ 0) fills a buffer from xorshift32 with state N, one step per element, each element
the state after its step, truncated to the element's width (G. Marsaglia, "Xorshift RNGs",
*Journal of Statistical Software* 8(14), 2003, doi:10.18637/jss.v008.i14; shift triple 13, 17, 5).
`ones` is the value 1 (1.0 in a float buffer); `iota` gives element i the value i;
`const:N` is the value or `0x` bits N; `file:NAME` reads raw little-endian bytes next to the test.

### 2.3 Parameter binding

Buffers bind to the `buffer` slots of the entry kernel's `.params`, in order; scalars bind to the
other slots in order, converted to the slot's kind (an integer for `float` becomes its value as a
float; a whole float for `int` becomes the integer; `scalar` takes the value as written: an
integer's two's complement or a float's `f32` bits). Without `.params`, buffers come first, then
scalars. Arguments that do not match the slots are passed as given, so the implementation refuses
the mismatch (E506) rather than the runner.

## 3. Kinds

| Kind | Runs on | PASS when |
|---|---|---|
| `identical` | every point | every expected buffer equals its expectation; buffers without one are equal across the points of each sweep value (FAIL `cross-mode` otherwise) |
| `per-mode` | every point | each column equals its own expectation (every buffer given); only for clauses the specification calls mode-defined |
| `refused` | the toolchain (assemble, check) or every point (launch, run) | the module or launch stops at `stage` with `code`, and `message_contains` when given (message text is otherwise never compared). `line` is allowed only at the assemble and check stages, where the front end reports it. A run-stage refusal is also met by a deadlock or livelock report with that code (and `message_contains`) |
| `diagnostic` | the toolchain | `lint::check` (front-end warnings, W1xx, N2xx with `strict = true`, and X3xx) reports exactly `codes`, in line order, at `lines` |
| `static` | the toolchain | every assertion of the normative analyses holds: `reconv = [{ branch_line, at_line }]` (or `branch`/`at` labels, or `at = "none"`), `uniform = [{ line, value }]`, `divergent = [{ branch_line, value }]`, `roundtrip = "identity"` (`assemble(emit(assemble(t)))` equals `assemble(t)` up to lines, R7.4) |
| `allowed` | every point | every observed outcome tuple is in `allowed` and none is `forbidden`; `interesting` tuples are reported when seen, never required |
| `progress` | every point | per column: `terminates` (completes, with matching buffers when given), `no-progress` (stops with a deadlock or livelock report naming `at_line` and `code` when given, never by the cycle cap), `never-completes` (does not complete: a report as for `no-progress`, or the cycle cap), `may-hang` (anything but a crash) |
| `ub` | every point | the implementation neither crashes nor hangs the host; results are not compared. With detector checking on, the detector `detect` names fired |
| `encoding` | the toolchain | each `[[case]]` (§3.9) decodes, refuses or re-encodes as it says |

`no-progress` is for a deadlock, which an implementation must report (spec R12.13).
`never-completes` is for a livelock: the launch must not end, but R14.9 only recommends the
report, so a run up to the cycle cap passes too. A report that is given must still name `code` and
`at_line`. `may-hang` is for a kernel that a column may complete.

`allowed` tests name outcome words as `outcome = ["out[5]", "out[6]"]`. With
`instances = { count = N, stride = { out = 16 } }` one launch runs N independent instances, word
`buf[i]` of instance k being `buf[i + k*stride]`; every instance's tuple is judged. The runner
also launches each `allowed` test once per point, at its first sweep value, as a **write probe**:
every outcome word of every instance starts as the byte `0xA5` repeated, and a word that still
holds it after the launch FAILs the test with tag `unwritten-outcome`. A test therefore cannot pass
by naming words its kernel never writes.

### 3.9 Binary-form cases

An `encoding` file has `format = 1`, `id`, `title`, `spec`, `since = "0.1"`, `[expect] kind =
"encoding"` and `[[case]]` tables, each with its own `id` (unique in the suite) and `spec`. The case
fields are defined in `encoding/README.md`. The runner reports one result per case.

## 4. Sweeps and profiles

A test runs once per value of the cartesian product of `[params] sgsize`, then `[sweep]`, then
the target's `[impl.<name>.sweep]`, each table's keys in sorted order. The product MUST NOT exceed 256 points in
either profile; a larger product is a load error, never truncated. Implementation sweep keys are
dotted settings; their meaning is the implementation's (simpipe: `--set` paths, and `config`, a
named bundle of `points/simpipe-memory.toml`).

The CI profile runs every test except those tagged `nightly` and not `ci`, with the `[sweep]`
tables. The nightly profile runs every test and uses the `[nightly.*]` tables where given.

## 5. Columns, points and the points file

The contract has three columns, `simt`, `its` and `mimd` (spec chapter 2). An implementation
declares in `points/<implementation>.toml` (spec R16.4, R17.5) its capabilities, the `%sgsize`
values it runs, and every configuration it runs, each inheriting a column:

```toml
format         = 1
implementation = "simpipe"               # the key of its [impl.<name>] tables
capabilities   = ["matrix", "f16", "sg64"]
sgsize         = [8, 16, 32, 64]         # empty or absent: any

[[point]]
name     = "sisd"
column   = "mimd"
progress = "weakly-parallel"             # a weaker progress class than the column's ("none": the column's)
set      = { exec_model = "sisd" }
```

Every point runs every test of its column; a configuration that differs from its column only in
progress class declares it, and `progress` tests use its `[expect.progress_class.<class>]` table.
Every point of a hybrid configuration MUST pass every non-progress test of its column (spec R2.5):
the oracle that placement never changes a correct result. A configuration is listed only once it
runs; a point is never passed by placeholder. A file may also hold `[[config]]` tables (`name`,
`set`): named bundles an implementation sweep selects.

## 6. Statuses, `xfail` and the verdict

The runs of one test at one point fold into one result: ERROR if any run errs, else FAIL if any
fails, else SKIP if every run skips, else PASS (a partly skipped sweep is PASS with a note). Then
`xfail`, looked up by point name and else by column, turns FAIL into XFAIL and PASS into XPASS. An
empty id (`xfail = { mimd = "ISSUE-7", sisd = "" }`) exempts a point from its column's mark.

- PASS, XFAIL and SKIP never fail a run; SKIP is counted and printed with its reason.
- A run that runs nothing fails (spec R17.6b): an empty suite or selection, no result on a given
  implementation, or a points file without `[[point]]`; so does an unknown `xfail` key (R17.4a).
  The report lists these as *problems*.
- FAIL, XPASS and ERROR fail a run (R17.6). An XPASS means the bug is fixed: remove the mark.
- A **release run** also fails on XFAIL: no known bug is released unnoticed.

A FAIL carries a tag: `expect-mismatch`, `cross-mode {a, b}`, `wrong-refusal`, `cap`,
`unexpected-outcome`, `forbidden`, `not-allowed`, `unwritten-outcome`, `setup` (the implementation cannot set up what
the test asks, such as a setting it lacks), `analysis` or `encoding`.

## 7. Reports

- **Human**: every result that is not PASS (status, id, point, detail, and the ids it waits
  on), the counts per point, and the verdict.
- **JSON, format 1** (schema `schema/conform-1.json`, checked by `tests/conform_runner.rs`):
  `{ "format": 1, "impl", "release", "passed", "not_run", "problems", "counts": { point:
  { pass, fail, xfail, xpass, skip, error } }, "results": [ { "id", "point", "column", "status",
  "sweep", "runs", "skipped_runs", "detail": { "tag", "text" } | null, "reason", "waits_on",
  "interesting" } ] }`.
- **JUnit**: one `testsuite` per point.

Every report is deterministic: suite order, points in declaration order, no timing or host data.
Toolchain-only results are reported at the pseudo-point `toolchain`.

## 8. Running

- In the crate, with no implementation: `cargo test --test conformance_static` (the toolchain
  kinds) and `--test conform_runner` (the runner itself).
- With simpipe: `cargo test --release -p simpipe-core --test openximx_conformance`, or
  `simpipe ximx conform [--only PATTERN] [--column C] [--nightly] [--release] [--json OUT]
  [--junit OUT]`.

## 9. Rules for authors

1. Every test cites at least one anchor; every MUST and every appendix-A row is cited by a test
   (`tools/check_anchors.py` enforces both directions).
2. Prefer `identical`. Use `per-mode` only for a clause the specification calls mode-defined.
3. A known implementation bug is `xfail` with the id of the issue that tracks it, listed in
   `status.waits_on`, never a changed expectation (R17.4).
4. Expectations come from the specification, derived by hand (a `# derivation:` comment) or by a
   reference interpreter, never pasted from an implementation's output.
5. Outputs are deterministic: no `%clock`, `%cuid` or timing in compared buffers.
6. A test whose arithmetic assumes an SG width says `[params] sgsize = N`.

## References

Not verified against the sources in this revision (UNVERIFIED); checked from the authors' records.

1. WebAssembly Community Group, *WebAssembly Core Specification* and its reference interpreter's
   script format (`.wast`), <https://github.com/WebAssembly/spec/tree/main/interpreter#scripts>.
2. RISC-V International, *RISC-V Architectural Test Framework* (riscv-arch-test),
   <https://github.com/riscv-non-isa/riscv-arch-test>.
3. RISC-V International, *RISCOF: the RISC-V Compatibility Framework*,
   <https://github.com/riscv-software-src/riscof>.
4. J. Alglave, L. Maranget and M. Tautschnig, "Herding Cats: Modelling, Simulation, Testing, and
   Data Mining for Weak Memory", *ACM Transactions on Programming Languages and Systems* 36(2),
   article 7, 2014, doi:10.1145/2627752.
5. J. Alglave, L. Maranget, S. Sarkar and P. Sewell, "Litmus: Running Tests against Hardware",
   *TACAS 2011*, LNCS 6605, pp. 41-44, Springer, 2011, doi:10.1007/978-3-642-19835-9_5.
