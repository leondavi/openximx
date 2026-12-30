# 5. Types and numerics

This chapter defines the data types, how values of each type sit in a 32-bit register, the arithmetic rules every instruction follows, the conversions of `cvt`, and how immediates are stored. Chapter 9 gives each instruction's semantics in terms of these rules. Rules carry anchors `{#num-…}`.

## 5.1 Types

**R5.1** {#num-types} OpenXIMX 0.1 has 13 types:

| Type | Kind | Width in memory | In a register |
|---|---|---|---|
| `u32` | unsigned integer | 4 bytes | all 32 bits |
| `s32` | two's-complement integer | 4 bytes | all 32 bits |
| `b32` | untyped bits | 4 bytes | all 32 bits |
| `f32` | IEEE 754 binary32 | 4 bytes | all 32 bits |
| `u8`, `u16` | unsigned integer | 1, 2 bytes | zero-extended to 32 bits |
| `s8`, `s16` | two's-complement integer | 1, 2 bytes | sign-extended to 32 bits |
| `f16` | IEEE 754 binary16 | 2 bytes | bits [15:0]; bits [31:16] zero |
| `bf16` | bfloat16 (the upper half of a binary32) | 2 bytes | bits [15:0]; bits [31:16] zero |
| `f16x2`, `bf16x2` | two packed 16-bit floats | 4 bytes | element 0 in bits [15:0], element 1 in bits [31:16] |
| `b64` | 64 untyped bits | — | two consecutive registers, low word first (chapter 4, R4.3); only `sgvote.ballot` |

Registers are 32 bits wide and untyped (chapter 4); the type is a property of the instruction, not of the register. The narrow types (`u8`, `s8`, `u16`, `s16`, `f16`, `bf16`) exist for memory accesses, conversions and the inputs of `dot4` and `tmac` (chapter 6, V-1); arithmetic on 16-bit floats uses the packed types.

## 5.2 Integer arithmetic

**R5.2** {#num-int-wrap} Integer addition, subtraction, multiplication (`mul`, `mad`), negation and `abs` wrap modulo 2^32. They never trap. `abs.s32` and `neg.s32` of −2^31 give −2^31.

**R5.3** {#num-int-div} Division and remainder are total (outcome class *defined*; appendix A):

| Case | `div` | `rem` |
|---|---|---|
| divisor 0, `u32`, `s32` or `b32` | `0xFFFFFFFF` (all ones) | the dividend |
| `b32` operands | read as `u32` (unsigned division) | read as `u32` |
| `s32` dividend −2^31, divisor −1 | −2^31 | 0 |
| otherwise | the quotient truncated toward zero | `a − b·div(a, b)`, with the sign of the dividend |

**R5.4** {#num-shift} Shift amounts are read as unsigned 32-bit values. `shl`, and `shr` with `u32` or `b32`, give 0 for an amount of 32 or more; `shr.s32` shifts in copies of the sign bit, and an amount of 32 or more gives 0 or −1.

**R5.5** {#num-mulhi} `mul.hi` gives bits [63:32] of the exact 64-bit product, signed for `s32` and unsigned for `u32` and `b32`.

Comparisons (`cmp`, `min`, `max`) on `s32` are signed and on `u32` and `b32` unsigned.

## 5.3 Floating point

**R5.6** {#num-f32} `f32` operations follow IEEE 754-2019 binary32 with these rules:

1. Every `f32` arithmetic result is rounded to nearest, ties to even. There is no dynamic rounding mode; `cvt` is the only instruction with a rounding field (§5.6).
2. Subnormal inputs and results are kept; nothing is flushed to zero.
3. No operation traps and there are no exception flags.
4. **Canonical NaN.** Every arithmetic operation whose result is a NaN returns the canonical NaN `0x7FFFFFFF`. `mov`, `neg`, `abs`, `sel`, loads, stores and shuffles move bits and do not canonicalise; `neg` and `abs` change only the sign bit, also of a NaN.
5. `min` and `max` are IEEE 754-2008 minNum and maxNum: if one operand is a NaN the result is the other operand; if both are NaN the result is the canonical NaN; −0 is less than +0.
6. `add`, `sub`, `mul`, `div`, `sqrt`, `rcp` (`1/a`), `fma` and `mad.f32` (a fused multiply-add) are correctly rounded. `rsqrt` is the correctly rounded reciprocal of the correctly rounded square root (two roundings).
7. `sin`, `cos`, `exp2` and `log2` are accurate to within 1 ulp of the exact result. Within that bound the result is implementation-defined, but it MUST be a function of the input only: the same input gives the same bits in every mode and every run of one implementation.
8. Comparisons: an ordered comparison (`eq`, `lt`, `le`, `gt`, `ge`) with a NaN operand is false; `ne` with a NaN operand is true (C's `!=`); the unordered forms `equ`, `neu`, `ltu`, `leu`, `gtu`, `geu` are true when either operand is a NaN; `num` is true when neither operand is a NaN, and `nan` when either is.

**R5.7** {#num-f16} Packed `f16x2` and `bf16x2` operations act on both elements independently. Each element result is the exact result rounded once to the 16-bit format, to nearest, ties to even (`fma` included: one rounding of `a·b + c`). Subnormals are kept. A NaN result is the canonical 16-bit NaN `0x7FFF`. `min` and `max` follow R5.6 item 5 per element.

Note (informative): simpipe computes `sin`, `cos`, `exp2` and `log2` with a portable port of musl's libm (the Rust `libm` crate), so its results are identical on every host. The canonical NaN `0x7FFFFFFF` is the pattern many GPUs return.

## 5.4 Narrow values in registers

**R5.8** {#num-narrow-reg} A load of a narrow integer type sign- or zero-extends the value to 32 bits by the type's signedness; a load of `f16` or `bf16` zero-extends the 16-bit pattern. A store of a narrow type writes the low 1 or 2 bytes of the register.

## 5.5 Vector and 64-bit values

A vector operand names consecutive registers (chapter 6 §6.2). `b64` occupies two registers, low word first; it is the destination type of `sgvote.ballot` for SGs wider than 32 lanes (chapter 11, R11.6). 64-bit integer and float arithmetic is not part of OpenXIMX 0.1.

## 5.6 Conversions (`cvt`)

**R5.9** {#num-cvt-classes} `cvt.D.S` converts a value of source type S to destination type D. The pair (D, S) MUST belong to one of the classes below (otherwise E301, rule V-2), and the rounding direction MUST be one the class allows (otherwise E302). The same table is chapter 8's R8.10, which gives the encoding.

| Class | D ← S | Allowed rounding | Default | Canonical spelling | Result |
|---|---|---|---|---|---|
| int → int | integer ← integer | none | none | — | the source value (read by S's signedness) truncated to D's width and extended by D's signedness |
| int → float | `f32` ← integer | RN | RN | `.rn` | the nearest binary32 value, ties to even |
| float → int | integer ← `f32` | RZ, RN, RM, RP | RZ | `.rzi`, `.rni`, `.rmi`, `.rpi` | round to an integral value in the direction, then saturate to D's range; NaN converts to 0 |
| same-format float | `f32` ← `f32` | none, RZ, RN, RM, RP | none | —, `.rzi`, `.rni`, `.rmi`, `.rpi` | none: the bits are copied; otherwise round to an integral value in the direction (the sign is kept; a NaN gives the canonical NaN) |
| widen | `f32` ← `f16`, `bf16` | none | none | — | exact |
| narrow | `f16`, `bf16` ← `f32`; `f16x2`, `bf16x2` ← two `f32` | RZ, RN, RM, RP | RN | `.rz`, `.rn`, `.rm`, `.rp` | round to the 16-bit format in the direction; overflow gives infinity, or the largest finite value when the direction rounds toward zero; the packed forms take element 0 from S0 and element 1 from S1 |

"Integer" is any of `u32`, `s32`, `b32`, `u8`, `s8`, `u16`, `s16`. Rounding directions: RZ toward zero, RN to nearest with ties to even, RM toward −∞, RP toward +∞. Chapter 7, table 7.4-A lists the accepted alternative spellings.

## 5.7 Immediates

**R5.10** {#num-immediates} An immediate (a literal operand) is a 32-bit pattern, stored and decoded unchanged (chapter 8, R8.16). The text front end forms it from the type of its slot (R5.11):

1. **Integers.** An integer immediate for `u32`, `s32` or `b32` is any value from −2^31 to 2^32−1, stored as its 32-bit two's-complement pattern. For a narrower integer type it MUST fit that type (the signed range for `s8` and `s16`, the unsigned range for `u8` and `u16`; E204), and it is stored sign- or zero-extended to 32 bits by the type's signedness.
2. **`f32`.** A decimal number, `inf`, `infinity` (any case), or an integer written in decimal, is converted to the nearest binary32 value, ties to even, and stored as its pattern. `nan` (any case) is the quiet NaN `0x7FC00000`, and `-nan` is `0xFFC00000`. `0fXXXXXXXX` (exactly 8 hexadecimal digits, after PTX ISA 9.5 §4.5.2) gives the pattern exactly, NaN payloads included.
3. **`f16` and `bf16`.** A number is rounded to the 16-bit format (to nearest, ties to even) and stored in bits [15:0] with bits [31:16] zero; `nan` gives the canonical 16-bit NaN `0x7FFF`. For `f16x2` and `bf16x2` the 16-bit pattern is replicated into both halves.
4. **Bit patterns.** For a float type, a hexadecimal or binary integer written without a sign is a bit pattern: any 32-bit pattern for `f32`, `f16x2` and `bf16x2`; for `f16` and `bf16` it MUST fit in 16 bits (E204).

**R5.11** {#num-immediate-slot-type} The type an immediate is formed with is the type its slot reads: the instruction's type for ordinary sources; the source type for S0 and S1 of `cvt`; `u32` for shift amounts, bit-field positions and lengths (`bfe`, `bfi`), `perm` selectors, `dot4` operands, shuffle lane and segment-width operands, `wgbcast` ids, and barrier ids and counts. Chapter 9 gives the slot types of every instruction.

Rule V-21 (chapter 6 §6.6) checks items 1 and 4 on the IR, so a binary module cannot carry an immediate that the text form refuses.
