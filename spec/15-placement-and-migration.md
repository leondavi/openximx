# 15. Placement and migration

This chapter defines the parts of OpenXIMX that concern *where* threads run: placement hints, hybrid configurations, and migration between SIMT-lane execution and scalar execution. None of them changes a result. That is the property that makes placement a research variable: a hybrid configuration may be swept over its parameters, and every point must give a result its column allows.

Rules are labelled R15.*n* and carry an anchor (`{#mig-…}`) listed in `spec/anchors.txt`.

## 15.1 Placement hints

A placement hint tells a hybrid configuration how a branch is likely to behave. OpenXIMX 0.1 has one hint key, `region`, with two values:

| Text | Meaning | Binary (chapter 8 §8.8.6) |
|---|---|---|
| `@p bra.thin L` | the branch is expected to diverge with a thin path: few threads on one side; a hybrid policy may run that path on scalar lanes | `HINT` key 1, value 1 |
| `@p bra.wide L` | the branch is not worth splitting: a hybrid policy should keep it on the SIMT path | `HINT` key 1, value 2 |
| `.hint L region=thin`, `.hint L region=wide` | the same hint, attached to the `bra` at label `L` (chapter 7, R7.7) | as above |

Hints are a side table of the kernel, keyed by the branch's instruction index; they are not part of any instruction (chapter 6, R6.1).

**R15.1** {#mig-hints-neutral} `bra.thin`, `bra.wide` and `.hint` directives are semantics-neutral. A conforming implementation MAY ignore them. A program's set of allowed results MUST NOT depend on whether hints are honoured, ignored or stripped. Outcome class: defined.

**R15.2** {#mig-hints-identity} Hints are not part of an instruction's identity: two modules that differ only in hints are the same module for every rule of this specification except the round-trip fidelity of the text and binary forms (chapters 7 and 8), which preserve them. Outcome class: defined.

**R15.3** {#mig-hint-target} A `region` hint MUST be attached to a `bra` (text: E105; binary: E808). A hint on an unguarded branch, or on a branch the divergence analysis proves uniform, is accepted, kept and has no effect; the linter warns (W109). A `.hint` naming an unknown key is reported with warning W108 and dropped (chapter 7, R7.7), as a binary decoder ignores an unknown `HINT` key (chapter 8, R8.31). Outcome class: erroneous for a `region` hint not on a `bra`; defined otherwise.

## 15.2 Hybrid configurations

A **hybrid configuration** moves threads of one SG between SIMT-lane execution (the SIMT group, issued as a vector) and scalar execution (scalar lanes, each issued alone), during a launch. DualFlow is the hybrid configuration of OpenXIMX 0.1 implementations.

**R15.4** {#mig-hybrid-column} A hybrid configuration inherits a column (chapter 2 §2.2): SIMT when it never splits, ITS when it splits, MIMD when every lane is scalar. It MUST pass every non-progress conformance test of the column it inherits, at every setting of its parameters. Outcome class: defined.

**R15.5** {#mig-hybrid-collectives} In a hybrid configuration the SIMT group and the scalar lanes of one SG are members of the same dynamic instances (R11.1). A tangled instruction never forces threads at different PCs to merge, and a thread blocked at a collective waits only for threads of its SG that can still join it, on whichever side they run (R11.3). Outcome class: defined.

Note (informative): the parameters that set the SIMT:MIMD ratio, the migration cost and the divergence policy are implementation parameters, not part of the ISA. In simpipe they are the `[gpu.dualflow]` keys (`scalar_issue`, `scalar_alus`, `scalar_contexts`, `split_cycles`, `merge_cycles`, `state`, `migrate_bytes_per_cycle`, `drain`, `policy`, `split_lanes`, `merge`, `min_residency`), described in simpipe's guide and DESIGN.md §6.

## 15.3 Migration rules

A **migration** is a thread's move from the SIMT group to a scalar lane (a split) or back (a merge).

**R15.6** {#mig-not-sync} A migration is not a synchronization event: it creates no ordering (no sw edge, chapter 13), no barrier arrival and no unblock. Program order is unchanged. Outcome class: defined.

**R15.7** {#mig-membership} Membership is per thread and invariant: a thread's logical identity (`%lane`, `%sgid`, `%lid`, its SG and WG), its barrier-phase membership and its pending tangled-instruction state never change by migration. Outcome class: defined.

**R15.8** {#mig-horizon} A migrating thread's outstanding memory accesses stay ordered before its later fences and releases: an implementation MUST make a fence or release issued on either execution path wait for the accesses the thread issued on the other. Outcome class: defined.

**R15.9** {#mig-coherence-domain} If a migration changes the thread's coherence domain (another compute unit, or a private cache or store buffer), the implementation MUST act as a thread-local `fence.acq_rel` at the smallest scope covering both domains: it drains the thread's stores and invalidates the destination's stale copies for it. Without this, CoWR and CoRR (A1) would break across the move. Outcome class: defined.

**R15.10** {#mig-merge-same-pc} At a barrier's phase completion, lanes that migrated rejoin their SG's SIMT group only if they wait at the same PC as that group; otherwise they stay split and continue. An SG with scalar lanes arrives at a barrier when its SIMT group (if it has lanes) and each of its live scalar lanes have arrived, under B-4a. Outcome class: defined.

**R15.11** {#mig-no-forced-merge} A tangled instruction never forces threads at different PCs to merge; the scalar lanes and the SIMT group of one SG are members of one instance under R11.1. Outcome class: defined.

**R15.12** {#mig-blocked} A thread may migrate while it is blocked. Its arrival or wait state moves with it, keyed by thread, not by issue slot. Outcome class: defined.

**R15.13** {#mig-no-reorder} No timing optimisation of either execution path may reorder the functional effects of one thread's memory operations, or let a later SIMT-group access of an SG pass an earlier scalar-lane access of the same thread to the same location. Outcome class: defined.

**R15.14** {#mig-home-sg} In OpenXIMX 0.1 a migrating thread stays in its home SG and its home compute unit. An implementation MUST refuse a configuration that would move a thread to another SG (simpipe: `dualflow.home_lane = false`) until barrier counting per thread across SGs is specified. Outcome class: erroneous (the configuration is refused).

**R15.15** {#mig-cost-reported} An implementation SHOULD report the cycles it spends on migrations, including the fences of R15.9, as migration cost. Outcome class: implementation-defined.

## 15.4 Example: a split and a merge

Figure F9 ([figures/f9-dualflow.svg](figures/f9-dualflow.svg), source `figures/f9-dualflow.py`) shows one SG of 32 threads at the kernel below.

```ximx
.ximx 0.1
.kernel thin_collective          // examples/spec/15-thin-collective.ximx (DESIGN.md 6.7, A4)
.params buffer
    ld.arg.u32 r0, [0]
    mov.u32 r1, %lane
    mov.u32 r3, 0
    cmp.ge.u32 p0, r1, 4
    @p0 bra.thin SKIP            // lanes 0-3 take the thin path
    sgreduce.add.u32 r3, r1      // instance of lanes 0-3: 0+1+2+3 = 6
SKIP:
    mov.u32 r4, %lid.x
    shl.u32 r4, r4, 2
    add.u32 r4, r4, r0
    st.global.u32 [r4], r3
```

1. At `@p0 bra.thin SKIP` lanes 4-31 take the branch and lanes 0-3 fall through. A hybrid policy may **split**: lanes 0-3 move to scalar lanes (cost: the split cycles, plus a register copy if the implementation moves state).
2. The four scalar lanes execute `sgreduce` as one instance (R11.1, R15.11). The SIMT group of 28 lanes stands at `SKIP`, from which the `sgreduce` cannot be reached, so it does not delay the instance (R11.3). The result is 6 in lanes 0-3.
3. At the reconvergence point `SKIP` the lanes **merge** back into one SIMT group of 32 (cost: the merge cycles).

Every column and every hybrid setting gives `out[lid] = 6` when `%lane < 4` and 0 otherwise, with the hint honoured, ignored or stripped (R15.1; DESIGN.md 6.7, A4 and A6).

Note (informative): if the 28 SIMT lanes waited at the merge point for the collective while the collective waited for them, the launch would deadlock; R15.11 and R11.3 rule that out.

## 15.5 Conformance

| Test | Rules | Expectation |
|---|---|---|
| L34 CoRR, CoWR and MP across a split and a merge | R15.6, R15.8, R15.9, A1 | no forbidden outcome |
| T22 every barrier test T01-T21 with splitting off | R15.4 | identical to SIMT |
| T23 a thin path stores, runs `barrier.wait 0` and reads its neighbour; the SIMT group reaches the same barrier at the same PC after the join | R15.10, B-4a, B-7 | defined: one phase; lanes merge at the same PC; values equal ITS |
| T24 split lanes reach the barrier id at a different PC from the SIMT group, not uniformly (B-4c) | B-4b, R15.10 | strict: stopped (D-B3) |
| A4 `if (lane < 4) sgreduce` (§15.4) | R15.11, R11.3 | completes with SIMT's result at every hybrid setting |
| A6 buffers identical across every divergence policy and with hints honoured, ignored or stripped | R15.1, R15.2 | identical |

These tests live in `conformance/hybrid/` and `conformance/memory/` and cite the anchors above.

## 15.6 References

1. W. W. L. Fung, I. Sham, G. Yuan, T. M. Aamodt, "Dynamic Warp Formation and Scheduling for Efficient GPU Control Flow", MICRO 2007, pp. 407-420. doi:10.1109/MICRO.2007.30 (Crossref).
2. S. Chetput, A. Nallathambi, S. Bowles, J. Cambridge, A. Chitsazzadeh, G. Gundala, Z. Han, J. Hong, G. Hu, R. Nallagatla, A. Patel, K. Pham, A. Ramshanker, H. Yan, F. Zhang, Z. Lagpacan, C. Hughes, K. Pedretti, M. Johnson, T. G. Rogers, "Integrating RISC-V SIMT and Scalar Cores: Loosely to Tightly Coupled", in *High Performance Computing. ISC High Performance 2024 International Workshops*, LNCS, Springer, 2024, pp. 339-353. doi:10.1007/978-3-031-73716-9_24 (Crossref).
3. A. ElTantawy, T. M. Aamodt, "MIMD Synchronization on SIMT Architectures", MICRO 2016, pp. 1-14. doi:10.1109/MICRO.2016.7783714 (Crossref).
