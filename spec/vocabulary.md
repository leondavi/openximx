# Vocabulary

Defined terms of the OpenXIMX specification, in alphabetical order within each group. A definition here is a summary; the rule it points to is normative. Sources: SPIR-V 1.6 §2.2, PTX ISA 9.5 §8, C++ [intro.progress], Sorensen et al. (2016, 2021).

## Threads, groups and launches

| Term | Meaning | Rule |
|---|---|---|
| CU | compute unit: a hardware unit that runs WGs. Not a scope; programs cannot name it except through `%cuid` | R4.6 |
| column | one of the contract's execution modes: SIMT, ITS or MIMD | R2.1 |
| configuration | an implementation setting that is not a column and inherits one (SIMD, SISD, DualFlow) | R2.5 |
| cooperative launch | a launch that makes every WG of the grid resident at once | R3.3 |
| grid | the WGs of one launch | §3.1 |
| lane | a thread's position in its SG, `%lane` | R3.2 |
| launch | one execution of a kernel over a grid | §3.1 |
| linear thread id | `lid.x + wgsize.x · (lid.y + wgsize.y · lid.z)` | R3.1 |
| live thread | a thread that has not executed `exit` | §11.1 |
| logical SG | the SG as a group of threads, independent of how they issue; in MIMD the SG is logical only | R2.2 |
| partial SG | the last SG of a WG whose size is not a multiple of `%sgsize` | R3.2 |
| resident | a WG is resident from its dispatch until its last thread exits | R3.3 |
| SG (sub-group) | `%sgsize` threads of a WG with consecutive linear ids (NVIDIA: warp; AMD: wavefront) | R3.2 |
| thread | one execution of a kernel with its own registers and predicates (SPIR-V: invocation; OpenCL: work-item) | §3.1 |
| WG (work-group) | the threads of one dispatch unit, sharing local memory and barriers (CUDA: block; PTX: CTA) | §3.1 |

## Control flow and tangled operations

| Term | Meaning | Rule |
|---|---|---|
| conditional branch | a guarded `bra` | R10.2 |
| converged | the live threads of an SG are converged at an instruction if one dynamic instance holds all of them | §11.1 |
| dynamic instance | one execution of a static instruction by the threads that execute it together: the threads of an SG that reach it with equal iteration counts of every loop around it | R11.1 |
| exit rules | E1 and E2: a guarded `bra` to an unguarded `exit`, and a guarded `exit`, have only their fall-through edge | R10.1 |
| feedback edge | an edge from a node of a loop to that loop's head | R10.6 |
| head (of a loop) | the first node of a WTO component | R10.6 |
| instance completion | an instance completes when every live thread of the SG has arrived at it or cannot join it | R11.3 |
| iteration count | how many times a thread has taken a feedback edge to a loop's head since it entered the loop | R10.7 |
| loop | a component of the weak topological order of the CFG | R10.6 |
| participant | a thread of a dynamic instance whose guard is true | R11.2 |
| reachable in the same iteration | reachable by a CFG path that takes no feedback edge to the head of a loop that encloses both instructions | R10.7a |
| reconvergence point | the immediate post-dominator of a conditional branch in the CFG of R10.1, or none | R10.2 |
| tangle | the threads of one dynamic instance of a tangled instruction (SPIR-V) | §11.1 |
| tangled instruction | an instruction whose result depends on other threads executing it | §11.1 |
| virtual exit | the CFG node that every unguarded `exit` leads to | R10.1 |
| WTO | weak topological order (Bourdoncle 1993) | R10.6 |

## Memory model

| Term | Meaning | Rule |
|---|---|---|
| acquire pattern | an acquire read, or a strong read followed in program order by an acquire fence | §13.5.2 |
| `cause` | causality order: `(po ∪ sw)⁺ ∪ (obs ; (po ∪ sw)⁺)` | §13.5.4 |
| coherence domain | the set of caches or copies a thread's accesses are served from; a migration that changes it acts as a fence | R15.9 |
| conflict | two accesses by different threads that overlap in a byte, at least one a write | §13.6 |
| `co` | coherence order: a total order of the writes to each byte location | §13.5.1 |
| cumulativity | a release orders, before the synchronized thread, every write its thread observed before the release | §13.5.4 |
| data race | a conflicting pair that is neither cause-ordered nor morally strong | §13.6 |
| Fence-SC order (S) | the total order of `.sc` fences and atomics | §13.5.3 |
| `fr` | from-read: `rf⁻¹ ; co` | §13.5.1 |
| morally strong | two operations in program order of one thread, or both strong with mutually inclusive scopes and, for memory operations, the same address and size | §13.4.3 |
| `obs` | reads-from between morally strong operations of different threads | §13.5.1 |
| `po` | program order of one thread | §13.5.1 |
| release pattern | a release write, or a release fence followed in program order by a strong write | §13.5.2 |
| release sequence | the maximal run of RMWs that follow a release's write in `co` | §13.5.3 |
| `rf` | reads-from | §13.5.1 |
| scope | the set of threads an operation synchronizes with: `.sg ⊂ .wg ⊂ .dev ⊂ .sys` | §13.3 |
| scope instance; includes | scope S of an operation by thread t includes thread u if u is in t's S-instance (same SG, WG, device; anything at `.sys`) | §13.3 |
| scope race | a conflicting strong pair whose scopes do not include each other; a kind of data race | §13.6 |
| strong access | `ld`/`st` with an order, atomics, fences, barriers, `grid.sync`, channels, launch boundaries | §13.4.1 |
| `sw` | synchronizes-with | §13.5.3 |
| weak access | `ld`/`st` without an order; `.cg` does not make an access strong | §13.4.1 |

## Synchronization and progress

| Term | Meaning | Rule |
|---|---|---|
| arrival | a thread's arrival at a barrier phase; arrival is per thread | `sync-B-4a` |
| blocked, running | a thread waiting at a sync point is blocked; otherwise it is running | §14.1 |
| complete, unblock | a barrier phase completes when its expected set has arrived; its waiters are unblocked ("release" is kept for the memory order) | `sync-B-6` |
| concurrent, parallel, weakly parallel | forward-progress classes of C++ [intro.progress] | §14.1 |
| deadlock | every live thread waits at a sync point that cannot complete | `sync-B-8` |
| detector | an implementation check for a portability violation (D-B1, D-B2, D-B3, D-C1) | §12.9.1 |
| effective progress class | the progress class a configuration gives inside an SG, used by the launch check | `prog-effective-class` |
| expected set | the threads a barrier phase waits for | §12.2 |
| livelock | threads run but none can progress: no value-changing write, arrival, completion, exit or dispatch, and every running thread polls unchanged state | `prog-livelock` |
| memory-polling loop, watched state, spin | a loop whose exit depends only on loaded values (its watched state); a thread in one is spinning | §14.1 |
| occupancy-bound execution (OBE) | only resident WGs are guaranteed progress (Sorensen et al. 2016) | §14.1 |
| phase | one completion cycle of a barrier | §12.2 |
| portability counter | a detector count that marks code not portable to other ISAs but valid in OpenXIMX (D-C1) | `sync-D-C1` |
| sync point | an instruction at which a thread may wait for others: barriers, WG and SG collectives, `grid.sync`, blocking channel operations | §14.1 |
| uniform arrivals | arrivals of one SG in one barrier phase that no program order separates: equal iteration counts, and neither instruction reachable from the other in the same iteration | `sync-B-4c` |
| yield-based progress | ITS: a lane waiting at an implicit reconvergence point is eventually released if the lanes it waits for keep polling, or wait for it | `prog-its-yield` |

## Placement and hybrids

| Term | Meaning | Rule |
|---|---|---|
| hybrid configuration | a configuration that moves threads between SIMT-lane and scalar execution during a launch (DualFlow) | §15.2 |
| merge | a migration from scalar execution back into the SIMT group | §15.3 |
| migration | a thread's move between SIMT-lane and scalar execution (a split or a merge); not a synchronization event | R15.6 |
| placement hint | `bra.thin`, `bra.wide`, `.hint`: semantics-neutral | R15.1 |
| scalar lane | a thread of an SG that a hybrid configuration issues alone | §15.2 |
| SIMT group | the threads of an SG that a hybrid configuration issues together as a vector | §15.2 |
| split | a migration from the SIMT group to scalar execution | §15.3 |

## Encoding

| Term | Meaning | Rule |
|---|---|---|
| canonical encoding | the one encoding of an instruction; every other pattern is rejected | R8.21 |
| canonical text | the text the emitter prints for a module | R7.8, R7.9 |
| count source | where a vector operand's register count comes from | §8.5.4 |
| literal pool | a kernel's table of 32-bit literals beyond the inline one | R8.19 |
| MEM class | which memory-flag fields an opcode has | R8.13 |
| operand signature | per slot, the set of operand kinds an instruction accepts | §6.5 |
| stage A, stage B | decoding bits into IR (E81x), then the shared IR validator (V-rules) | §8.1 |
| SUB layout | the meaning of the SUB field for an opcode | §8.3.2 |
