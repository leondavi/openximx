<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<!-- SPDX-FileCopyrightText: David Leon -->

# Running and writing conformance tests

The conformance suite in [`conformance/`](../../conformance/README.md) is
how an implementation shows that it follows the specification
([chapter 17](../../spec/17-conformance.md)). It holds 224 tests of the
three-mode contract, the text form, numerics, memory-model litmus tests,
barriers, forward progress, declarations and undefined behaviour, and 166
cases of the binary form. The test format is normative and is written down
in [FORMAT.md](../../conformance/FORMAT.md); this page is the practical
companion to it.

## Run the suite

| What | Command |
|---|---|
| the toolchain tests (`static`, `diagnostic`, `encoding`, refusals at the assemble stage), no implementation needed | `cargo test --test conformance_static` and `cargo test --test encoding_conformance` |
| the runner's own tests | `cargo test --test conform_runner` |
| every test on simpipe, at every point of `conformance/points/simpipe.toml` | `simpipe ximx conform`, or `cargo test --release -p simpipe-core --test openximx_conformance` in a simpipe checkout |

`simpipe ximx conform` takes `--only PATTERN` (test ids, `*` as a
wildcard), `--column simt,its`, `--nightly` (the longer sweeps),
`--release`, and `--json OUT` and `--junit OUT` for the reports.

## Read the result

Each test runs at every configuration *point* of the implementation whose
contract column the test covers: SIMT, ITS or MIMD, and the configurations
that inherit one of them, such as simpipe's SISD, SIMD and DualFlow
points. The toolchain tests are reported once, at the pseudo-point
`toolchain`. Every result has one status:

| Status | Meaning |
|---|---|
| PASS | the outcome matches the expectation |
| FAIL | it does not |
| XFAIL | it does not, and the test marks this point as a known bug (`xfail`) |
| XPASS | it matches although the test expects a known bug: the mark must go |
| SKIP | the point lacks a capability, `%sgsize` or point the test needs |
| ERROR | the target crashed or the test could not run |

A run passes when no result is FAIL, XPASS or ERROR (R17.6); the runner
also fails a run that ran nothing. A release run (`--release`) also fails on any
XFAIL, so no known bug ships unnoticed. The human report lists every result
that is not PASS and the counts per point; the JSON report follows the
schema [`conform-1.json`](../../conformance/schema/conform-1.json), and the
JUnit report has one test suite per point.

## Write a test

A test is a pair of files with the same stem: `NAME.ximx`, the kernel, and
`NAME.toml`, what to launch and what to expect. This test checks that
`sgreduce` counts the odd values of an SG of 32 lanes in every mode:

```ximx
.ximx 0.1
// The number of odd values in the sub-group, stored by every thread.
.kernel odd_count
    .params buffer
    ld.arg.u32 r0, [0]
    mov.u32 r1, %lane
    and.u32 r2, r1, 1
    sgreduce.add.u32 r3, r2
    mov.u32 r4, %gid.x
    shl.u32 r4, r4, 2
    add.u32 r4, r0, r4
    st.global.u32 [r4], r3
    exit
```

```toml
format = 1
id     = "collectives.guide.odd_count"
title  = "sgreduce.add counts the odd lanes of a full sub-group"
spec   = ["tangled-C1", "tangled-C2"]

# derivation:
#   `tangled-C1`: the participants are the 32 lanes of the SG, all active.
#   Lanes 1, 3, ..., 31 contribute 1 and the others 0, so every lane
#   receives 16 (`tangled-C2`: the same in every column).

[params]
sgsize = 32

[launch]
block = [32, 1, 1]

[[buffer]]
name  = "out"
type  = "u32"
count = 32
init  = "zero"

[expect]
kind = "identical"
out  = ["16*32"]
```

The fields, by line:

- `id` is unique and stable forever; `title` says what the test checks.
- `spec` lists the anchors of the rules the test checks, from
  [`spec/anchors.txt`](../../spec/anchors.txt); at least one is required
  (R17.3).
- The `# derivation:` comment derives the expectation from the
  specification. Expectations never come from an implementation's output.
- `[params] sgsize = 32` says that the arithmetic assumes SGs of 32 lanes;
  an implementation without that width reports SKIP, not FAIL.
- `[launch]`, `[[buffer]]` and `[[scalar]]` describe the launch. Buffers
  bind to the kernel's `buffer` parameters in order.
- `[expect]` gives the kind and the expected values. `identical` means the
  same result in every column; `"16*32"` is 16 repeated 32 times.

The other kinds are `per-mode` (a clause the specification calls
mode-defined), `refused` (a stage and a diagnostic code), `diagnostic`,
`static` (reconvergence points and other analysis facts), `allowed` (a
set of outcomes, for memory-model litmus tests), `progress`, `ub` and
`encoding`. FORMAT.md §3 defines each, §2.1 the overrides per column,
point and `%sgsize`, and §9 the rules for authors.

Before you commit a test, check that it loads and that its anchors exist:

```sh
cargo test --test conformance_static                  # every test loads; the toolchain kinds pass
python3 conformance/tools/check_anchors.py            # every cited anchor exists (Python 3.11+)
python3 conformance/tools/check_anchors.py --uncovered tangled   # rules no test cites yet
```

A known bug of an implementation is marked, never worked around by
changing the expectation: `xfail = { its = "ID" }` names the work that
fixes it, and `[status] waits_on` lists the same id.

## Declare your implementation

An implementation declares itself in a points file,
`conformance/points/NAME.toml`: its name, its capabilities, the `%sgsize`
values it provides, and every configuration it runs, each with the
contract column it inherits:

```toml
format         = 1
implementation = "mysim"
capabilities   = []
sgsize         = [32]

[[point]]
name   = "simt"
column = "simt"
set    = { exec_model = "simt" }
```

The `set` table is passed to the implementation as settings; the runner
does not interpret it. A configuration that inherits a column, such as a
hybrid, must pass every test of that column but the progress tests (R2.5). FORMAT.md §5 has the
details, and [Using the crate](using-the-crate.md#run-the-conformance-suite-against-your-implementation)
shows the Rust side: a `conform::Target` that runs the jobs.
