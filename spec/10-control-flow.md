# 10. Control flow and reconvergence

This chapter defines the control-flow graph of a kernel, the reconvergence point of each conditional branch, and the loop structure that chapter 11 uses to define dynamic instances. Everything here is computed from the kernel alone, before it runs, and is the same in every column. The columns differ only in what they *do* at a reconvergence point (§10.3).

Rules carry anchors `{#cf-…}` listed in `spec/anchors.txt`.

## 10.1 The instruction-level CFG

The CFG has one node per instruction, numbered by its pc (0 to `n − 1`), plus a **virtual exit** node X. A kernel's entry is pc 0.

**R10.1** {#cf-R10.1} The successors of the instruction at pc *i* are:

| Instruction | Successors |
|---|---|
| unguarded `exit` | X |
| guarded `exit` | *i* + 1 only (rule **E2**) {#cf-E2} |
| unguarded `bra L` | L only |
| guarded `bra L`, where L is an unguarded `exit` | *i* + 1 only (rule **E1**) {#cf-E1} |
| any other guarded `bra L` | *i* + 1, then L |
| any other instruction | *i* + 1 |

where *i* + 1 means X when *i* is the last instruction. (The text front end appends an `exit` to a kernel whose last instruction is not an unguarded `exit` or `bra`, chapter 7, so in practice the last instruction never falls through.) The order "fall-through first, then target" is part of the definition: §10.4 uses it.

Rationale (informative): the exit rules keep a thread that leaves early from being treated as a path that must reconverge. Without E1 and E2, the immediate post-dominator of a branch around a guarded `exit` (or around a jump to the final `exit`) is the virtual exit, so in ITS the lanes of the other path would wait at a convergence point they can never share with the exited lanes, and a later barrier would never complete. Rule E1 treats "jump to an unguarded `exit`" exactly like a guarded `exit`, which it is.

## 10.2 Reconvergence point

A **conditional branch** is a guarded `bra`. (A guarded `exit` is not a branch: by E2 it has one successor.)

**R10.2** {#cf-R10.2} The **reconvergence point** of a conditional branch at pc *b* is its immediate post-dominator in the CFG of R10.1: the post-dominator of *b*, other than *b*, that every other post-dominator of *b* post-dominates. If that node is X, the branch has no reconvergence point (written *none*). If *b* has no path to X in that CFG (so no immediate post-dominator exists), R10.2a gives its reconvergence point.

A node *d* post-dominates *v* if every path from *v* to X passes through *d*. Paths that never reach X (infinite loops) do not count. For a branch that E1 leaves with one successor, the reconvergence point is that successor.

**R10.2a** {#cf-R10.2a} *Branches in a loop left only by early exits.* Let G1 be the CFG of R10.1, R the set of its nodes that have a path to X, and G2 the graph G1 plus, for every **exit site** that is not in R, the edge that E1 or E2 removed from it: a guarded `exit` at *i* gets the edge *i* → X, and a guarded `bra L` to an unguarded `exit` at L gets the edge to L. (If no edge is added, G2 is G1.) The reconvergence point of a conditional branch *b* MUST be:

1. if *b* is in R: its immediate post-dominator in G1 (R10.2);
2. otherwise, if *b* has a path to X in G2: its immediate post-dominator in G2;
3. otherwise (a loop with no way out at all): *none*.

In each case a result of X means *none*.

Rationale (informative): E1 and E2 drop exit edges because lanes that exit leave the SG and need not be waited for. When a loop's only ways out are such exits, no node of the loop reaches X, post-dominance is vacuous, and without R10.2a every branch in the loop would have no reconvergence point: the two sides of a data-divergent `if` in the loop would stay apart until their lanes exited. G2 is plain IPDOM (Fung et al. 2007) exactly where the exit rules leave no post-dominator, so those branches rejoin every iteration. A branch in R keeps its G1 answer, including one outside such a loop that leads into it: its lanes leave by exiting. simpipe's `gpu::asm` computes the same rule.

Example: in

```ximx
 0      mov r1, %lane
 1      mov r2, 0
 2  L:  cmp.ge.u32 p0, r2, 4
 3      @p0 exit
 4      and r3, r1, 1
 5      cmp.eq.u32 p1, r3, 0
 6      @p1 bra A
 7      add r4, r4, 1
 8      bra J
 9  A:  add r4, r4, 2
10  J:  add r2, r2, 1
11      bra L
```

no node reaches X in G1 (by E2, pc 3 has only the edge to pc 4, and the last instruction is an unguarded `bra`). G2 adds 3 → X, and the reconvergence point of pc 6 is J (pc 10). Writing `@p0 bra END` with `END: exit` after pc 11 instead gives the same answer for pc 6; the branch at pc 3 is then itself an exit site outside R, and its reconvergence point in G2 is END. In `0: mov r1, %lane; 1: cmp.lt.u32 p2, r1, 4; 2: @p2 bra LOOP; 3: add r5, r5, 1; 4: exit; LOOP: 5: cmp.ge.u32 p0, r2, 4; 6: @p0 exit; 7: add r2, r2, 1; 8: bra LOOP`, pc 2 reaches X through pc 3 and 4, so it keeps its G1 reconvergence point, pc 3.

**R10.3** {#cf-R10.3} Reconvergence points MUST be computed exactly as R10.1, R10.2 and R10.2a say. They are not encoded in either form of a module (chapter 8, R8.18); every implementation recomputes them, and the crate's normative analysis (`src/analysis/reconv.rs`) and a brute-force oracle in its tests pin the result.

## 10.3 What each column does at a reconvergence point

**R10.4** {#cf-R10.4} *Defined, every column.* Divergence changes no value except through tangled instructions (chapter 11). A thread's registers, predicates and memory effects are those of running its own path alone, in program order.

**R10.5** {#cf-R10.5} *Column-specific execution (timing and progress only).*

- **SIMT.** The paths of a divergent branch run one after another, and paths that meet join (§10.6). Which path runs is *implementation-defined*; R11.1 and R11.3 hold whichever it is.
- **ITS.** Lanes that diverge at a branch wait at its reconvergence point for the lanes they diverged from, subject to the yield rule of chapter 14, which may let a lane pass without the others. Reconvergence is attempted, not guaranteed.
- **MIMD.** The reconvergence point has no execution effect.

The reconvergence point says where an implementation waits for lanes, never which lanes execute a tangled instruction together: that follows from the loops of §10.4 alone (chapter 11, R11.1). An implementation MAY issue threads that stand at one pc together although their iteration counts differ, except that a tangled instruction executes once for each dynamic instance.

Note (informative): simpipe's SIMT runs the taken path first. Its `gpu::asm::compute_reconvergence` implements R10.1-R10.2; a differential test compares it with the crate's analysis on every corpus kernel.

## 10.4 Loops and iteration counts

Chapter 11 needs, for each instruction, the loops that enclose it and, for each thread, how many times it has gone round each of them. Both come from Bourdoncle's weak topological order (WTO), which is defined for every CFG, reducible or not (Bourdoncle 1993).

**R10.6** {#cf-R10.6} The **loop nesting forest** of a kernel is the hierarchy of components of the WTO of its CFG, computed by Bourdoncle's recursive algorithm from pc 0, visiting the successors of each node in the order of R10.1 (fall-through first, then target). Each component is a **loop**; its first node in the WTO is its **head**. A loop **encloses** every instruction in its component. An edge from a node of a loop to that loop's head is a **feedback edge**; for every other edge *u* → *v*, *u* precedes *v* in the WTO.

**R10.6a** {#cf-R10.6a} The forest is that of the CFG as the module gives it: an edge counts whether or not a thread ever takes it. A tool that rewrites a kernel MUST NOT add or remove an edge if that changes which threads share a dynamic instance (R11.1) or whether arrivals at a sync point are uniform (B-4c). (§11.7, derivation 3, uses an edge that is never taken.)

When every loop of a kernel has one entry, its loops and heads do not depend on the order in which successors are visited. A loop with several entries has no such natural head: the order of R10.1 decides, so inverting a branch, with the program otherwise the same, can change the head and with it the iteration counts and the results of collectives.

**R10.7** {#cf-R10.7} A thread's **iteration count** of a loop is 0 when the thread enters the loop from outside it (at any node), and increases by one each time the thread takes a feedback edge to the loop's head. When the thread leaves the loop the count is discarded; a later entry starts again at 0.

**R10.7a** {#cf-R10.7a} An instruction *q* is **reachable in the same iteration** from an instruction *p* if *p* = *q*, or the CFG of R10.1 has a path from *p* to *q* that takes no feedback edge to the head of a loop that encloses both. (The path may take feedback edges of loops that enclose only one of them, or neither.) Of two different instructions at most one is reachable from the other in the same iteration, because every edge that the path may take at the innermost level common to both leads forward in the WTO.

For a reducible loop (one entry, the head) these are the ordinary loop and back-edge notions: the count is the number of completed iterations. For an irreducible loop the head is the entry the depth-first walk meets first, and threads that enter at another node also start at count 0.

Note (informative): R10.7 is LLVM's convergence "imaginary counter" (`llvm.experimental.convergence.loop`: "an imaginary counter is incremented" each time the loop's heart runs), applied to the WTO head. For a loop with one entry it agrees with LLVM's *Convergence And Uniformity*, which compares how often two threads have executed the loop's header since they entered it. For a loop with several entries the two differ, because R10.7 counts feedback edges and LLVM counts executions of the header. Take worked CFG 7 below, whose head is A, and two threads, one that enters at A and one that enters at B. By R10.7 both are in iteration 0 when they first reach B, and they are not in the same iteration when each first reaches A (0 and 1). By LLVM's rule it is the reverse: they converge at A, which neither has executed before, and not at B, where only one of them has. SPIR-V avoids the question by requiring structured control flow for shaders; OpenXIMX defines it for every CFG so that irreducible kernels from other front ends have defined collective results.

## 10.5 Worked CFGs

The eight worked CFGs are the `static` conformance tests `conformance/control/cfg_*`, copied unchanged into `examples/spec/10-cfg*.ximx`. Figure F5 (`figures/f5-cfgs.svg`, generated by `figures/f5-cfgs.py` from those files) draws them. pcs count instructions from 0, including the implicit final `exit` of R7.2 where a kernel has none. The table gives the reconvergence point with the exit rules (normative) and, for comparison, plain IPDOM without them (informative).

| # | Kernel | Shape | Branch | Reconvergence point (R10.2) | Plain IPDOM |
|---|---|---|---|---|---|
| 1 | `cfg_if_else` | if/else | pc 3 | pc 7 (JOIN) | pc 7 |
| 2 | `cfg_loop_break` | loop with a divergent break and a divergent latch | pc 5 (break) | pc 8 (DONE) | pc 8 |
| | | | pc 7 (latch) | pc 8 | pc 8 |
| 3 | `cfg_early_return` | early return that does work before its `exit` | pc 5 | none (E1 does not apply: the target is not an `exit`) | none |
| 4 | `cfg_guarded_exit` | guarded `exit` on one arm | pc 4 | pc 9 (JOIN), by E2 | none |
| 5 | `cfg_nested_loops` | nested loops, lane-dependent inner trip count | pc 8 (inner latch) | pc 9 | pc 9 |
| | | | pc 11 (outer latch) | pc 12 | pc 12 |
| 6 | `cfg_switch` | four-way switch as a compare chain | pc 4, pc 6, pc 8 | pc 16 (END) | pc 16 |
| 7 | `cfg_irreducible` | irreducible loop with two entries | pc 5, pc 8, pc 11 | pc 12 (OUT) | pc 12 |
| 8 | `cfg_branch_to_final_exit` | branch to the final `exit` inside an if/else | pc 6 | pc 11 (JOIN) | pc 12 (END) |
| | | | pc 9 | pc 10, by E1 | pc 12 |

**Worked CFG 4 in detail** (`10-cfg4-guarded-exit.ximx`):

```ximx
 0      ld.arg r0, [0]
 1      mov r1, %lane
 2      cmp.lt.u32 p0, r1, 16
 3      cmp.eq.u32 p1, r1, 20
 4      @p0 bra THEN
 5      @p1 exit
 6      add r2, r1, 1
 7      bra JOIN
 8  THEN: add r2, r1, 2
 9  JOIN: shl r3, r1, 2
10      add r3, r3, r0
11      st.global.u32 [r3], r2
12      exit                        // implicit (R7.2)
```

By E2, pc 5 has the single successor 6. Every path from pc 4 then reaches pc 9: through 5-6-7 or through 8. So pc 9 post-dominates pc 4, and nothing between them does; the reconvergence point is pc 9. Without E2, pc 5 also has the edge to X, the path 4-5-X avoids pc 9, and the immediate post-dominator of pc 4 is X: lanes 0-15 would never reconverge with lanes 16-31 before the store.

**Worked CFG 3** shows where E1 stops. The target of `@p0 bra RET` (pc 5) is a store, not an `exit`, so the branch keeps both edges; both paths end in their own `exit`, no node other than X post-dominates pc 5, and the branch has no reconvergence point. The paths reconverge only by exiting.

**Worked CFG 7 in detail** (`10-cfg7-irreducible.ximx`). The loop {6, …, 11} has two entries: A (pc 6, by the fall-through of pc 5) and B (pc 9, by its target). The depth-first walk from pc 0 visits the fall-through of pc 5 first, so it meets pc 6 first: A is the head (R10.6). A lane that enters at B has iteration count 0 at B and count 1 when it next reaches A through the edge 11 → 6; a lane that enters at A has count 0 at A and at B, and count 1 at its next A. Every branch reconverges at OUT (pc 12), the only way out of the loop.

**Worked CFG 8** shows E1 inside an if/else. `@p1 bra END` (pc 9) targets the unguarded `exit` at pc 12, so it keeps only its fall-through edge and its reconvergence point is pc 10. The enclosing branch at pc 6 therefore still reconverges at JOIN (pc 11); without E1 the path 6-9-12 would make END (pc 12) the reconvergence point of pc 6, and lanes 16-31 would wait past the store.

**R10.8** {#cf-implicit-exit} *Defined.* The implicit final `exit` that the text front end appends (chapter 7, R7.2) is an instruction of the CFG like any other: a label written after the last written instruction names it, and a guarded `bra` to that label falls under E1. (A label after a final unguarded `exit` or `bra` names no instruction; chapter 7, R7.2.)

## 10.6 SIMT reconvergence stacks (informative)

**The IPDOM stack.** A SIMT implementation can realise R10.5 with a per-SG stack of entries (next pc, reconvergence pc, active mask), the IPDOM stack of Fung et al. (2007):

1. A non-divergent instruction advances the top entry's pc.
2. At a conditional branch whose guard differs between active lanes, the top entry's pc becomes the reconvergence point, and one entry per path is pushed, each with the reconvergence point as its reconvergence pc and the lanes that took that path as its mask. (With reconvergence point *none*, the paths are pushed with no reconvergence pc.)
3. When the top entry's pc equals its reconvergence pc, it is popped.
4. A lane that executes `exit` is removed from every entry's mask.

Figure F6 (`figures/f6-simt-stack.svg`) shows the stack over worked CFG 1 and the back edge of worked CFG 2.

This stack does **not** compute the dynamic instances of chapter 11 for every kernel, not even for every reducible one. In the loop

```ximx
HEAD: add.u32 r2, r2, 1
      ...                       // p1 = first iteration and lane < 4
      @p1 bra HEAD              // "continue"
      sgreduce.add.u32 r3, 1    // the reconvergence point of the branch above
```

lanes 0-3 go round and reach the collective in iteration 1, where the stack joins them with lanes 4-31, which wait there in iteration 0. By R11.1 these are two instances. In the other direction, the stack keeps lanes apart that chapter 11 puts in one instance: those that reach one instruction over both paths of a branch before its reconvergence point (§11.7, derivation 2), for example after a `break` in an `if`.

An implementation may use this stack, or any other schedule, wherever it gives the instances of R11.1 and the completion of R11.3; the specification prescribes only those.

**The ordered stack.** A machine that gives the instances of chapter 11 for every CFG runs paths in the order of the WTO. Number the instructions in WTO order, and give each loop one more number, `next(L)`, after its last instruction. These numbers are *slots*. A feedback edge to the head of L leads to the slot `next(L)`, every other edge to the slot of its target.

```text
pend = { slot(pc 0): all lanes }              # slot → mask
while pend is not empty:
    k, m = remove the lowest occupied slot
    if k = next(L):  pend[slot(head(L))] = m;  continue        # the next iteration starts
    execute the instruction of slot k for the lanes m           # a tangled one: m is its instance
    for each lane l of m that has not exited:
        k' = the slot of the edge that l takes;  pend[k'] = pend[k'] ∪ {l}
```

Why this is right: no edge other than a feedback edge leads to a lower slot, and lanes that took a feedback edge wait in `next(L)` until the body of L is empty. So all lanes in the slots of a loop are in one iteration of it, and when a slot is the lowest one, no other lane can still reach it in that iteration. The machine needs no counters, and it does not use that a loop has one entry. Barriers, and leaving the lowest slot early to give another path progress, need the rules of chapters 11, 12 and 14 on top: `next(L)` may start only when no lane in a lower slot is in L or can still enter it, and a collective waits for every lane that can join it (R11.3).

Running paths by a static priority of their blocks is the idea of thread frontiers (Diamos et al. 2011); a priority alone, without the `next(L)` slots, does not keep the iterations of a loop apart.

## 10.7 References

- F. Bourdoncle, "Efficient chaotic iteration strategies with widenings", *Formal Methods in Programming and Their Applications*, LNCS 735, Springer, 1993. doi:10.1007/BFb0039704.
- S. K. Kim, A. J. Venet, A. V. Thakur, "Memory-Efficient Fixpoint Computation", arXiv:2009.05865, 2020: restates the definition of the WTO (Definition 2). https://arxiv.org/abs/2009.05865.
- G. Diamos, B. Ashbaugh, S. Maiyuran, A. Kerr, H. Wu, S. Yalamanchili, "SIMD Re-Convergence At Thread Frontiers", MICRO 2011. https://casl.gatech.edu/publications/simd-re-convergence-at-thread-frontiers.
- W. W. L. Fung, I. Sham, G. Yuan, T. M. Aamodt, "Dynamic Warp Formation and Scheduling for Efficient GPU Control Flow", MICRO 2007, pp. 407-420. doi:10.1109/MICRO.2007.30.
- LLVM Project, *Convergent Operation Semantics*. https://llvm.org/docs/ConvergentOperations.html; *Convergence And Uniformity*. https://llvm.org/docs/ConvergenceAndUniformity.html.
- Khronos Group, *SPIR-V Specification* 1.6, §2.2 (dynamic instance), §2.11 (structured control flow). https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html.

Full entries: [references.md](references.md).
