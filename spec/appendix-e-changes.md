# Appendix E. Changes

## 0.1.0 (simpipe v0.2.0)

First specified version.

- The three-mode contract: columns SIMT, ITS and MIMD; configurations that inherit a column (chapter 2).
- Control flow: the instruction-level CFG with exit rules E1 and E2; reconvergence as the immediate post-dominator; loops, feedback edges and iteration counts from the weak topological order (chapter 10).
- Tangled operations: the dynamic-instance rule C1 (equal iteration counts, whatever branches were taken) and the instance-completion rule, with results identical in every column (chapter 11).
- Barriers and synchronization, with rules B-4a (uniform arrivals, defined) and B-4b (undefined, detected) (chapter 12).
- The memory model with `.relaxed` loads and stores, cumulative release and a Fence-SC order (chapter 13).
- Forward-progress classes per column and `.progress sg` with a configuration-aware launch check (chapter 14).
- Placement hints `bra.thin` and `bra.wide`, and migration rules (chapter 15).
- `sgvote.ballot.b64`; `.b32` refused above 32 lanes.
- The binary form `.xbin` (container 1.0), with two-stage decoding and the shared IR validator (chapters 6 and 8).

Retired anchors: none.
