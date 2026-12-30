<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
<!-- SPDX-FileCopyrightText: David Leon -->

# Writing OpenXIMX kernels

This tutorial writes three small kernels in `.ximx`, the text form of
OpenXIMX, and runs them under the three execution modes. It assumes you
have written a loop in some assembly language before. It takes about half
an hour.

The `openximx` crate assembles, checks and formats kernels; it does not
execute them. Running a kernel needs an implementation, and the examples
here use [simpipe](https://github.com/leondavi/simpipe) v0.2.0, whose
`simpipe ximx` commands are the crate's toolchain and whose `simpipe gpu`
command runs kernels on its GPU models. Every kernel on this page is
assembled, linted, formatted and round-tripped through the binary form by
the test `tests/readme.rs`, so it is valid OpenXIMX 0.1.

## 1. A first kernel

Each thread doubles one element of a buffer:

```ximx
.ximx 0.1
// out[i] = 2 * in[i], one element per thread.
.kernel scale
    .params buffer, buffer
    ld.arg.u32 r0, [0]          // in
    ld.arg.u32 r1, [1]          // out
    mov.u32 r2, %gid.x
    shl.u32 r2, r2, 2           // byte offset of element i
    add.u32 r3, r0, r2
    ld.global.u32 r4, [r3]
    shl.u32 r4, r4, 1           // 2x
    add.u32 r3, r1, r2
    st.global.u32 [r3], r4
    exit
```

Line by line:

- `.ximx 0.1` declares the ISA version the file is written for (spec
  chapter 16). An implementation of version 0.1 refuses a file that asks for
  any other version.
- `.kernel scale` starts a kernel, and `.params buffer, buffer` declares
  its two parameters, both device addresses. `ld.arg.u32 r0, [0]` loads
  parameter 0 into register `r0` (spec chapter 3 gives the launch ABI).
- Code is written for **one thread**. `%gid.x` is the thread's global
  index; `%lid.x` (its index in the work-group), `%wgid.x` (the
  work-group's index) and `%lane` (its lane in the sub-group) are the other
  special registers this page uses (spec chapter 4).
- Every instruction names its type: `shl.u32`, `ld.global.u32`. Addresses
  are byte addresses, so element `i` of a `u32` buffer is at `4 * i`.
- `exit` ends the thread.

Save it as `scale.ximx`, check it, and run it with 8 threads on a buffer
holding 0 to 7:

```sh
simpipe ximx check scale.ximx
simpipe gpu scale.ximx --block 8 --buffer u32:8:iota --buffer u32:8:zero
```

`simpipe ximx check` prints `checked 1 file: 0 errors, 0 warnings`. The
launch prints the cycles and the memory statistics of the default GPU
preset, then the buffers:

```text
buffer 0 (u32[8]): [0, 1, 2, 3, 4, 5, 6, 7]
buffer 1 (u32[8]): [0, 2, 4, 6, 8, 10, 12, 14]
```

If the kernel has a mistake, the checker says where and suggests a fix.
Change `mov.u32` to `mvo.u32` and `simpipe ximx check` reports E103 with a
caret under the word and the suggestion "did you mean `mov`?";
`simpipe ximx explain E103` prints the code's explanation, an example and
the fix. Every code is listed in
[appendix C](../../spec/appendix-c-diagnostics.md).

## 2. Divergence and the three modes

The threads of a sub-group (SG) can take different paths. This kernel
counts the Collatz steps of each element, a loop whose trip count differs
from thread to thread, with an `if`/`else` inside:

```ximx
.ximx 0.1
// out[i] = the number of Collatz steps from in[i] down to 1: a loop whose
// trip count differs from thread to thread.
.kernel collatz
    .params buffer, buffer
    ld.arg.u32 r0, [0]          // in
    ld.arg.u32 r1, [1]          // out
    mov.u32 r2, %gid.x
    shl.u32 r2, r2, 2
    add.u32 r3, r0, r2
    ld.global.u32 r4, [r3]      // x = in[i]
    mov.u32 r5, 0               // steps
    cmp.le.u32 p0, r4, 1
    @p0 bra DONE
LOOP:
    and.u32 r6, r4, 1
    cmp.eq.u32 p1, r6, 0
    @p1 bra EVEN
    mul.u32 r4, r4, 3           // odd: 3x + 1
    add.u32 r4, r4, 1
    bra NEXT
EVEN:
    shr.u32 r4, r4, 1           // even: x / 2
NEXT:
    add.u32 r5, r5, 1
    cmp.gt.u32 p0, r4, 1
    @p0 bra LOOP
DONE:
    add.u32 r3, r1, r2
    st.global.u32 [r3], r5
    exit
```

`cmp.le.u32 p0, r4, 1` writes predicate `p0`, and `@p0 bra DONE` branches
only in the threads where `p0` is true. Labels end with a colon.

The same kernel runs under three execution modes, defined by one contract
([chapter 2](../../spec/02-execution-modes.md)):

| Mode | How a divergent branch runs |
|---|---|
| SIMT | The SG has one program counter and a reconvergence stack. The two paths run one after the other, and the lanes join where the paths meet, here at the branch's reconvergence point, its immediate post-dominator ([chapter 10](../../spec/10-control-flow.md)). |
| ITS | Every lane has its own program counter. Lanes at the same PC issue together and reconverge at the same points; a lane may wait for another. |
| MIMD | Every thread runs on its own scalar context. The SG is logical: `%lane`, `%sgsize` and the SG collectives keep their meaning. |

`--listing` shows the reconvergence point of each branch. The inner `if`
rejoins at `NEXT`, and the loop's back edge at `DONE`:

```sh
simpipe gpu collatz.ximx --block 32 --buffer u32:32:iota --buffer u32:32:zero --listing
```

```text
    11  @p1 bra EVEN                                // reconverge at NEXT (pc 16)
    18  @p0 bra LOOP                                // reconverge at DONE (pc 19)
```

`-m all` runs the kernel under SIMT, ITS and MIMD and compares them:

```sh
simpipe gpu collatz.ximx --block 32 --buffer u32:32:iota --buffer u32:32:zero -m all
```

The table has a column per mode. Its SIMD efficiency row shows the cost of
divergence: under SIMT and ITS an SG issues each instruction for the lanes
still looping, so most lanes idle while lane 27 takes its 111 steps, and
under MIMD every issue is one thread's. The last line is the contract at
work:

```text
buffers after the launch: identical under every model
```

The contract says which results must agree. For a kernel like this one,
with no data race and no undefined behaviour, the buffers are the same in
every mode; only the timing differs.

### The hybrid: DualFlow

DualFlow is simpipe's hybrid of SIMT and MIMD: a SIMT core with scalar
contexts beside it. When lanes diverge, some can split off to run as
scalar threads and merge back later. `-m dualflow` runs it, and the
summary line counts the splits and merges and the share of instructions
each part ran. Placement never changes a correct result: DualFlow inherits
a contract column and must pass that column's conformance tests
([chapter 15](../../spec/15-placement-and-migration.md)).

A kernel can suggest where its divergent paths should run.
`@p0 bra.thin SKIP` says that the branch is expected to diverge with a
thin path, few threads on one side, which a hybrid may run on its scalar
contexts; `bra.wide` says that the branch is not worth splitting. Hints
never change a result, and an implementation may ignore them
([chapter 15](../../spec/15-placement-and-migration.md) R15.1,
[example](../../examples/spec/15-thin-collective.ximx)).

### Threads that wait for each other

Under SIMT, a lane that spins on a lock held by another lane of its own SG
can wait forever, because the holder never gets to run. A kernel that
needs one lane of an SG to wait for another declares `.progress sg`, and
an implementation that cannot give that forward progress refuses the
launch with E603 instead of hanging
([chapter 14](../../spec/14-forward-progress.md),
[example](../../examples/spec/14-sg-lock.ximx)).

## 3. Collectives

A collective combines values across lanes without going through memory.
This kernel counts the odd values of its SG, ranks each odd value among
them, and reads the next lane's value:

```ximx
.ximx 0.1
// Sub-group collectives: every thread learns how many lanes of its
// sub-group hold an odd value, how many of them sit below it, and the
// value of the next lane (the last lane keeps its own).
.kernel odd_lanes
    .params buffer, buffer
    ld.arg.u32 r0, [0]          // in
    ld.arg.u32 r1, [1]          // out: three words per thread
    mov.u32 r2, %gid.x
    shl.u32 r3, r2, 2
    add.u32 r3, r0, r3
    ld.global.u32 r4, [r3]        // x = in[i]
    and.u32 r5, r4, 1             // 1 if x is odd
    sgreduce.add.u32 r6, r5       // odd lanes in the sub-group
    sgscan.excl.add.u32 r7, r5    // odd lanes below this one
    sgshuffle.down.u32 r9, r4, 1  // the value of lane + 1
    mul.u32 r10, r2, 12
    add.u32 r10, r1, r10
    st.global.u32 [r10], r6
    st.global.u32 [r10+4], r7
    st.global.u32 [r10+8], r9
    exit
```

```sh
simpipe gpu odd_lanes.ximx --block 32 --buffer u32:32:iota --buffer u32:96:zero -m all
```

With the input 0 to 31 in one SG of 32 lanes, every thread writes 16 (the
odd values), then `lane / 2` rounded down (the odd values below it), then
`lane + 1`, except lane 31, which has no next lane and keeps its own 31.
The run ends with `identical under every model`. The SG collectives are in
[section 9.10](../../spec/09-instructions/sub-group.md): `sgvote` (`any`,
`all`, `ballot`), `sgshuffle`, `sgreduce` and `sgscan`.

A work-group collective combines every thread of the work-group (WG), all
its SGs:

```ximx
.ximx 0.1
// out[g] = the sum of the elements of work-group g; thread 0 of each
// work-group stores it.
.kernel wg_sum
    .params buffer, buffer
    ld.arg.u32 r0, [0]          // in
    ld.arg.u32 r1, [1]          // out: one word per work-group
    mov.u32 r2, %gid.x
    shl.u32 r2, r2, 2
    add.u32 r2, r0, r2
    ld.global.u32 r3, [r2]
    wgreduce.add.u32 r4, r3     // every thread of the work-group gets the sum
    mov.u32 r5, %lid.x
    cmp.eq.u32 p0, r5, 0
    mov.u32 r6, %wgid.x
    shl.u32 r6, r6, 2
    add.u32 r6, r1, r6
    @p0 st.global.u32 [r6], r4
    exit
```

```sh
simpipe gpu wg_sum.ximx --grid 2 --block 64 --buffer u32:128:iota --buffer u32:2:zero
```

The output buffer holds 2016 and 6112, the sums of 0 to 63 and of 64 to
127. `@p0 st.global.u32` is a guarded store: only thread 0 of each WG
writes. The WG collectives and the barriers (`barrier.wait`,
`barrier.arrive`, `grid.sync`) are in
[section 9.9](../../spec/09-instructions/synchronization.md); a barrier is
what orders accesses to `.local` memory between the threads of a WG
([chapter 12](../../spec/12-synchronization.md)).

### Collectives in divergent code

A collective may sit inside divergent code. Its participants are the lanes
that execute the same *dynamic instance* of it: the same instruction, in
the same iteration of every loop around it, whichever branches they took
to get there. The result depends
only on the participants and their operands, so it is the same in every
mode, even where SIMT, ITS and MIMD schedule the lanes differently
([chapter 11](../../spec/11-tangled-operations.md)). In the hint example
above, only the lanes below 4 reach the `sgreduce`, and they get
0 + 1 + 2 + 3 = 6 in every mode.

## 4. Keeping kernels tidy

- `simpipe ximx fmt --write kernel.ximx` puts a file in the canonical
  layout and keeps its comments; `--check` only reports, for CI.
- The linter (part of `simpipe ximx check`) warns about code that
  assembles but is probably wrong: a register read before it is written,
  unreachable instructions, a placement hint on a branch that cannot
  diverge (W109). Each warning has a code that `simpipe ximx explain`
  explains.
- `simpipe ximx asm kernel.ximx -o kernel.xbin` writes the binary form,
  and `simpipe ximx disasm kernel.xbin` turns it back into text
  ([chapter 8](../../spec/08-binary-encoding.md)).

## Where next

- [Using the crate](using-the-crate.md): the same steps from Rust.
- [Running and writing conformance tests](conformance.md).
- The [instruction reference](../../spec/09-instructions/README.md), one
  entry per instruction with its semantics in every mode.
- The [specification](../../spec/README.md), and [DESIGN.md](../../DESIGN.md)
  for why the ISA is shaped this way.
