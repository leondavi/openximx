# 13. Memory model

This chapter defines which values a load may return. It is an axiomatic, scoped release-consistency model with PTX-style cumulative causality and HRF-indirect scope inclusion. Section 13.5 is the normative core; section 13.9 is the programmer's summary.

Terms are defined in [vocabulary.md](vocabulary.md). Rules are labelled R13.*n* or by their axiom name (A1 to A6) and carry an anchor (`{#mm-…}`) listed in `spec/anchors.txt`.

## 13.1 Principles

**R13.1** {#mm-no-mode} One model with no mode parameter: SIMT, ITS, MIMD and every configuration that inherits a column (chapter 2) allow exactly the same set of outcomes. Nothing in this chapter names a column. Columns change performance and the interleavings an implementation produces, never the set of allowed outcomes. Outcome class: defined.

**R13.2** {#mm-logical} Threads, SGs and WGs are logical. No scope names a compute unit, core, cache or scalar context. Placement and migration are invisible to the model (§13.7, chapter 15). Outcome class: defined.

**R13.3** {#mm-stronger-allowed} An implementation MAY be stronger than this model: it MAY produce only a subset of the allowed outcomes (for example only sequentially consistent ones). It MUST NOT produce an outcome the model forbids. Outcome class: defined (the allowed set) / implementation-defined (which allowed outcomes occur).

Rationale (informative): every outcome PTX forbids for a race-free program is forbidden here. In addition, load buffering is forbidden (A3), because no column of the reference implementation can produce it and it removes out-of-thin-air reasoning.

## 13.2 Address spaces

| Space | Shared by | Widest meaningful scope | Notes |
|---|---|---|---|
| `.global` | every thread of the device; the host at launch boundaries | `.sys` | |
| `.local` (older spelling `.shared`) | the threads of one WG | `.wg` | a wider scope on a local access acts as `.wg` |
| `.arg` | read-only during a launch | — | cannot race |
| registers, predicates | one thread | — | not memory |
| `.const`, `.private`, generic addressing | — | — | not in OpenXIMX 0.1 |

**R13.4** {#mm-fence-all-spaces} Fences and barriers order accesses to **every** space. There are no per-space fence flags. A scope wider than `.wg` on an access to `.local` memory acts as `.wg`. Outcome class: defined.

Note (informative): simpipe executes local memory sequentially consistently, which R13.3 allows.

## 13.3 Threads, events and scopes

- A **thread** (SPIR-V: invocation; OpenCL: work-item) is the unit of program order. In SIMT and ITS a thread is a lane of an SG; in MIMD it is one scalar context.
- **Program order** `po` is a total order of the events of one thread. An instruction executed by several threads at once (by an SG in SIMT) is one event per participating thread, and those events are unordered among the threads.
- **Scopes** are `.sg`, `.wg`, `.dev` and `.sys`, ordered `.sg ⊂ .wg ⊂ .dev ⊂ .sys`. The implicit thread scope has no modifier; it is the scope of weak accesses and of the same-thread rules. Older spellings: `.cta` = `.wg`, `.gl` = `.dev` (chapter 7).
- **Scope instance.** Scope S of an operation by thread t **includes** thread u if and only if u is in t's S-instance: the same logical SG (`.sg`), the same WG (`.wg`), the same launch's device (`.dev`), or any agent sharing the memory (`.sys`).

**R13.5** {#mm-default-scope} The default scope of `atom`, `atom.noret` and `fence` is `.dev`. `ld` and `st` take a scope only together with an order (V-7). A barrier's scope is given by B-7 (chapter 12). Outcome class: defined.

Note (informative): HSA and AMDGPU have a wavefront scope and Vulkan has Subgroup; PTX has no warp scope (PTX ISA §8.5). OpenXIMX keeps `.sg` because its SG collectives and the MIMD logical SG make it meaningful. Its cost is not promised to be zero: a spatial hybrid with private per-core L1 caches must implement it.

## 13.4 Operations and orders

### 13.4.1 Weak and strong operations

**R13.6** {#mm-weak} `ld` and `st` without an order (spaces `.global` and `.local`) are **weak** accesses. The cache hint `.cg` never makes an access strong. Outcome class: defined.

**R13.7** {#mm-strong} These operations are **strong**:

| Operation | Orders |
|---|---|
| `ld.global.relaxed.S`, `ld.global.acquire.S` | relaxed, acquire |
| `st.global.relaxed.S`, `st.global.release.S` | relaxed, release |
| `atom.{global,local}.OP[.ORDER].S` | relaxed (the default), acquire, release, acq_rel, sc |
| `atom.noret.{global,local}.OP[.ORDER].S` | relaxed (the default), release; reductions form no acquire pattern (as PTX §8.11.1) |
| `fence[.ORDER].S` | acquire, release, acq_rel, sc; a bare `fence` is `fence.sc.dev` |
| `barrier.*`, WG collectives, `grid.sync`, `chan.*`, launch boundaries | the synchronization constructs of chapter 12; their effect is sw cases 3-5 of §13.5 |

Outcome class: defined.

`.relaxed` on `ld` and `st` is new in OpenXIMX 0.1 (PTX `ld.relaxed`/`st.relaxed`; C11 `memory_order_relaxed`).

### 13.4.2 Orders

- **relaxed**: atomicity and coherence, no ordering of other accesses. Needed for counters and polls.
- **acquire**: later accesses of the thread are not performed before it.
- **release**: earlier accesses of the thread are performed before it.
- **acq_rel**: both; used by read-modify-write locks and hand-offs.
- **sc**: acq_rel plus membership in one total order S of all sc operations (§13.5, sw case 2). Only `atom` and `fence` take `sc`. A sequentially consistent load or store is written `fence.sc` followed by an acquire load, or a release store followed by `fence.sc` (the PTX mapping, proved for C++ by Lustig et al. 2019).

Note (informative): Vulkan forbids `SequentiallyConsistent` semantics. OpenXIMX keeps `sc` because SB- and IRIW-shaped code (Dekker, Peterson) and OpenCL `seq_cst` need it.

### 13.4.3 Morally strong

**R13.8** {#mm-morally-strong} Two operations are **morally strong** if and only if

- they are in program order of one thread, **or**
- both are strong, each one's scope includes the other's thread, and, when both are memory operations, they access exactly the same bytes (same address and size).

Outcome class: defined. This is PTX's definition (PTX ISA §8.7).

## 13.5 Relations and axioms

### 13.5.1 Events and base relations

- `po`: program order (§13.3).
- `rf` (reads-from): relates each write to the reads that return its value, per byte.
- `co` (coherence order): a total order of the writes to each byte location; the write of a read-modify-write follows, in `co`, the write its read returned.
- `fr = rf⁻¹ ; co` (from-read).
- `obs` (observation): `rf` between morally strong operations of different threads.

### 13.5.2 Release and acquire patterns

A **release pattern** on location M is
- a release write: `st.release`, `atom` with `release`, `acq_rel` or `sc`, `atom.noret.release`; or
- a `fence.release`, `fence.acq_rel` or `fence.sc` po-before a strong write to M.

The arrival of a barrier with a fence scope (`barrier.wait.S` or `barrier.arrive.S`, S one of `.wg`, `.dev`, `.sys`; V-8) counts as a `fence.release.S` here, besides its place in case 3 of §13.5.3.

An **acquire pattern** on M is
- an acquire read: `ld.acquire`, `atom` with `acquire`, `acq_rel` or `sc`; or
- a strong read of M po-before a `fence.acquire`, `fence.acq_rel` or `fence.sc`.

A completed `barrier.wait.S` counts as a `fence.acquire.S` here in the same way, for the reads po-before its arrival.

Note (informative): simpipe invalidates the whole L1 cache of the CU when a `barrier.wait.S` completes, so other threads of the CU, and reads that no acquire pattern orders, may see fresh values too. That is more than this rule gives; a portable program does not rely on it.

### 13.5.3 Synchronizes-with

**R13.9** {#mm-sw} The synchronizes-with relation `sw` is the union of these five cases. Outcome class: defined.

1. {#mm-sw-release-acquire} **Release/acquire.** A release pattern R synchronizes-with an acquire pattern Q if their memory operations are morally strong and Q's read returns the value of R's write or of a later read-modify-write in R's **release sequence**: the maximal run of read-modify-writes that follow R's write in `co`. (C11; PTX §8.9.4.)
2. {#mm-sw-fence-sc} **Fence-SC.** The `fence.sc` and `atom.sc` operations are totally ordered by **S**, per scope instance, restricted to morally strong pairs (PTX's Fence-SC order). Each sc operation synchronizes-with the sc operations after it in S.
3. {#mm-sw-barrier} **Barrier phase.** Every arrival (`barrier.arrive` or `barrier.wait`) of a phase synchronizes-with every completed `barrier.wait` of that phase, each at the scope of its own instruction. A bare barrier orders local memory and global memory at `.wg`; `.dev` and `.sys` widen the global part (chapter 12, B-7). The WG collectives `wgreduce`, `wgscan` and `wgbcast` order like a bare `barrier.wait`. `grid.sync` orders like a barrier at `.dev` over the grid. `sgsync` will order acq_rel at `.sg` among its participants. **SG collectives order nothing.**
4. {#mm-sw-channel} **Channels.** The `chan.send` of a word synchronizes-with the `chan.recv` that takes it, at `.wg`. A failed try orders nothing; `chan.count` is a relaxed read.
5. {#mm-sw-launch} **Launch boundary.** Everything a stream did before a launch (uploads, earlier launches, an event wait) synchronizes-with every thread's first event. Every thread's last event synchronizes-with the stream's later commands and the host's successful completion query, at `.sys`.

### 13.5.4 Causality order

**R13.10** {#mm-cause} The causality order is

```text
cause = (po ∪ sw)⁺ ∪ (obs ; (po ∪ sw)⁺)
```

Outcome class: defined.

This is PTX's base causality order with its observation extension (PTX ISA §8.9.5): a strong write that a thread observed before its release is ordered before everything that release reaches. That is **cumulativity**. C11's happens-before lacks the `obs` term for relaxed observations; OpenXIMX takes PTX's stronger rule, because it costs an implementation the same and makes WRC behave as GPU programmers expect (§13.10).

### 13.5.5 Axioms

**R13.11** {#mm-axioms} Every execution of an OpenXIMX program MUST satisfy axioms A1 to A6. An outcome that only an execution violating one of them could produce is forbidden. Outcome class: defined.

| Axiom | Statement |
|---|---|
| **A1** {#mm-A1} **Coherence** | For each location, `cause|loc ∪ rf ∪ co ∪ fr`, restricted to pairs that are morally strong or cause-ordered, is acyclic. Same-thread accesses are always morally strong, so CoRR, CoWR, CoRW and CoWW hold within one thread for weak accesses too. |
| **A2** {#mm-A2} **Atomicity** | No write is between the read and the write of a read-modify-write in `co`, for morally strong pairs. Two scope-mismatched atomics are a scope race (§13.6), and PTX's "Atomicity Test 2" outcome is allowed. |
| **A3** {#mm-A3} **No load buffering** | `po ∪ rf` is acyclic. This is stronger than PTX (§8.10.4): it excludes out-of-thin-air values by construction. |
| **A4** {#mm-A4} **Fence-SC** | S (sw case 2) is consistent with `cause`. If F1 precedes F2 in S, every write cause-before F1 is visible to every read cause-after F2. |
| **A5** {#mm-A5} **Causality** | If a write W is cause-before a read R of the same location, R returns the value of W or of a write `co`-after W. A1 implies this for morally strong pairs; A5 states it for weak reads ordered by `cause`. |
| **A6** {#mm-A6} **Eventual visibility** | A strong write is eventually visible to every strong read in its scope: a poll with `ld.relaxed.dev` or `ld.acquire.dev` of a location that some thread writes with a strong store terminates. Weak polls have no such promise. (C++ [atomics.order], "reasonable amount of time".) |

Note (informative): A3 costs simpipe nothing, because its loads read when they are applied. A future out-of-order load path must keep A3, or a new major version of this specification must weaken it.

## 13.6 Races, undefined behaviour and the guarantee

- Two accesses **conflict** if they are by different threads, overlap in at least one byte, and at least one of them is a write.

**R13.12** {#mm-race} A **data race** is a conflicting pair that is neither cause-ordered nor morally strong. A **scope race** (a heterogeneous race, Hower et al. 2014) is a conflicting pair of strong operations whose scopes do not include each other's threads; it counts as a data race. Scope inclusion follows HRF-indirect, as HSA and AMDGPU do ("HRF-indirect with scope inclusion"), not OpenCL's exact scope match: synchronization chains may mix scopes, and transitivity through `cause` makes them work. A program SHOULD be free of data races and scope races. Outcome class: undefined, bounded by R13.13.

**R13.13** {#mm-bounded-ub} In an execution with a data race, a racing read returns, for each byte, a value written to that byte by some write that is not cause-after the read, or the byte's initial value. There are no out-of-thin-air values (A3), no trap, and no effect on other locations or on control flow beyond the values read. Mixed-size races are covered byte by byte. Outcome class: undefined (bounded).

Rationale (informative): this is weaker than C11's catch-fire on purpose: a simulator can define it, and conformance can compare against it. simpipe's racy result is deterministic for one configuration but may differ between columns, configurations and placements.

**R13.14** {#mm-sc-drf} **Guarantee.** An execution of a program with no data race and no scope race has a sequentially consistent result: the result of some interleaving of the threads' program orders. Consequently the set of allowed results of such a program is the same in every column, and a race-free program whose result does not depend on the order of its synchronization (for example one that combines values only with commutative atomics) gives the same result in every column. Outcome class: defined.

## 13.7 Migration

**R13.15** {#mm-migration} A migration between execution modes (a DualFlow split or merge, any SIMT-to-scalar move, a WG moved to another unit) is not a synchronization event: it creates no sw edge, arrives at no barrier and keeps program order. Everything in §13.2-§13.6 holds identically across a migration. The implementation requirements that make this true (the outstanding-access horizon, the coherence-domain fence, identity, no reordering of functional effects) are R15.7, R15.8, R15.9 and R15.13 in chapter 15. Outcome class: defined.

## 13.8 Interaction with the host CPU (informative)

- In OpenXIMX 0.1 the host CPU and the device share no memory during a launch. The only synchronization between them is the launch boundary (sw case 5), stream order, events (a `record` synchronizes-with the matching `wait`) and the host's successful completion query. `.sys` therefore means `.dev` plus the launch boundary.
- If host-visible device buffers or shared virtual memory are added, `.sys` operations will have to order with the CPU's own model (RVWMO for RISC-V, x86-TSO for x86) through morally strong `.sys` operations on both sides, as HSA's system scope does; CPU accesses will count as threads with program order from the CPU model, and the race definition will extend unchanged.
- Concurrent kernels on different streams may communicate only through strong `.dev` operations; chapter 14 says which progress guarantees hold between them (only resident WGs make progress). simpipe does not model communication between concurrent kernels in v0.2.0.

## 13.9 Plain-language rules (informative)

1. Plain loads and stores are fine for data that only one thread touches between synchronizations.
2. To publish data, write it and then `st.global.release.S` the flag (or `fence.release.S`, then a strong store). To consume, `ld.global.acquire.S` the flag (or a strong load, then `fence.acquire.S`). S must include both threads: `.wg` within a WG, `.dev` across WGs.
3. Poll with a strong load (`.relaxed` or `.acquire`), never with a plain load or `.cg`.
4. `barrier.wait` publishes everything before it to every thread of the WG after it, for local memory and for global memory at `.wg`. Use `barrier.wait.dev` if another WG will read the data after a later device-scope synchronization. Cumulativity makes a plain barrier followed by a `.dev` release enough.
5. `fence.acq_rel` is enough for message passing. Use `fence.sc` (or `atom.sc`) only for SB- or IRIW-shaped code such as Dekker- or Peterson-style flags.
6. Atomics are coherent and atomic at their scope. Use acquire when taking a lock and release when dropping it.
7. A scope too narrow for the threads involved is a race, even with atomics. Where the WGs happen to run does not matter.
8. If your program is race-free, its result is the same in every execution mode.

## 13.10 Litmus tests

A litmus test is a small multi-threaded program and a question: may this outcome occur? The suite `conformance/memory/` (tests L1-L35) runs every test in every column, configuration and implementation memory setting; a test **passes** when every observed outcome is allowed (observed ⊆ allowed).

**R13.16** {#mm-litmus} An implementation MUST NOT produce, in any column or configuration, an outcome the table below marks forbidden for the race-free form of the test. Outcome class: defined.

Figure F8 ([figures/f8-litmus.svg](figures/f8-litmus.svg), source `figures/f8-litmus.py`) draws the shapes. In every test the threads are in different WGs, `x`, `y`, `z` are distinct global words initially 0, `S` is `.dev`, and `r` are registers.

| Shape | Threads | Outcome asked | Race-free form | Answer |
|---|---|---|---|---|
| **MP** message passing | T0: `st x,1`; `st.release.S y,1` / T1: `ld.acquire.S r0,y`; `ld r1,x` | r0 = 1, r1 = 0 | as shown | **forbidden** (sw case 1, A5). With plain accesses to `y`: a race, allowed. With scope `.wg` across WGs: a scope race, allowed (L4) |
| **SB** store buffering | T0: `st.relaxed.S x,1`; `fence.sc.S`; `ld.relaxed.S r0,y` / T1: the mirror on `y`, `x` | r0 = 0, r1 = 0 | as shown | **forbidden** (A4). With `fence.acq_rel` instead of `fence.sc`: allowed (L10) |
| **LB** load buffering | T0: `ld r0,x`; `st y,1` / T1: `ld r1,y`; `st x,1` | r0 = 1, r1 = 1 | any form, plain included | **forbidden** (A3; PTX allows it) |
| **IRIW** independent reads of independent writes | T0: `st.relaxed.S x,1` / T1: `st.relaxed.S y,1` / T2: `ld.relaxed.S r0,x`; `fence.sc.S`; `ld.relaxed.S r1,y` / T3: `ld.relaxed.S r2,y`; `fence.sc.S`; `ld.relaxed.S r3,x` | r0 = 1, r1 = 0, r2 = 1, r3 = 0 | as shown | **forbidden** (A4). With acquire reads and no `fence.sc`: allowed (L14) |
| **WRC** write-to-read causality | T0: `st.relaxed.S x,1` / T1: `ld.relaxed.S r0,x`; `st.release.S y,1` / T2: `ld.acquire.S r1,y`; `ld r2,x` | r0 = 1, r1 = 1, r2 = 0 | as shown | **forbidden** (cumulativity, R13.10; C11 allows it) |
| **CoRR** coherence of read-read | T0: `st.relaxed.S x,1` / T1: `ld.relaxed.S r0,x`; `ld r1,x` | r0 = 1, r1 = 0 | as shown | **forbidden** (A1: the two reads of T1 are morally strong by program order) |
| **ISA2** | T0: `st x,1`; `st.release.S y,1` / T1: `ld.acquire.S r0,y`; `st.release.S z,1` / T2: `ld.acquire.S r1,z`; `ld r2,x` | r0 = 1, r1 = 1, r2 = 0 | as shown, also with T1's release replaced by a bare barrier of a WG containing T0 and T1 followed by a `.dev` release | **forbidden** (transitivity of `cause`) |

**R13.17** {#mm-litmus-fences} *Defined.* A fence orders only strong accesses: a release pattern is a release fence followed in program order by a **strong** write, and an acquire pattern a **strong** read followed by an acquire fence (§13.5.2). A fence-based litmus test (for example L3, L9, L10, L15 and L17-L19) therefore has its "forbidden" outcome only in its race-free form, in which the flag accesses, and any data access that would otherwise race, are `.relaxed` (or stronger). Written with plain flag accesses, the same program has a data race, and every outcome its racing reads permit (§13.6, bounded undefined behaviour) is allowed. The conformance tests use the race-free form.

The full list L1-L35 (variants with fences, atomics, `.wg` scope, barriers, `grid.sync`, channels and migration) is in `conformance/memory/README.md`; L34 (coherence and message passing across a DualFlow split and merge) is listed in chapter 15.

### 13.10.1 Example: MP with release and acquire

```ximx
.ximx 0.1
.kernel mp_release_acquire       // examples/spec/13-mp-release-acquire.ximx
.params buffer                   // buf[0] = x, buf[1] = y, buf[2] = r0, buf[3] = r1
    ld.arg.u32 r0, [0]
    mov.u32 r1, %wgid.x
    mov.u32 r2, %lid.x
    cmp.ne.u32 p0, r2, 0
    @p0 exit                     // one thread per WG takes part
    cmp.eq.u32 p1, r1, 0
    @!p1 bra CONSUMER
    st.global.u32 [r0], 42                   // T0: x = 42
    st.global.release.dev.u32 [r0+4], 1      //     y = 1 (release)
    exit
CONSUMER:
    ld.global.acquire.dev.u32 r3, [r0+4]     // T1: r0 = y (acquire)
    ld.global.u32 r4, [r0]                   //     r1 = x
    st.global.u32 [r0+8], r3
    st.global.u32 [r0+12], r4
```

Launch two WGs. Allowed results: (`buf[2]`, `buf[3]`) = (0, 0), (0, 42) or (1, 42). The result (1, 0) is forbidden by sw case 1 and A5. The consumer does not spin, so the test needs no progress guarantee between WGs (chapter 14).

## 13.11 Relation to published models (informative)

| Model | What OpenXIMX takes | What it does differently |
|---|---|---|
| PTX (ISA §8; Lustig et al. 2019) | morally strong, release and acquire patterns, causality order with observation (cumulativity), Fence-SC, reductions without acquire, barrier synchronizes-with | adds the `.sg` scope; forbids LB (A3); bounded undefined behaviour instead of "the axioms do not apply" for mixed-size races |
| HSA / AMDGPU (LLVM AMDGPU memory model) | wavefront (`.sg`) scope; scope inclusion (HRF-indirect) | names follow OpenCL and SYCL |
| HRF (Hower et al. 2014), HRF-Relaxed (Gaster et al. 2015) | SC for heterogeneous-race-free programs; scope races; relaxed atomics and scope inclusion | — |
| Vulkan / SPIR-V memory model | Subgroup scope; a control barrier with memory semantics gives barrier ordering; races must not occur | keeps `sc`; no availability and visibility operations in the ISA (the implementation provides them) |
| OpenCL 2.0 / 3.0 | the memory orders relaxed, acquire, release, acq_rel, seq_cst; scopes from work-item to device | scope inclusion instead of OpenCL's exact scope match |
| C11 / C++11 (Batty et al. 2011) | orders, release sequences, happens-before, the data-race definition | cumulativity through relaxed observation (C11 allows relaxed WRC); bounded undefined behaviour |

Note (informative), legacy `.simt`: simpipe's `.simt` language keeps its behaviour. Its kernels lower to the same engine IR, so they observe the same model; `.simt` has no `.relaxed` spelling, and its `.cg` loads are weak.

## 13.12 References

1. NVIDIA, *Parallel Thread Execution ISA*, version 9.5, §8 Memory Consistency Model (§8.5 scope; §8.7 morally strong; §8.8 release and acquire patterns; §8.9.4 synchronizes-with; §8.9.5 causality order; §8.10 axioms; §8.11.1 `red`). https://docs.nvidia.com/cuda/parallel-thread-execution/index.html (fetched, 2026-12-28).
2. D. Lustig, S. Sahasrabuddhe, O. Giroux, "A Formal Analysis of the NVIDIA PTX Memory Consistency Model", ASPLOS 2019, pp. 257-270. doi:10.1145/3297858.3304043 (Crossref).
3. D. R. Hower, B. A. Hechtman, B. M. Beckmann, B. R. Gaster, M. D. Hill, S. K. Reinhardt, D. A. Wood, "Heterogeneous-Race-Free Memory Models", ASPLOS 2014, pp. 427-440. doi:10.1145/2541940.2541981 (Crossref).
4. B. R. Gaster, D. Hower, L. Howes, "HRF-Relaxed: Adapting HRF to the Complexities of Industrial Heterogeneous Memory Models", *ACM TACO* 12(1), 2015. doi:10.1145/2701618 (Crossref).
5. LLVM Project, *User Guide for AMDGPU Backend*, memory model ("HRF-indirect with scope inclusion"). https://llvm.org/docs/AMDGPUUsage.html (verified).
6. HSA Foundation, *HSA Platform System Architecture Specification*, version 1.2, issue date 2 May 2018, chapter 3 (HSA Memory Consistency Model; §3.3.7 scope instances; §3.13.1.5-§3.13.1.6 synchronization through scope inclusion and transitivity; the wavefront scope). http://hsafoundation.com/wp-content/uploads/2021/02/HSA-SysArch-1.2.pdf (fetched 2026-12-28).
7. Khronos Group, *Vulkan Specification*, appendix Memory Model. https://docs.vulkan.org/spec/latest/appendices/memorymodel.html (verified).
8. Khronos Group, OpenCL 3.0 reference pages `memory_order` and `memory_scope`. https://registry.khronos.org/OpenCL/sdk/3.0/docs/man/html/memory_order.html (verified).
9. M. Batty, S. Owens, S. Sarkar, P. Sewell, T. Weber, "Mathematizing C++ Concurrency", POPL 2011, pp. 55-66. doi:10.1145/1926385.1926394 (Crossref).
10. ISO/IEC 14882 working draft, [atomics.order] (stores visible to loads "within a reasonable amount of time"). https://eel.is/c++draft/atomics.order (fetched 2026-12-28; phrase checked).
11. J. Alglave, M. Batty, A. F. Donaldson, G. Gopalakrishnan, J. Ketema, D. Poetzl, T. Sorensen, J. Wickerson, "GPU Concurrency: Weak Behaviours and Programming Assumptions", ASPLOS 2015, pp. 577-591. doi:10.1145/2694344.2694391 (Crossref).
12. J. Alglave, L. Maranget, M. Tautschnig, "Herding Cats: Modelling, Simulation, Testing, and Data Mining for Weak Memory", *ACM TOPLAS* 36(2), 2014. doi:10.1145/2627752 (Crossref).
