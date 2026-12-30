# Appendix A. Defined, implementation-defined, erroneous and undefined cases

This appendix lists every case whose outcome a reader might doubt, with its class (chapter 0 §0.4) and the rule that decides it. Tags: **D** defined, **ID** implementation-defined (documented and, where stated, queryable), **E** erroneous (always reported: assembly, decode, launch or run-time error), **UB** undefined within the stated bounds.

**R-A.1** {#app-a-complete} Every row has an anchor (its first column), and the conformance suite cites every row (chapter 17, R17.3): D rows with `identical` or `static` tests, E rows with `refused` tests, ID and UB rows with `ub` tests that are tagged rather than compared.

## A.1 Arithmetic and conversions

| Anchor | Tag | Case | Outcome | Rule |
|---|---|---|---|---|
| {#app-a-int-wrap} | D | integer overflow in `add`, `sub`, `mul`, `mad`, `neg`, `abs` | wraps modulo 2^32 | R5.2 |
| {#app-a-div-zero} | D | integer `div` by 0 | `0xFFFFFFFF` | R5.3 |
| {#app-a-rem-zero} | D | integer `rem` by 0 | the dividend | R5.3 |
| {#app-a-div-min} | D | `div.s32` of −2^31 by −1 | −2^31 (`rem`: 0) | R5.3 |
| {#app-a-shift} | D | shift amount ≥ 32 | 0, or the sign fill for `shr.s32` | R5.4 |
| {#app-a-nan} | D | an `f32` operation produces a NaN | canonical NaN `0x7FFFFFFF` (16-bit: `0x7FFF`) | R5.6, R5.7 |
| {#app-a-subnormal} | D | subnormal inputs and results | kept (no flush to zero) | R5.6 |
| {#app-a-minmax-nan} | D | `min`/`max` with a NaN operand; of −0 and +0 | the other operand; −0 < +0 | R5.6 |
| {#app-a-sfu-ulp} | ID | the exact result of `sin`, `cos`, `exp2`, `log2` | within 1 ulp; a function of the input only | R5.6 |
| {#app-a-cvt-sat} | D | `cvt` float → integer out of range | saturates to the destination range | R5.9 |
| {#app-a-cvt-nan} | D | `cvt` NaN → integer | 0 | R5.9 |
| {#app-a-cvt-narrow-ovf} | D | `cvt` narrowing overflow | infinity, or the largest finite value when rounding toward zero | R5.9 |
| {#app-a-imm-narrow} | E | an immediate that does not fit its narrow slot type | E204 (text and binary) | R5.10, V-21 |

## A.2 Instructions, encodings and modules

| Anchor | Tag | Case | Outcome | Rule |
|---|---|---|---|---|
| {#app-a-validity} | E | a module that breaks a validity rule V-1 to V-22 | the V-rule's code, in text and binary | R6.5, R8.3 |
| {#app-a-decode} | E | a binary word or container that is reserved, illegal or not canonical | E801-E816 | R8.22, R8.36 |
| {#app-a-unencodable} | E | encoding a module with programs, roles, channels, or a 256th pool literal | E817 | R8.34, R8.38 |
| {#app-a-version} | E | a version the implementation does not read | E601 (text), E803 (binary) | R16.2, R16.2a |
| {#app-a-reg-init} | UB | reading a register before writing it | some 32-bit value, no other effect | R4.2 |
| {#app-a-hint-unknown} | D | an unknown hint key | dropped (text: W108) | R7.7, R8.31 |

## A.3 Memory accesses

| Anchor | Tag | Case | Outcome | Rule |
|---|---|---|---|---|
| {#app-a-misaligned} | E | a misaligned global or local access | run-time error | R4.9 |
| {#app-a-oob} | E | an access outside every allocated buffer or the WG's local memory | run-time error; no other memory touched | R4.10 |
| {#app-a-arg-index} | E | `ld.arg` index beyond the bound arguments | E502 (when `.params` is declared) or a launch error | R4.11, V-9 |
| {#app-a-race} | UB | a data race or a scope race | bounded: each racing read returns, per byte, a value some write not cause-after it wrote, or the initial value | `mm-race`, `mm-bounded-ub` (R13.12, R13.13) |
| {#app-a-mm-outcomes} | ID | which of the allowed outcomes of a race-free program occur | any allowed outcome; implementations may be stronger | `mm-stronger-allowed` |

## A.4 Control flow and tangled operations

| Anchor | Tag | Case | Outcome | Rule |
|---|---|---|---|---|
| {#app-a-simt-order} | ID | the order in which SIMT runs the paths of a divergent branch | implementation's choice; never affects values | R10.5 |
| {#app-a-divergent-collective} | D | a collective in divergent control flow | the result of its dynamic instance, identical in every column | R11.1-R11.7 |
| {#app-a-shfl-nonpart} | D | a shuffle from a non-participant, from outside the segment or outside the SG | the caller's own value | R11.5 |
| {#app-a-shfl-seg-reg} | D | a shuffle segment width from a register that is not a power of two, or 0 | rounded down to a power of two; 0 means the whole SG | R11.5 |
| {#app-a-shfl-seg-imm} | E | a literal shuffle segment width that is not a power of two up to 64 | E206 | V-11 |
| {#app-a-scan-excl-first} | D | the first participant of an exclusive scan | the operation's identity | R11.7 |
| {#app-a-f32-sgsize} | D | an `.f32` reduction at a different `%sgsize` | MAY differ (the lane order changes) | R11.7 |
| {#app-a-ballot32} | E | `sgvote.ballot.b32` with `%sgsize` > 32 | E604 at launch | R11.6 |
| {#app-a-tmac-mimd} | E | `tmac` under MIMD or SISD | E603 at launch | R2.7, R11.8 |
| {#app-a-tmac-partial} | E | `tmac` without every live lane of the SG, or with wrong fragment counts | run-time error | R11.8, R-B.3 |
| {#app-a-wg-collective} | E | a WG collective reached at different static instructions | run-time error, every column | `sync-wg-collective-uniform` |
| {#app-a-wgbcast} | E | `wgbcast` from a thread that did not contribute | run-time error | `sync-wg-collective-set` |

## A.5 Barriers and synchronization

| Anchor | Tag | Case | Outcome | Rule |
|---|---|---|---|---|
| {#app-a-bar-count} | E | barrier count not a multiple of `%sgsize`, or above the WG size | E605 at launch, every column | `sync-B-2` |
| {#app-a-bar-mixed-count} | E | arrivals in one phase with different counts | run-time error | `sync-B-3` |
| {#app-a-bar-ifelse} | D | uniform barrier arrivals of one SG, such as those from both arms of a divergent branch | one phase, completed when every live thread has arrived | `sync-B-4a`, `sync-B-4c` |
| {#app-a-bar-nonuniform} | UB | any other non-uniform barrier arrival within one SG, including one SG's lanes split between two barrier instructions, one instruction reached in different iterations (B-4c), and a partial-SG arrival at a counted barrier | not specified (deadlock or completion); counted, and stopped under `strict` (E910) | `sync-B-4b` |
| {#app-a-sync-unreconverged} | UB | a WG collective or `grid.sync` that threads of one SG reach with different iteration counts (B-4c) | not specified (a result without some of the SG's threads, or completion with all of them) | `sync-B-4c` |
| {#app-a-bar-rearrive} | E | `barrier.arrive id` then `barrier.wait id` by one thread | run-time error | `sync-B-5` |
| {#app-a-deadlock} | E | a phase that can never complete (deadlock) | run-time error with a report | `sync-B-8`, `sync-deadlock-report` |
| {#app-a-grid-sync} | E | `grid.sync` without a cooperative launch | refused | `sync-grid-sync` |
| {#app-a-reserved-sync} | E | `mbar.*` or `sgsync` in OpenXIMX 0.1 | E103 (text), E810 (binary) | `sync-mbar-reserved`, `sync-sgsync-reserved` |
| {#app-a-detectors} | ID | which divergence detectors exist and their settings | documented; `count` is the default | `sync-check-settings` |
| {#app-a-barrier-ids} | D | number of barrier ids | 16 (ids 0-15), fixed by the ISA | `sync-B-1` |

## A.6 Progress and launches

| Anchor | Tag | Case | Outcome | Rule |
|---|---|---|---|---|
| {#app-a-progress-decl} | E | `.progress sg`, or a `.model` list, needing a stronger class than the configuration has | E603 at launch, naming the class | R3.7, `prog-launch-check` |
| {#app-a-livelock} | E | livelock | the launch stops with a report | `prog-livelock` |
| {#app-a-coop} | E | a cooperative launch that cannot be made fully resident | refused | R3.3, `prog-cooperative` |
| {#app-a-its-yield} | ID | when ITS gives up waiting at a reconvergence point | within the yield rule | `prog-its-yield` |
| {#app-a-df-split} | ID | a DualFlow split is not possible (no free context) | the implementation's fallback; it MUST report a livelock it can prove, and otherwise SHOULD warn that a lane waits for a context | `prog-dualflow-split` |
| {#app-a-args} | E | arguments that do not match `.params` | E506 | R3.5 |

## A.7 Placement and migration

| Anchor | Tag | Case | Outcome | Rule |
|---|---|---|---|---|
| {#app-a-hints} | D | hints honoured, ignored or stripped | the same allowed results | `mig-hints-neutral` |
| {#app-a-hint-target} | E | a `region` hint that does not name a `bra` | E105 (text), E808 (binary) | `mig-hint-target` |
| {#app-a-home-sg} | E | a hybrid configuration that moves a thread out of its home SG | refused | `mig-home-sg` |
| {#app-a-migration-cost} | ID | the reported cost of a migration | implementation's model, reported | `mig-cost-reported` |

## A.8 Implementation-defined limits

| Anchor | Tag | Limit | Bounds | Rule |
|---|---|---|---|---|
| {#app-a-sgsize} | ID | `%sgsize` | 1-64, fixed for a launch; 64 needs `sg64` | R3.2, R16.3 |
| {#app-a-regs} | ID | registers per thread | at most 255 | R4.1 |
| {#app-a-local} | ID | local memory per WG | documented | R3.6 |
| {#app-a-residency} | ID | resident WGs per launch | documented; all with a cooperative launch | R3.3 |
| {#app-a-cuid-clock} | ID | `%cuid`, `%clock` | placement- and timing-dependent | R4.6 |
| {#app-a-filesize} | ID | largest `.xbin` file | documented (simpipe: 256 MiB) | R8.35 |
