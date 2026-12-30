# 17. Conformance

This chapter defines what conformance means, how the suite is organised and run, and what passing means. The test format itself is `conformance/FORMAT.md` (format 1), which is normative for test files. Rules carry anchors `{#conf-…}`.

## 17.1 What conformance means

**R17.1** {#conf-implementation} A conforming implementation:

1. accepts every valid module in both forms and rejects every invalid one with the diagnostic this specification gives (chapters 6-8);
2. supports at least one column (chapter 2), and in every column and configuration it supports gives only results this specification allows;
3. passes every test of `conformance/` in every column and configuration it supports, except tests that SKIP for a missing capability (chapter 16, R16.3) or an implementation-defined limit it does not provide;
4. documents its capabilities, limits and points (§17.3).

A toolchain that only assembles, decodes or analyses (no execution) conforms if it passes the `static`, `diagnostic`, `refused` (assemble and check stages) and `encoding` tests.

**R17.2** {#conf-format} Tests follow `conformance/FORMAT.md` format 1: a test is `NAME.ximx` plus `NAME.toml`, with a stable dotted id, the anchors it checks, the capabilities it requires, a launch, its buffers and its expectation. The kinds are:

| Kind | Pass when |
|---|---|
| `identical` | every column gives the same buffers, equal to the expectation if one is given |
| `per-mode` | each column equals its own expectation (used only for progress-dependent outcomes; no value rule of this specification is column-defined) |
| `refused` | the assembler, checker, launch or run stops at the named stage with the named code |
| `diagnostic` | exactly the listed lint codes appear at the listed lines |
| `static` | the toolchain's analysis (reconvergence points, uniformity) equals the expectation |
| `allowed` | the observed outcomes of a litmus test are a subset of its allowed set, and no forbidden outcome appears |
| `progress` | per column: `terminates`, `no-progress` (stops with a deadlock or livelock report, never by the cycle cap), `never-completes` (such a report, or the cycle cap) or `may-hang` |
| `ub` | the implementation neither crashes nor hangs the host; results are not compared |
| `encoding` | a binary module decodes to the expected IR (or is rejected with the expected E8xx code), and encoding the IR gives the expected bytes |

**R17.3** {#conf-anchors} Every MUST of this specification and every appendix-A row is cited by at least one test, and every test cites at least one anchor (`spec = ["tangled-C1", …]`, using the anchor names of `spec/anchors.txt`). A documentation check enforces both directions.

**R17.4** {#conf-expectations} Expectations come from this specification, derived by hand (each derivation recorded in the test's `derivation` comment) or by a reference interpreter, never copied from an implementation's output without checking. A known implementation bug is marked `xfail` with a bug id per column, never by changing the expectation; an unexpected pass (XPASS) fails the run so that the mark is removed.

**R17.4a** {#conf-xfail-points} An `xfail` key names a column or a point of the implementation (or `toolchain`). A point uses its own key when there is one and its column's otherwise; an empty id exempts a point from its column's mark (a configuration that passes where its column's engine has the bug). Every non-empty id is listed in the test's `[status] waits_on`. A key that names neither a column, `toolchain` nor a point of the implementation fails the run.

## 17.2 Suite layout

| Directory | Content | Main anchors |
|---|---|---|
| `text/` | lexical rules, grammar, directives, diagnostics | `text-*`, `fmt-V-*` |
| `encoding/` | worked examples, one test per SUB layout, MEM class, kind and count source, limits, every E8xx | `enc-*` |
| `numerics/` | integer edge cases, IEEE rules, `cvt` classes, immediates | `num-*` |
| `control/` | the eight worked CFGs (`static`), exit rules, divergence | `cf-*` |
| `collectives/` | dynamic instances, participants, results | `tangled-*` |
| `barriers/` | barrier rules B-1 to B-8, WG collectives, `grid.sync` | `sync-*` |
| `memory/` | litmus tests L1-L35 | `mm-*` |
| `progress/` | progress classes, `.progress sg`, livelock and deadlock reports | `prog-*` |
| `migration/` | hybrid tests across splits and merges (L34, T22-T24, A4, A6) | `mig-*` |
| `instructions/` | generated, one test per instruction and type | chapter 9 |
| `ub/` | one test per appendix-A UB and ID row | appendix A |

## 17.3 Columns, configurations and points

**R17.5** {#conf-points} An implementation lists, in a points file (`conformance/points/<implementation>.toml`), every configuration it runs and the column each inherits, with the settings that select it. The runner runs every test at every point of its column. A configuration that differs from its column only in progress class (SISD, MIMD `serial`) declares its class, and `progress` tests use the expectation for that class. Every point of a hybrid configuration MUST pass every non-progress test of its column (chapter 2, R2.5): this is the oracle that placement never changes a correct result.

## 17.4 Running the suite

The crate's runner (`openximx::conform`) loads and validates the tests, expands sweeps (at most 256 points per test) and drives a target through the trait `conform::Target`; an implementation provides the target. The `static`, `diagnostic` and `encoding` kinds and the assemble stage of `refused` run inside the crate with no implementation. Reports are a human-readable matrix (test × point: PASS, FAIL, XFAIL, XPASS, SKIP with a reason, ERROR), JSON (format 1) and JUnit.

Note (informative): with simpipe, `simpipe ximx conform conformance/ --column simt,its,mimd` runs the suite, and `cargo test -p simpipe-core openximx_conformance` runs it as a test. The whole suite on the three columns is budgeted at under 60 s with 4 simulation slots.

**R17.6** {#conf-pass} A run passes when no test reports FAIL, XPASS or ERROR at any point. SKIP never fails a run but is counted and printed with its reason.

**R17.6a** {#conf-release} A release run also fails on XFAIL: no known bug may remain marked at a release.

**R17.6b** {#conf-empty-run} A run that runs nothing fails: an empty suite, a selection that matches no test, a run on an implementation in which no test reaches the implementation, or an implementation whose points file declares no point. A conformance claim never rests on an empty run.

## 17.5 Diagnostic codes checked by the suite

**R17.7** {#conf-codes} An implementation MUST report each condition below with its code, so that `refused` tests can check the code and not only the stage. Codes of the assembly and decode stages are already in the catalogue (appendix C); the launch and run-time codes marked *new* are assigned here, and appendix C gains their entries. Message texts are not normative (chapter 16, R16.5).

| Stage | Condition | Code |
|---|---|---|
| assemble | unknown directive (directive names are whole words: `.kernelfoo` is not `.kernel`) | E101 |
| assemble | version header misplaced or repeated | E102 |
| assemble | a `.ximx` version the implementation does not read (R16.2, R16.2a) | E601 |
| assemble | unknown mnemonic (including `mbar.*` and `sgsync` in 0.1) | E103 |
| assemble | wrong number of operands, or an operand missing or extra by V-13 | E104 |
| assemble | malformed directive, wrong or extra directive argument, repeated directive, bad `.hint` target | E105 |
| assemble | bad register, predicate or special register | E201, E202, E203 |
| assemble | malformed literal, or a literal outside its slot's type | E204 |
| assemble | bad memory operand | E205 |
| assemble | constant out of range (barrier id or count, shuffle width, `xop` function) | E206 |
| assemble | type, modifier or missing-modifier errors | E301, E302, E303 |
| assemble | undefined or duplicate label | E401, E402 |
| assemble | guarded barrier or `grid.sync` | E404 |
| assemble | resource and directive limits | E501-E507 |
| decode, build | a kernel that does not end with an unguarded `exit` or `bra` (V-22; the text form never produces one) | E508 (*new*) |
| decode | binary form errors | E801-E816 |
| encode | not encodable in container 1.0 | E817 |
| launch | kernel not found; arguments do not match `.params` | E505, E506 |
| launch | progress class or mode exception | E603 |
| launch | `ballot.b32` with `%sgsize` > 32 | E604 |
| launch | barrier thread count breaks B-2 | E605 (*new*) |
| launch | `grid.sync` without a cooperative launch, or a cooperative launch that cannot be made resident | E606 (*new*) |
| launch | registers or local memory beyond the implementation's limits | E607 (*new*) |
| run | misaligned access (R4.9) | E901 (*new*) |
| run | out-of-bounds access (R4.10) | E902 (*new*) |
| run | arrivals with different counts in one phase (B-3) | E903 (*new*) |
| run | a second arrival in one phase (B-5) | E904 (*new*) |
| run | deadlock (B-8), with the report of R12.13 | E905 (*new*) |
| run | livelock (R14.9) | E906 (*new*) |
| run | WG collective at different static instructions (R12.6) | E907 (*new*) |
| run | `wgbcast` from a non-contributor (R12.7) | E908 (*new*) |
| run | `tmac` without the whole SG, or with wrong fragment counts (R11.8, R-B.3) | E909 (*new*) |
| run | a detector (D-B1, D-B2, D-B3) under `sync_check = strict`; the message names the detector | E910 (*new*) |

The E9xx block holds the run-time errors. Until an implementation emits a code, a test checks the stage only and records the missing code as a known gap (`xfail`).
