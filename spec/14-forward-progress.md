# 14. Forward progress

This chapter says when a thread that can make progress is guaranteed to make it. Columns differ here, and only here (R2.4): the values a program computes are the same in every column (chapters 11 and 13), but whether a program that waits for another thread terminates depends on the progress class of the column or configuration. A kernel states what it needs with `.progress sg`, and an implementation refuses a launch that cannot provide it.

Rules are labelled R14.*n* and carry an anchor (`{#prog-…}`) listed in `spec/anchors.txt`.

## 14.1 Definitions

- **Progress classes** (C++ [intro.progress]):
  - **concurrent**: every thread that has not terminated eventually makes progress;
  - **parallel**: a thread that has executed one step eventually makes progress;
  - **weakly parallel**: no guarantee; a thread may run only when the threads before it block or terminate.
- **Occupancy-bound execution** (OBE, Sorensen et al. 2016, 2021): only WGs that are resident make progress; a WG that has not been dispatched gives no guarantee.
- A WG is **resident** from its dispatch to the exit of its last thread (R3.3). A thread of a resident WG is resident.
- A thread is **blocked** while it waits at a sync point: a barrier (`barrier.wait`), a WG collective, `grid.sync`, an SG collective whose instance has not completed (R11.3), an implicit reconvergence point (R10.3), or a blocking channel operation. A thread that is neither blocked nor terminated is **running**.
- A **memory-polling loop** is a loop (R10.6) one of whose iterations writes no memory location and changes no value that a later iteration reads, except values it loads from memory. Its **watched state** is the set of memory values its iteration loads. A thread **spins** when it takes the back edge of a memory-polling loop and its watched state is the same as at its previous back edge.
- **Yield-based** progress (a class OpenXIMX adds between none and concurrent for ITS): a thread blocked at an implicit reconvergence point is eventually unblocked if every thread it waits for spins (R14.3).

## 14.2 Guarantees

**R14.1** {#prog-guarantees} Every implementation MUST give at least the guarantees of this table for the column or configuration it runs. Outcome class: defined (a program that relies only on these guarantees terminates).

| Level | SIMT, SIMD, DualFlow with splitting off | ITS; DualFlow with splitting on | MIMD (policies `rr`, `gto`) | SISD; MIMD `serial` |
|---|---|---|---|---|
| threads of one SG | **none**: a path need not run until the paths before it have reached the point where they join it, or block | **yield-based** (R14.3); DualFlow only where a split is possible (R14.10) | **concurrent** | **weakly parallel**: a thread switches only at sync points |
| SGs of one WG | concurrent while resident | same | same | same |
| WGs of one launch | occupancy-bound; a cooperative launch makes every WG resident | same | same | same |

**R14.2** {#prog-cooperative} A **cooperative launch** makes every WG of the grid resident at once, or is refused when the implementation cannot. `grid.sync` (R12.8) requires one. Outcome class: defined; the refusal is erroneous (a launch error).

Note (informative): the inter-WG rows follow Sorensen et al.: OpenXIMX promises only OBE, not the stronger LOBE, because some GPUs lack it.

Note (informative): the table gives the least an implementation must provide, and it may provide more. Under SISD and MIMD `serial` an implementation may also switch a core away from a thread that spins (§14.1), so that a wait for another SG of the WG, which row 2 guarantees, ends even when both SGs share one core; simpipe does this after a few back edges with unchanged watched state. Such a switch does not change the configuration's effective class (R14.6): it stays weakly parallel, so `.progress sg` is still refused there with E603 (R14.7), and a kernel that waits for a thread of its own SG remains non-portable (R14.5 rule 3).

## 14.3 Progress inside an SG under ITS

**R14.3** {#prog-its-yield} In ITS (and in a hybrid configuration where a split is possible), a thread blocked at an implicit reconvergence point MUST eventually be unblocked if every thread it waits for spins, or is blocked where only the waiting thread's progress can unblock it (R11.3). After the yield, the threads of the SG at different PCs run independently until they meet again at a reconvergence point. How many back edges with unchanged watched state an implementation waits before it yields is implementation-defined. Outcome class: defined (termination), implementation-defined (when).

The guarantee is about implicit reconvergence points only: it is what lets an intra-SG spin lock terminate (the lock holder waits at the loop's exit for the spinning losers; the losers spin; the holder is unblocked, leaves the critical section and releases the lock). A thread waiting at an SG collective is governed by R14.4 instead.

Note (informative): simpipe yields after `its.yield_backedges` back edges with unchanged watched state, or after `its.drift_backedges` back edges whose watched state changes, and counts `yields` in the statistics. It counts the back edges of the loops in which a value read from memory may reach the guard of a branch or exit, in program order along some path of the body. A loop whose trip count registers set when it starts never makes a waiting thread yield, whatever else those registers held before.

## 14.4 Tangled instructions

**R14.4** {#prog-instance-completion} An instance of an SG tangled instruction completes by R11.3. A thread waiting for an instance waits only for threads of its SG that can still join it. It never waits for a thread from which the instruction is not reachable in the same iterations of their common loops, nor for a thread in a later iteration. In particular, a path that spins on the result of a collective ends its spin under ITS and MIMD when that collective is not reachable from the spin without a new iteration of a loop that encloses both. Outcome class: defined.

Consequence (informative): a kernel in which one path of a divergent branch spins on the result of a collective that the other path executes (test T16) terminates under ITS and MIMD, provided that the spinning path cannot reach the collective too. Under SIMT it terminates or livelocks depending on the stack order, which is implementation-defined (R10.5); a livelock is reported by R14.9.

If the spinning path can reach the collective, nothing ends the spin in any column:

```ximx
      @p1 bra X                 // lanes 4-31
W:    ld.global.relaxed.dev.u32 r5, [r0+256]
      cmp.eq.u32 p2, r5, 0
      @p2 bra W                 // lanes 0-3 wait for the flag
X:    sgreduce.add.u32 r3, 1    // one instance: waits for lanes 0-3
      st.global.relaxed.dev.u32 [r0+256], 1
```

Lanes 4-31 wait at `X` for lanes 0-3, and lanes 0-3 spin until a lane has passed `X`. This is a wait for a thread of the same SG outside a sync point, which R14.5 rule 3 excludes, and `.progress sg` does not help. A kernel that needs the two groups apart writes the collective once on each path.

Note (informative): the same happens when a thread holds a lock across a collective in the body of a `break`, and the losers go round and could still reach it. A never-taken branch from the end of the critical section to the head of the lock's loop (chapter 11 §11.7, derivation 3) keeps each winner's critical section in its own iteration. On the ordered stack of chapter 10 §10.6 it also makes a spin lock complete: the winner's critical section then lies before the losers' next attempt. No SIMT configuration promises this (R14.1): an implementation may keep the reconvergence stack for a kernel whose instances it already gives, as simpipe does, and the lock then still livelocks there. A kernel that relies on it declares `.progress sg`. ElTantawy and Aamodt (2016) reach that order by moving the loop's back edge behind the unlock.

## 14.5 What portable code may assume

**R14.5** {#prog-portable} A kernel without a `.progress` declaration MUST be correct under the weakest row of R14.1. It may assume only:

1. A sync point completes if every participant reaches it (B-4a, B-6, R11.3, R12.6).
2. A thread may wait (spin) for a thread of **another SG of its own WG**, or for a thread of another WG when the launch is cooperative.
3. A thread MUST NOT wait for a thread of its own SG except through a sync point, and MUST NOT wait for a WG that is not resident.

Outcome class: a kernel that breaks rule 3 is erroneous in a configuration that does not provide the progress it needs: it may livelock, and R14.9 reports the livelock.

Note (informative): rule 2 holds behind a join too. In

```ximx
      @p1 bra WAIT
      barrier.arrive 0                       // lanes 0-3
      bra JOIN
WAIT: barrier.wait 0                         // lanes 4-31
JOIN: @p2 bra NEXT
      st.global.release.dev.u32 [r7], 1      // lane 0
```

another SG of the WG may spin on the flag before it arrives at barrier 0. Lanes 4-31 are blocked, so lanes 0-3 run on (R14.1, first row): they need no lane of their own SG. An implementation that holds them at `JOIN` lets them go (R11.3a, R14.3).

## 14.6 Declarations and the launch check

**R3.7** (chapter 3) defines `.progress sg`: the kernel needs independent forward progress between threads of one SG. **R3.8** keeps `.model m1, m2, …` as a legacy spelling.

**R14.6** {#prog-effective-class} The **effective progress class** of a configuration is the intra-SG class of this table:

| Configuration | Effective class |
|---|---|
| MIMD, policies `rr` and `gto` | concurrent |
| ITS | yield-based |
| DualFlow with splitting on | yield-based |
| DualFlow with splitting off (no scalar issue, or a policy that never splits) | none (SIMT's class) |
| SIMT, SIMD | none |
| SISD, MIMD `serial` | weakly parallel |

`.progress sg` needs the class concurrent or yield-based. Outcome class: defined.

**R14.7** {#prog-launch-check} An implementation MUST refuse, with E603, the launch of a kernel whose declaration needs a stronger class than the configuration's effective class. The diagnostic MUST name the kernel, the declaration and the effective class. The check takes the configuration into account, not only the column's name. Outcome class: erroneous.

**R14.8** {#prog-model-alias} `.model m1, m2, …` needs the class of the weakest listed model, under the order none < weakly parallel < yield-based < concurrent, with the models mapped by R14.6 (`simt`, `simd`: none; `sisd`: weakly parallel; `its`, `dualflow`: yield-based; `mimd`: concurrent). `.model its, mimd` is therefore equivalent to `.progress sg`, and `.model simt, its` declares nothing. Outcome class: defined.

Note (informative): simpipe spells the DualFlow switches `dualflow.scalar_issue = 0` and `dualflow.policy = "never"`. Before R14.7, simpipe compared only the model name, so `.model its, mimd, dualflow` ran under a DualFlow configuration that never splits and spun like SIMT.

### 14.6.1 Example: an intra-SG spin lock

```ximx
.ximx 0.1
.kernel sg_lock                  // examples/spec/14-sg-lock.ximx
.params buffer                   // buf[0] = lock (0 = free), buf[1] = counter
.progress sg                     // threads of one SG wait for each other
    ld.arg.u32 r0, [0]
RETRY:
    atom.global.cas.acquire.dev.b32 r1, [r0], 0, 1
    cmp.ne.u32 p0, r1, 0
    @p0 bra RETRY                // spin until this thread holds the lock
    ld.global.u32 r2, [r0+4]
    add.u32 r2, r2, 1
    st.global.u32 [r0+4], r2     // critical section
    st.global.release.dev.u32 [r0], 0
```

With one WG of 32 threads, ITS, DualFlow with splitting on and MIMD (`rr`, `gto`) finish with `buf[1] = 32`. SIMT, SIMD, SISD, MIMD `serial` and DualFlow with splitting off refuse the launch with E603 (R14.7). Without `.progress sg` the kernel breaks R14.5 rule 3, and under SIMT it may livelock (R14.9).

## 14.7 Livelock

**R14.9** {#prog-livelock} Livelock is erroneous. An implementation SHOULD stop a launch in which, for a configured number of cycles, no thread performs a memory write that changes a value, a barrier arrival, a phase or instance completion, an exit or a WG dispatch, and every running thread spins. The report MUST name the spinning threads, their source lines and the polled addresses, and the blocked threads with the sync points they wait at. Outcome class: erroneous.

**R14.9a** {#prog-livelock-sound} A report stops the launch, so an implementation MUST NOT report a launch that can still end. The rule itself is sound: with no value-changing write, no polled value can change, so no spinning thread can leave its loop. It needs three things of an implementation. A thread *spins* only when two back edges of **one activation** of a polling loop find unchanged everything that the loop's branches and its memory accesses (their addresses, values and guards) depend on. The exits alone are not enough: a loop that counts its iterations and stores a flag once the count is high enough ends, although no exit tests the count. A loop entered again and again, with one back edge each time, does not spin either. Every writer counts, also those outside the launch: another launch, a copy to the device, a CPU program that shares the memory. And a thread that merely has not run yet is not a blocked one. The rule is mode-neutral, and it turns hangs (M2 probes B4 and B5 under SIMT, B8 in every column) into reports.

Note (informative): simpipe's setting is `gpu.progress_check_cycles` (default 1,000,000; 0 turns the detector off). It checks every quarter of that interval: an interval without any event, every store counted as one, starts a watch in which stores count only when they change a value and each lane is followed through its polling loops, from one taken backward branch to the next and until it issues an instruction outside the loop; the launch stops with E906 once it has gone `progress_check_cycles` cycles without progress while every lane that issued spins and every other lane waits for one that does. The detector is incomplete by design. It does not follow a loop that holds a barrier or a collective, one that never reads memory, or one in which a value that changes on every iteration reaches a branch or a memory access (a timeout counter, a ticket). Nor does it report a loop that stores the same value on every iteration, or a launch next to which another launch, a copy or the CPU program of a CPU + GPU run may still write. Such a launch runs to `max_cycles`.

## 14.8 Hybrid configurations

**R14.10** {#prog-dualflow-split} A hybrid configuration with splitting on gives yield-based progress inside an SG only when it can split: when a lane that must run is blocked behind a spinning path and no scalar context is free, an OpenXIMX 0.1 implementation MAY fail to make progress. It MUST report the livelock when it can prove it by R14.9, and otherwise SHOULD warn that a lane waits for a scalar context. Outcome class: implementation-defined (whether the split is possible); erroneous (the livelock report).

Note (informative): a spin lock inside an SG is the usual case. The spinning threads can take every scalar context of a scheduler, and the thread that holds the lock then waits for one. Under simpipe's DualFlow this happens with the default number of contexts (one SG per scheduler) when several SGs share a scheduler; it then warns while the launch runs, and reports E906 where it proves the livelock. More contexts (`gpu.dualflow.scalar_contexts`) often let the lock complete, but not always; ITS needs no context.

**Path rotation.** A planned fallback gives ITS progress inside an SG whatever the number of scalar contexts: when a split is refused for lack of contexts and the SIMT group spins, the implementation swaps the top of the reconvergence stack with the next pending path of the same SG (ElTantawy and Aamodt 2016), at the cost of a merge. When it is specified, the permission of R14.10 to fail is withdrawn.

## 14.9 Conformance

These tests live in `conformance/progress/` and cite the anchors above.

| Test | Rule | Expectation |
|---|---|---|
| T16 collective with a sibling spinning on its result | R14.4, R14.9 | ITS, MIMD: terminates; SIMT: `may-hang`, livelock reported |
| T19 intra-SG spin lock with `.progress sg` (§14.6.1) | R14.3, R14.7 | ITS, MIMD, DualFlow splitting on: counter = 32; SIMT, DualFlow splitting off: refused (E603) |
| T20 producer and consumer in different SGs of one WG, through a flag, under every scheduling policy | R14.1 row 2 | terminates |
| T21 a spin nobody releases | R14.9 | never completes, every column; a report, if given, names the polling line |
| `.model its, mimd, dualflow` under DualFlow with splitting off | R14.7, R14.8 | refused (E603) |
| T25 DualFlow spin lock with scalar contexts exhausted | R14.10 | livelock reported, or a warning that a lane waits for a context (with path rotation: terminates) |

## 14.10 References

1. ISO/IEC 14882 working draft, [intro.progress]. https://eel.is/c++draft/intro.progress (verified).
2. T. Sorensen, A. F. Donaldson, M. Batty, G. Gopalakrishnan, Z. Rakamarić, "Portable Inter-workgroup Barrier Synchronisation for GPUs", OOPSLA 2016, pp. 39-58. doi:10.1145/2983990.2984032 (Crossref).
3. T. Sorensen, H. Evrard, A. F. Donaldson, "GPU Schedulers: How Fair Is Fair Enough?", CONCUR 2018, LIPIcs 118, 23:1-23:17. doi:10.4230/LIPIcs.CONCUR.2018.23 (DataCite; fetched).
4. T. Sorensen, L. F. Salvador, H. Raval, H. Evrard, J. Wickerson, M. Martonosi, A. F. Donaldson, "Specifying and Testing GPU Workgroup Progress Models", *Proc. ACM Program. Lang.* 5(OOPSLA), 2021. doi:10.1145/3485508 (Crossref).
5. A. ElTantawy, T. M. Aamodt, "MIMD Synchronization on SIMT Architectures", MICRO 2016, pp. 1-14. doi:10.1109/MICRO.2016.7783714 (Crossref).
6. NVIDIA, *CUDA Programming Guide* v13.5, §5.9 (forward progress), §5.9.2 (cooperative grids). https://docs.nvidia.com/cuda/cuda-programming-guide/ (fetched).
7. NVIDIA, "NVIDIA Tesla V100 GPU Architecture", whitepaper WP-08608-001_v1.1, 2017 (independent thread scheduling). https://images.nvidia.com/content/volta-architecture/pdf/volta-architecture-whitepaper.pdf (fetched).
8. Khronos Group, *The OpenCL API Specification* v3.0, glossary and `CL_DEVICE_SUB_GROUP_INDEPENDENT_FORWARD_PROGRESS`. https://registry.khronos.org/OpenCL/specs/3.0-unified/html/OpenCL_API.html (verified).
