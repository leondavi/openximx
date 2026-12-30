# 12. Synchronization

This chapter defines the synchronization constructs of OpenXIMX: named WG barriers, split-phase arrival, WG collectives, `grid.sync`, and the reserved constructs (`sgsync`, `mbar.*`, channels). It gives the memory ordering each construct implies and the diagnostics an implementation reports.

Terms are defined in [vocabulary.md](vocabulary.md). The memory-ordering words *release*, *acquire*, *synchronizes-with* (sw) and *scope* are defined in chapter 13. A barrier phase **completes** and its waiters are **unblocked**; the word *release* is kept for the memory order.

Rules are labelled R12.*n* or by their model name (B-1 to B-8) and carry an anchor (`{#sync-…}`) listed in `spec/anchors.txt`. Every rule names its outcome class (appendix A):

| Class | Meaning |
|---|---|
| defined | the result is specified and identical in every column (chapter 2) |
| implementation-defined | the implementation chooses and documents the result |
| erroneous | the launch or the assembly stops with the named diagnostic, always |
| undefined | no result is specified; an implementation detects it where it can (§12.9) |

## 12.1 Principles

**R12.1** {#sync-per-thread} Every synchronization rule is stated for threads. The columns SIMT, ITS and MIMD, and every configuration that inherits one (chapter 2 §2.2), differ only in timing and in the outcome of programs that break a rule whose class is *undefined*. Outcome class: defined.

**R12.2** {#sync-ordering-with-control} A barrier is a control barrier **and** a memory-ordering operation: its arrival is a release and its completed wait an acquire, at the scope the instruction gives (B-7). An implementation whose hardware barrier carries no ordering MUST add the fences that give it. Outcome class: defined.

**R12.3** {#sync-migration-invisible} Moving a thread between SIMT-lane execution and scalar execution (a migration, chapter 15) changes no result, no barrier membership and no ordering. Outcome class: defined.

## 12.2 Participants, phases and expected sets

- A **live** thread is one that has not executed `exit`.
- A barrier object has a sequence of **phases**. A phase opens with its first arrival and completes when its expected set has arrived (B-6). The next arrival at that barrier opens the next phase.
- The **expected set** of a phase is:
  - with a thread count `n`: any `n` threads of the WG;
  - with no count: every live thread of the WG.
- A thread that executes `exit` leaves the expected set of every phase it has not arrived at. This matches PTX: "Barriers exclusively waiting on arrivals from exited threads are always released" (PTX ISA 9.5 §9.7.14.7).
- **Arrival is per thread.** An SG counts as arrived when every one of its live threads has arrived. The thread count `n` is counted in threads; B-2 keeps it a multiple of `%sgsize`, so counting SGs and counting threads agree for every valid program.

## 12.3 Named WG barriers

Syntax (chapter 7; encoding: chapter 8 §8.3.2, layout BAR):

```text
barrier.wait[.S]   [id[, n]]       // arrive, then wait until the phase completes
barrier.arrive[.S] [id[, n]]       // arrive, do not wait
```

`id` is a literal barrier id and `n` a literal thread count (V-10). `.S` is an optional fence scope `.wg`, `.dev` or `.sys` (V-8). A barrier cannot be guarded (V-17).

**B-1** {#sync-B-1} Each WG has 16 barrier objects, ids 0 to 15. A `barrier.wait` or `barrier.arrive` without an id uses id 0. Outcome class: defined.

**B-2** {#sync-B-2} A thread count `n` MUST be a multiple of `%sgsize` and at most the number of threads in the WG, in every column. With no `n`, the expected set is the WG's live threads. Outcome class: erroneous otherwise, in every column, so that a kernel valid in MIMD is valid in SIMT. Because `n` is a literal and `%sgsize` and the WG size are fixed at launch, the check is a launch check: the launch MUST be refused with E605 before any thread runs, naming the instruction, `n`, `%sgsize` and the WG size, whether or not the barrier would be executed.

**B-3** {#sync-B-3} Every arrival in one phase MUST give the same `n`, or every arrival none. Outcome class: erroneous otherwise, always reported.

**B-4c** {#sync-B-4c} Two arrivals by threads of one SG in one phase, at the instructions *p* and *q*, are **uniform** when, each judged at its own arrival,

1. the iteration counts (R10.7) of every loop that encloses both *p* and *q* are equal, and
2. *p* = *q*, or neither instruction is reachable from the other in the same iteration (R10.7a).

The arrivals of an SG in a phase are uniform when every two of them are. A WG collective or a `grid.sync` counts here as a phase at which each of its threads arrives. Outcome class: a definition; B-4a, B-4b, R12.6 and R12.8 say what follows from it.

**B-4a** {#sync-B-4a} When the arrivals of one SG in a phase of barrier `id` (by `barrier.wait` or `barrier.arrive`, alike) are uniform, the SG has arrived once every one of its live threads has arrived, whatever branches they took. The phase then completes by B-6. Outcome class: defined, identical in every column.

Note (informative): uniform arrivals are those that no program order separates. Defined by B-4a are a barrier on both sides of an `if`/`else`, also in a nest of branches; one barrier instruction reached over different branches; a barrier after a loop with different trip counts; and a barrier in a loop that all threads run equally often. Not uniform is a barrier inside an `if` together with one after it, a barrier in a loop together with one after it, or one barrier instruction that some threads of the SG reach in one iteration and others in the next, as with `if (i == (lane & 1)) barrier.wait` in a loop, or after a `continue` that only some threads took. A thread that arrives by `barrier.arrive` may run on before the phase completes; in `if (c) arrive Y else wait Y; J: ...` the arriving threads may pass `J` first. An implementation that counts arrivals by SG counts the SG with its last live thread, never with its first path.

**B-4b** {#sync-B-4b} An arrival is **non-uniform** when two threads of **one SG** arrive in one phase and their arrivals are not uniform (B-4c), or when some live threads of an SG arrive at a phase of barrier `id` while other live threads of that SG are waiting at a barrier instruction with another id (this does not apply between two threads that both arrive, uniformly, in the same phase of one of the two barriers), or when some live threads of an SG arrive at a phase of a **counted** barrier (`n` given) and other threads of that SG, live or exited, never arrive at that phase, or when a thread of a partial SG (R3.2) arrives at a counted barrier (both are a **partial-SG arrival**: the count is in threads, but an implementation may count an SG's arrival as a whole, as PTX's `bar.sync` with a thread count does, PTX ISA 9.5 §9.7.15.1, so the phase may complete with another set of threads or never). Examples: a barrier inside a loop whose trip count depends on the thread; threads that arrive inside an `if` while other threads of their SG arrive only after the join; a barrier that some lanes reach one iteration later than the others, because they took a `continue`; the lanes of one SG split between `barrier.wait 1` and `barrier.wait 2` (test T11); lanes 0-15 of an SG executing `barrier.wait 0, 32` inside an `if` while lanes 16-31 skip it, with another SG filling the count. A program MUST NOT contain a non-uniform arrival. Outcome class: undefined (a deadlock and a completion are both allowed); detected by D-B1, D-B2 and D-B3 (§12.9). Not non-uniform: arrivals of **different** SGs from different instructions, such as the counted producer/consumer pattern in which one SG executes `barrier.arrive id, n` and another `barrier.wait id, n` (defined by B-6); and arrivals with different counts, which are erroneous by B-3 whatever their instructions.

Note (informative): SGs that synchronize only within themselves need one barrier id each. On one shared id with a count of one SG, a phase completes with any threads that fill the count, whichever SGs they belong to.

Note (informative): what simpipe does with a non-uniform arrival. When no thread of an SG can run and its threads wait at two or more barriers, none of which can complete without the others, the launch stops in every column, whatever the detector setting: with E910, whose message names the instructions and the threads at each, or with the deadlock report under MIMD and SISD. Otherwise simpipe never counts an SG at a barrier without its live threads, SIMT included: the other threads run on, past a join if need be, and the launch gives what the threads give one by one. A barrier with a thread count is the exception, as its count can fill without them; D-B1 detects that. The first arrival that D-B1, D-B2 or D-B3 finds non-uniform gives the launch a warning, and `strict` stops there. Some kinds of non-uniform arrival are not seen: under ITS, MIMD and SISD and on DualFlow's scalar lanes, one barrier instruction that threads reach in different iterations; in every column, one `barrier.arrive` that threads pass in different iterations, a barrier id reached from two exclusive arms in the body of a loop in different iterations, and arrivals that do not overlap in the run. So a launch without a warning does not show that the kernel is defined. When threads of an SG reach a WG collective or a `grid.sync` with different iteration counts (R12.6, R12.8), simpipe completes it once, with the contribution of every thread that arrived, and gives the warning at most: under ITS, MIMD and SISD it gives none. When threads reach a WG collective while others of their SG wait at another one, it stops the launch with an error that names both instructions.

Note (informative): a SIMT stack that holds threads of an SG at a join while others wait at a barrier inside may count the SG without them only when they would go on to `exit` without arriving in that phase and without waiting for the threads at the barrier (§11.4 has a kernel in which they do wait). An IPDOM stack cannot tell that in general. In

```ximx
LOOP: cmp.eq.u32 p2, r2, 1
      @p2 bra BAR                // second iteration
      cmp.lt.u32 p1, r1, 4
      @p1 bra NEXT               // lanes 0-3
JOIN: add.u32 r2, r2, 1          // the reconvergence point of the branch above
      cmp.lt.u32 p3, r2, 2
      @p3 bra LOOP
      exit
NEXT: add.u32 r2, r2, 1
      bra LOOP
BAR:  barrier.wait
      bra JOIN
```

lanes 0-3 wait at `BAR` in iteration 1 while an IPDOM stack holds lanes 4-31 at `JOIN` in iteration 0. These arrive at `BAR` in iteration 1 too, so all arrivals are uniform and there is one phase.

**B-5** {#sync-B-5} A thread arrives at most once per phase. A thread that has arrived (by `barrier.arrive` or `barrier.wait`) MUST NOT arrive at the same barrier again before the phase completes. `barrier.arrive id` followed by `barrier.wait id` in one thread is erroneous **whether or not** the phase completed in between, so the outcome does not depend on timing. Use a second id, or the token barriers of §12.4. Outcome class: erroneous, always reported.

**B-6** {#sync-B-6} A phase completes when the number of arrived threads equals `n`, or, with no count, when every thread of the expected set has arrived. Every waiter of the phase is then unblocked. `barrier.arrive` never waits. Outcome class: defined.

**B-7** {#sync-B-7} Every arrival of a phase synchronizes-with every completed `barrier.wait` of that phase: an arrival is a release and a completed wait an acquire, each at the scope of its own instruction (chapter 13 §13.5, sw case 3). The instructions of one phase can have different scopes; an implementation may then use the widest of them for all. A bare barrier orders local memory, and global memory at scope `.wg`; `.dev` and `.sys` widen the global part to that scope. The ordering is cumulative through causality order (chapter 13 §13.5). In this, `barrier.wait.wg` orders exactly as a bare `barrier.wait`; a barrier with a fence scope is in addition a fence in the patterns of §13.5.2. Outcome class: defined.

Note (informative): `barrier.wait.wg` is kept as a distinct instruction form (chapter 8, BAR layout with FENCE = 1) because an implementation may time it differently from a bare barrier; simpipe makes it wait for the arriving SGs' outstanding global accesses.

**B-8** {#sync-B-8} A phase that can never complete is a deadlock: every live thread of the WG waits at a sync point, and the phase's expected set cannot all arrive. Threads that wait at an SG collective count as waiting: when they wait there for threads of their SG that can still join the instance (R11.3), and those wait at a barrier whose phase needs the first ones, that is a deadlock too (§11.4 has a kernel), whatever arrivals the phase already holds. Outcome class: erroneous; the implementation MUST stop the launch with the report of R12.13.

### 12.3.1 Example: B-4a, a barrier on both sides of an if/else (test T03)

```ximx
.ximx 0.1
.kernel b4a_if_else              // examples/spec/12-b4a-if-else.ximx
.params buffer
    ld.arg.u32 r0, [0]
    mov.u32 r1, %lid.x
    shl.u32 r2, r1, 2
    add.u32 r2, r2, r0           // r2 = &out[lid]
    and.u32 r3, r1, 1
    cmp.eq.u32 p0, r3, 0
    @p0 bra EVEN
    st.global.u32 [r2], 1        // odd threads write 1 ...
    barrier.wait                 // ... and arrive here
    bra JOIN
EVEN:
    st.global.u32 [r2], 2        // even threads write 2 ...
    barrier.wait                 // ... and arrive here
JOIN:
    xor.u32 r4, r1, 1            // the neighbour of the other parity
    shl.u32 r4, r4, 2
    add.u32 r4, r4, r0
    ld.global.u32 r5, [r4]
    st.global.u32 [r2+256], r5   // out[64 + lid] = out[lid ^ 1]
```

Neither `barrier.wait` is reachable from the other, and no loop encloses them, so the arrivals are uniform (B-4c) and B-4a applies. Each SG arrives once all its live threads have arrived, the barrier completes in **one** phase, and by B-7 every thread then reads its neighbour's value. With one WG of 64 threads and a buffer of 128 words, `out[64 + lid]` is 2 for odd `lid` and 1 for even `lid`, in every column.

Note (informative): a machine that completes one phase per path would read stale values here. The kernel is conformance test T03.

### 12.3.2 Examples: B-4b, non-uniform arrivals (tests T04, T05)

```ximx
.ximx 0.1
.kernel b4b_loop                 // examples/spec/12-b4b-loop.ximx: undefined (B-4b)
    mov.u32 r1, %lane
    and.u32 r1, r1, 3            // trip count 1..4 depends on the thread
    mov.u32 r2, 0
LOOP:
    barrier.wait                 // arrivals of one phase come from different iterations
    add.u32 r2, r2, 1
    cmp.le.u32 p0, r2, r1
    @p0 bra LOOP
    barrier.wait                 // threads that left the loop early arrive here meanwhile
```

A thread with trip count 1 arrives once in the loop and then after it, while a thread of the same SG with trip count 4 still arrives in the loop. The second barrier is reachable from the first without a new iteration of a loop that encloses both (there is none), so the arrivals of one phase are not uniform (B-4c). (Without the last barrier, a thread that leaves the loop only exits and leaves the expected set of the later phases (§12.2), so every arrival is defined.) D-B2 fires in every column (§12.9.1), with D-B3 where lanes of an SG wait separately and D-B1 where an SG is counted without some of them; under `strict` (R12.12) the first detector that fires stops the launch with E910.

```ximx
.ximx 0.1
.kernel b4b_inside_and_after     // examples/spec/12-b4b-inside-and-after.ximx: undefined (B-4b)
    mov.u32 r1, %lane
    cmp.lt.u32 p0, r1, 16
    @!p0 bra JOIN
    barrier.wait                 // half of each SG arrives inside the if ...
JOIN:
    barrier.wait                 // ... and every thread arrives again after the join
```

Lanes 0-15 arrive at the first barrier and lanes 16-31 at the second, which is reachable from the first: the arrivals are not uniform, B-4b (T05).

## 12.4 Split-phase barriers

- `barrier.arrive id, n` is a release-only arrival (B-7). The usual producer/consumer pattern uses two thread groups on one id: producers execute `barrier.arrive`, consumers `barrier.wait`. B-5 applies to each thread.
- **Token barriers `mbar.*`** will provide a barrier object in local memory, after PTX `mbarrier` and C++20 `std::barrier`: per-thread arrival counting in every column, a phase token returned by the arrival, a release arrival and an acquire wait at `.wg`. Opcodes 0x4B-0x4F are reserved for them (chapter 8 §8.3.1). Transaction counts wait for an asynchronous copy engine.

**R12.4** {#sync-mbar-reserved} An OpenXIMX 0.1 implementation MUST reject `mbar.*` (text: E103; binary: E810). Outcome class: erroneous.

## 12.5 SG synchronization (`sgsync`)

`sgsync [mask]` will make the named threads of an SG wait for each other, order memory as `fence.acq_rel.sg` among its participants and, in ITS and DualFlow, guarantee that the named threads reconverge. Opcode 0x5D is reserved for it.

**R12.5** {#sync-sgsync-reserved} An OpenXIMX 0.1 implementation MUST reject `sgsync` (text: E103; binary: E810). Until it exists, the only way to require convergence in ITS is SG-uniform control flow. Outcome class: erroneous.

SG collectives (`sgshuffle`, `sgvote`, `sgreduce`, `sgscan`, `tmac`) are defined in chapter 11. Their values follow the dynamic-instance rule R11.1 in every column, and an instance completes by R11.3, so a thread waiting at an SG collective waits only for threads of its SG that can still join it. They carry no memory ordering (R11.7, R12.9).

## 12.6 WG collectives and `grid.sync`

**R12.6** {#sync-wg-collective-uniform} A WG collective (`wgreduce`, `wgscan`, `wgbcast`) MUST be reached by every live thread of the WG at one static instruction. Which threads are live is judged when the collective completes: a thread that exits without reaching it, even while others wait there, is not live then and does not contribute (R12.7). Threads of one SG MUST reach it uniformly (B-4c), that is, with equal iteration counts of every loop that encloses it. Outcome class: erroneous at different static instructions (a run-time error, checked in every column; test T12); undefined when the threads of an SG reach it with different counts.

**R12.7** {#sync-wg-collective-set} The contributing set of a WG collective is the threads that executed it with a true guard: threads that exited and guard-false threads do not contribute. A `wgbcast` whose source thread is not a contributor is erroneous. A WG collective orders memory like a bare `barrier.wait` (B-7). Outcome class: defined; erroneous for the `wgbcast` case.

**R12.8** {#sync-grid-sync} `grid.sync` needs a cooperative launch (chapter 14 §14.2). Every live thread of every WG of the grid MUST reach it, at one static instruction, and threads of one SG MUST reach it uniformly (B-4c). It is a release and an acquire at `.dev` among all threads of the grid. Outcome class: defined with a cooperative launch; erroneous without one (the launch is refused) or when a live thread never reaches it (a deadlock, B-8); undefined when the threads of an SG reach it with different iteration counts.

## 12.7 Memory ordering implied by each construct

**R12.9** {#sync-ordering-table} Each construct implies exactly the ordering of this table; chapter 13 §13.5 gives the formal synchronizes-with cases. Outcome class: defined.

| Construct | Ordering | Scope |
|---|---|---|
| `barrier.wait` (bare) | every arrival is a release and every completed wait an acquire; every arrival sw every completed wait of the phase | local memory, and global memory at `.wg` |
| `barrier.wait.wg` | as bare | as bare |
| `barrier.wait.dev`, `barrier.wait.sys` | same | global memory widened to `.dev` / `.sys` |
| `barrier.arrive[.S]` | release only | as the corresponding `barrier.wait` |
| WG collectives | as bare `barrier.wait` | `.wg` |
| `grid.sync` | release and acquire | `.dev` |
| SG collectives | none | — |
| `sgsync` | acq_rel among participants | `.sg` |
| `mbar.arrive` / a successful `mbar.wait` or `mbar.test` | release / acquire | `.wg` |
| `chan.send` / `chan.recv` | release / acquire, per word; a failed try orders nothing; `chan.count` is a relaxed read | `.wg` |
| migration (chapter 15) | none | — |
| launch boundaries | chapter 13 §13.5, sw case 5 | `.sys` |

## 12.8 Channels and roles

Channels (`chan.*`), roles and programs are a planned feature (capability `programs`, chapter 16) and are not encodable in container 1.0 (chapter 8 §8.8.8). The rule below is fixed now so that implementations agree when the feature lands. The full text will add per-thread send and receive, depth rules, and blocked channel operations as sync points.

**R12.10** {#sync-channel-order} When channels are implemented, a `chan.send` of a word synchronizes-with the `chan.recv` that takes that word, at `.wg`; a failed `chan.trysend` or `chan.tryrecv` orders nothing; `chan.count` is a relaxed read. A blocked send or receive is a sync point: a thread that waits there delays an SG collective's instance like any other live thread, if it can still join it (R11.3), and it counts in the deadlock and livelock reports. Outcome class: defined.

## 12.9 Diagnostics

### 12.9.1 Detectors

**R12.11** {#sync-detectors} An implementation SHOULD provide these detectors:

| Detector | Columns | Fires when |
|---|---|---|
| **D-B1** {#sync-D-B1} | every column that counts whole SGs; the first case only in an implementation that counts an SG at a barrier without some of its live threads | an SG is counted at a barrier (by `barrier.wait` or `barrier.arrive`) without some of its live threads, and either the barrier has a thread count; or a thread left behind can still arrive at it, or at any barrier with a thread count; or threads of the SG wait there, and a thread left behind can reach a `barrier.wait` of another id at whose open phase not all of those waiting threads have arrived. Also: an SG is counted at a barrier with a thread count, and fewer than `%sgsize` of its threads have arrived in that phase. Also: an SG completes a phase with a thread count while another SG has arrived there with only some of its live threads (two SGs that share a barrier id with a count of one SG; the note under B-4b). Whether the arrivals overlap like this depends on timing, so a run without the report does not show that the ids are right. A thread that can only pass a `barrier.arrive` of another id and run to `exit` leaves the expected set (§12.2) and fires nothing |
| **D-B2** {#sync-D-B2} | every column | a phase receives arrivals of the threads of **one SG** from two static instructions, and the arrivals are not uniform (B-4c); in SIMT, a live thread of the arriving SG that waits at the head of another path, at a barrier instruction of the same id, counts as arriving from that instruction |
| **D-B3** {#sync-D-B3} | wherever lanes of one SG wait at a barrier separately: ITS, the scalar lanes of a hybrid configuration, and a SIMT implementation that lets the other lanes run on | lanes of one SG wait at one barrier id from two PCs or, if the implementation has iteration counts, from one PC with different counts, and the arrivals are not uniform (B-4c). A WG collective and a `grid.sync` count as a barrier here (R12.6, R12.8) |
| **D-C1** {#sync-D-C1} | every column | an SG collective's instance does not hold every live thread of the SG (a collective in divergent control flow) |

D-B1, D-B2 and D-B3 detect B-4b. Arrivals of different SGs from different instructions are not non-uniform (B-4b) and fire no detector. Whether one of two static instructions is reachable from the other in the same iteration is a property of the CFG, so D-B2 and D-B3 can decide the second condition of B-4c when a kernel is loaded. The first, equal iteration counts, needs counts or an equivalent at run time; a detector MAY leave it out. The SIMT clause of D-B2 is for an implementation that counts an SG without some of its live threads: those threads cannot move on, so they would arrive in a later phase, but they are already at the barrier instruction from which a per-thread column arrives in this one (T04, T05). D-C1 is a **portability counter**, not a violation: by R11.1 such a collective has a defined result in OpenXIMX, but other ISAs (SPIR-V, OpenCL, CUDA) require SG-uniform control flow for sub-group operations (lint X301 reports the same static pattern). D-C1 never stops a launch.

Note (informative): a detector that decides from the CFG and from where the threads are, without iteration counts, can miss a violation that another column reports. D-B1 can report a program that this chapter defines: a barrier that threads left behind could reach, but never do. `strict` stops such a program too.

**R12.12** {#sync-check-settings} An implementation that provides the detectors SHOULD offer three settings:

| Setting | Effect |
|---|---|
| `off` | no detection |
| `count` (the default) | the detectors run and count; results and timing do not change; an implementation SHOULD warn once per launch when a detector finds a B-4b violation, since the results of the launch are then undefined |
| `strict` | the first detected B-4b violation stops the launch, naming the rule, the instructions and source lines, the WG, the SG or thread, and the column |

The conformance suite runs under `strict` (chapter 17). Outcome class: implementation-defined (which detectors exist and how they are configured); the semantics of B-4b stay undefined.

Note (informative): simpipe spells the setting `gpu.sync_check = "off" | "count" | "strict"`, with `--strict-sync` on the command line and `Device(strict_sync=True)` in Python, and serializes the counters `sync_divergent_barriers` (D-B1), `sync_mixed_barrier_pcs` (D-B2) and `sync_mixed_lane_pcs` (D-B3) only when they are non-zero. Under `count`, the first detection of D-B1, D-B2 or D-B3 is also a warning of the launch, one per launch, in every column: on stderr on the command line, a `RuntimeWarning` in Python, and in the app's event log. Whether a thread left behind "can still reach" a barrier is decided statically, from the CFG, so `strict` is conservative: it also stops a launch whose left-behind threads have a path to a barrier that they would never take. simpipe 0.2.0 does not provide D-C1 (future work: a counter of collective instances that miss live threads of their SG; lint X301 reports the static pattern meanwhile). A partial-SG arrival at a counted barrier (B-4b) is detected by D-B1 in every column that counts whole SGs; MIMD and SISD count threads, so there it completes or deadlocks as the threads do, without a D-B1.

### 12.9.2 The deadlock report

**R12.13** {#sync-deadlock-report} When B-8 stops a launch, the report MUST name, for each WG involved, the barrier id and phase, its expected count and the arrived count, and every live thread or SG that has not arrived, with the instruction and source line where it waits. It SHOULD add the detector hints of §12.9.1 that apply. Outcome class: erroneous.

Example (informative; the wording is the implementation's):

```text
error: deadlock in kernel `k`, WG (0,0,0): barrier 0 phase 3 expects 64 threads, 32 arrived
  SG 0: arrived at line 12 (barrier.wait)
  SG 1: waits at line 15 (barrier.wait 1): barrier 1 phase 0 expects 64 threads, 32 arrived
  hint (D-B2): barrier 0 received arrivals from lines 12 and 18 in one phase
```

Livelock is defined and reported by chapter 14 §14.6.

## 12.10 Conformance

These tests live in `conformance/barriers/` and cite the anchors above.

| Test | Rule | Expectation |
|---|---|---|
| T01 converged tree reduction | B-6, B-7 | defined, identical in every column |
| T02 early exit, then a barrier | §12.2 expected set, B-6 | defined |
| T03 barrier on both sides of an if/else | B-4a | defined: one phase, `out[64 + lid]` as in §12.3.1 |
| T04, T05 | B-4b | strict: stopped with D-B1, D-B2 or D-B3, whichever the implementation detects first |
| T06 mismatched counts on one id | B-3 | erroneous |
| T07 counted barrier that cannot fill | B-8, R12.13 | deadlock report |
| T08 `barrier.arrive` producer, `barrier.wait` consumer | B-6, B-7 | defined |
| T09 `barrier.arrive id` then `barrier.wait id` by one thread | B-5 | erroneous, with and without skew |
| T10 divergent `barrier.arrive` on both sides | B-4a | defined: one arrival per thread |
| T11 lanes of one SG at two ids | B-4b, B-8 | strict: stopped, or the deadlock report |
| T12 WG collective on both sides of an if/else | R12.6 | erroneous |
| T13 `grid.sync` with and without a cooperative launch | R12.8 | defined / refused |
| `bar3` (count 3 at `%sgsize` 32) | B-2 | erroneous in every column |

## 12.11 References

1. NVIDIA, *Parallel Thread Execution ISA*, version 9.5: §9.7.15.1 `bar, barrier`; §9.7.14.7 `exit`; §8.9.4 synchronizes-with; §8.9.5 causality order; §9.7.15.2 `bar.warp.sync`; §9.7.15.16 `mbarrier`. https://docs.nvidia.com/cuda/parallel-thread-execution/index.html (fetched, 2026-12-28).
2. NVIDIA, *CUDA Programming Guide* v13.5, §5.4.4.1 `__syncthreads`, §5.4.4.2 `__syncwarp`, §4.4.8 cooperative groups. https://docs.nvidia.com/cuda/cuda-programming-guide/ (fetched, 2026-12-28).
3. Khronos Group, *The OpenCL C Specification* v3.0, §6.15.8. https://registry.khronos.org/OpenCL/specs/3.0-unified/html/OpenCL_C.html (verified).
4. Khronos Group, *SPIR-V Specification* 1.6, §2.2 Terms, §3.3.20 OpControlBarrier. https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html (fetched).
5. Khronos Group, *Vulkan Specification*, appendix Memory Model, "Synchronizes-With". https://docs.vulkan.org/spec/latest/appendices/memorymodel.html (verified).
6. ISO/IEC 14882 working draft, [thread.barrier.class]. https://eel.is/c++draft/thread.barrier.class (verified).
7. LLVM Project, *AMDGPU Execution Synchronization*. https://llvm.org/docs/AMDGPUExecutionSynchronization.html (verified). AMD's own ISA guide could not be fetched: UNVERIFIED at AMD's site.
