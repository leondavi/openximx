# 2. Execution modes

OpenXIMX defines three **columns** of its contract, SIMT, ITS and MIMD, each by its scheduling abstraction. Every other execution configuration (SIMD, SISD, DualFlow and any future hybrid) inherits one column. Rules carry anchors `{#modes-…}`.

## 2.1 The three columns

**R2.1** {#modes-columns} The columns are defined by the state that issues instructions (chapter 4 §4.4 gives the full state):

| Column | Issue state | Issue rule | Divergence |
|---|---|---|---|
| **SIMT** | one PC per SG, a reconvergence stack, an active mask | one instruction for the SG's active lanes | the paths of a divergent branch run one after another, and paths that meet join (chapter 10); the order of paths is implementation-defined |
| **ITS** | one PC per lane, implicit convergence barriers at reconvergence points | the lanes of one SG that stand at the same PC may issue together | lanes progress independently; reconvergence is attempted at reconvergence points and may be given up for progress (chapter 14) |
| **MIMD** | one scalar context (PC, registers, predicates) per thread | each thread issues alone | none: the reconvergence point has no execution effect |

The issue rules in pseudocode (informative: they describe the abstraction, not a required microarchitecture; the scheduling choices marked *choose* are implementation-defined):

```text
SIMT, per SG:   loop: e = top(stack); i = instr[e.pc]
                      execute i for lanes {l in e.mask | guard(l)}
                      if i is a divergent conditional branch: push paths
                      join paths that meet (chapter 10 §10.6)
ITS, per SG:    loop: choose a PC q held by runnable lanes
                      G = {l | pc(l) = q, l not blocked}
                      execute instr[q] for {l in G | guard(l)}; advance each l in G
MIMD, per thread t: loop: if t not blocked: execute instr[pc(t)] for t if guard(t); advance t
```

**R2.2** {#modes-logical-sg} In every column an SG is a group of `%sgsize` threads with lane numbers `%lane` = 0 to `%sgsize` − 1 (chapter 3). In MIMD the SG is logical only: it groups threads for tangled instructions, scopes and barrier counting, and `%lane` and `%sgsize` keep their meaning.

**R2.3** {#modes-identical} *Defined.* The results of a program that has no data race (chapter 13) and that meets the requirements of chapters 11 and 12 MUST be identical in every column. Results of tangled instructions are identical in every column whatever the control flow (chapter 11, R11.4).

**R2.4** {#modes-differ} Columns differ only in timing and in forward progress (chapter 14). A program that relies on progress a column does not give (for example a spin lock between threads of one SG under SIMT) may not terminate in that column; it declares its need with `.progress sg` (chapter 3, R3.7), and a launch in a column that cannot satisfy it is refused.

## 2.2 Configurations

**R2.5** {#modes-configurations} Every execution configuration that is not a column inherits exactly one column and MUST pass every non-progress conformance test of that column (chapter 17). Its progress class is given in the table; chapter 14 R14.6 gives the launch check.

| Configuration | Column | Progress class inside an SG |
|---|---|---|
| SIMD (static divergence, scalar unit) | SIMT | none (as SIMT) |
| SISD (one thread at a time per core) | MIMD | weakly parallel |
| MIMD with `thread_policy = serial` | MIMD | weakly parallel |
| DualFlow with splitting disabled | SIMT | none (as SIMT) |
| DualFlow with splitting enabled | ITS | as ITS when a split is possible |
| DualFlow with every lane scalar | MIMD | concurrent |

Figure F1 (`figures/f1-columns.svg`) draws the columns and the configurations that inherit them.

Note (informative): in simpipe the configurations are values of `exec_model` and the `[gpu.dualflow]` keys; SIMD and SISD are implemented by mapping onto the SIMT and MIMD engines (DESIGN.md §8.2).

## 2.3 What a mode never changes

**R2.6** {#modes-invariants} *Defined.* No column or configuration changes: instruction semantics (chapter 9), the validity of a module (chapter 6 §6.6), the memory model (chapter 13), barrier membership and counting (chapter 12), or the result of any tangled instruction (chapter 11).

## 2.4 Mode exceptions

**R2.7** {#modes-exceptions} *Erroneous.* A mode exception is a listed instruction that a column does not support; launching a kernel that contains it in that column MUST be refused with E603. OpenXIMX 0.1 lists one: `tmac` under MIMD, and under configurations that inherit MIMD. A conformance test that uses `tmac` declares the capability `matrix` and is skipped where it is unavailable (chapter 16).
