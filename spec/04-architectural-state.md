# 4. Architectural state

This chapter defines the state a kernel can name or observe: general registers, predicates, special registers, the per-SG, per-WG and per-device state of each column, and the memory spaces. Rules carry anchors `{#state-…}`.

## 4.1 General registers

**R4.1** {#state-registers} Each thread has general registers `r0` to `r254`: at most 255, each 32 bits wide and untyped. The number a kernel uses is declared by `.reg` or implied by the highest register it names (chapter 3, R3.6). An implementation MAY provide fewer than 255 registers per thread (implementation-defined, queryable) and MUST refuse a launch of a kernel that needs more. `r255` does not exist: in the text form it is E201, and in the binary form the register field value 255 is reserved to mean "no base register" in a memory operand (chapter 8 §8.5.2).

**R4.2** {#state-register-init} At thread start the contents of every general register are undefined (outcome class *undefined*, bounded: reading one returns some 32-bit value and has no other effect). Reading a register before writing it is reported by the linter (W102), not by the assembler.

**R4.3** {#state-pairs} A 64-bit value occupies two consecutive registers, the low word in the lower-numbered register (`sgvote.ballot.b64` writes `{rN, rN+1}`). A register vector (chapter 6 §6.2) names 1 to 64 consecutive registers; the last MUST be at most `r254`.

## 4.2 Predicates

**R4.4** {#state-predicates} Each thread has 8 one-bit predicates `p0` to `p7`, all false at thread start. Predicates are written by `cmp`, `sgvote.any`, `sgvote.all` and the channel try forms, and read as guards (chapter 6 §6.3) and as operands of `sel` and `sgvote`, where a read may be negated (`!p1`).

## 4.3 Special registers

Special registers are read-only built-in values, read as source operands (kind S). The per-dimension registers have `.x`, `.y` and `.z` forms.

**R4.5** {#state-sregs} The special registers of OpenXIMX 0.1 and their values:

| Name | Value | Uniform over | Binary code (chapter 8) |
|---|---|---|---|
| `%lid.{x,y,z}` | the thread's index in its WG | — | 0x00-0x02 |
| `%wgsize.{x,y,z}` | the WG size | the grid | 0x04-0x06 |
| `%wgid.{x,y,z}` | the WG's index in the grid | the WG | 0x08-0x0A |
| `%nwg.{x,y,z}` | the grid size, in WGs | the grid | 0x0C-0x0E |
| `%gid.{x,y,z}` | `%wgid · %wgsize + %lid`, modulo 2^32 | — | 0x10-0x12 |
| `%lane` | the thread's lane in its SG (chapter 3, R3.2) | — | 0x20 |
| `%sgid` | the SG's index in its WG, `⌊linear id / %sgsize⌋` | the SG | 0x21 |
| `%sgsize` | the SG width, implementation-defined, 1-64 | the grid | 0x22 |
| `%cuid` | the index of the compute unit running the thread | — | 0x23 |
| `%clock` | the low 32 bits of a cycle counter | — | 0x24 |
| `%role`, `%rlid`, `%rsize` | role id, index and size in a MIMD program | — | reserved in container 1.0 |

**R4.6** {#state-placement-sregs} `%cuid` and `%clock` depend on placement and timing. Their values are implementation-defined and MAY differ between columns, configurations and runs; a program whose results depend on them is not portable, and the conformance suite never compares them. Every other special register is defined and identical in every column.

Note (informative): simpipe's `.simt` language exposes, under the name `%sgid`, the SG's slot in its compute unit. OpenXIMX defines `%sgid` as the SG's index in its WG, which is placement-independent; simpipe's lowering of OpenXIMX kernels computes it from the linear thread id.

## 4.4 State per thread, SG, WG and device, per column

**R4.7** {#state-per-column} The architectural state is owned as follows, for each column and for the hybrid configuration DualFlow (which inherits a column, chapter 2 §2.2). Only the rows in bold differ, and they affect timing and progress only (chapter 2, R2.4):

| Owner | State | SIMT | ITS | MIMD | DualFlow |
|---|---|---|---|---|---|
| thread | registers `r0`-`r254`, predicates `p0`-`p7` | per thread | per thread | per thread | per thread, wherever the thread runs (`mig-membership`) |
| thread | **program counter** | one per SG, shared by the active lanes | per thread | per thread | one for the SG's SIMT group; one per scalar lane |
| thread | membership of barrier phases; pending tangled-instruction instance | per thread | per thread | per thread | per thread; unchanged by a split or merge |
| SG | **reconvergence state** | a stack of paths (chapter 10 §10.6) | implicit convergence barriers at reconvergence points | none | a stack of paths for the SIMT group; scalar lanes rejoin it by merging (chapter 15 §15.3) |
| SG | **the set of lanes issued together** | the top stack entry's mask | the lanes at one PC | one thread | the SIMT group's top mask, or one scalar lane |
| SG | **split state** | — | — | — | which lanes are scalar; a scalar lane stays in its home SG and compute unit (`mig-home-sg`) |
| WG | local memory (`.local`) | one instance per WG | one instance per WG | one instance per WG | one instance per WG |
| WG | 16 named barriers: phase, arrivals, expected count (chapter 12) | per WG | per WG | per WG | per WG; a split SG arrives when its SIMT group and all its live scalar lanes have arrived |
| device | global memory (`.global`), the argument space (`.arg`) | per device and launch | per device and launch | per device and launch | per device and launch |

A DualFlow configuration with splitting disabled has exactly SIMT's state; with every lane scalar it has MIMD's. Chapter 15 gives the rules a split and a merge obey: neither is a synchronization event, and neither changes a thread's identity, membership or results.

Figure F2 (`figures/f2-state.svg`) draws the same table.

In MIMD the SG is logical (chapter 2, R2.2): it has no shared PC or mask, but it still defines `%lane`, `%sgid`, `%sgsize`, the members of SG tangled instructions, the `.sg` scope and barrier counting.

## 4.5 Memory spaces

**R4.8** {#state-spaces} OpenXIMX 0.1 has three memory spaces. Addresses and offsets are 32-bit unsigned byte addresses; address arithmetic wraps modulo 2^32 (chapter 8, R8.17).

| Space | Spelling (older) | Shared by | Lifetime | Accessed by |
|---|---|---|---|---|
| argument | `.arg` (`.param`) | every thread of the launch; read-only | the launch | `ld.arg` with a parameter index (chapter 3, R3.4) |
| global | `.global` | every thread of the device; the host at launch boundaries | buffers allocated by the host | `ld`, `st`, `atom`, `atom.noret` |
| local | `.local` (`.shared`) | the threads of one WG | the WG | `ld`, `st`, `atom`, `atom.noret` |

A private (per-thread) memory space, a constant space and generic addressing are not part of OpenXIMX 0.1.

**R4.9** {#state-alignment} *Erroneous.* Every global or local access MUST be aligned to its size: the element size of its type times its vector width (1, 2 or 4), so a `.v4` access of `u32` needs 16-byte alignment. A misaligned access stops the launch with a run-time error naming the thread, the instruction and the address.

**R4.10** {#state-bounds} *Erroneous.* A global access MUST lie entirely within a buffer the host allocated for the launch, and a local access within the WG's `.local` size. An access outside stops the launch with a run-time error naming the thread, the instruction, the space and the address. An implementation MUST NOT let such an access read or change other memory.

**R4.11** {#state-arg-index} *Erroneous.* An `ld.arg` index MUST be less than the number of argument slots bound at launch; the text and binary forms check it against `.params` when declared (V-9, E502).

How accesses to the same location by different threads are ordered and which values they may read is the subject of chapter 13.
