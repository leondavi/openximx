# Appendix B. Matrix fragments

This appendix defines how the tiles of `tmac` are held in registers. It is normative for `tmac` (capability `matrix`, chapter 16). Rules carry anchors `{#mat-…}`.

## B.1 The operation

`tmac.SHAPE.ACC.IN D, A, B, C` computes `D = A × B + C` for an M × K tile A, a K × N tile B and M × N tiles C and D, cooperatively over the lanes of one SG (chapter 11, R11.8).

| Shape | M | N | K | multiply-accumulates |
|---|---|---|---|---|
| `m8n8k8` | 8 | 8 | 8 | 512 |
| `m16n16k16` | 16 | 16 | 16 | 4096 |

| ACC.IN | Inputs (A, B) | Accumulators (C, D) |
|---|---|---|
| `f32.f16` | binary16 | binary32 |
| `f32.bf16` | bfloat16 | binary32 |
| `s32.s8` | signed 8-bit integers | 32-bit integers |
| `s32.u8` | unsigned 8-bit integers | 32-bit integers |

**R-B.1** {#mat-accumulation} *Defined.* For each element (i, j), starting from `C[i][j]`, the K products are added in increasing order of k:

```text
float:    acc = f32(C[i][j]);  for k in 0..K-1:  acc = fma(f32(A[i][k]), f32(B[k][j]), acc)
          D[i][j] = bits32(acc)              # each fma rounds once, to nearest even (R5.6);
                                             # a NaN result is the canonical NaN 0x7FFFFFFF
integer:  acc = C[i][j];  for k in 0..K-1:  acc = acc +w (A[i][k] ×w B[k][j])
          D[i][j] = acc                      # A, B elements extended by their signedness
```

so results are exact and the same in every implementation.

## B.2 Fragment layout

**R-B.2** {#mat-layout} *Defined.* A tile is held in the registers of the SG as a **fragment**:

1. Take the tile's elements in row-major order and pack them into 32-bit words, element 0 of a word in its low bits: two 16-bit inputs or four 8-bit inputs per word, one 32-bit accumulator per word. Call the number of words W.
2. With an SG of S = `%sgsize` lanes, each lane holds R = ⌈W / S⌉ consecutive words in R consecutive registers, starting at the operand's first register: word *w* is in lane ⌊*w* / R⌋, register `base + (w mod R)` of that lane.
3. Lanes with no words (when W < S·R, the last lanes) hold nothing; their registers in the vector are not read and not written.

The fragment is the tile's row-major memory image cut into S pieces of R words, so one vector load per lane fills it from a row-major matrix.

**R-B.3** {#mat-counts} *Erroneous otherwise.* Each vector operand of `tmac` MUST name exactly R registers for its fragment at the launch's `%sgsize` (D and C: the accumulator count; A and B: the input count). Because R depends on `%sgsize`, the check is made at launch, and the binary form encodes the counts explicitly (chapter 8 §8.5.4). A mismatch stops the launch with a diagnostic giving the expected count.

Registers per lane (R) for each fragment:

| Fragment | W | S = 8 | S = 16 | S = 32 | S = 64 |
|---|---|---|---|---|---|
| `m8n8k8` A or B, 16-bit inputs | 32 | 4 | 2 | 1 | 1 (lanes 32-63 hold nothing) |
| `m8n8k8` A or B, 8-bit inputs | 16 | 2 | 1 | 1 (lanes 16-31 hold nothing) | 1 (lanes 16-63 hold nothing) |
| `m8n8k8` C or D | 64 | 8 | 4 | 2 | 1 |
| `m16n16k16` A or B, 16-bit inputs | 128 | 16 | 8 | 4 | 2 |
| `m16n16k16` A or B, 8-bit inputs | 64 | 8 | 4 | 2 | 1 |
| `m16n16k16` C or D | 256 | 32 | 16 | 8 | 4 |

## B.3 Example: `m16n16k16.f32.f16` at `%sgsize` = 32

A is a 16 × 16 tile of f16: 256 elements, W = 128 words, R = 4. Lane L holds words 4L to 4L + 3, which are row ⌊L/2⌋, columns 8·(L mod 2) to 8·(L mod 2) + 7: one 16-byte vector load per lane.

```
            columns 0..7        columns 8..15
          +-----------------+-----------------+
  row  0  | lane  0 r0..r3  | lane  1 r0..r3  |
  row  1  | lane  2         | lane  3         |
   ...    |       ...       |       ...       |
  row 15  | lane 30         | lane 31         |
          +-----------------+-----------------+
```

A complete `m8n8k8` kernel that a test assembles and runs is `examples/spec/08-tmac-m8n8k8.ximx`.

C and D are 16 × 16 f32: W = 256, R = 8. Lane L holds row ⌊L/2⌋, columns 8·(L mod 2) to +7, one f32 per register.

```ximx
tmac.m16n16k16.f32.f16 {r16..r23}, {r24..r27}, {r28..r31}, {r16..r23}
//                      D           A           B           C
```

## B.4 Modes

`tmac` needs every live lane of the SG in one dynamic instance (chapter 11, R11.8). Under MIMD and configurations that inherit it, `tmac` is a mode exception in OpenXIMX 0.1 (chapter 2, R2.7: E603 at launch).

Note (informative): simpipe times a `tmac` as ⌈M·N·K / rate⌉ cycles on a matrix unit, with `rate = matrix.macs_per_cycle` for 16-bit inputs and `matrix.int8_macs_per_cycle` for 8-bit inputs, and D ready `matrix.latency` cycles later. The layout above is simpipe's `gpu/matrix.rs`.
