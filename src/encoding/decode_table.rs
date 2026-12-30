// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The decode table `DECODE` (spec section 8.9.2) and the SUB field codec,
//! generated from the instruction tables at build time.
//!
//! **One source of truth.** Every number here comes from `src/tables/`:
//! the major opcode, SUB layout, MEM class, RND and VN fields and vector
//! count source of each entry (`tables/encoding.rs`), its operand
//! signature, and the code of every SUB value. The link from a table entry
//! to its IR variant, the entry's *template* (the [`Opcode`] with its
//! sub-fields at their first code), is `tables/index.rs`'s, which also
//! gives [`crate::tables::info`] its O(1) lookup.
//!
//! [`ENTRIES`] and [`DECODE`] are statics computed by `const fn`s, so the
//! tables are checked while the crate compiles: an entry without an
//! encoding, or two entries claiming one major opcode, stop the build with
//! a message (`tables/index.rs` stops it for an entry without a template
//! and a template without an entry).
//!
//! Decoding an opcode is one array access (`DECODE[opc]`) and one access to
//! the entry; decoding SUB reads at most two fields and one 16-entry
//! reverse array per field. Nothing allocates.

use super::fault::WordFault;
use crate::ir::opcode::{Opcode, XopUnit};
use crate::ir::types::{
    AtomOp, BarrierFence, Cmp, MulPart, RedOp, Rnd, ScanKind, Scope, ShflMode, Space, Tile, Ty, VecWidth, VoteMode,
};
use crate::ir::Instr;
use crate::tables::encoding::{
    atom_op_code, cmp_code, fence_code, kind_code, mul_part_code, red_op_code, rnd_code, scan_kind_code, scope_code,
    shfl_code, space_code, tile_code, ty_code, vote_code, CountSource, Encoding, LitUse, OpcAssign, SubLayout,
    SubValues, XOP_BASE,
};
use crate::tables::field_codes::vn_code;
use crate::tables::index::{template_index, INFO, TEMPLATES};
use crate::tables::{Kind, KindSet};

/// The operand-kind codes 1-6 of spec section 8.5.2 and the table kinds
/// each one stands for (kind 2 is a predicate, negated or not).
const CODED_KINDS: [Kind; 8] =
    [Kind::Reg, Kind::Pred, Kind::PredNeg, Kind::Sreg, Kind::Imm, Kind::Mem, Kind::Vec, Kind::Chan];

/// The kind code of a memory operand (spec section 8.5.2).
pub(crate) const KIND_MEM: u8 = 5;
/// The kind code of a literal operand.
pub(crate) const KIND_LIT: u8 = 4;
/// The kind code of a register vector.
pub(crate) const KIND_VEC: u8 = 6;
/// The reserved kind code (a resource index of a later version; E812).
pub(crate) const KIND_RESERVED: u8 = 7;

/// One instruction's row of the decode table: what stage A needs to turn a
/// word into IR fields, and what the encoder needs to do the reverse.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry {
    /// The IR variant, its sub-fields at code 0.
    pub(crate) template: Opcode,
    /// The entry's encoding columns.
    pub(crate) enc: Encoding,
    /// What LIT holds (spec section 8.6, rule 4).
    pub(crate) lit: LitUse,
    /// Per slot D, S0-S3, a mask of the kind codes the signature allows:
    /// bit `k` for kind `k`, bit 0 when the slot may be empty.
    pub(crate) kinds: [u8; 5],
    /// The slot of the vector whose count is 2^VN (`ld`: D, `st`: S1): the
    /// first slot whose signature has a vector; 5 when none.
    pub(crate) vec_slot: usize,
}

/// The kind-code mask of a slot's kind set.
const fn kind_mask(set: KindSet) -> u8 {
    let mut m = if set.allows_none() { 1 } else { 0 };
    let mut i = 0;
    while i < CODED_KINDS.len() {
        if set.has(CODED_KINDS[i]) {
            if let Some(c) = kind_code(CODED_KINDS[i]) {
                m |= 1 << c;
            }
        }
        i += 1;
    }
    m
}

const fn build_entries() -> [Entry; TEMPLATES.len()] {
    let placeholder = Entry {
        template: Opcode::Nop,
        enc: Encoding::plain(0, crate::ir::InstrClass::Control, SubLayout::Zero),
        lit: LitUse::Unused,
        kinds: [0; 5],
        vec_slot: 5,
    };
    let mut out = [placeholder; TEMPLATES.len()];
    let mut t = 0;
    while t < TEMPLATES.len() {
        let template = TEMPLATES[t];
        let info = INFO[t];
        let Some(enc) = info.encoding else {
            panic!("a table entry has no encoding columns");
        };
        let mut kinds = [0u8; 5];
        let mut vec_slot = 5;
        let mut s = 0;
        while s < 5 {
            kinds[s] = kind_mask(info.signature[s]);
            if vec_slot == 5 && info.signature[s].has(Kind::Vec) {
                vec_slot = s;
            }
            s += 1;
        }
        out[t] = Entry { template, enc, lit: info.lit_use(), kinds, vec_slot };
        t += 1;
    }
    out
}

/// One row per table entry, in template order.
pub(crate) static ENTRIES: [Entry; TEMPLATES.len()] = build_entries();

const fn build_decode() -> [Option<u8>; 256] {
    let entries = build_entries();
    let mut table = [None; 256];
    let mut t = 0;
    assert!(entries.len() < 255, "the decode table indexes entries with a u8");
    while t < entries.len() {
        let (lo, hi) = match entries[t].enc.opc {
            OpcAssign::Fixed(n) => (n as usize, n as usize),
            OpcAssign::Held(_) => (1, 0),
            OpcAssign::Extension => (XOP_BASE as usize, 0xFF),
        };
        let mut opc = lo;
        while opc <= hi {
            assert!(table[opc].is_none(), "two table entries claim one major opcode");
            // At most 255 entries, checked below.
            #[allow(clippy::cast_possible_truncation, reason = "t < 255 (asserted)")]
            let index = t as u8;
            table[opc] = Some(index);
            opc += 1;
        }
        t += 1;
    }
    assert!(table[0].is_none(), "OPC 0x00 is illegal (spec R8.22)");
    table
}

/// `DECODE`: the entry of each major opcode, as an index into [`ENTRIES`];
/// `None` for 0x00, every reserved value and the held 0x60-0x64 (E810).
pub(crate) static DECODE: [Option<u8>; 256] = build_decode();

/// The entry of major opcode `opc`, if it is assigned.
#[inline]
pub(crate) fn decode_entry(opc: u8) -> Option<&'static Entry> {
    DECODE[usize::from(opc)].map(|t| &ENTRIES[usize::from(t)])
}

/// The entry of an IR opcode.
#[inline]
pub(crate) fn entry_of(op: Opcode) -> &'static Entry {
    &ENTRIES[template_index(op)]
}

/// Declares a reverse lookup: the value of each code of a code table.
macro_rules! by_code {
    ($(#[$meta:meta])* $name:ident: $ty:ident, $code:ident, $len:literal) => {
        $(#[$meta])*
        static $name: [Option<$ty>; $len] = {
            let mut t = [None; $len];
            let mut i = 0;
            while i < $ty::ALL.len() {
                t[$code($ty::ALL[i]) as usize] = Some($ty::ALL[i]);
                i += 1;
            }
            t
        };
    };
}

by_code!(/// TY codes (spec section 8.4.1).
    TY_BY_CODE: Ty, ty_code, 16);
by_code!(/// RND codes (spec section 8.4.2).
    RND_BY_CODE: Rnd, rnd_code, 8);
by_code!(/// SCOPE codes (spec section 8.4.5).
    SCOPE_BY_CODE: Scope, scope_code, 4);
by_code!(/// VN codes (spec section 8.4.4).
    VN_BY_CODE: VecWidth, vn_code, 4);
by_code!(CMP_BY_CODE: Cmp, cmp_code, 16);
by_code!(SPACE_BY_CODE: Space, space_code, 4);
by_code!(ATOM_BY_CODE: AtomOp, atom_op_code, 8);
by_code!(RED_BY_CODE: RedOp, red_op_code, 8);
by_code!(VOTE_BY_CODE: VoteMode, vote_code, 4);
by_code!(SHFL_BY_CODE: ShflMode, shfl_code, 4);
by_code!(TILE_BY_CODE: Tile, tile_code, 2);
by_code!(MUL_BY_CODE: MulPart, mul_part_code, 2);
by_code!(SCAN_BY_CODE: ScanKind, scan_kind_code, 2);
by_code!(FENCE_BY_CODE: BarrierFence, fence_code, 2);

/// Reads `table[code]`, `None` past the end.
#[inline]
fn lookup<T: Copy>(table: &[Option<T>], code: u32) -> Option<T> {
    table.get(code as usize).copied().flatten()
}

/// The type of TY code `code`, or `None` for 13-15.
#[inline]
pub(crate) fn ty_of(code: u32) -> Option<Ty> {
    lookup(&TY_BY_CODE, code)
}

/// The rounding direction of RND code `code`, or `None` for 5-7.
#[inline]
pub(crate) fn rnd_of(code: u32) -> Option<Rnd> {
    lookup(&RND_BY_CODE, code)
}

/// The scope of MEM.SCOPE code `code` (every 2-bit code is assigned).
#[inline]
pub(crate) fn scope_of(code: u32) -> Option<Scope> {
    lookup(&SCOPE_BY_CODE, code)
}

/// The vector width of VN code `code`, or `None` for 3.
#[inline]
pub(crate) fn vn_of(code: u32) -> Option<VecWidth> {
    lookup(&VN_BY_CODE, code)
}

/// The SUB byte of an instruction: its sub-field codes placed in the fields
/// of its entry's layout (spec section 8.3.2).
pub(crate) fn encode_sub(entry: &Entry, instr: &Instr) -> u8 {
    use Opcode as O;
    let ty2 = instr.ty2().map_or(0, ty_code);
    // The values of the layout's fields, in the order `fields()` lists them.
    let values: [u8; 2] = match instr.opcode() {
        O::Cvt | O::Dot4 => [ty2, 0],
        O::Mul(p) => [mul_part_code(p), 0],
        O::Cmp(c) => [cmp_code(c), 0],
        O::Ld(s) | O::St(s) => [space_code(s), 0],
        O::Atom(s, a) | O::AtomNoret(s, a) => [atom_op_code(a), space_code(s)],
        O::WgReduce(r) | O::SgReduce(r) => [red_op_code(r), 0],
        O::WgScan(r, k) | O::SgScan(r, k) => [red_op_code(r), scan_kind_code(k)],
        O::SgVote(v) => [vote_code(v), 0],
        O::SgShuffle(m) => [shfl_code(m), 0],
        O::Tmac(t) => [tile_code(t), ty2],
        O::BarrierWait(f) | O::BarrierArrive(f) => [fence_code(f), 0],
        O::Xop { func, .. } => [func, 0],
        _ => [0, 0],
    };
    entry.enc.sub.fields().iter().zip(values).fold(0, |sub, (f, v)| sub | (v << f.lo))
}

/// The opcode and second type a SUB byte denotes under `entry`'s layout
/// (spec section 8.3.2, R8.7), for major opcode `opc`.
///
/// # Errors
///
/// E812 for a reserved code in a field of the layout (fields are checked
/// lowest first); E816 for a set bit outside every field.
pub(crate) fn decode_sub(entry: &Entry, opc: u8, sub: u8) -> Result<(Opcode, Option<Ty>), WordFault> {
    use Opcode as O;
    let mut values = [0u8; 2];
    let mut used = 0u8;
    for (i, f) in entry.enc.sub.fields().iter().enumerate() {
        let mask = u8::MAX >> (7 - (f.hi - f.lo));
        let v = (sub >> f.lo) & mask;
        used |= mask << f.lo;
        let ok = match f.values {
            SubValues::Codes(codes) => codes.iter().any(|&(c, _)| c == v),
            SubValues::Type => ty_of(u32::from(v)).is_some(),
            SubValues::Any => true,
        };
        if !ok {
            return Err(WordFault::Reserved { field: f.name, value: u32::from(v) });
        }
        if let Some(slot) = values.get_mut(i) {
            *slot = v;
        }
    }
    if sub & !used != 0 {
        return Err(WordFault::NonZero { field: "SUB bits outside the layout", value: u32::from(sub & !used) });
    }
    let [a, b] = values.map(u32::from);
    // The field checks above admit only assigned codes, so every lookup
    // below succeeds; a `None` would still be reported, never unwrapped.
    let reserved = |field: &'static str, value: u32| WordFault::Reserved { field, value };
    let ty2 = |v: u32| ty_of(v).ok_or(reserved("second type", v));
    let op = match entry.template {
        O::Cvt => return Ok((O::Cvt, Some(ty2(a)?))),
        O::Dot4 => return Ok((O::Dot4, Some(ty2(a)?))),
        O::Tmac(_) => {
            let tile = lookup(&TILE_BY_CODE, a).ok_or(reserved("shape", a))?;
            return Ok((O::Tmac(tile), Some(ty2(b)?)));
        }
        O::Mul(_) => O::Mul(lookup(&MUL_BY_CODE, a).ok_or(reserved("HI", a))?),
        O::Cmp(_) => O::Cmp(lookup(&CMP_BY_CODE, a).ok_or(reserved("comparison", a))?),
        O::Ld(_) => O::Ld(lookup(&SPACE_BY_CODE, a).ok_or(reserved("space", a))?),
        O::St(_) => O::St(lookup(&SPACE_BY_CODE, a).ok_or(reserved("space", a))?),
        O::Atom(..) | O::AtomNoret(..) => {
            let op = lookup(&ATOM_BY_CODE, a).ok_or(reserved("operation", a))?;
            let space = lookup(&SPACE_BY_CODE, b).ok_or(reserved("space", b))?;
            if matches!(entry.template, O::Atom(..)) {
                O::Atom(space, op)
            } else {
                O::AtomNoret(space, op)
            }
        }
        O::WgReduce(_) => O::WgReduce(lookup(&RED_BY_CODE, a).ok_or(reserved("operation", a))?),
        O::SgReduce(_) => O::SgReduce(lookup(&RED_BY_CODE, a).ok_or(reserved("operation", a))?),
        O::WgScan(..) | O::SgScan(..) => {
            let r = lookup(&RED_BY_CODE, a).ok_or(reserved("operation", a))?;
            let k = lookup(&SCAN_BY_CODE, b).ok_or(reserved("EXCL", b))?;
            if matches!(entry.template, O::WgScan(..)) {
                O::WgScan(r, k)
            } else {
                O::SgScan(r, k)
            }
        }
        O::SgVote(_) => O::SgVote(lookup(&VOTE_BY_CODE, a).ok_or(reserved("mode", a))?),
        O::SgShuffle(_) => O::SgShuffle(lookup(&SHFL_BY_CODE, a).ok_or(reserved("mode", a))?),
        O::BarrierWait(_) => O::BarrierWait(lookup(&FENCE_BY_CODE, a).ok_or(reserved("FENCE", a))?),
        O::BarrierArrive(_) => O::BarrierArrive(lookup(&FENCE_BY_CODE, a).ok_or(reserved("FENCE", a))?),
        O::Xop { .. } => O::Xop { unit: XopUnit(opc.wrapping_sub(XOP_BASE)), func: values[0] },
        other => other,
    };
    Ok((op, None))
}

/// The register count of a vector operand (kind 6) in slot `slot` (spec
/// section 8.5.4): 2^VN for the data slot of `ld` and `st`, 2 for the
/// destination of `sgvote.ballot`, `LIT` byte `slot` plus one for `tmac`
/// and `xop`, else 1 (a vector the signature does not allow is E813 before
/// this is asked).
#[inline]
pub(crate) fn vector_count(entry: &Entry, slot: usize, vn: u32, lit: u32) -> u32 {
    match entry.enc.count {
        CountSource::VecWidth if slot == entry.vec_slot => 1 << vn,
        CountSource::Pair if slot == 0 => 2,
        CountSource::LitBytes if slot < 4 => ((lit >> (8 * slot)) & 0xFF) + 1,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_has_one_row_and_the_opcode_map_matches() {
        assert_eq!(ENTRIES.len(), crate::tables::entries().count());
        for e in &ENTRIES {
            assert_eq!(entry_of(e.template).template.mnemonic(), e.template.mnemonic());
            match e.enc.opc {
                OpcAssign::Fixed(n) => {
                    assert_eq!(decode_entry(n).map(|x| x.template.mnemonic()), Some(e.template.mnemonic()));
                }
                OpcAssign::Held(n) => assert!(decode_entry(n).is_none(), "{} is held", e.template.mnemonic()),
                OpcAssign::Extension => {
                    assert!((XOP_BASE..=0xFF).all(|n| decode_entry(n).map(|x| x.template.mnemonic()) == Some("xop")));
                }
            }
        }
        // Spec section 8.3.1: 54 standard opcodes plus the 128 of `xop`.
        assert_eq!(DECODE.iter().filter(|e| e.is_some()).count(), 54 + 128);
        assert!(decode_entry(0x00).is_none() && decode_entry(0x0F).is_none() && decode_entry(0x60).is_none());
    }

    #[test]
    fn kind_masks_and_vector_slots() {
        let ld = entry_of(Opcode::Ld(Space::Global));
        assert_eq!(ld.kinds[0], 1 << 1 | 1 << KIND_VEC);
        assert_eq!(ld.kinds[1], 1 << KIND_MEM);
        assert_eq!(ld.kinds[2], 1, "an empty slot allows only kind 0");
        assert_eq!(ld.vec_slot, 0);
        assert_eq!(entry_of(Opcode::St(Space::Global)).vec_slot, 2);
        let sel = entry_of(Opcode::Sel);
        assert_eq!(sel.kinds[3], 1 << 2, "a negatable predicate is kind 2");
        assert_eq!(entry_of(Opcode::Add).kinds[1], 1 << 1 | 1 << 3 | 1 << KIND_LIT);
        for e in &ENTRIES {
            assert!(e.kinds.iter().all(|m| m & (1 << KIND_RESERVED) == 0), "kind 7 is reserved");
        }
    }

    #[test]
    fn reverse_tables_invert_the_code_tables() {
        for &t in Ty::ALL {
            assert_eq!(ty_of(u32::from(ty_code(t))), Some(t));
        }
        assert_eq!(ty_of(13), None);
        assert_eq!(rnd_of(5), None);
        assert_eq!(vn_of(3), None);
        for w in [VecWidth::X1, VecWidth::X2, VecWidth::X4] {
            assert_eq!(vn_of(u32::from(vn_code(w))), Some(w));
        }
        for &s in Scope::ALL {
            assert_eq!(scope_of(u32::from(scope_code(s))), Some(s));
        }
    }

    /// Every opcode with every sub-field value survives SUB and back.
    #[test]
    fn sub_round_trips_for_every_opcode() {
        let mut n = 0;
        for op in crate::tables::tests::every_opcode() {
            if matches!(op, Opcode::Atom(Space::Arg, _) | Opcode::AtomNoret(Space::Arg, _)) {
                continue; // no encoding: the ATOM layout reserves `arg`
            }
            let e = entry_of(op);
            let ty2 = match op {
                Opcode::Cvt => Some(Ty::F32),
                Opcode::Dot4 => Some(Ty::S8),
                Opcode::Tmac(_) => Some(Ty::Bf16),
                _ => None,
            };
            let mut b = Instr::build(op);
            if let Some(t) = ty2 {
                b = b.ty2(t);
            }
            let sub = encode_sub(e, &b.peek());
            let opc = match e.enc.opc {
                OpcAssign::Fixed(n) => n,
                OpcAssign::Held(_) => continue,
                OpcAssign::Extension => match op {
                    Opcode::Xop { unit, .. } => XOP_BASE + unit.0,
                    _ => XOP_BASE,
                },
            };
            assert_eq!(decode_sub(e, opc, sub), Ok((op, ty2)), "{op:?}");
            n += 1;
        }
        assert!(n > 100, "{n}");
    }
}
