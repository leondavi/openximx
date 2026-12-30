<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<!-- SPDX-FileCopyrightText: David Leon -->

# Static analyses and the portability notes

The crate's module `openximx::analysis` holds every static analysis that the
specification makes normative or that the toolchain and simpipe's engine need:
the control-flow graph, reconvergence points, loops, divergence, spin loops and
liveness. `openximx::lint::portability` turns their results into the X301-X305
notes, and `openximx::analysis::Report` writes them as the `analyze-1` JSON
report. This page is the reference for all three. The design is in DESIGN.md
§3.2 rules 3 and 4; the normative rules are in spec chapters 10, 11 and 14.

## One implementation for every front end

Every analysis is written against the trait `CfgView`, not against the IR. The
crate implements it for `ir::Kernel` (`src/analysis/ir_view.rs`); simpipe
implements it for its engine kernels (`ximx/cfg_view.rs`), so `.simt` and
OpenCL kernels, which never pass through the OpenXIMX IR, get exactly the same
results (DESIGN.md §3.2 rule 4).

A view answers per-PC questions:

| Method | Meaning |
|---|---|
| `len`, `flow`, `guard` | the instructions, whether each falls through, branches or exits, and its guard |
| `successors` (provided) | the CFG successors of spec R10.1 (`{#cf-R10.1}`), fall-through first, then target |
| `defs`, `uses` | registers and predicates written and read (address bases and vector elements included; the guard is separate) |
| `value_source` | where a written value comes from: `Operands`, `Uniform`, `Varying` or `Collective` |
| `effects` | memory read, atomic, SG or WG collective, barrier, grid barrier, channel |
| `barrier_id`, `lane_immediate`, `asserts_uniform` | a barrier's id, an `sgshuffle` lane literal, `bra.uni` (defaults: none) |

The classification of instructions into value sources and effects is
normative, and every view MUST follow it:

| Instruction | Value source | Effects |
|---|---|---|
| arithmetic, logic, `cmp`, `sel`, `cvt`, SFU, `mov` | `Operands` | none |
| any instruction reading `%lid`, `%gid`, `%lane`, `%cuid`, `%clock`, `%role`, `%rlid`, `%rsize` | `Varying` | as the instruction |
| `ld.arg` | `Uniform` | none |
| `ld.global`, `ld.local` | `Varying` | memory read |
| `atom` | `Varying` | memory read, atomic |
| `atom.noret` | (no result) | atomic |
| `sgvote`, `sgreduce` | `Collective` | SG collective |
| `sgshuffle`, `sgscan`, `tmac`, `xop` | `Varying` | SG collective |
| `wgreduce`, `wgbcast` | `Collective` | WG collective |
| `wgscan` | `Varying` | WG collective |
| `barrier.wait`, `barrier.arrive` | (no result) | barrier |
| `grid.sync` | (no result) | grid barrier |
| `chan.*` | `Varying` | channel |

The special registers `%wgsize`, `%wgid`, `%nwg`, `%sgid` and `%sgsize` and
immediates are uniform operands (spec R4.5, `{#state-sregs}`).

`Analysis::new(&view)` runs every analysis once and keeps the results.

## The analyses

n is the number of instructions, e the number of CFG edges (at most 2n), R the
263 registers and predicates of a data-flow set, h the number of times any one
data-flow fact grows (at most R), d the loop nesting depth and b the number of
divergent branches. The k of the divergence row is how often the search for one
branch's join nodes visits a node (in practice at most the loop depth). No
analysis allocates inside its main loop.

| Analysis | Module | Algorithm | Time |
|---|---|---|---|
| CFG | `cfg` | compressed sparse rows of R10.1, forwards and backwards | O(n) |
| Reconvergence points | `reconv` | Lengauer-Tarjan on the reverse CFG, simple version | O(e log n) |
| Loops and WTO | `loops` | Bourdoncle's recursive SCC decomposition, iterative Tarjan | O(d (n + e)) |
| Divergence | `divergence` | forward data flow with sync dependence | O((h + b k + b d) (n + e) R/64), k as below |
| Spin loops | `spin` | closure, then forward data flow in the loops it leaves | O(l (n + e) + l c n + s h (n + e)), budgeted |
| Liveness | `liveness` | backward data flow | O(h (n + e) R/64) |

### Reconvergence points (spec R10.2, `{#cf-R10.2}`, and R10.2a)

The reconvergence point of a conditional branch is its immediate
post-dominator in the CFG of R10.1, or *none* when that is the virtual exit.
`PostDominators::reconvergence(pc)` gives it; `analysis::ipdom(&view)` gives
the per-PC vector that simpipe's `reconv` field holds, for the differential
test that pins simpipe's `gpu::asm::compute_reconvergence` to this module
(DESIGN.md §3.2 rule 3).

A branch that cannot reach the virtual exit at all (inside a loop whose only
ways out are early returns, which the exit rules E1 and E2 remove from the
CFG) has no immediate post-dominator. For it R10.2a (`{#cf-R10.2a}`)
restores the dropped exit edge of every exit site that cannot reach the exit
and takes the immediate post-dominator in that graph, G2, so a data-divergent
branch in such a loop rejoins every iteration instead of never; a branch that
reaches the exit in neither graph has *none*. `PostDominators::ipdom` stays
the plain post-dominator tree of the CFG; `reconvergence` applies R10.2a.
simpipe's `gpu::asm` implements the same rule. No corpus kernel has such a
branch (the crate's `tests/corpus`: 65 files, 71 kernels, 297 conditional
branches, all exit-reaching), and the reconvergence point of all 542
conditional branches of the corpus, conformance and example kernels is the
same with and without R10.2a.

The tests compare every node's immediate post-dominator, and every
reconvergence point under R10.2a, with a brute-force computation from the
definitions on 4000 random CFGs with E1 and E2 sites, and the post-dominators
on every corpus kernel, assembled by the crate's front end.

### Loops and the weak topological order (spec R10.6, `{#cf-R10.6}`)

The components of Bourdoncle's weak topological order are the loops; each
starts with its head. The walk starts at PC 0 and visits successors in the
order of R10.1, so the head of an irreducible loop is the entry the
fall-through reaches first. `LoopForest` gives every PC's WTO position, its
innermost loop and the chain of enclosing loops (allocation-free), each loop's
head, parent, depth and WTO range, and whether an edge is a back edge. Dynamic
instances are identified with these counts (R10.7, R11.1).

### Divergence (spec R11.1, `{#tangled-C1}`)

A value is *uniform* when it is the same in every lane of one dynamic
instance; dynamic instances are defined alike in SIMT, ITS and MIMD, so
uniformity is too. The analysis never reports `uniform` for a value that can
differ between the lanes of an instance.

- Registers are varying at thread start (undefined, R4.2); predicates are
  uniform (false, R4.4).
- A result is varying when its source is `Varying`, when it reads a varying
  operand (`Operands`), when it is a collective inside a divergent region
  (`Collective`), or when its guard is varying. A write under a uniform guard
  keeps the old value where the guard is false.
- A conditional branch with a varying guard is *divergent*. The lanes it
  separates are all in one instance again at its *gathering point*: the first of
  its reconvergence point, the reconvergence point of that one, and so on, that
  no path from the branch reaches with another iteration count (R10.7). It
  differs from the reconvergence point behind a `continue` that jumps over that
  point: the lanes then gather after the loop. The branch's region is every
  instruction reachable from it before the gathering point, or every reachable
  instruction when there is none.
- Lanes from the two sides can meet earlier too, wherever a path from one side
  joins a path from the other. Every value written on the way is varying where
  they meet (sync dependence), which also makes values defined in a loop with a
  divergent exit varying after the loop (temporal divergence).
- An instruction may run with part of an SG (`in_divergent_region`) when it is
  in the region of a divergent branch or under a varying guard. An early return
  (E1) and a guarded exit (E2) create no region.

Worked example (the test `tests/analysis_docs.rs` reads and checks it):

```ximx
.kernel worked
ld.arg r0, [0]
mov r1, %lane
and r2, r1, 1
cmp.eq.u32 p0, r2, 0
@p0 bra EVEN
mov r3, 100
bra JOIN
EVEN:
mov r3, 200
JOIN:
mov r4, r3
add r5, r0, 4
st.global.u32 [r0], r4
exit
```

The branch at PC 4 is divergent (its guard depends on `%lane`) and reconverges
at PC 8 (`JOIN`). `mov r3, 100` at PC 5 is uniform, but in a divergent region.
At the join, `r3` holds 100 in some lanes and 200 in others, so `mov r4, r3` at
PC 8 is varying. `add r5, r0, 4` at PC 9 is uniform and runs with the whole SG.
Only `r0` is live across the branch.

The tests (`tests/analysis_divergence.rs`) run kernels on an 8-lane SG, instance
by instance as R11.1 forms them, and check every claim on every instance: all
kernels with up to four basic blocks, irreducible ones included, and 10,000
random ones. They find no false `uniform`.

### Spin loops (spec R14.3, `{#prog-its-yield}`)

A spin loop is a loop whose exit depends on a value it reads from memory that
other threads may write. Only such a loop can wait for a lane of its own SG,
so only its back edges count towards an ITS yield, and only it can livelock
under SIMT. simpipe's engine runs `SpinLoops` on the kernels it executes. It
works on the raw edges (the exit rules do not apply). The watched state is the
guards of the loop's branches and exits, closed over the registers and
predicates that write them, plus the loaded values. The analysis stops after
2^26 steps, and the loops left then count as spin loops.

Values are followed in order. A counted loop whose counter register held a
loaded value earlier in the body, as register allocation often makes it, is
no spin loop: the count replaces the load before the exit tests it. Where the
order does not settle it, the loop counts as a spin loop, because the two
mistakes are not alike. A counted loop taken for a spin releases waiting
lanes too early, which costs cycles; a spin taken for a counted loop never
releases them, and the kernel hangs. So:

- a guarded write does not replace the old value, and its result depends on
  its guard;
- where paths meet, a value loaded on one of them counts;
- every branch of the body counts, not only the exits, so a loop around a
  polling loop is a spin loop too;
- all jumps back to one target close one loop, so a loop that loads a flag on
  one path and tests it on another, each with its own jump back, is found.

The classification takes every backward `bra` as closing a loop (compiled
code also jumps backwards to shared tails) and counts branches that do not
leave it. `SpinLoops::polling_exits` names, for one spin loop, the exits that
test a value derived from a load of the loop. Lint X302 uses both: on the
corpus 37 jumps back close spin loops, and 5 loops get the note.

### Liveness

`Liveness::live_in(pc)` is the set of registers and predicates some path from
`pc` reads before writing; `live_reg_count(pc)` is DualFlow's R_live for
`dualflow.state = copy`. A guarded write does not kill: where the guard is
false the old value survives.

## The `analyze-1` report

`Report::add_kernel(&view, &analysis, &notes)` adds one kernel; `to_json()`
writes one line of JSON. The schema is `conformance/schema/analyze-1.json`;
the tests check every report against it.

| Field | Meaning |
|---|---|
| `format`, `isa`, `file` | 1, the ISA version, the file name as given |
| `name`, `models`, `regs`, `local_bytes`, `instrs` | per kernel; `models` is the declared list, empty for none |
| `uniform`, `divergent_region` | per PC, as above |
| `branches` | per conditional branch: `pc`, `line`, `target`, `target_pc`, `reconv_pc`, `reconv_label`, `reconv_line` (null for none), `uniform`, `back_edge`, `loop_depth`, `path_len` (instructions reachable from the taken and fall-through successors before the reconvergence point), `contains` (barrier, collective, channel, atomic on those paths), `spin_loop`, `hints` |
| `findings` | the portability notes, `CODE@LINE` (or `CODE@pcN` without a line) |

## The portability notes X301-X305

`lint::portability(&view, &analysis, &context)` returns the notes of one
kernel, ordered by PC. They are notes, not warnings: the code is correct
OpenXIMX, but may behave differently on another ISA, in another configuration,
or in a mode with weaker progress. `PortabilityContext::for_kernel` reads the
kernel's `.progress` and `.model`; `with_min_sg_size` sets the smallest SG
width the kernel targets (default 32, simpipe's default presets).

X302 fires on a spin loop closed by a back edge of the weak topological order
with an exit that polls memory (`polling_exits`) and has a varying guard. On
the corpus the notes are X302 on `message_passing` (a flag poll), rodinia
`BFS_1` and parboil `gen_hists` (whose loop bounds are reloaded each
iteration), and X301 on `sg_shuffle_reduce` (its shuffle offset comes from
`%lid.x - %lane`, uniform per SG but beyond a two-point lattice).

The notes are advisory. Conformance tests of kind `identical` may get them:
the C1 tests put collectives in divergent code on purpose (X301), and some
tests poll across SGs or WGs, which the lint cannot tell from a poll inside one
SG (X302). The conformance runner ignores notes unless a test expects
them. Known limitation: the uniformity lattice has no affine values, so a value
such as `%lid.x - %lane` (uniform within an SG) counts as varying; the X301 on
`sg_shuffle_reduce` comes from that.

X305 reads the `.uni` assertions from `Kernel::uniform_assertions`. A kernel
decoded from `.xbin` has none (the UNI bit is reserved in container 1.0), so it
never gets X305.

A kernel *admits a configuration with no progress inside an SG* when it
declares no `.model` or lists SIMT, SIMD, SISD or DualFlow (spec R14.6,
`{#prog-effective-class}`). X303 follows two lanes that a
divergent branch separates from barrier to barrier and says why their arrivals
in one phase may be non-uniform (`{#sync-B-4c}`): one path runs through both,
they are in different iterations of a loop, or one lane waits at another sync
point or does not arrive. It says "may" because the analysis does not know which
paths are taken. A barrier without the note is defined by rule B-4a
(`{#sync-B-4a}`), as far as the lanes of one SG go.

### Catalogue

<!-- gen:x3xx begin -->

#### X301: Collective in a divergent region

An SG or WG collective runs where only part of the SG may be active. OpenXIMX defines the result in every mode (rule C1: the participants are the instance's guard-true threads), but SPIR-V, OpenCL and CUDA require uniform control flow for these functions, so the kernel does not port to them as it is. A WG collective in divergent code is also erroneous unless every live thread of the WG reaches it at this one instruction (R11.8).

Example:

```ximx
.kernel k
mov r0, %lane
cmp.lt.u32 p0, r0, 4
@p0 bra SKIP
sgreduce.add.u32 r1, r0
SKIP:
nop
exit
```

Fix: move the collective out of the branch, and give the lanes that should not contribute an identity value (0 for add) or a false guard.

```ximx
.kernel k
mov r0, %lane
cmp.lt.u32 p0, r0, 4
sel.u32 r2, 0, r0, p0
sgreduce.add.u32 r1, r2
exit
```

#### X302: Spin loop with a varying exit needs `.progress sg`

A loop polls memory and its exit differs between lanes, as in a spin lock. Under SIMT (and SIMD, SISD, or DualFlow with splitting off) a lane inside an SG gets no forward progress, so the lanes that hold the lock may never run while their siblings spin: the launch livelocks (E906). The kernel declares neither `.progress sg` nor only models that guarantee progress. Restructuring the loop so that the lanes that succeed leave it while the others keep polling (one lane per SG takes the lock) also removes the note.

Example:

```ximx
.kernel k
ld.arg r0, [0]
LOCK:
atom.global.cas.b32 r1, [r0], 0, 1
cmp.ne.u32 p0, r1, 0
@p0 bra LOCK
atom.global.exch.b32 r2, [r0], 0
exit
```

Fix: declare `.progress sg`, so that configurations without progress inside an SG refuse the kernel (E603).

```ximx
.kernel k
.progress sg
ld.arg r0, [0]
LOCK:
atom.global.cas.b32 r1, [r0], 0, 1
cmp.ne.u32 p0, r1, 0
@p0 bra LOCK
atom.global.exch.b32 r2, [r0], 0
exit
```

#### X303: Lanes of a sub-group may arrive at a barrier non-uniformly

A barrier is in a divergent region, and two lanes of one SG may arrive in one phase over paths of which one leads through both arrivals, or in different iterations of a loop, or one lane may arrive while the other waits at another sync point or, with a thread count, does not arrive. Such arrivals are non-uniform (rules B-4b and B-4c): undefined, counted by `sync_check = count` and refused by `strict` (E910). The analysis does not know which paths are taken, so a kernel with this note can still be defined. No note is given where rule B-4a defines the arrivals: a barrier on both sides of an `if`/`else`, or on one side when the other lanes exit without another barrier.

Example:

```ximx
.kernel k
mov r0, %lane
cmp.lt.u32 p0, r0, 4
@p0 bra SKIP
barrier.wait 0
SKIP:
barrier.wait 0
exit
```

Fix: move the barrier out of the branch, or put a barrier with the same id on every path from the branch to the point where the paths join (the if/else form of B-4a).

```ximx
.kernel k
mov r0, %lane
cmp.lt.u32 p0, r0, 4
barrier.wait 0
@p0 bra SKIP
nop
SKIP:
barrier.wait 0
exit
```

#### X304: Lane immediate not below the smallest SG width

An `sgshuffle` names a lane, delta or mask at or above the smallest SG width the kernel targets. At that width the source lane does not exist, so the caller receives its own value (R11.4) and the result depends on the configuration.

Example:

```ximx
.kernel k
mov r0, %lane
sgshuffle.idx.u32 r1, r0, 40
exit
```

Fix: compute the lane from `%sgsize`, or keep immediates below the smallest SG width the kernel targets.

```ximx
.kernel k
mov r0, %lane
sgshuffle.idx.u32 r1, r0, 3
exit
```

#### X305: `.uni` branch not proven uniform

`bra.uni` asserts that every lane takes the branch the same way, but the analysis cannot prove its guard uniform. `.uni` never changes the semantics; the note says the assertion may be false. Kernels decoded from `.xbin` carry no `.uni` (the UNI bit is reserved in container 1.0), so they never get this note.

Example:

```ximx
.kernel k
mov r0, %lane
cmp.lt.u32 p0, r0, 4
@p0 bra.uni DONE
nop
DONE:
exit
```

Fix: remove `.uni`, or compute the guard from uniform values only (immediates, `ld.arg`, `%wgid`, `%sgsize`).

```ximx
.kernel k
mov r0, %lane
cmp.lt.u32 p0, r0, 4
@p0 bra DONE
nop
DONE:
exit
```

<!-- gen:x3xx end -->

## Host cost

`cargo bench --bench analysis` prints nanoseconds per instruction for every
analysis. On the largest corpus kernel (rodinia `lud_perimeter`, 440
instructions, from `tests/corpus`) all
analyses together take about 130-140 ns per instruction on the shared
development Mac; on a synthetic 16,002-instruction kernel about 170-280 ns.

## References

- F. Bourdoncle, "Efficient chaotic iteration strategies with widenings", in
  *Formal Methods in Programming and Their Applications*, LNCS 735, Springer,
  1993, pp. 128-141. doi:10.1007/BFb0039704. (Crossref: title, author, pages;
  the year is that of LNCS 735.)
- T. Lengauer, R. E. Tarjan, "A Fast Algorithm for Finding Dominators in a
  Flowgraph", *ACM Transactions on Programming Languages and Systems* 1(1),
  1979, pp. 121-141. doi:10.1145/357062.357071. (Crossref.)
- R. E. Tarjan, "Depth-First Search and Linear Graph Algorithms", *SIAM Journal
  on Computing* 1(2), 1972, pp. 146-160. doi:10.1137/0201010. (Crossref.)
- B. Coutinho, D. Sampaio, F. M. Q. Pereira, W. Meira Jr., "Divergence Analysis
  and Optimizations", *PACT 2011*, pp. 320-329. doi:10.1109/PACT.2011.63.
  (Crossref.)
- D. Sampaio, R. Martins de Souza, C. Collange, F. M. Q. Pereira, "Divergence
  Analysis", *ACM Transactions on Programming Languages and Systems* 35(4),
  2013, pp. 1-36. doi:10.1145/2523815. (Crossref; the gamma and eta functions
  of sections 3.2-3.3 read in the authors' copy.)
- LLVM Project, "Convergence And Uniformity".
  https://llvm.org/docs/ConvergenceAndUniformity.html (fetched 2026-12-28:
  uniformity analysis, divergent branch, join node, temporal divergence).
- A. ElTantawy, T. M. Aamodt, "MIMD Synchronization on SIMT Architectures",
  *MICRO 2016*, pp. 1-14. doi:10.1109/MICRO.2016.7783714. (Crossref.)
- A. V. Aho, M. S. Lam, R. Sethi, J. D. Ullman, *Compilers: Principles,
  Techniques, and Tools*, 2nd ed., Addison-Wesley, 2006, chapter 9 (data-flow
  analysis; live variables). A textbook without a DOI, cited by chapter.
