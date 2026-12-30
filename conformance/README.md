<!--
SPDX-FileCopyrightText: 2026 David Leon
SPDX-License-Identifier: GPL-3.0-or-later
-->
# OpenXIMX conformance tests

A test is a pair `NAME.ximx` + `NAME.toml` in the format of `FORMAT.md` (format 1, normative).
The crate's runner `openximx::conform` loads and runs the suite; an implementation provides a
`conform::Target` and declares its points in `points/<implementation>.toml`. This page says how to
run the suite, lists the directories, and the conventions the tests
follow.

## Running

| What | Command |
|---|---|
| the toolchain kinds (`static`, `diagnostic`, `encoding`, assemble-stage refusals), no implementation | `cargo test --test conformance_static` (and `--test encoding_conformance`) |
| the runner's own tests | `cargo test --test conform_runner` |
| the whole suite on simpipe, every point of `points/simpipe.toml` | `cargo test --release -p simpipe-core --test openximx_conformance` |
| the same from the command line, with reports | `simpipe ximx conform [--only PATTERN] [--column simt,its] [--nightly] [--release] [--json OUT] [--junit OUT]` |

A run passes when no result is FAIL, XPASS or ERROR (spec R17.6); a release run (`--release`) also
fails on XFAIL. Results are reported per test and point: the toolchain kinds at the pseudo-point
`toolchain`, the others at each point of the implementation whose column the test covers. To add
a test, write the pair, cite anchors, derive the expectation by hand in a `# derivation:` comment,
and run the commands above.

## Directories

| Directory | Tests | What they pin |
|---|---:|---|
| `control/` | 15 | the CFG exit rules E1/E2 and R10.8, the eight worked CFGs of spec §10.5 (`static`), divergence never changing a value, placement hints, the SIMD and SISD configurations |
| `collectives/` | 39 | dynamic instances (`tangled-C1`), also in loops with `continue`, `break`, an early return or two entries, `tmac` without the whole SG, linear thread ids, participants, completion, results of every SG collective, ballot widths, partial SGs, the logical SG identity |
| `text/` | 50 | lexical rules, grammar, directives, versions, multi-kernel files, older spellings, `.hint`, reserved `sgsync`/`mbar`, the canonical round trip |
| `numerics/` | 10 | integer division, wrapping and shifts, `cvt` saturation, NaN, rounding and f16 overflow, canonical NaN, subnormals, min/max, SFU determinism, narrow types |
| `ub/` | 10 | appendix A's erroneous, undefined and implementation-defined cases: barrier counts, misaligned and out-of-bounds accesses, argument mismatch, `tmac` under MIMD/SISD, register limits and initial values, `%cuid`/`%clock`, the bounded data race |
| `declarations/` | 4 | `.progress sg`, the `.model` alias, `.params` kinds |
| `memory/` | 47 | litmus tests L1-L35 of chapter 13 |
| `barriers/` | 37 | barrier rules B-1 to B-8, WG-collective contributors and `wgbcast`, `grid.sync`, WG-collective ordering, DualFlow points |
| `progress/` | 7 | sibling spins on a collective, a spin that a shared collective keeps alive, intra-SG locks with and without `.progress sg`, livelock |
| `encoding/` | 167 cases in 5 files | the binary form of chapter 8: the worked examples, every SUB layout, MEM class, operand kind and count source, the limits, every E801-E817 and E508, one V-rule per case decoded from binary (format: `encoding/README.md`) |
| `points/simpipe.toml` | | simpipe's capabilities, `%sgsize` values and points: simt, its, mimd, sisd, simd, df-0, df-split, df-all-scalar |
| `points/simpipe-memory.toml` | | named simpipe configurations for the memory sweeps |

The file names keep the numbers of the test lists in the specification. `tNN` is a test of section
12.10 or 14.9: T01-T13, T20 and T22-T24 are in `barriers/`; T14 and T15 are
`collectives/converged` and `collectives/one_arm`; T16, T19 and T21 are in `progress/`. T17, T18 and
T25-T27 need features that are only planned (`sgsync`, masked collectives, path rotation, per-thread
channels, `mbar`) and are not written. `lNN` is a litmus test of chapter 13. L33 (the `.relaxed`
spellings of L15, L17, L18, L19 and L22) is in the `lNN_*_relaxed` files next to their racy base test;
L3, L9, L10 and L16 are written directly in their race-free form (`mm-litmus-fences`). Where one
number has several shapes, the stem names the shape (`l20_wrc_race_free_{release,exch,rmw}`,
`l28_{2p2w,r,s}_*`).

## Conventions

- **Anchors.** `spec = ["tangled-C1", "sync-B-4a", "mm-A3", "app-a-div-zero"]` cites rule anchors
  of `spec/anchors.txt`. `tools/check_anchors.py` fails if a test cites an anchor that does not exist
  or none at all; `--uncovered PREFIX...` lists the anchors no test cites. Every anchor of chapters 2,
  3, 5, 7, 8 and 10-16 and every appendix-A row is cited (the binary form's in `encoding/`), except
  the 13 that no test of the suite can reach: `enc-no-timing` (equal results from `.xbin` and `.ximx`,
  tested in simpipe), statistics and configuration refusals of simpipe's hybrid tool
  (`app-a-df-split`, `app-a-home-sg`, `app-a-migration-cost`, `mig-cost-reported`, `mig-home-sg`),
  the D-C1 counter (`sync-D-C1`), and the policy rules `app-a-complete` and `ver-deprecation`,
  `ver-query`, `ver-stable-anchors`, `ver-stable-codes`, `ver-stable-encoding`.
- **Derivations.** Every TOML carries a `# derivation:` comment showing how its expectation follows
  from the specification. Expectations were derived by hand and then compared with a
  simulator; where they differ, the test is marked and never changed.
- **Codes.** Every `refused` expectation and every erroneous `progress` outcome names its code from
  spec §17.5 (R17.7, `conf-codes`), including the run-time block E901-E910.
- **`[status]`** is optional and informative: what a named build does with the test. The runner does
  not judge by it, but prints `waits_on` next to failures and refuses a test whose `xfail` id is not
  in `waits_on`.
- **`xfail`** marks a known bug of an implementation, in a column or at a point; a point's own key
  wins over its column's. An XPASS fails the run, so a fix forces the mark to go, and a release run
  (`--release`) fails while any `xfail` remains. No test is marked at present.
- **SG width.** A test whose arithmetic assumes 32 lanes says `[params] sgsize = 32`, so an
  implementation with another width reports SKIP rather than FAIL.
- **Configurations.** SIMD, SISD and the DualFlow points inherit a column (spec 2.2) and run every
  test of it: point `simd` runs every test with column `simt`, point `sisd` every test with column
  `mimd`, `df-0` column `simt`, `df-split` column `its`, `df-all-scalar` column `mimd`. Explicit
  per-point expectations: `control/configuration_points` (SIMD and SISD give the column's buffer),
  `ub/tmac_mimd` (`tmac` refused under SISD with E603, run under SIMD). Progress-dependent tests give
  `[expect.progress_class.weakly-parallel]` for SISD and MIMD `serial`: `declarations/progress_sg`,
  `model_alias`, `model_dualflow` (refused, E603), `progress/t19_lock_progress_sg` (refused, E603)
  and `progress/t19_lock_undeclared` (completes: one thread at a time never finds the lock taken).
- **Memory sweeps.** Litmus tests sweep the delay scalar `step` and, for simpipe,
  `memory_model = ["coherent", "relaxed"]` and named configurations. Tests tagged `ci` form the CI
  subset (26 litmus tests x 10 delays x 2 models x 2 configurations x 3 columns, about 3,100 launches of about 33 ms each: under a minute on 4 simulation slots); the
  nightly run replaces the sweep with `[nightly.*]` (21 delays x 2 models x 4 configurations).

## Points of interpretation

Where a reader might expect another result, the tests follow these rules:
fences order only strong accesses (`mm-litmus-fences`); shuffle source lanes follow the pseudocode of
`tangled-C3`; f32 arithmetic rounds to nearest and NaN results are 0x7FFFFFFF (`num-f32`), while the
literal `nan` is 0x7FC00000 (`num-immediates`); B-4b covers threads of one SG only, so counted
arrive/wait across SGs (T08) is defined and mismatched counts (T06) are B-3, E903; B-4a covers
`barrier.arrive`; one SG split between two barrier ids (T11) is B-4b, undefined, with E910 under
strict checking; a bad barrier count is the launch check E605; versions other than the implementation's are
E601; `dualflow` counts as yield-based in a `.model` list; a partial SG reads the configured
`%sgsize`; the 16 barrier ids are fixed; diagnostic codes are listed in §17.5; `.hint LABEL
region=thin|wide` is defined (R7.7); a branch to the implicit final exit falls under E1 (R10.8).
Labels may start with a digit (`text-lexical` item 4), so `text/ident_leading_digit` tests a kernel
name.
