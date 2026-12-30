// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The encoding columns of the instruction tables (spec chapter 8): per
//! entry its major opcode, SUB layout, MEM class, rounding and vector-width
//! fields and vector count source, and the code tables of the SUB, TY,
//! RND, SCOPE and operand-kind fields.
//!
//! These are the data the decode table is generated from
//! (spec section 8.9.2: "`DECODE` is a 256-entry table indexed by OPC,
//! generated from `src/tables/`"), and the data the generated opcode map
//! (spec section 8.3.1) and the Encoding section of every chapter 9 page
//! are rendered from. Each code table is written out with its codes, in
//! code order, so that it reads like the spec table it implements; the
//! tests check that each lists every IR value exactly once.

use super::Kind;
use crate::ir::opcode::InstrClass;
use crate::ir::types::{
    AtomOp, BarrierFence, Cmp, MulPart, RedOp, Rnd, ScanKind, Scope, ShflMode, Space, Tile, Ty, VoteMode,
};

/// The first major opcode of the extension range, `xop` (spec section
/// 8.3.1): OPC `0x80 + unit` encodes `xop` on extension unit `unit`.
pub(crate) const XOP_BASE: u8 = 0x80;

/// How an entry's major opcode is assigned (spec section 8.3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpcAssign {
    /// One major opcode.
    Fixed(u8),
    /// Held for the entry, but reserved in container 1.0: the entry is not
    /// encodable (the `chan.*` instructions, spec section 8.8.8).
    Held(u8),
    /// The whole extension range [`XOP_BASE`]-0xFF (`xop`).
    Extension,
}

/// The SUB layout of a major opcode (spec section 8.3.2): how the 8-bit
/// SUB field holds the opcode's sub-fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubLayout {
    /// SUB is 0.
    Zero,
    /// `[0]` the high half of `mul`.
    Hi,
    /// `[3:0]` a second type: the source type of `cvt`, the input type of
    /// `dot4`.
    SrcTy,
    /// `[3:0]` the comparison of `cmp`.
    Cmp,
    /// `[1:0]` the space of `ld` and `st`.
    Space,
    /// `[2:0]` the operation and `[5:4]` the space of an atomic.
    Atom,
    /// `[2:0]` the reduction operation.
    RedOp,
    /// `[2:0]` the reduction operation and `[3]` the scan kind.
    Scan,
    /// `[1:0]` the vote mode.
    Vote,
    /// `[1:0]` the shuffle mode.
    Shfl,
    /// `[0]` the tile shape and `[4:1]` the input type of `tmac`.
    Tile,
    /// `[0]` the fence flag of a barrier.
    Bar,
    /// `[0]` UNI of `bra`, reserved in OpenXIMX 0.1.
    Bra,
    /// `[7:0]` the function of an extension unit.
    Xop,
}

/// The values a SUB field may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SubValues {
    /// The listed codes; every other code of the field is reserved (E812).
    Codes(&'static [(u8, &'static str)]),
    /// A type, coded by [`TY_CODES`].
    Type,
    /// Any value 0-255.
    Any,
}

/// One field of a SUB layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SubField {
    /// The highest bit of the field in SUB.
    pub(crate) hi: u8,
    /// The lowest bit.
    pub(crate) lo: u8,
    /// What the field holds.
    pub(crate) name: &'static str,
    /// Its values.
    pub(crate) values: SubValues,
}

const fn field(hi: u8, lo: u8, name: &'static str, values: SubValues) -> SubField {
    SubField { hi, lo, name, values }
}

impl SubLayout {
    /// Every layout, in the order of spec section 8.3.2's table.
    pub(crate) const ALL: [SubLayout; 14] = [
        SubLayout::Zero,
        SubLayout::Hi,
        SubLayout::SrcTy,
        SubLayout::Cmp,
        SubLayout::Space,
        SubLayout::Atom,
        SubLayout::RedOp,
        SubLayout::Scan,
        SubLayout::Vote,
        SubLayout::Shfl,
        SubLayout::Tile,
        SubLayout::Bar,
        SubLayout::Bra,
        SubLayout::Xop,
    ];

    /// The layout's name in the opcode map: `0`, `HI`, `SRCTY`, ...
    pub(crate) const fn name(self) -> &'static str {
        match self {
            SubLayout::Zero => "0",
            SubLayout::Hi => "HI",
            SubLayout::SrcTy => "SRCTY",
            SubLayout::Cmp => "CMP",
            SubLayout::Space => "SPACE",
            SubLayout::Atom => "ATOM",
            SubLayout::RedOp => "REDOP",
            SubLayout::Scan => "SCAN",
            SubLayout::Vote => "VOTE",
            SubLayout::Shfl => "SHFL",
            SubLayout::Tile => "TILE",
            SubLayout::Bar => "BAR",
            SubLayout::Bra => "BRA",
            SubLayout::Xop => "XOP",
        }
    }

    /// The layout's fields, lowest bits first. Every SUB bit outside them
    /// MUST be 0 (E816, spec R8.7).
    pub(crate) const fn fields(self) -> &'static [SubField] {
        match self {
            SubLayout::Zero => &[],
            SubLayout::Hi => HI_FIELDS,
            SubLayout::SrcTy => SRCTY_FIELDS,
            SubLayout::Cmp => CMP_FIELDS,
            SubLayout::Space => SPACE_FIELDS,
            SubLayout::Atom => ATOM_FIELDS,
            SubLayout::RedOp => REDOP_FIELDS,
            SubLayout::Scan => SCAN_FIELDS,
            SubLayout::Vote => VOTE_FIELDS,
            SubLayout::Shfl => SHFL_FIELDS,
            SubLayout::Tile => TILE_FIELDS,
            SubLayout::Bar => BAR_FIELDS,
            SubLayout::Bra => BRA_FIELDS,
            SubLayout::Xop => XOP_FIELDS,
        }
    }
}

const HI_FIELDS: &[SubField] = &[field(0, 0, "HI", SubValues::Codes(&[(0, "`mul`"), (1, "`mul.hi`")]))];
const SRCTY_FIELDS: &[SubField] = &[field(3, 0, "second type", SubValues::Type)];
const CMP_FIELDS: &[SubField] = &[field(3, 0, "comparison", SubValues::Codes(CMP_CODES))];
const SPACE_FIELDS: &[SubField] = &[field(1, 0, "space", SubValues::Codes(SPACE_CODES))];
const ATOM_FIELDS: &[SubField] = &[
    field(2, 0, "operation", SubValues::Codes(ATOM_OP_CODES)),
    field(5, 4, "space", SubValues::Codes(ATOM_SPACE_CODES)),
];
const REDOP_FIELDS: &[SubField] = &[field(2, 0, "operation", SubValues::Codes(RED_OP_CODES))];
const SCAN_FIELDS: &[SubField] = &[
    field(2, 0, "operation", SubValues::Codes(RED_OP_CODES)),
    field(3, 3, "EXCL", SubValues::Codes(&[(0, "inclusive (the default, `.incl`)"), (1, "exclusive (`.excl`)")])),
];
const VOTE_FIELDS: &[SubField] = &[field(1, 0, "mode", SubValues::Codes(VOTE_CODES))];
const SHFL_FIELDS: &[SubField] = &[field(1, 0, "mode", SubValues::Codes(SHFL_CODES))];
const TILE_FIELDS: &[SubField] =
    &[field(0, 0, "shape", SubValues::Codes(TILE_CODES)), field(4, 1, "input type", SubValues::Type)];
const BAR_FIELDS: &[SubField] = &[field(
    0,
    0,
    "FENCE",
    SubValues::Codes(&[(0, "no memory fence"), (1, "the barrier is also a fence at the scope in MEM.SCOPE")]),
)];
const BRA_FIELDS: &[SubField] = &[field(0, 0, "UNI", SubValues::Codes(&[(0, "the only value in OpenXIMX 0.1")]))];
const XOP_FIELDS: &[SubField] = &[field(7, 0, "function", SubValues::Any)];

/// Declares a code table: the spelling of each code of a field, in code
/// order, and the code of each IR value.
macro_rules! code_table {
    ($(#[$meta:meta])* $table:ident, $code_of:ident: $ty:ident { $($variant:ident = $code:literal,)* }) => {
        $(#[$meta])*
        pub(crate) const $table: &[(u8, &str)] = &[$(($code, $ty::$variant.name())),*];

        #[doc = concat!("The code of a `", stringify!($ty), "` in its field (`", stringify!($table), "`).")]
        pub(crate) const fn $code_of(v: $ty) -> u8 {
            match v { $($ty::$variant => $code,)* }
        }
    };
}

code_table! {
    /// TY (spec section 8.4.1); 13-15 are reserved.
    TY_CODES, ty_code: Ty {
        U32 = 0, S32 = 1, F32 = 2, B32 = 3, U8 = 4, S8 = 5, U16 = 6, S16 = 7,
        F16 = 8, Bf16 = 9, F16x2 = 10, Bf16x2 = 11, B64 = 12,
    }
}

code_table! {
    /// RND (spec section 8.4.2): the rounding direction; 5-7 are reserved.
    RND_CODES, rnd_code: Rnd { None = 0, Rz = 1, Rn = 2, Rm = 3, Rp = 4, }
}

code_table! {
    /// The CMP layout (spec section 8.3.2); 14-15 are reserved.
    CMP_CODES, cmp_code: Cmp {
        Eq = 0, Ne = 1, Lt = 2, Le = 3, Gt = 4, Ge = 5, Equ = 6, Neu = 7,
        Ltu = 8, Leu = 9, Gtu = 10, Geu = 11, Num = 12, Nan = 13,
    }
}

code_table! {
    /// The SPACE layout; 3 is reserved.
    SPACE_CODES, space_code: Space { Global = 0, Local = 1, Arg = 2, }
}

/// The space field of the ATOM layout: SPACE's codes, where `arg` (2) and
/// 3 are reserved.
pub(crate) const ATOM_SPACE_CODES: &[(u8, &str)] = &[(0, "global"), (1, "local")];

code_table! {
    /// The operation field of the ATOM layout.
    ATOM_OP_CODES, atom_op_code: AtomOp {
        Add = 0, Min = 1, Max = 2, Exch = 3, Cas = 4, And = 5, Or = 6, Xor = 7,
    }
}

code_table! {
    /// The REDOP layout and the operation of SCAN; 3-7 are reserved (the
    /// codes are ATOM's, so `and`, `or` and `xor` can be added at 5-7).
    RED_OP_CODES, red_op_code: RedOp { Add = 0, Min = 1, Max = 2, }
}

code_table! {
    /// The VOTE layout; 3 is reserved.
    VOTE_CODES, vote_code: VoteMode { Any = 0, All = 1, Ballot = 2, }
}

code_table! {
    /// The SHFL layout.
    SHFL_CODES, shfl_code: ShflMode { Idx = 0, Up = 1, Down = 2, Xor = 3, }
}

code_table! {
    /// The shape field of the TILE layout.
    TILE_CODES, tile_code: Tile { M8n8k8 = 0, M16n16k16 = 1, }
}

/// The code of the HI field of the HI layout (`HI_FIELDS` spells the codes
/// for the opcode map).
pub(crate) const fn mul_part_code(p: MulPart) -> u8 {
    match p {
        MulPart::Lo => 0,
        MulPart::Hi => 1,
    }
}

/// The code of the EXCL field of the SCAN layout: inclusive, the default,
/// is 0.
pub(crate) const fn scan_kind_code(k: ScanKind) -> u8 {
    match k {
        ScanKind::Incl => 0,
        ScanKind::Excl => 1,
    }
}

/// The code of the FENCE field of the BAR layout.
pub(crate) const fn fence_code(f: BarrierFence) -> u8 {
    match f {
        BarrierFence::Plain => 0,
        BarrierFence::Fenced => 1,
    }
}

code_table! {
    /// MEM.SCOPE (spec section 8.4.5). The code order differs from the
    /// order of scope widths: 0 is the default, `dev`.
    SCOPE_CODES, scope_code: Scope { Dev = 0, Sg = 1, Wg = 2, Sys = 3, }
}

/// The 3-bit operand kind code of a slot (spec section 8.5.2); 0 is
/// "none". A channel has no code in container 1.0: kind 7 is reserved
/// (spec section 8.8.8).
pub(crate) const fn kind_code(kind: Kind) -> Option<u8> {
    match kind {
        Kind::Reg => Some(1),
        Kind::Pred | Kind::PredNeg => Some(2),
        Kind::Sreg => Some(3),
        Kind::Imm => Some(4),
        Kind::Mem => Some(5),
        Kind::Vec => Some(6),
        Kind::Chan => None,
    }
}

/// The MEM class of an opcode (spec R8.13): which MEM fields it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MemClass {
    /// No MEM field: MEM is 0.
    None,
    /// `ld`: order, SCOPE and the L2 hint.
    Load,
    /// `st`: order and SCOPE.
    Store,
    /// `atom`, `atom.noret`: order (all order bits 0 is relaxed) and SCOPE.
    Atomic,
    /// `fence`: order and SCOPE.
    Fence,
    /// `barrier.wait`, `barrier.arrive`: SCOPE when SUB.FENCE is 1.
    Barrier,
}

impl MemClass {
    /// Every class, in the order of spec R8.13's table.
    pub(crate) const ALL: [MemClass; 6] =
        [MemClass::None, MemClass::Load, MemClass::Store, MemClass::Atomic, MemClass::Fence, MemClass::Barrier];

    /// The class's name in spec R8.13.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            MemClass::None => "none",
            MemClass::Load => "load",
            MemClass::Store => "store",
            MemClass::Atomic => "atomic",
            MemClass::Fence => "fence",
            MemClass::Barrier => "barrier",
        }
    }

    /// The MEM fields of the class, in words.
    pub(crate) const fn fields(self) -> &'static str {
        match self {
            MemClass::None => "none: MEM is 0",
            MemClass::Load => "order (ACQ, REL, SC, RLX), SCOPE and L2",
            MemClass::Store | MemClass::Fence => "order (ACQ, REL, SC, RLX) and SCOPE",
            MemClass::Atomic => "order (ACQ, REL, SC; all 0 is relaxed, RLX is E816) and SCOPE",
            MemClass::Barrier => "SCOPE when SUB.FENCE = 1, otherwise none",
        }
    }
}

/// Where the register count of a vector operand comes from (spec section
/// 8.5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CountSource {
    /// The entry takes no vector operand.
    None,
    /// The data slot (D of `ld`, S1 of `st`) holds 2^VN registers.
    VecWidth,
    /// The destination of `sgvote.ballot.b64` holds 2 registers.
    Pair,
    /// Byte *s* of LIT holds `count - 1` of the vector in slot *s* (D, S0,
    /// S1, S2): `tmac`, `xop`.
    LitBytes,
}

impl CountSource {
    /// The source in words, as the opcode map's notes give it.
    pub(crate) const fn describe(self) -> &'static str {
        match self {
            CountSource::None => "none (no vector operand)",
            CountSource::VecWidth => "2^VN registers in the data slot",
            CountSource::Pair => "2 registers, implied by TY = `b64`",
            CountSource::LitBytes => "LIT bytes: byte s holds count - 1 of the vector in slot s (D, S0, S1, S2)",
        }
    }
}

/// What the literal word LIT (`w3`) of an instruction holds (spec section
/// 8.6, rule 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LitUse {
    /// Nothing: LIT is 0.
    Unused,
    /// The first literal operand in slot order (field 0xFF); further
    /// literals take literal-pool entries.
    FirstLiteral,
    /// The offset of the memory operand, `sext32(LIT)`; for `ld.arg` the
    /// parameter index.
    MemOffset,
    /// The branch offset in instruction words, `sext32(LIT)`.
    BranchOffset,
    /// The vector counts ([`CountSource::LitBytes`]).
    VectorCounts,
}

impl LitUse {
    /// The use in words.
    pub(crate) const fn describe(self) -> &'static str {
        match self {
            LitUse::Unused => "unused: LIT = 0",
            LitUse::FirstLiteral => "the first literal operand (field 0xFF); further literals from the literal pool",
            LitUse::MemOffset => "the memory offset, sext32(LIT)",
            LitUse::BranchOffset => "the branch offset in instruction words, sext32(LIT), relative to the branch",
            LitUse::VectorCounts => "the vector counts, one byte per slot (count - 1)",
        }
    }
}

/// The encoding columns of one table entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Encoding {
    /// The major opcode.
    pub(crate) opc: OpcAssign,
    /// The class in the opcode map.
    pub(crate) class: InstrClass,
    /// The SUB layout.
    pub(crate) sub: SubLayout,
    /// The MEM class.
    pub(crate) mem: MemClass,
    /// True if RND is a field of the instruction (`cvt`); otherwise RND
    /// MUST be 0 (spec R8.9).
    pub(crate) rnd: bool,
    /// True if VN is a field (`ld`, `st`); otherwise VN MUST be 0 (spec
    /// R8.12).
    pub(crate) vn: bool,
    /// Where vector counts come from.
    pub(crate) count: CountSource,
    /// What this instruction allows of its SUB layout's codes beyond the
    /// layout's own reserved codes, and the stage-B rule that refuses the
    /// rest; empty when every code of the layout is valid.
    pub(crate) sub_note: &'static str,
    /// What LIT holds for this instruction beyond [`LitUse::describe`]
    /// (`ld.arg`: the parameter index); usually empty.
    pub(crate) lit_note: &'static str,
}

impl Encoding {
    /// An encoding with no MEM, RND, VN or vector field.
    pub(crate) const fn plain(opc: u8, class: InstrClass, sub: SubLayout) -> Encoding {
        Encoding {
            opc: OpcAssign::Fixed(opc),
            class,
            sub,
            mem: MemClass::None,
            rnd: false,
            vn: false,
            count: CountSource::None,
            sub_note: "",
            lit_note: "",
        }
    }

    /// The same encoding with a note on the SUB codes this instruction
    /// allows.
    pub(crate) const fn sub_note(self, sub_note: &'static str) -> Encoding {
        Encoding { sub_note, ..self }
    }

    /// The same encoding with a note on what LIT holds.
    pub(crate) const fn lit_note(self, lit_note: &'static str) -> Encoding {
        Encoding { lit_note, ..self }
    }

    /// The same encoding with MEM class `mem`.
    pub(crate) const fn mem(self, mem: MemClass) -> Encoding {
        Encoding { mem, ..self }
    }

    /// The same encoding with the given vector count source.
    pub(crate) const fn count(self, count: CountSource) -> Encoding {
        Encoding { count, ..self }
    }
}

/// The reserved major opcodes that hold a note in the opcode map, besides
/// the opcodes [`OpcAssign::Held`] entries hold: (first, last, note).
pub(crate) const RESERVED_NOTES: &[(u8, u8, &str)] = &[
    (0x4B, 0x4F, "reserved (planned: `mbar.*`)"),
    (0x5D, 0x5F, "reserved (planned: `sgsync` at 0x5D)"),
    (0x65, 0x7F, "reserved for future standard opcodes"),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Each table lists every value of its IR enum once, with distinct
    /// codes in increasing order, and agrees with its `*_code` function.
    #[test]
    fn code_tables_are_complete_and_ordered() {
        fn check<T: Copy>(table: &[(u8, &str)], all: &[T], code: fn(T) -> u8, name: fn(T) -> &'static str) {
            assert_eq!(table.len(), all.len());
            assert!(table.windows(2).all(|w| w[0].0 < w[1].0), "codes increase");
            for &v in all {
                assert!(table.contains(&(code(v), name(v))), "{}", name(v));
            }
        }
        check(TY_CODES, Ty::ALL, ty_code, Ty::name);
        check(RND_CODES, Rnd::ALL, rnd_code, Rnd::name);
        check(CMP_CODES, Cmp::ALL, cmp_code, Cmp::name);
        check(SPACE_CODES, Space::ALL, space_code, Space::name);
        check(ATOM_OP_CODES, AtomOp::ALL, atom_op_code, AtomOp::name);
        check(RED_OP_CODES, RedOp::ALL, red_op_code, RedOp::name);
        check(VOTE_CODES, VoteMode::ALL, vote_code, VoteMode::name);
        check(SHFL_CODES, ShflMode::ALL, shfl_code, ShflMode::name);
        check(TILE_CODES, Tile::ALL, tile_code, Tile::name);
        check(SCOPE_CODES, Scope::ALL, scope_code, Scope::name);
        // The fields whose codes the layouts spell out themselves.
        let codes = |f: &SubField| match f.values {
            SubValues::Codes(c) => c.iter().map(|&(v, _)| v).collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        assert_eq!(codes(&HI_FIELDS[0]), MulPart::ALL.iter().map(|&p| mul_part_code(p)).collect::<Vec<_>>());
        assert_eq!(codes(&SCAN_FIELDS[1]), ScanKind::ALL.iter().map(|&k| scan_kind_code(k)).collect::<Vec<_>>());
        assert_eq!(codes(&BAR_FIELDS[0]), BarrierFence::ALL.iter().map(|&f| fence_code(f)).collect::<Vec<_>>());
        // Spec section 8.4.1 and 8.4.5 pin a few codes.
        assert_eq!((ty_code(Ty::B64), scope_code(Scope::Dev), scope_code(Scope::Wg)), (12, 0, 2));
    }

    /// Fields of a layout do not overlap and fit in 8 bits.
    #[test]
    fn sub_fields_fit() {
        for l in SubLayout::ALL {
            let mut used = 0u16;
            for f in l.fields() {
                assert!(f.lo <= f.hi && f.hi < 8, "{}", l.name());
                let bits = ((1u16 << (f.hi - f.lo + 1)) - 1) << f.lo;
                assert_eq!(used & bits, 0, "{}: overlapping fields", l.name());
                used |= bits;
                if let SubValues::Codes(c) = f.values {
                    assert!(c.iter().all(|&(v, _)| u16::from(v) < 1 << (f.hi - f.lo + 1)), "{}", l.name());
                }
            }
        }
        assert_eq!(kind_code(Kind::PredNeg), Some(2));
        assert_eq!(kind_code(Kind::Chan), None);
    }
}
