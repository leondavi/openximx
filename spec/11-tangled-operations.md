# 11. Tangled operations

A **tangled instruction** is one whose result depends on other threads executing it: it communicates between threads. This chapter defines which threads execute an execution of a tangled instruction together (its **dynamic instance**), which of them contribute (its **participants**), when it completes, and what it returns. These rules are the core of the three-mode contract: the results of tangled instructions are identical in SIMT, ITS and MIMD, also in divergent control flow (R11.4).

Rules are the clauses C0-C7 (§11.2-§11.6), each with an R-number and an anchor `{#tangled-…}` listed in `spec/anchors.txt`. The conformance tests of `conformance/collectives/` cite them.

## 11.1 Terms

The vocabulary follows SPIR-V 1.6 §2.2 (Khronos 2024), in OpenXIMX's words:

- **Thread** (SPIR-V: invocation): one execution of the kernel with its own registers and predicates.
- **Dynamic instance**: one execution of a static instruction by a set of threads that execute it together (§11.2). The threads of one dynamic instance of a tangled instruction form a **tangle**.
- **Live thread**: a thread that has not executed `exit`.
- **Converged**: the live threads of an SG are converged at an instruction if one dynamic instance holds all of them. Converged execution is not required for any result in OpenXIMX (§11.8).

OpenXIMX's tangled instructions:

| Scope | Instructions | Rules |
|---|---|---|
| SG | `sgshuffle`, `sgvote`, `sgreduce`, `sgscan`, `tmac` | this chapter |
| WG | `wgreduce`, `wgscan`, `wgbcast` | §11.9 and chapter 12 |
| WG | `barrier.wait`, `barrier.arrive` | chapter 12 |
| grid | `grid.sync` | chapter 12 |
| program | `chan.*` | chapter 12 §12.8 |

In this chapter "collective" means an SG tangled instruction.

## 11.2 Dynamic instances (clause C1)

**R11.1** {#tangled-C1} *Defined, identical in every column.* Two live threads of one logical SG execute the **same dynamic instance** of a static SG tangled instruction if and only if they reach it with equal iteration counts (chapter 10, R10.7) of every loop that encloses it (R10.6). An instruction outside every loop has one dynamic instance per SG. The branches a thread took to get there do not matter.

A thread executing an instruction many times (a loop) executes a new dynamic instance each time.

**R11.1a** {#tangled-once} *Defined, identical in every column.* A dynamic instance executes once, for all its threads together: an implementation MUST NOT execute it in parts, a first time for some of its threads and again for others with the same iteration counts.

Note (informative): the rule is not new. It is in substance the *maximal converged-with* relation of LLVM's *Convergence And Uniformity*, under which two threads converge at an instruction if, for every cycle around it, they executed the cycle's header equally often. The two differ only in loops with several entries (§10.4), where the result also depends on which way round a branch is written (R10.6). For structured control flow it matched, in tests on random programs, what SPIR-V's extension `SPV_KHR_maximal_reconvergence` asks for, except for a collective in the body of a `break` or `return` inside a loop (derivation 3) and in `switch` cases that fall through, which that extension leaves to the implementation. The IPDOM reconvergence stack does not compute R11.1 for every kernel; chapter 10 §10.6 shows where it fails and describes a stack that always does.

## 11.3 Participants (clause C0)

**R11.2** {#tangled-C0} *Defined.* The **participants** of a dynamic instance are its threads whose guard is true (an unguarded instruction: all its threads). A guard-false thread belongs to the instance, executes the instruction and receives nothing: its destination is unchanged. Only participants contribute values.

Threads of the SG that are not in the instance, because they are on another path, in another iteration, or have exited, are neither participants nor members.

## 11.4 Completion and progress (clause C6)

**R11.3** {#tangled-C6} *Defined.* A dynamic instance *I* of the instruction at *q* **completes** when every live thread of the SG has arrived at it or cannot join it. A thread at *p* **can join** *I* when, over the loops that enclose both *p* and *q*, outermost first,

1. its iteration counts are lexicographically less than those of *I* (at the outermost loop where the two differ, the thread's count is the lower one), or
2. its iteration counts are equal to those of *I* and *q* is reachable from *p* in the same iteration (R10.7a).

Here *p* is the instruction the thread executes next, or at which it waits. Whether a thread can join is a property of the CFG and the counts, not of what the thread will do: an instance also waits for a thread that will never come, until that thread has passed the last point from which it could, or has exited. Waiting at a sync point does not change it: a thread that waits at a barrier, a WG collective or `grid.sync` and can join *I* keeps *I* waiting. A thread in a later iteration never delays an instance.

A thread that arrives at an instance waits there until the instance completes, then receives its result. If every live thread of the WG waits and no instance and no barrier phase can complete, the launch is a deadlock (B-8), which every implementation has to report (R12.13).

**R11.3a** {#tangled-no-hold} *Defined.* An implementation that holds threads at a reconvergence point (R10.5) MUST let them go on when an instance or a barrier phase cannot complete without them, whatever the threads that they are held for do, or behave as if it did.

Chapter 14 (R14.4) states what this means for forward progress.

Note (informative): SG tangled instructions alone never deadlock. Order the instances at which threads wait by their counts and their place in the WTO; no waiting thread can join the first one. A deadlock needs a barrier (or another WG sync point) as well, as in

```ximx
      cmp.ge.u32 p0, %lane, 4
      @p0 bra SUM
      barrier.wait              // lanes 0-3
SUM:  sgreduce.add.u32 r3, 1
```

No loop encloses `SUM`, so the reduction has one instance per SG. Lanes 4-31 wait there for lanes 0-3, which can still join it, and lanes 0-3 wait at the barrier for lanes 4-31: a deadlock. A machine that lets the kernel end has either executed the instance twice, for 28 lanes and then for 4, or completed the barrier without lanes 4-31. The same happens in a loop when some lanes wait at a collective one iteration ahead of lanes that wait at a barrier.

## 11.5 Results (clauses C2-C5)

**R11.4** {#tangled-C2} *Defined, identical in every column.* The result of a dynamic instance, for every participant, MUST depend only on the instance's participants, their operand values and the instruction; never on the column, the configuration, the order in which paths run, or timing. The results are those of R11.5-R11.8.

The pseudocode uses the notation of chapter 0 §0.6. `I` is the dynamic instance, `P = participants(I)` its participants as a set of lanes, and `a[l]` operand S0 read by lane `l` (likewise `b`, `w`). Every participant `l` evaluates its sources before any destination of the instance is written.

**R11.5** {#tangled-C3} `sgshuffle.MODE.b32 d, a, b[, w]`:

```text
for each l in P:
    seg  = segment_width(w[l])          # 0, absent, or ≥ %sgsize: the whole SG;
                                        # otherwise rounded down to a power of two
    base = l & ~(seg - 1)
    src  = case MODE of
             idx:  base + (b[l] mod seg)
             up:   l - b[l]
             down: l + b[l]
             xor:  l ^ b[l]
    d[l] = (src in [base, base + seg) and src in P) ? a[src] : a[l]
```

The lane operand `b[l]` is read as an unsigned 32-bit integer and the arithmetic above is exact (so `up` with `b[l] > l` gives a negative `src`, which is outside the segment). For `idx` the source is always inside the segment (`b mod seg`). This is the source-lane computation of PTX `shfl` (`up`, `down`, `bfly`, `idx` with the segment as its clamp), restated so that it stands alone. A source outside the caller's segment, outside the SG, or not a participant of the same instance gives the caller its own value `a[l]`. A literal segment width that is not a power of two from 1 to 64 is erroneous at assembly (V-11, E206); a width from a register is rounded down to a power of two, and 0 means the whole SG. Unlike PTX `shfl.sync`, whose result is undefined for a source outside the member mask, every case is defined.

**R11.6** {#tangled-C4} `sgvote`:

```text
any:     for each l in P:  d[l] = OR  over k in P of q[k]
all:     for each l in P:  d[l] = AND over k in P of q[k]
ballot:  m = Σ over k in P with q[k] of 2^k             # bit k = lane k
         for each l in P:  d[l] = m                      # b32: one register; b64: two, low word first
```

where `q[k]` is the (possibly negated) predicate operand. `sgvote.ballot.b32` is valid only when `%sgsize` ≤ 32; a launch with a `.b32` ballot and `%sgsize` > 32 is *erroneous* (E604, at launch). `sgvote.ballot.b64` is valid at every `%sgsize`; bits at and above `%sgsize` are 0.

**R11.7** {#tangled-C5} `sgreduce.OP.T d, a` and `sgscan[.incl|.excl].OP.T d, a`, with OP one of `add`, `min`, `max`:

```text
reduce:  r = fold(OP, [a[k] for k in P in ascending order])
         for each l in P:  d[l] = r
scan:    for each l in P:
             S = [a[k] for k in P in ascending order, k ≤ l]        # inclusive (the default)
             S = [a[k] for k in P in ascending order, k <  l]       # .excl
             d[l] = fold(OP, S)                                     # empty S: identity(OP, T)
```

`fold` combines from left to right, applying OP to an accumulator and the next element, so `.f32` addition is sequential in ascending lane order, with one rounding per step (R5.6). `min` and `max` on `f32` follow R5.6 item 5. The identity of `add` is 0 (+0.0 for `f32`); of `min`, the largest value of T (+∞ for `f32`); of `max`, the smallest (−∞ for `f32`). Because the order is fixed, an `.f32` result is the same in every column; a different `%sgsize` MAY change it.

**R11.8** {#tangled-tmac} `tmac` computes `D = A × B + C` over the whole SG with the fragment layout of appendix B. Every live thread of the SG MUST be a participant of one instance: a `tmac` executed by an instance that does not hold every live thread of the SG, or by a guard-false thread, is *erroneous* (detected at run time). Under MIMD (and SISD), `tmac` is the one listed mode exception of OpenXIMX 0.1: launching a kernel that contains it is *erroneous* (E603, chapter 2 R2.7).

**R11.9** {#tangled-no-order} SG tangled instructions carry no memory ordering (chapter 13): they exchange register values only.

## 11.6 Outcome classes (clause C7)

**R11.10** {#tangled-C7} *Defined.* No result of an SG tangled instruction is undefined or column-defined. The only non-defined cases are *erroneous* and stop the launch: a `.b32` ballot at `%sgsize` > 32 (E604), `tmac` under MIMD or SISD (E603), `tmac` without the whole SG (R11.8), and a literal segment width that is not a power of two (E206, at assembly). Appendix A lists them.

## 11.7 Worked derivations

Each kernel below is in `examples/spec/` with its expected output. The derivations use only chapter 10 and this chapter. Launch for all: one WG of 32 threads, `%sgsize` = 32, so `%lane` = `%lid.x`.

### Derivation 1: a collective under an `if` in a loop (`11-loop-if-instance.ximx`)

```ximx
 0      ld.arg.u32 r0, [0]
 1      mov.u32 r1, %lane
 2      mov.u32 r2, 0               // loop counter
 3      mov.u32 r9, 0
 4      cmp.lt.u32 p1, r1, 4
 5      sel.u32 r6, 1, 0, p1        // r6 = 1 for lanes 0-3, else 0
 6  LOOP: add.u32 r8, r6, r2
 7      cmp.eq.u32 p0, r8, 0
 8      @p0 bra SKIP
 9      sgreduce.add.u32 r5, r1
10      mul.u32 r9, r9, 1000
11      add.u32 r9, r9, r5
12  SKIP: add.u32 r2, r2, 1
13      cmp.lt.u32 p3, r2, 2
14      @p3 bra LOOP
15      ... store r9 to out[%lid.x]
```

1. **CFG and reconvergence (chapter 10).** The branch at pc 8 has successors 9 and 12; pc 12 post-dominates it and nothing between does, so its reconvergence point is pc 12. The back edge at pc 14 has successors 15 and 6; its reconvergence point is pc 15.
2. **Loops (R10.6, R10.7).** The WTO has one component {6, …, 14} with head pc 6. It encloses the `sgreduce` at pc 9. Every thread enters it at pc 6 with iteration count 0, and the count becomes 1 when it takes the edge 14 → 6.
3. **Iteration 0.** `r8 = r6 + 0`, so lanes 0-3 have `p0` false and fall through to pc 9; lanes 4-31 have `p0` true and take the branch to pc 12. At pc 9, lanes 0-3 have count 0. From pc 12, lanes 4-31 reach pc 9 only through the feedback edge 14 → 6, so by R11.3 they cannot join this instance: they have count 1 when they next reach pc 9. The instance I0 completes with members and participants {0, 1, 2, 3}, and R11.7 gives `r5 = 0 + 1 + 2 + 3 = 6`. So `r9 = 0·1000 + 6 = 6` in lanes 0-3.
4. **Iteration 1.** `r8 = r6 + 1 ≥ 1` in every lane, so all 32 lanes fall through to pc 9 with count 1. They form instance I1, `r5 = 0 + 1 + … + 31 = 496`.
5. **Result.** Lanes 0-3: `r9 = 6·1000 + 496 = 6496`. Lanes 4-31: `r9 = 0·1000 + 496 = 496`. Output `[6496 × 4, 496 × 28]`, in every column.

Figure F7 (`figures/f7-instances.svg`) draws the two instances. Merging lanes 4-31 in iteration 1 with lanes 0-3 in iteration 0, which both stand at pc 9, would give `496006` in lanes 0-3 and violates R11.1.

### Derivation 2: one collective reached from both arms (`11-merge-arms.ximx`)

```ximx
 0      ld.arg.u32 r0, [0]
 1      mov.u32 r1, %lane
 2      mov.u32 r3, 0
 3      and.u32 r2, r1, 1
 4      cmp.eq.u32 p0, r2, 1
 5      @p0 bra B                   // odd lanes take it
 6      cmp.lt.u32 p1, r1, 8
 7      @p1 bra X
 8      bra JOIN
 9  B:  cmp.lt.u32 p2, r1, 16
10      @p2 bra X
11      bra JOIN
12  X:  sgreduce.add.u32 r3, 1
13  JOIN: ... store r3 to out[%lid.x]
```

1. **Reconvergence.** pc 5 has successors 6 and 9. Every path from either reaches pc 13, while pc 12 can be avoided (6-7-8-13 and 9-10-11-13), so the reconvergence point of pc 5 is pc 13, behind the collective. By R11.1 this does not matter.
2. **Who reaches pc 12.** Even lanes below 8 (0, 2, 4, 6) fall through at pc 5 and take pc 7. Odd lanes below 16 (1, 3, …, 15) take pc 5 and pc 10. No loop encloses pc 12.
3. **One instance (R11.1).** No loop encloses pc 12, so the twelve lanes execute one instance, {0, 1, 2, …, 7, 9, 11, 13, 15}, although they come over different sides of pc 5. By R11.3 it completes when no other live lane can reach pc 12: the even lanes from 8 and the odd lanes from 16 leave its reach when they get to pc 8 and pc 11.
4. **Results (R11.7).** `sgreduce.add` of the literal 1 counts participants: 12. Every other lane keeps `r3 = 0`.
5. **Output** `[12 × 8, 0, 12, 0, 12, 0, 12, 0, 12, 0 × 16]`, in every column. A machine that keeps the two sides of pc 5 apart until pc 13, as an IPDOM stack does, gives 4 and 8 instead, which violates R11.1. In the source this is `if (odd ? lane < 16 : lane < 8) C;` with the condition compiled to branches: the lanes for which it holds execute `C` together.

### Derivation 3: a collective in the body of a `break` (`11-break-body.ximx`)

```ximx
 0      ld.arg.u32 r0, [0]
 1      mov.u32 r1, %lane
 2      add.u32 r6, r1, 1
 3      mov.u32 r2, 0               // loop counter
 4      mov.u32 r3, 0
 5  LOOP: add.u32 r2, r2, 1
 6      cmp.eq.u32 p1, r2, r6
 7      @p1 bra FOUND               // lane l leaves here in iteration l
 8      cmp.lt.u32 p2, r2, 4
 9      @p2 bra LOOP
10      bra DONE
11  FOUND: sgreduce.add.u32 r3, 1
12  DONE: ... store r3 to out[%lid.x]
```

In a structured language this kernel can come from two programs:

```text
while (1) { i++; if (i == lane + 1) { C; break; }  if (i >= 4) break; }                          // P1
while (1) { i++; if (i == lane + 1) { found = 1; break; }  if (i >= 4) break; }  if (found) C;    // P2, jumps threaded
```

P1 has `C` inside the loop, so its reader expects lanes that leave in different iterations to execute it apart. P2 has it after the loop, where they are expected to execute it together. The CFG is the same, so no rule that looks only at the CFG can satisfy both. R11.1 follows the CFG: pc 11 has no path back to pc 5, so no loop encloses it.

1. **Loops.** The WTO has one component {5, …, 9} with head pc 5.
2. **Instances.** Lanes 0-3 leave to pc 11 in iterations 0 to 3; lanes 4-31 never do. No loop encloses pc 11, so lanes 0-3 execute one instance, whatever iteration they left in.
3. **Output** `[4 × 4, 0 × 28]`, in every column.

**Keeping a break body in its iteration.** A front end that translates P1 can give the body a path back to the loop's head that no thread ever takes. It sets a predicate that is always false before the loop, and ends the body with a guarded branch to the head:

```ximx
      cmp.ne.u32 p6, r3, r3       // always false
      ...
FOUND: sgreduce.add.u32 r3, 1
      @p6 bra LOOP                // never taken: FOUND belongs to the loop
DONE: ...
```

By R10.6 the loop now also encloses the body and the new branch, so lanes that leave in different iterations execute different instances: each of the lanes 0-3 gets 1 (`11-break-body-in-loop.ximx`). The same holds for a body that ends in `return`. In nested loops the branch goes to the head of the innermost loop that the body belongs to in the source; when that inner loop itself has no path back to the outer head, as when all of its exits leave the outer loop too, it needs a branch of its own to the outer head.

**A barrier in such a body** needs the branch for another reason. Let some lanes leave a loop by `barrier.arrive` and `exit` while the others wait in the loop:

```ximx
LOOP: ...
      @!p0 bra STAY
      barrier.arrive 0
      @p7 bra LOOP                // never taken
      exit
STAY: barrier.wait 0
      ...
      bra LOOP
```

Without the marked branch no loop encloses the arrival at `barrier.arrive`, and it can be reached from `barrier.wait` by the next round of the loop, so the two arrivals of one phase are not uniform (chapter 12, B-4c) and the results are undefined. With it the loop encloses both, the lanes arrive with equal iteration counts, and neither instruction can be reached from the other in the same iteration: the arrivals are uniform, and by B-4a there is one phase in each round.

This costs a predicate register and one issued instruction for each thread group that passes the body, and it changes the reconvergence points of the branches around it, so timing. Its limit is that the meaning lies in an edge that no thread takes. An OpenXIMX tool has to keep such an edge (R10.6a), but an optimizer that does not know the rule, for example a pass that runs before the kernel is written out as OpenXIMX, may delete the branch as dead code when it can see that the predicate is false. A later version of OpenXIMX may add an encoding that states the membership directly; version 1.0 has none.

Note (informative): LLVM describes the same ambiguity (*Convergent Operation Semantics*, "Extended Cycles: Divergent Exit from a Loop") and resolves it with convergence control tokens; SPIR-V resolves it with the structured loop declaration, by which "the instructions in a break block will execute as if they were still diverged according to the loop iteration" (`SPV_KHR_maximal_reconvergence`).

### Two more cases, briefly

- **`11-coll-layout.ximx`.** No loop encloses the `sgreduce` at `AFTER`, so all 32 lanes form one instance: `496` in every lane. That AFTER is placed before the loop in the file makes no difference: when every loop has one entry, neither the layout nor the polarity of the branches matters to R11.1 (R10.6).
- **`11-its-layout.ximx`.** Lane *l* runs the loop `100·l` times, then branches to `DONE`. No loop encloses `DONE`: one instance of 32 lanes, `sgreduce.add 1` = `32` in every lane, however long the other lanes spin or whether ITS yields.

## 11.8 Portability note

Converged control flow is not required for correctness in OpenXIMX: R11.1-R11.7 define every result. Lint X301 marks a collective in divergent control flow as a portability note for other ISAs and languages (SPIR-V, OpenCL and CUDA require uniform control flow, or an explicit member mask, for their sub-group functions).

## 11.9 WG tangled instructions

**R11.11** {#tangled-wg} *Defined.* Which threads reach and contribute to a WG collective (`wgreduce`, `wgscan`, `wgbcast`) is stated by chapter 12, R12.6 and R12.7: every live thread of the WG at one static instruction (erroneous otherwise), and the contributing set is the threads that executed it with a true guard. `wgreduce` and `wgscan` combine in two levels, with the fold and identities of R11.7: first the contributions of each logical SG in ascending lane order, giving one partial per SG, then the partials in ascending SG order. A scan's result for thread *t* is the fold of the partials of the SGs before *t*'s SG followed by *t*'s in-SG prefix (inclusive or exclusive). For `u32` and `s32` this equals one fold in linear thread order; for `f32` the two-level order is normative, so results are reproducible in every column. `wgbcast d, a, id` gives every contributor the `a` of the contributing thread whose linear id is `id`. WG collectives order memory like a bare `barrier.wait` (chapter 12, R12.9).

## 11.10 References

- Khronos Group, *SPIR-V Specification* 1.6, §2.2 Terms. https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html.
- Khronos Group, *SPV_KHR_maximal_reconvergence*. https://github.khronos.org/SPIRV-Registry/extensions/KHR/SPV_KHR_maximal_reconvergence.html.
- LLVM Project, *Convergent Operation Semantics*. https://llvm.org/docs/ConvergentOperations.html.
- LLVM Project, *Convergence And Uniformity* (maximal converged-with). https://llvm.org/docs/ConvergenceAndUniformity.html.
- NVIDIA, *Parallel Thread Execution ISA* 9.5, `shfl.sync` (comparison only).

Full entries: [references.md](references.md).
