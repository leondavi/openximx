// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Table entries: logic, shifts, bit fields, `dot4` and `cmp` (opcodes
//! 0x10-0x1F, spec section 8.3.1). Shift amounts, bit positions and
//! lengths and `perm` selectors are read as `u32` whatever the
//! instruction's type (spec R5.4, R5.11); `cmp` follows the comparison
//! rules of spec R5.6 item 8.

use super::contract::case;
use super::docs::{modifier, op, InstrDoc, OperandDoc, SlotType as St, A, B, D};
use super::encoding::{Encoding, SubLayout};
use super::{Form, Group, InstrInfo, KindSet as K, Section, TypeSuffixes as T, INT32, T32};
use crate::ir::instr::Slot;
use crate::ir::opcode::{InstrClass, Unit};
use crate::ir::types::{Ty, TySet};

const V: K = K::VALUE;
const NO: K = K::EMPTY;

const fn enc(opc: u8) -> Encoding {
    Encoding::plain(opc, InstrClass::Alu, SubLayout::Zero)
}

const fn form(name: &'static str, syntax: &'static str, summary: &'static str, example: &'static str) -> Form {
    Form::new(name, syntax, summary, example, Unit::Alu)
}

/// The ALU entries for bits and comparisons, in opcode order.
pub(super) const ENTRIES: &[InstrInfo] = &[
    InstrInfo::binding("and", INT32, [K::R, V, V, NO, NO])
        .doc(Section::Bits, &[form("and", "and.T d, a, b", "Bitwise AND.", "and.b32 r2, r0, 0xff")])
        .encoded(enc(0x10))
        .described(&AND),
    InstrInfo::binding("or", INT32, [K::R, V, V, NO, NO])
        .doc(Section::Bits, &[form("or", "or.T d, a, b", "Bitwise OR.", "or.b32 r2, r0, r1")])
        .encoded(enc(0x11))
        .described(&OR),
    InstrInfo::binding("xor", INT32, [K::R, V, V, NO, NO])
        .doc(Section::Bits, &[form("xor", "xor.T d, a, b", "Bitwise exclusive OR.", "xor.b32 r2, r0, r1")])
        .encoded(enc(0x12))
        .described(&XOR),
    InstrInfo::binding("not", INT32, [K::R, V, NO, NO, NO])
        .doc(Section::Bits, &[form("not", "not.T d, a", "Bitwise complement.", "not.b32 r1, r0")])
        .encoded(enc(0x13))
        .described(&NOT),
    InstrInfo::binding("shl", INT32, [K::R, V, V, NO, NO])
        .doc(
            Section::Bits,
            &[form("shl", "shl.T d, a, b", "Shifts `a` left by `b` bits; a shift of 32 or more gives 0.", "shl.b32 r1, r0, 2")],
        )
        .encoded(enc(0x14))
        .described(&SHL),
    InstrInfo::binding("shr", INT32, [K::R, V, V, NO, NO])
        .doc(
            Section::Bits,
            &[form(
                "shr",
                "shr.T d, a, b",
                "Shifts right: logical for `.u32` and `.b32` (32 or more gives 0), arithmetic for `.s32` (32 or more \
                 fills with the sign bit).",
                "shr.s32 r1, r0, 4",
            )],
        )
        .encoded(enc(0x15))
        .described(&SHR),
    InstrInfo::binding("popcount", INT32, [K::R, V, NO, NO, NO])
        .doc(Section::Bits, &[form("popcount", "popcount.T d, a", "Number of one bits in `a`.", "popcount.b32 r1, r0")])
        .encoded(enc(0x16))
        .described(&POPCOUNT),
    InstrInfo::binding("clz", INT32, [K::R, V, NO, NO, NO])
        .doc(
            Section::Bits,
            &[form("clz", "clz.T d, a", "Number of leading zero bits in `a` (32 for 0).", "clz.b32 r1, r0")],
        )
        .encoded(enc(0x17))
        .described(&CLZ),
    InstrInfo::binding("bitrev", INT32, [K::R, V, NO, NO, NO])
        .doc(
            Section::Bits,
            &[form("bitrev", "bitrev.T d, a", "Reverses the order of the 32 bits of `a`.", "bitrev.b32 r1, r0")],
        )
        .encoded(enc(0x18))
        .described(&BITREV),
    InstrInfo::binding("bfe", TySet::of(&[Ty::U32, Ty::S32]), [K::R, V, V, V, NO])
        .doc(
            Section::Bits,
            &[form(
                "bfe",
                "bfe.T d, a, pos, len",
                "Extracts `len` bits of `a` starting at bit `pos`, zero-extended for `.u32` and sign-extended for \
                 `.s32`.",
                "bfe.u32 r1, r0, 8, 4",
            )],
        )
        .encoded(enc(0x19))
        .described(&BFE),
    InstrInfo::binding("bfi", INT32, [K::R, V, V, V, V])
        .doc(
            Section::Bits,
            &[form(
                "bfi",
                "bfi.T d, a, b, pos, len",
                "Inserts the low `len` bits of `a` into `b` at bit `pos`.",
                "bfi.b32 r2, r0, r1, 8, 4",
            )],
        )
        .encoded(enc(0x1A))
        .described(&BFI),
    InstrInfo::binding("perm", INT32, [K::R, V, V, V, NO])
        .doc(
            Section::Bits,
            &[form(
                "perm",
                "perm.T d, a, b, sel",
                "Builds `d` byte by byte from the eight bytes of `b:a` (bytes 0-3 from `a`): nibble `i` of `sel` picks \
                 byte `i` of the result; a nibble with bit 3 set gives a zero byte.",
                "perm.b32 r2, r0, r1, 0x3210",
            )],
        )
        .encoded(enc(0x1B))
        .described(&PERM),
    InstrInfo::binding("dot4", TySet::of(&[Ty::U32, Ty::S32]), [K::R, V, V, V, NO])
        .suffixes(T::Two)
        .doc(
            Section::Bits,
            &[form(
                "dot4",
                "dot4.T.T2 d, a, b, c",
                "`c` plus the dot product of the four 8-bit values packed in `a` and `b` (`.s32.s8` or `.u32.u8`).",
                "dot4.s32.s8 r3, r0, r1, r2",
            )],
        )
        .encoded(
            Encoding::plain(0x1C, InstrClass::Alu, SubLayout::SrcTy)
                .sub_note("(TY, SUB.SRCTY) must be (`s32`, `s8`) or (`u32`, `u8`); stage B refuses others with E301 (V-3)"),
        )
        .described(&DOT4),
    InstrInfo::binding("cmp", T32, [K::P, V, V, NO, NO])
        .groups(&[Group::Cmp])
        .doc(
            Section::Compare,
            &[form(
                "cmp",
                "cmp.CMP.T p, a, b",
                "Sets predicate `p` to the comparison of `a` and `b`. `CMP` is `eq ne lt le gt ge`; for `.f32` also the \
                 unordered forms `equ neu ltu leu gtu geu` (true when either operand is NaN) and `num` / `nan`.",
                "cmp.lt.u32 p0, r1, r2",
            )],
        )
        .encoded(
            Encoding::plain(0x1F, InstrClass::Alu, SubLayout::Cmp)
                .sub_note("codes 6-13 (the unordered comparisons, `num`, `nan`) need TY = `f32`; stage B: E301 (V-16)"),
        )
        .described(&CMP),
];

/// The shift amount, bit position or length operand `name`, read as `u32`.
const fn amount(slot: Slot, name: &'static str, role: &'static str) -> OperandDoc {
    op(slot, name, role, St::U32)
}

const AND: InstrDoc = InstrDoc::lane(
    "Bitwise AND",
    &[D, A, B],
    "\
for each l in P:
    d[l] = a[l] and b[l]",
)
.example(
    "\
mov.u32 r1, %gid.x
and.b32 r2, r1, 0xff
and.u32 r3, r1, r2",
);

const OR: InstrDoc = InstrDoc::lane(
    "Bitwise OR",
    &[D, A, B],
    "\
for each l in P:
    d[l] = a[l] or b[l]",
)
.example(
    "\
mov.u32 r1, %lane
or.b32 r2, r1, 0x80000000",
);

const XOR: InstrDoc = InstrDoc::lane(
    "Bitwise exclusive OR",
    &[D, A, B],
    "\
for each l in P:
    d[l] = a[l] xor b[l]",
)
.example(
    "\
mov.u32 r1, %lane
xor.b32 r2, r1, 1",
);

const NOT: InstrDoc = InstrDoc::lane(
    "Bitwise complement",
    &[D, A],
    "\
for each l in P:
    d[l] = a[l] xor 0xFFFFFFFF",
)
.example(
    "\
mov.u32 r1, %lane
not.b32 r2, r1",
);

const SHL: InstrDoc = InstrDoc::lane(
    "Shift left",
    &[D, A, amount(Slot::S1, "b", "shift amount")],
    "\
for each l in P:
    d[l] = (b[l] >= 32) ? 0 : w32(a[l] * 2^b[l])",
)
.note("The amount is read as an unsigned 32-bit value (R5.4, `num-shift`).")
.cases(&[case("app-a-shift", "an amount of 32 or more gives 0")])
.example(
    "\
mov.u32 r1, %gid.x
shl.b32 r2, r1, 2
shl.u32 r3, 1, r1",
);

const SHR: InstrDoc = InstrDoc::lane(
    "Shift right",
    &[D, A, amount(Slot::S1, "b", "shift amount")],
    "\
for each l in P:
    if T = s32:  d[l] = w32(floor(sext32(a[l]) / 2^min(b[l], 31)))      # arithmetic
    else:        d[l] = (b[l] >= 32) ? 0 : floor(a[l] / 2^b[l])          # logical",
)
.note(
    "The amount is read as an unsigned 32-bit value. `shr.s32` shifts in copies of the sign bit, so an amount of 32 \
     or more gives 0 or -1 (R5.4, `num-shift`).",
)
.cases(&[case("app-a-shift", "an amount of 32 or more: 0, or the sign fill for `shr.s32`")])
.example(
    "\
mov.u32 r1, %gid.x
shr.u32 r2, r1, 5
shr.s32 r3, -64, 3",
);

const POPCOUNT: InstrDoc = InstrDoc::lane(
    "Population count",
    &[D, A],
    "\
for each l in P:
    d[l] = |{ i in 0..31 : a[l][i] = 1 }|",
)
.note("The older spelling `popc` is accepted (appendix D).")
.example(
    "\
mov.u32 r1, %gid.x
popcount.b32 r2, r1",
);

const CLZ: InstrDoc = InstrDoc::lane(
    "Count leading zeros",
    &[D, A],
    "\
for each l in P:
    d[l] = (a[l] = 0) ? 32 : 31 - max{ i : a[l][i] = 1 }",
)
.example(
    "\
mov.u32 r1, %gid.x
clz.b32 r2, r1",
);

const BITREV: InstrDoc = InstrDoc::lane(
    "Reverse bits",
    &[D, A],
    "\
for each l in P:
    for i in 0..31:  d[l][i] = a[l][31 - i]",
)
.note("The older spelling `brev` is accepted (appendix D).")
.example(
    "\
mov.u32 r1, %lane
bitrev.b32 r2, r1",
);

const BFE: InstrDoc = InstrDoc::lane(
    "Bit-field extract",
    &[D, A, amount(Slot::S1, "pos", "first bit of the field"), amount(Slot::S2, "len", "length of the field")],
    "\
for each l in P:
    p = pos[l] and 0xFF;  n = len[l] and 0xFF
    if p >= 32:     d[l] = (T = s32 and a[l][31] = 1) ? 0xFFFFFFFF : 0
    else:
        n = min(n, 32 - p)
        if n = 0:   d[l] = 0
        else:       f = a[l][p+n-1 : p]
                    d[l] = (T = s32) ? sext(f, n) : zext(f, n)",
)
.note(
    "Only the low 8 bits of `pos` and `len` count, and a field that runs past bit 31 is cut at bit 31. Every case is \
     defined.",
)
.example(
    "\
mov.u32 r1, %gid.x
bfe.u32 r2, r1, 8, 4
bfe.s32 r3, r1, 28, 8",
);

const BFI: InstrDoc = InstrDoc::lane(
    "Bit-field insert",
    &[
        D,
        op(Slot::S0, "a", "the bits to insert", St::Ty),
        op(Slot::S1, "b", "the value they are inserted into", St::Ty),
        amount(Slot::S2, "pos", "first bit of the field"),
        amount(Slot::S3, "len", "length of the field"),
    ],
    "\
for each l in P:
    p = pos[l] and 0xFF;  n = len[l] and 0xFF
    if p >= 32: n = 0
    else:       n = min(n, 32 - p)
    m = (2^n - 1) * 2^p                         # the field's bits
    d[l] = (b[l] and not m) or (w32(a[l] * 2^p) and m)",
)
.note("Only the low 8 bits of `pos` and `len` count; an empty field (`n` = 0) gives `b` unchanged.")
.example(
    "\
mov.u32 r1, %lane
bfi.b32 r2, r1, 0xffff0000, 4, 8",
);

const PERM: InstrDoc = InstrDoc::lane(
    "Byte permute",
    &[D, A, B, amount(Slot::S2, "sel", "four 4-bit byte selectors")],
    "\
for each l in P:
    x = b[l] * 2^32 + a[l]                      # bytes 0-3 from a, 4-7 from b
    for i in 0..3:
        s = sel[l][4i+3 : 4i]
        d[l][8i+7 : 8i] = (s[3] = 1) ? 0 : x[8s+7 : 8s]",
)
.example(
    "\
mov.u32 r1, %gid.x
perm.b32 r2, r1, 0, 0x0123
perm.b32 r3, r1, r1, 0x8810",
);

const DOT4: InstrDoc = InstrDoc::lane(
    "Four-way 8-bit dot product",
    &[
        D,
        op(Slot::S0, "a", "four packed `T2` values", St::U32),
        op(Slot::S1, "b", "four packed `T2` values", St::U32),
        op(Slot::S2, "c", "accumulator", St::Ty),
    ],
    "\
for each l in P:
    acc = c[l]
    for i in 0..3:
        x = a[l][8i+7 : 8i];  y = b[l][8i+7 : 8i]       # extended by T2's signedness
        acc = acc +w (ext8(x) *w ext8(y))
    d[l] = acc",
)
.types_note("`T.T2` is `s32.s8` or `u32.u8` (rule V-3, E301).")
.note(
    "Byte 0 is bits [7:0]; `ext8` extends a byte by `T2`'s signedness (`s8` sign, `u8` zero). Accumulation wraps \
     modulo 2^32 (R5.2, `num-int-wrap`).",
)
.cases(&[case("fmt-V-3", "any other type pair: E301")])
.example(
    "\
mov.u32 r1, %gid.x
dot4.s32.s8 r2, r1, 0x01ff01ff, 100
dot4.u32.u8 r3, r1, r1, 0",
);

const CMP: InstrDoc = InstrDoc::lane(
    "Compare",
    &[op(Slot::D, "p", "destination predicate, not negated", St::Pred), A, B],
    "\
for each l in P:
    if T = f32 and (isnan(F(a[l])) or isnan(F(b[l]))):
        p[l] = CMP in {ne, equ, neu, ltu, leu, gtu, geu, nan}
    else:
        x = (T = f32) ? F(a[l]) : int(a[l]);  y = (T = f32) ? F(b[l]) : int(b[l])
        p[l] = case CMP of  eq, equ: x = y    ne, neu: x != y   lt, ltu: x < y
                            le, leu: x <= y   gt, gtu: x > y    ge, geu: x >= y
                            num: true         nan: false",
)
.types_note("The unordered comparisons `equ neu ltu leu gtu geu num nan` need `f32` (rule V-16, E301).")
.modifiers(&[modifier(
    Group::Cmp,
    "`.eq` `.ne` `.lt` `.le` `.gt` `.ge` `.equ` `.neu` `.ltu` `.leu` `.gtu` `.geu` `.num` `.nan`",
    "the comparison; required (E303). The ordered forms are false with a NaN operand except `ne`, which is true (as \
     C's `!=`); the `u` forms are true with a NaN operand; `num` is true when neither operand is a NaN, `nan` when \
     either is (R5.6 item 8). Integers compare signed for `s32`, unsigned for `u32` and `b32`; for `f32`, -0 equals \
     +0",
)])
.note("The older spelling `setp` is accepted (appendix D). The predicate destination cannot be negated (rule V-12).")
.cases(&[case("fmt-V-16", "an unordered comparison on an integer type: E301")])
.example(
    "\
mov.u32 r1, %lane
cmp.lt.u32 p0, r1, 16
cmp.ge.s32 p1, r1, -1
cvt.f32.u32 r2, r1
cmp.neu.f32 p2, r2, r2",
);
