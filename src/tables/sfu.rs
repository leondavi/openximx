// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Table entries: `rcp`, `sqrt`, `rsqrt`, `sin`, `cos`, `exp2`, `log2`
//! (opcodes 0x20-0x26, spec section 8.3.1). All take and default to `f32`;
//! their accuracy is spec R5.6 items 6 and 7.

use super::contract::{case, Case};
use super::docs::{InstrDoc, A, D};
use super::encoding::{Encoding, SubLayout};
use super::pipe::{EnergyClass, PipeClass};
use super::{Form, InstrInfo, KindSet as K, Section};
use crate::ir::opcode::{InstrClass, Unit};
use crate::ir::types::{Ty, TySet};

/// An SFU entry: `NAME.f32 d, a` at major opcode `opc`.
const fn sfu(name: &'static str, opc: u8, forms: &'static [Form], docs: &'static InstrDoc) -> InstrInfo {
    InstrInfo::binding(name, TySet::of(&[Ty::F32]), [K::R, K::VALUE, K::EMPTY, K::EMPTY, K::EMPTY])
        .default_type(Ty::F32)
        .doc(Section::Special, forms)
        .encoded(Encoding::plain(opc, InstrClass::Sfu, SubLayout::Zero))
        .described(docs)
}

/// The form `NAME.f32 d, a`.
const fn form(name: &'static str, syntax: &'static str, summary: &'static str, example: &'static str) -> Form {
    Form::new(name, syntax, summary, example, Unit::Sfu)
}

/// The SFU entries, in opcode order.
pub(super) const ENTRIES: &[InstrInfo] = &[
    sfu("rcp", 0x20, &[form("rcp", "rcp.f32 d, a", "Reciprocal `1 / a`, correctly rounded.", "rcp.f32 r1, r0")], &RCP),
    sfu("sqrt", 0x21, &[form("sqrt", "sqrt.f32 d, a", "Square root, correctly rounded.", "sqrt.f32 r1, r0")], &SQRT),
    sfu(
        "rsqrt",
        0x22,
        &[form("rsqrt", "rsqrt.f32 d, a", "Reciprocal square root `1 / sqrt(a)`.", "rsqrt.f32 r1, r0")],
        &RSQRT,
    ),
    sfu("sin", 0x23, &[form("sin", "sin.f32 d, a", "Sine of `a` radians.", "sin.f32 r1, r0")], &SIN),
    sfu("cos", 0x24, &[form("cos", "cos.f32 d, a", "Cosine of `a` radians.", "cos.f32 r1, r0")], &COS),
    sfu("exp2", 0x25, &[form("exp2", "exp2.f32 d, a", "Two to the power `a`.", "exp2.f32 r1, r0")], &EXP2),
    sfu("log2", 0x26, &[form("log2", "log2.f32 d, a", "Base-2 logarithm of `a`.", "log2.f32 r1, r0")], &LOG2),
];

/// The note of the correctly rounded functions.
const ROUNDED: &str =
    "Correctly rounded, to nearest even, subnormals kept, no traps; a NaN result is the canonical NaN \
     (R5.6 items 1-4 and 6, `num-f32`).";

/// The note of the transcendental functions.
const WITHIN_ULP: &str = "`approx_sin`, `approx_cos`, `approx_exp2` and `approx_log2` are the implementation's \
     functions: each within 1 ulp of the exact result and a function \
     of the input only, so the same input gives the same bits in every column and run (R5.6 item 7, `num-f32`). A \
     NaN result is the canonical NaN. The older `.approx` modifier is accepted and dropped.";

/// The cases of the transcendental functions.
const ULP_CASES: &[Case] = &[
    case("app-a-sfu-ulp", "the result within 1 ulp is implementation-defined, a function of the input only"),
    case("app-a-nan", "a NaN result is the canonical NaN"),
];

/// An SFU instruction's reference data: `d = expr` per lane.
const fn special(title: &'static str, semantics: &'static str, note: &'static str) -> InstrDoc {
    InstrDoc::lane(title, &[D, A], semantics).note(note).timing(PipeClass::Sfu, EnergyClass::Sfu)
}

const RCP: InstrDoc = special(
    "Reciprocal",
    "\
for each l in P:
    d[l] = R(1 / F(a[l]))",
    ROUNDED,
)
.cases(&[case("app-a-nan", "a NaN result is the canonical NaN")])
.example(
    "\
mov.u32 r1, %lane
cvt.f32.u32 r2, r1
rcp.f32 r3, r2",
);

const SQRT: InstrDoc = special(
    "Square root",
    "\
for each l in P:
    d[l] = R(sqrt(F(a[l])))                     # sqrt(-0) = -0; sqrt(x < 0) is NaN",
    ROUNDED,
)
.cases(&[case("app-a-nan", "a NaN result is the canonical NaN")])
.example(
    "\
mov.u32 r1, %lane
cvt.f32.u32 r2, r1
sqrt.f32 r3, r2",
);

const RSQRT: InstrDoc = special(
    "Reciprocal square root",
    "\
for each l in P:
    d[l] = R(1 / F(R(sqrt(F(a[l])))))           # two roundings",
    "The correctly rounded reciprocal of the correctly rounded square root (R5.6 item 6, `num-f32`); a NaN result is \
     the canonical NaN.",
)
.cases(&[case("app-a-nan", "a NaN result is the canonical NaN")])
.example(
    "\
mov.u32 r1, %lane
cvt.f32.u32 r2, r1
rsqrt.f32 r3, r2",
);

const SIN: InstrDoc = special(
    "Sine",
    "\
for each l in P:
    d[l] = approx_sin(F(a[l]))                  # a in radians",
    WITHIN_ULP,
)
.cases(ULP_CASES)
.example(
    "\
mov.u32 r1, %lane
cvt.f32.u32 r2, r1
sin.f32 r3, r2",
);

const COS: InstrDoc = special(
    "Cosine",
    "\
for each l in P:
    d[l] = approx_cos(F(a[l]))                  # a in radians",
    WITHIN_ULP,
)
.cases(ULP_CASES)
.example(
    "\
mov.u32 r1, %lane
cvt.f32.u32 r2, r1
cos.f32 r3, r2",
);

const EXP2: InstrDoc = special(
    "Base-2 exponential",
    "\
for each l in P:
    d[l] = approx_exp2(F(a[l]))                 # 2^a",
    WITHIN_ULP,
)
.cases(ULP_CASES)
.example(
    "\
mov.u32 r1, %lane
cvt.f32.u32 r2, r1
exp2.f32 r3, r2",
);

const LOG2: InstrDoc = special(
    "Base-2 logarithm",
    "\
for each l in P:
    d[l] = approx_log2(F(a[l]))                 # log2(0) = -inf; log2(x < 0) is NaN",
    WITHIN_ULP,
)
.cases(ULP_CASES)
.example(
    "\
mov.u32 r1, %lane
cvt.f32.u32 r2, r1
log2.f32 r3, r2",
);
