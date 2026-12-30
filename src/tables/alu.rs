// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Table entries: moving data and arithmetic, `mov` to `max` (opcodes
//! 0x01-0x0E, spec section 8.3.1). The numeric rules the semantics rely on
//! are chapter 5's: integer wrap-around (R5.2), total division (R5.3),
//! `f32` rounding and the canonical NaN (R5.6), packed 16-bit floats
//! (R5.7) and the conversion classes of `cvt` (R5.9).

use super::contract::case;
use super::docs::{modifier, op, InstrDoc, SlotType as St, A, B, C, D};
use super::encoding::{Encoding, SubLayout};
use super::pipe::{EnergyClass, PipeClass};
use super::{Form, Group, InstrInfo, KindSet as K, Section, TypeSuffixes as T, INT32, NARROW, PACKED, T32};
use crate::ir::instr::Slot;
use crate::ir::opcode::{InstrClass, Unit};
use crate::ir::types::{Ty, TySet};

const V: K = K::VALUE;
const NO: K = K::EMPTY;
const T32P: TySet = T32.union(PACKED);
/// Every type a `cvt` operand may have; V-2 restricts the pairs.
const CVT: TySet = T32.union(PACKED).union(NARROW);

const fn enc(opc: u8) -> Encoding {
    Encoding::plain(opc, InstrClass::Alu, SubLayout::Zero)
}

/// The ALU entries for data and arithmetic, in opcode order.
pub(super) const ENTRIES: &[InstrInfo] = &[
    InstrInfo::binding("mov", T32P, [K::R, V, NO, NO, NO])
        .doc(
            Section::Data,
            &[Form::new(
                "mov",
                "mov.T d, a",
                "Copies a register, an immediate or a special register into `d`.",
                "mov.u32 r1, %lid.x",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x01))
        .described(&MOV),
    InstrInfo::binding("sel", T32P, [K::R, V, V, K::P_NEG, NO])
        .doc(
            Section::Data,
            &[Form::new(
                "sel",
                "sel.T d, a, b, [!]p",
                "Picks per lane: `d = p ? a : b`.",
                "sel.u32 r3, r1, r2, p0",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x02))
        .described(&SEL),
    InstrInfo::binding("cvt", CVT, [K::R, V, V.or(K::NONE), NO, NO])
        .groups(&[Group::Rounding])
        .suffixes(T::Two)
        .doc(
            Section::Data,
            &[Form::new(
                "cvt",
                "cvt[.RND].DT.ST d, a[, b]",
                "Converts `a` from type `ST` to type `DT`. `.rni .rzi .rmi .rpi` round a float to a whole number \
                 (nearest even, toward zero, down, up); `.rn .rz .rm .rp` choose the rounding of a narrowing float \
                 conversion. `cvt.rn.f16x2.f32 d, a, b` packs two values.",
                "cvt.f32.s32 r2, r1",
                Unit::Alu,
            )],
        )
        .encoded(Encoding { rnd: true, ..Encoding::plain(0x03, InstrClass::Alu, SubLayout::SrcTy) }.sub_note(
            "the pair (TY, SUB.SRCTY) must be a conversion class of R5.9 (stage B: E301) and RND one the class \
             allows (E302), rule V-2",
        ))
        .described(&CVT_DOC),
    InstrInfo::binding("add", T32P, [K::R, V, V, NO, NO])
        .doc(
            Section::Arithmetic,
            &[Form::new(
                "add",
                "add.T d, a, b",
                "Adds. Integers wrap around modulo 2^32; floats round to nearest even.",
                "add.u32 r2, r0, r1",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x04))
        .described(&ADD),
    InstrInfo::binding("sub", T32P, [K::R, V, V, NO, NO])
        .doc(
            Section::Arithmetic,
            &[Form::new(
                "sub",
                "sub.T d, a, b",
                "Subtracts `b` from `a`, with the same rules as `add`.",
                "sub.s32 r2, r0, 1",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x05))
        .described(&SUB),
    InstrInfo::binding("mul", T32P, [K::R, V, V, NO, NO])
        .groups(&[Group::MulPart])
        .doc(
            Section::Arithmetic,
            &[Form::new(
                "mul",
                "mul[.hi].T d, a, b",
                "Multiplies. For integers the result is the low 32 bits of the product; `.hi` gives the high 32 bits \
                 instead (`.u32`, `.s32` or `.b32`).",
                "mul.hi.u32 r2, r0, r1",
                Unit::Alu,
            )],
        )
        .encoded(
            Encoding::plain(0x06, InstrClass::Alu, SubLayout::Hi)
                .sub_note("HI = 1 needs an integer TY (`u32`, `s32`, `b32`); otherwise stage B refuses it with E301"),
        )
        .described(&MUL),
    InstrInfo::binding("mad", T32, [K::R, V, V, V, NO])
        .doc(
            Section::Arithmetic,
            &[Form::new(
                "mad",
                "mad.T d, a, b, c",
                "`d = a * b + c`. Integers wrap around; for floats the multiply-add is fused (rounded once), exactly \
                 like `fma`.",
                "mad.u32 r4, r1, r2, r3",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x07))
        .described(&MAD),
    InstrInfo::binding("fma", TySet::of(&[Ty::F32]).union(PACKED), [K::R, V, V, V, NO])
        .default_type(Ty::F32)
        .doc(
            Section::Arithmetic,
            &[Form::new(
                "fma",
                "fma.T d, a, b, c",
                "Fused multiply-add `d = a * b + c`, rounded once. `T` is `.f32`, `.f16x2` or `.bf16x2`.",
                "fma.f32 r4, r1, r2, r3",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x08))
        .described(&FMA),
    InstrInfo::binding("div", T32, [K::R, V, V, NO, NO])
        .doc(
            Section::Arithmetic,
            &[Form::new(
                "div",
                "div.T d, a, b",
                "Divides `a` by `b`. Integer division by zero gives all ones (0xffffffff) instead of trapping.",
                "div.f32 r2, r0, r1",
                Unit::Sfu,
            )],
        )
        .encoded(enc(0x09))
        .described(&DIV),
    InstrInfo::binding("rem", INT32, [K::R, V, V, NO, NO])
        .doc(
            Section::Arithmetic,
            &[Form::new(
                "rem",
                "rem.T d, a, b",
                "Integer remainder of `a / b` (sign of `a` for `.s32`); by zero it gives `a`.",
                "rem.u32 r2, r0, 3",
                Unit::Sfu,
            )],
        )
        .encoded(enc(0x0A))
        .described(&REM),
    InstrInfo::binding("neg", T32P, [K::R, V, NO, NO, NO])
        .doc(
            Section::Arithmetic,
            &[Form::new(
                "neg",
                "neg.T d, a",
                "Negates. For floats only the sign bit flips (also on NaN).",
                "neg.f32 r1, r0",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x0B))
        .described(&NEG),
    InstrInfo::binding("abs", T32P, [K::R, V, NO, NO, NO])
        .doc(
            Section::Arithmetic,
            &[Form::new(
                "abs",
                "abs.T d, a",
                "Absolute value. For floats the sign bit is cleared; `abs.s32` of the most negative number is that \
                 number.",
                "abs.s32 r1, r0",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x0C))
        .described(&ABS),
    InstrInfo::binding("min", T32P, [K::R, V, V, NO, NO])
        .doc(
            Section::Arithmetic,
            &[Form::new(
                "min",
                "min.T d, a, b",
                "The smaller of `a` and `b` (signed for `.s32`). For floats a NaN operand is ignored when the other is a \
                 number.",
                "min.s32 r2, r0, r1",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x0D))
        .described(&MIN),
    InstrInfo::binding("max", T32P, [K::R, V, V, NO, NO])
        .doc(
            Section::Arithmetic,
            &[Form::new(
                "max",
                "max.T d, a, b",
                "The larger of `a` and `b`, with the same rules as `min`.",
                "max.f32 r2, r0, r1",
                Unit::Alu,
            )],
        )
        .encoded(enc(0x0E))
        .described(&MAX),
];

/// The note every `f32` and packed operation shares.
const FLOAT_RULES: &str = "Floats: one rounding to nearest even, subnormals kept, no traps, and a NaN result is the \
     canonical NaN (R5.6, `num-f32`); packed types act on both elements (R5.7, `num-f16`). Integers wrap modulo \
     2^32 (R5.2, `num-int-wrap`).";

const MOV: InstrDoc = InstrDoc::lane(
    "Move",
    &[D, A],
    "\
for each l in P:
    d[l] = a[l]",
)
.note(
    "The 32 bits are copied unchanged whatever `T` is: a NaN is not canonicalised (R5.6 item 4). An immediate is \
     formed with type `T` (R5.10, `num-immediates`).",
)
.example(
    "\
.params buffer
ld.arg.u32 r0, [0]
mov.u32 r1, %gid.x
shl.b32 r2, r1, 2
add.u32 r2, r0, r2
mov.f32 r3, 1.5
st.global.f32 [r2], r3",
);

const SEL: InstrDoc = InstrDoc::lane(
    "Select",
    &[D, A, B, op(Slot::S2, "p", "selector, may be negated (`!p`)", St::Pred)],
    "\
for each l in P:
    d[l] = p[l] ? a[l] : b[l]          # p[l] is negated when written !p",
)
.note("The bits of the chosen source are copied unchanged, as by `mov`.")
.example(
    "\
mov.u32 r1, %lane
cmp.lt.u32 p0, r1, 16
sel.u32 r2, 1, 2, p0
sel.f32 r3, 0.5, -0.5, !p0",
);

const CVT_DOC: InstrDoc = InstrDoc::lane(
    "Convert between types",
    &[
        D,
        op(Slot::S0, "a", "source (element 0 of a packing conversion)", St::Ty2),
        op(Slot::S1, "b", "element 1 of a packing conversion (`f16x2`, `bf16x2` only)", St::Ty2),
    ],
    "\
for each l in P:
    case class(T, T2) of                # R5.9; T = DT, T2 = ST
      int -> int:      d[l] = ext_T(int2(a[l]) mod 2^width(T))
      int -> float:    d[l] = bits32(round(int2(a[l]), RN))
      float -> int:    v = F2(a[l])
                       d[l] = isnan(v) ? 0 : sat_T(round_integral(v, RND))
      float -> float:  d[l] = (RND = none) ? a[l] : R(round_integral(F2(a[l]), RND))
      widen:           d[l] = bits32(F2(a[l]))                  # exact
      narrow:          if T is packed:
                           d[l] = pack(round16(F2(a[l]), RND), round16(F2(b[l]), RND))
                       else:
                           d[l] = round16(F2(a[l]), RND)",
)
.types_note(
    "`DT` is the first type suffix (`T`) and `ST` the second (`T2`). The pair must belong to one conversion class of \
     R5.9 (rule V-2, E301): integer to integer, integer to `f32`, `f32` to integer, `f32` to `f32`, `f16`/`bf16` to \
     `f32` (widen), or `f32` to `f16`, `bf16`, `f16x2`, `bf16x2` (narrow). \"Integer\" is `u32 s32 b32 u8 s8 u16 \
     s16`. `b` is present exactly for the packed destinations (rule V-13, E104).",
)
.modifiers(&[modifier(
    Group::Rounding,
    "`.rn` `.rz` `.rm` `.rp` `.rni` `.rzi` `.rmi` `.rpi`",
    "the rounding direction RN, RZ, RM, RP. Allowed and default per class (R8.10): int -> float RN; float -> int RZ \
     (default), RN, RM, RP, printed `.rzi` `.rni` `.rmi` `.rpi`; float -> float none (default) or a direction \
     (round to an integral value); narrow RN (default), RZ, RM, RP; int -> int and widen none (E302 otherwise, rule \
     V-2)",
)])
.note(
    "`class(T, T2)` is the conversion class of R5.9. `int2(x)` reads `x` as an integer of `ST` (its `width` and \
     signedness) and `F2(x)` in `ST`'s float format; `round(v, RN)` rounds to the nearest binary32 value. \
     `sat_T` clamps to `DT`'s range, `round_integral` rounds to an integral value in the direction, `round16` rounds \
     to `DT`'s 16-bit format in the direction (overflow gives infinity, or the largest finite value when the \
     direction rounds toward zero), and `pack` puts element 0 in bits [15:0] (R5.9, `num-cvt-classes`). A \
     narrow-type immediate must fit `ST` (rule V-21, E204).",
)
.cases(&[
    case("app-a-cvt-sat", "float -> integer out of range: saturates"),
    case("app-a-cvt-nan", "NaN -> integer: 0"),
    case("app-a-cvt-narrow-ovf", "narrowing overflow: infinity, or the largest finite value toward zero"),
    case("app-a-imm-narrow", "an immediate that does not fit `ST`: E204"),
    case("fmt-V-2", "a pair outside the classes (E301) or a rounding the class does not allow (E302)"),
])
.example(
    "\
mov.u32 r1, %lane
cvt.f32.u32 r2, r1
mul.f32 r2, r2, 0.75
cvt.rni.s32.f32 r3, r2
cvt.rn.f16x2.f32 r4, r2, r2
cvt.u8.u32 r5, r1",
);

const ADD: InstrDoc = InstrDoc::lane(
    "Add",
    &[D, A, B],
    "\
for each l in P:
    if T is float:  d[l] = R(F(a[l]) + F(b[l]))
    else:           d[l] = a[l] +w b[l]",
)
.note(FLOAT_RULES)
.cases(&[case("app-a-int-wrap", "integer overflow wraps"), case("app-a-nan", "a NaN result is the canonical NaN")])
.example(
    "\
mov.u32 r1, %gid.x
add.u32 r2, r1, 0xffffffff
add.s32 r3, r1, -5
add.f16x2 r4, r4, 1.0",
);

const SUB: InstrDoc = InstrDoc::lane(
    "Subtract",
    &[D, A, B],
    "\
for each l in P:
    if T is float:  d[l] = R(F(a[l]) - F(b[l]))
    else:           d[l] = a[l] -w b[l]",
)
.note(FLOAT_RULES)
.cases(&[case("app-a-int-wrap", "integer overflow wraps"), case("app-a-nan", "a NaN result is the canonical NaN")])
.example(
    "\
mov.u32 r1, %lid.x
sub.u32 r2, 31, r1
sub.f32 r3, 1.0, 0.25",
);

const MUL: InstrDoc = InstrDoc::lane(
    "Multiply",
    &[D, A, B],
    "\
for each l in P:
    if T is float:  d[l] = R(F(a[l]) * F(b[l]))
    elif .hi:       d[l] = (int(a[l]) * int(b[l]))[63:32]
    else:           d[l] = a[l] *w b[l]",
)
.types_note("`.hi` takes the integer types `u32`, `s32` and `b32` only (E301).")
.modifiers(&[modifier(
    Group::MulPart,
    "`.hi`",
    "bits [63:32] of the exact 64-bit product, signed for `s32` and unsigned for `u32` and `b32` (R5.5, \
     `num-mulhi`); without it the low 32 bits (the older `.lo` is accepted and dropped)",
)])
.note(FLOAT_RULES)
.cases(&[case("app-a-int-wrap", "the low half wraps modulo 2^32")])
.example(
    "\
mov.u32 r1, %gid.x
mul.u32 r2, r1, 2654435761
mul.hi.u32 r3, r1, 2654435761
mul.f32 r4, r4, 0.5",
);

const MAD: InstrDoc = InstrDoc::lane(
    "Multiply-add",
    &[D, A, B, C],
    "\
for each l in P:
    if T is float:  d[l] = R(F(a[l]) * F(b[l]) + F(c[l]))     # one rounding (fused)
    else:           d[l] = (a[l] *w b[l]) +w c[l]",
)
.note(
    "`mad.f32` is a fused multiply-add, exactly `fma.f32` (R5.6 item 6, `num-f32`); integers wrap (R5.2, \
     `num-int-wrap`).",
)
.cases(&[case("app-a-int-wrap", "integer overflow wraps"), case("app-a-nan", "a NaN result is the canonical NaN")])
.example(
    "\
mov.u32 r1, %lid.x
mov.u32 r2, %wgid.x
mov.u32 r3, %wgsize.x
mad.u32 r4, r2, r3, r1",
);

const FMA: InstrDoc = InstrDoc::lane(
    "Fused multiply-add",
    &[D, A, B, C],
    "\
for each l in P:
    d[l] = R(F(a[l]) * F(b[l]) + F(c[l]))          # the exact a*b+c, rounded once",
)
.note(
    "One rounding to nearest even, subnormals kept, no traps, and a NaN result is the canonical NaN (R5.6, \
     `num-f32`); packed types act on both elements, each rounded once (R5.7, `num-f16`).",
)
.cases(&[case("app-a-nan", "a NaN result is the canonical NaN"), case("app-a-subnormal", "subnormals kept")])
.example(
    "\
mov.u32 r1, %lane
cvt.f32.u32 r2, r1
fma.f32 r3, r2, 2.0, 3.0
fma.bf16x2 r4, r4, r4, 1.0",
);

const DIV: InstrDoc = InstrDoc::lane(
    "Divide",
    &[D, A, B],
    "\
for each l in P:
    if T is float:   d[l] = R(F(a[l]) / F(b[l]))
    elif b[l] = 0:   d[l] = 0xFFFFFFFF
    elif T = s32 and a[l] = 0x80000000 and b[l] = 0xFFFFFFFF:
                     d[l] = 0x80000000
    else:            d[l] = w32(trunc(int(a[l]) / int(b[l])))",
)
.note(
    "Integer division is total and truncates toward zero; `b32` divides unsigned (R5.3, `num-int-div`). `div.f32` is \
     correctly rounded (R5.6 item 6, `num-f32`).",
)
.cases(&[
    case("app-a-div-zero", "integer division by 0: 0xFFFFFFFF"),
    case("app-a-div-min", "`div.s32` of -2^31 by -1: -2^31"),
    case("app-a-nan", "a NaN result is the canonical NaN"),
])
.timing(PipeClass::Divide, EnergyClass::Sfu)
.example(
    "\
mov.u32 r1, %gid.x
div.u32 r2, r1, 3
div.s32 r3, -7, 2
cvt.f32.u32 r4, r1
div.f32 r5, 1.0, r4",
);

const REM: InstrDoc = InstrDoc::lane(
    "Remainder",
    &[D, A, B],
    "\
for each l in P:
    if b[l] = 0:     d[l] = a[l]
    elif T = s32 and a[l] = 0x80000000 and b[l] = 0xFFFFFFFF:
                     d[l] = 0
    else:            d[l] = w32(int(a[l]) - int(b[l]) * trunc(int(a[l]) / int(b[l])))",
)
.note("The remainder has the sign of the dividend; `b32` is unsigned (R5.3, `num-int-div`).")
.cases(&[case("app-a-rem-zero", "remainder by 0: the dividend"), case("app-a-div-min", "`rem.s32` of -2^31 by -1: 0")])
.timing(PipeClass::Divide, EnergyClass::Sfu)
.example(
    "\
mov.u32 r1, %gid.x
rem.u32 r2, r1, 3
rem.s32 r3, -7, 2",
);

const NEG: InstrDoc = InstrDoc::lane(
    "Negate",
    &[D, A],
    "\
for each l in P:
    if T = f32:         d[l] = a[l] xor 0x80000000
    elif T is packed:   d[l] = a[l] xor 0x80008000
    else:               d[l] = 0 -w a[l]",
)
.note(
    "For floats only the sign bit of each element flips, also on a NaN, which is not canonicalised (R5.6 item 4). \
     `neg.s32` of -2^31 is -2^31 (R5.2, `num-int-wrap`).",
)
.cases(&[case("app-a-int-wrap", "`neg.s32` of -2^31 gives -2^31")])
.example(
    "\
mov.u32 r1, %lane
neg.s32 r2, r1
neg.f32 r3, 2.5",
);

const ABS: InstrDoc = InstrDoc::lane(
    "Absolute value",
    &[D, A],
    "\
for each l in P:
    if T = f32:         d[l] = a[l] and 0x7FFFFFFF
    elif T is packed:   d[l] = a[l] and 0x7FFF7FFF
    elif T = s32:       d[l] = (sext32(a[l]) < 0) ? 0 -w a[l] : a[l]
    else:               d[l] = a[l]                   # u32, b32",
)
.note(
    "For floats only the sign bit of each element is cleared, also on a NaN (R5.6 item 4). `abs.s32` of -2^31 is \
     -2^31 (R5.2, `num-int-wrap`).",
)
.cases(&[case("app-a-int-wrap", "`abs.s32` of -2^31 gives -2^31")])
.example(
    "\
mov.u32 r1, %lane
sub.s32 r2, r1, 16
abs.s32 r3, r2
abs.f32 r4, -0.0",
);

const MIN: InstrDoc = InstrDoc::lane(
    "Minimum",
    &[D, A, B],
    "\
for each l in P:
    if T is float:  d[l] = minNum(a[l], b[l])
    else:           d[l] = (int(a[l]) <= int(b[l])) ? a[l] : b[l]",
)
.note(
    "`minNum` is IEEE 754-2008 minNum (R5.6 item 5, `num-f32`), per element for packed types: a NaN operand yields \
     the other operand, two NaNs the canonical NaN, and -0 is less than +0. Integers compare signed for `s32`, \
     unsigned for `u32` and `b32`.",
)
.cases(&[case("app-a-minmax-nan", "a NaN operand yields the other; -0 < +0")])
.example(
    "\
mov.u32 r1, %lane
min.u32 r2, r1, 7
min.s32 r3, r1, -1
min.f32 r4, r4, 0.0",
);

const MAX: InstrDoc = InstrDoc::lane(
    "Maximum",
    &[D, A, B],
    "\
for each l in P:
    if T is float:  d[l] = maxNum(a[l], b[l])
    else:           d[l] = (int(a[l]) >= int(b[l])) ? a[l] : b[l]",
)
.note(
    "`maxNum` is IEEE 754-2008 maxNum (R5.6 item 5, `num-f32`), per element for packed types: a NaN operand yields \
     the other operand, two NaNs the canonical NaN, and +0 is greater than -0. Integers compare signed for `s32`, \
     unsigned for `u32` and `b32`.",
)
.cases(&[case("app-a-minmax-nan", "a NaN operand yields the other; -0 < +0")])
.example(
    "\
mov.u32 r1, %lane
max.u32 r2, r1, 7
max.f32 r3, r3, 0.0",
);
