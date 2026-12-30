// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! One instruction to one word and back (spec sections 8.3-8.6 and 8.9.2):
//! the field codecs, literal placement and the canonical-form checks of
//! stage A.
//!
//! [`encode_instr`] writes the canonical word of an IR instruction (spec
//! R8.21), adding pool literals to its kernel's pool. [`decode_word`] is
//! stage A of the decoder, the pseudocode of spec section 8.9.2: it checks
//! the fields in that order, reports the first failure as a [`WordFault`],
//! and returns the instruction's fields as an [`InstrBuilder`] plus the
//! references that only the whole kernel can check (pool indices, the
//! branch target, the extension unit; spec R8.36 step 9). Stage B, the IR
//! validator, runs when the decoder finishes the builder.
//!
//! Both directions are O(1) and allocation-free per instruction (the
//! encoder's pool grows to at most 255 entries per kernel).
//!
//! Two points where spec section 8.9.2's pseudocode and table R8.22 meet:
//! operand kind 7 is checked before the signature, so it is E812 as R8.22
//! lists it (no signature contains kind 7, so the signature check would
//! otherwise always report E813 first); and the fields of a SUB layout are
//! checked for reserved codes (E812) before the bits outside them (E816).

use super::decode_table::{
    decode_entry, decode_sub, encode_sub, entry_of, rnd_of, scope_of, ty_of, vector_count, vn_of, Entry, KIND_LIT,
    KIND_MEM, KIND_RESERVED, KIND_VEC,
};
use super::fault::WordFault;
use super::limits::{INLINE_LITERAL, MAX_POOL, MAX_VECTOR, NO_BASE};
use super::word::{Word, G, GN, GP, KIND, LIT, MEM, OPC, OPERAND, R0, R1, RND, SUB, TY, VN};
use crate::ids::{Pc, PredId, RegId};
use crate::ir::{
    BarrierFence, Cache, Guard, Instr, InstrBuilder, MemOrder, MemRef, Opcode, Operand, Rnd, Scope, Slot, Sreg, VecRef,
    VecWidth,
};
use crate::tables::encoding::{rnd_code, scope_code, ty_code, CountSource, LitUse, MemClass, OpcAssign, XOP_BASE};
use crate::tables::field_codes::{
    mem_order_bits, mem_order_of, sreg_code, vn_code, MEM_L2, MEM_ORDER_BITS, MEM_RESERVED, MEM_RLX, MEM_SCOPE,
    MEM_SCOPE_SHIFT, SREG_BY_CODE,
};

/// Why an IR instruction has no encoding in container 1.0 (E817, spec
/// R8.34 and R8.38).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// A `chan.*` instruction or a channel operand (programs).
    Channel,
    /// A program special register, `%role`, `%rlid` or `%rsize`.
    ProgramSreg(Sreg),
    /// The kernel needs a 256th distinct pool literal.
    PoolFull,
    /// An extension-unit index the extension range cannot hold, or that
    /// names no unit of the kernel.
    XopUnit(u8),
}

/// The names of the four bytes of LIT that hold vector counts (spec R8.20).
const COUNT_BYTE: [&str; 4] = ["LIT[7:0]", "LIT[15:8]", "LIT[23:16]", "LIT[31:24]"];

/// The canonical word of `instr` at `pc` of a kernel with `xop_units`
/// extension units, adding its pool literals to `pool` (spec R8.21).
///
/// # Errors
///
/// A [`Refusal`] for an instruction container 1.0 cannot hold.
pub(crate) fn encode_instr(instr: &Instr, pc: u32, xop_units: usize, pool: &mut Vec<u32>) -> Result<Word, Refusal> {
    let op = instr.opcode();
    let e = entry_of(op);
    let opc = match (e.enc.opc, op) {
        (OpcAssign::Fixed(n), _) => n,
        (OpcAssign::Extension, Opcode::Xop { unit, .. }) if usize::from(unit.0) < xop_units => {
            XOP_BASE.checked_add(unit.0).ok_or(Refusal::XopUnit(unit.0))?
        }
        (OpcAssign::Extension, Opcode::Xop { unit, .. }) => return Err(Refusal::XopUnit(unit.0)),
        _ => return Err(Refusal::Channel),
    };
    let mut w = Word::default();
    w.set(OPC, u32::from(opc));
    w.set(SUB, u32::from(encode_sub(e, instr)));
    w.set(TY, u32::from(ty_code(instr.ty())));
    if e.enc.rnd {
        w.set(RND, u32::from(rnd_code(instr.rnd())));
    }
    if let Some(g) = instr.guard() {
        w.set(G, 1);
        w.set(GN, u32::from(g.negated));
        w.set(GP, u32::from(g.pred.get()));
    }
    if e.enc.vn {
        w.set(VN, u32::from(vn_code(instr.width())));
    }
    w.set(MEM, u32::from(encode_mem(e.enc.mem, instr)));

    let slots = instr.slots();
    // What LIT holds (spec section 8.6, rule 4); literals equal to `shared`
    // refer to LIT instead of the pool.
    let shared = match e.lit {
        LitUse::MemOffset => slots.iter().find_map(|o| match o {
            Some(Operand::Mem(m)) => Some(m.offset.cast_unsigned()),
            _ => None,
        }),
        LitUse::FirstLiteral => slots.iter().find_map(|o| match o {
            Some(Operand::Imm(v)) => Some(*v),
            _ => None,
        }),
        LitUse::VectorCounts | LitUse::BranchOffset | LitUse::Unused => None,
    };
    let lit = match e.lit {
        LitUse::VectorCounts => slots.iter().take(4).enumerate().fold(0, |acc, (s, o)| match o {
            Some(Operand::Vec(v)) => acc | (u32::from(v.count() - 1) << (8 * s)),
            _ => acc,
        }),
        LitUse::BranchOffset => {
            let target = instr.target().map_or(0, |t| i64::from(t.0));
            // Targets and PCs are below 2^24, so the offset fits in 32 bits.
            i32::try_from(target - i64::from(pc)).unwrap_or(0).cast_unsigned()
        }
        _ => shared.unwrap_or(0),
    };
    w.set(LIT, lit);
    for (s, operand) in slots.iter().enumerate() {
        if let Some(o) = *operand {
            let (kind, field) = operand_code(o, shared, pool)?;
            w.set(KIND[s], u32::from(kind));
            w.set(OPERAND[s], u32::from(field));
        }
    }
    Ok(w)
}

/// The kind code and field of an operand (spec section 8.5.2). A literal
/// equal to `shared` refers to LIT; any other takes a pool entry.
fn operand_code(o: Operand, shared: Option<u32>, pool: &mut Vec<u32>) -> Result<(u8, u8), Refusal> {
    Ok(match o {
        Operand::Reg(r) => (1, r.get()),
        Operand::Pred { pred, negated } => (2, pred.get() | (u8::from(negated) << 3)),
        Operand::Sreg(s) => (3, sreg_code(s).ok_or(Refusal::ProgramSreg(s))?),
        Operand::Imm(v) if shared == Some(v) => (KIND_LIT, INLINE_LITERAL),
        Operand::Imm(v) => (KIND_LIT, pool_index(pool, v)?),
        Operand::Mem(m) => (KIND_MEM, m.base.map_or(NO_BASE, RegId::get)),
        Operand::Vec(v) => (KIND_VEC, v.first().get()),
        Operand::Chan(_) => return Err(Refusal::Channel),
    })
}

/// The pool index of `value`, added if new: pool entries are distinct and in
/// first-use order (spec section 8.6, rule 4). A linear search of at most
/// 255 entries.
fn pool_index(pool: &mut Vec<u32>, value: u32) -> Result<u8, Refusal> {
    let i = match pool.iter().position(|&v| v == value) {
        Some(i) => i,
        None if pool.len() < MAX_POOL => {
            pool.push(value);
            pool.len() - 1
        }
        None => return Err(Refusal::PoolFull),
    };
    u8::try_from(i).map_err(|_| Refusal::PoolFull)
}

/// The MEM byte of an instruction of MEM class `class` (spec section 8.4.5,
/// R8.13, R8.14).
fn encode_mem(class: MemClass, instr: &Instr) -> u8 {
    let scope = scope_code(instr.scope()) << MEM_SCOPE_SHIFT;
    let order = mem_order_bits(instr.order());
    match class {
        MemClass::None => 0,
        MemClass::Load => order | scope | if instr.cache() == Cache::L2Only { MEM_L2 } else { 0 },
        MemClass::Store | MemClass::Fence => order | scope,
        MemClass::Atomic => (if instr.order() == MemOrder::Relaxed { 0 } else { order }) | scope,
        MemClass::Barrier => match instr.opcode() {
            Opcode::BarrierWait(BarrierFence::Fenced) | Opcode::BarrierArrive(BarrierFence::Fenced) => scope,
            _ => 0,
        },
    }
}

/// The order, scope and cache hint a MEM byte denotes for an instruction of
/// MEM class `class` and opcode `op` (spec section 8.4.5).
fn decode_mem(class: MemClass, op: Opcode, mem: u8) -> Result<(MemOrder, Scope, Cache), WordFault> {
    if mem & MEM_RESERVED != 0 {
        return Err(WordFault::Reserved { field: "MEM bit 6", value: 1 });
    }
    let order = mem_order_of(mem).ok_or(WordFault::Reserved {
        field: "MEM order bits (ACQ, REL, SC, RLX)",
        value: u32::from(mem & MEM_ORDER_BITS),
    })?;
    let scope_bits = u32::from((mem & MEM_SCOPE) >> MEM_SCOPE_SHIFT);
    let scope = scope_of(scope_bits).ok_or(WordFault::Reserved { field: "MEM.SCOPE", value: scope_bits })?;
    let nonzero = |field: &'static str, value: u8| Err(WordFault::NonZero { field, value: u32::from(value) });
    let l2 = mem & MEM_L2;
    match class {
        MemClass::None if mem != 0 => nonzero("MEM", mem),
        MemClass::None => Ok((MemOrder::Weak, Scope::Dev, Cache::Default)),
        MemClass::Load => Ok((order, scope, if l2 == 0 { Cache::Default } else { Cache::L2Only })),
        MemClass::Store | MemClass::Fence | MemClass::Atomic | MemClass::Barrier if l2 != 0 => nonzero("MEM.L2", 1),
        MemClass::Store | MemClass::Fence => Ok((order, scope, Cache::Default)),
        MemClass::Atomic if mem & MEM_RLX != 0 => {
            nonzero("MEM.RLX (an atomic encodes its default relaxed order as all order bits 0)", 1)
        }
        MemClass::Atomic => {
            Ok((if order == MemOrder::Weak { MemOrder::Relaxed } else { order }, scope, Cache::Default))
        }
        MemClass::Barrier if mem & MEM_ORDER_BITS != 0 => {
            nonzero("MEM order bits (a barrier has none)", mem & MEM_ORDER_BITS)
        }
        MemClass::Barrier => {
            let fenced =
                matches!(op, Opcode::BarrierWait(BarrierFence::Fenced) | Opcode::BarrierArrive(BarrierFence::Fenced));
            if fenced || scope_bits == 0 {
                Ok((MemOrder::Weak, scope, Cache::Default))
            } else {
                nonzero("MEM.SCOPE (a barrier has a scope only with SUB.FENCE = 1)", mem & MEM_SCOPE)
            }
        }
    }
}

/// A word after stage A: the instruction's fields, and the references that
/// step 9 of spec R8.36 checks against the whole kernel.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Decoded {
    /// The instruction's fields. A pool literal past the pool holds 0 until
    /// step 9 reports it, and a branch target is set by step 9.
    pub(crate) builder: InstrBuilder,
    /// The pool index each slot's literal refers to; [`INLINE_LITERAL`]
    /// where the slot holds no pool literal.
    pub(crate) pool_refs: [u8; 5],
    /// `pc + sext32(LIT)` of a `bra`, not yet checked against the kernel.
    pub(crate) target: Option<i64>,
    /// The extension unit `OPC - 0x80` of an `xop`, not yet checked.
    pub(crate) unit: Option<u8>,
}

/// Stage A: decodes word `w` at `pc` of a kernel whose literal pool is
/// `pool` (spec section 8.9.2).
///
/// # Errors
///
/// The first field that fails, in the order of the pseudocode: E810 to
/// E813 and E816 (E814 and E815 are step 9's).
pub(crate) fn decode_word(w: Word, pc: u32, pool: &[u32]) -> Result<Decoded, WordFault> {
    let opc = w.byte(OPC);
    let e = decode_entry(opc).ok_or(WordFault::Opcode(opc))?;
    if w.get(R0) != 0 || w.get(R1) != 0 {
        return Err(WordFault::ReservedBits);
    }
    let (op, ty2) = decode_sub(e, opc, w.byte(SUB))?;
    let ty = ty_of(w.get(TY)).ok_or(WordFault::Reserved { field: "TY", value: w.get(TY) })?;
    let rnd = match (e.enc.rnd, w.get(RND)) {
        (true, r) => rnd_of(r).ok_or(WordFault::Reserved { field: "RND", value: r })?,
        (false, 0) => Rnd::None,
        (false, r) => return Err(WordFault::NonZero { field: "RND", value: r }),
    };
    let vn = w.get(VN);
    let width = match (e.enc.vn, vn) {
        (true, v) => vn_of(v).ok_or(WordFault::Reserved { field: "VN", value: v })?,
        (false, 0) => VecWidth::X1,
        (false, v) => return Err(WordFault::NonZero { field: "VN", value: v }),
    };
    let (order, scope, cache) = decode_mem(e.enc.mem, op, w.byte(MEM))?;
    let guard = match (w.get(G), w.get(GN), w.get(GP)) {
        (0, 0, 0) => None,
        (0, gn, gp) => return Err(WordFault::NonZero { field: "GN and GP without G", value: gn | gp << 1 }),
        (_, gn, gp) => Some(Guard {
            pred: u8::try_from(gp).ok().and_then(PredId::new).ok_or(WordFault::Reserved { field: "GP", value: gp })?,
            negated: gn != 0,
        }),
    };
    let lit = w.get(LIT);
    let mut b = Instr::build(op).ty(ty).rnd(rnd).order(order).scope(scope).cache(cache).width(width);
    if let Some(t) = ty2 {
        b = b.ty2(t);
    }
    if let Some(g) = guard {
        b = b.guard(g);
    }
    let mut pool_refs = [INLINE_LITERAL; 5];
    let mut kinds = [0u8; 5];
    let mut lit_used = matches!(e.lit, LitUse::MemOffset | LitUse::VectorCounts | LitUse::BranchOffset);
    for (s, slot) in Slot::ALL.into_iter().enumerate() {
        let kind = w.byte(KIND[s]);
        kinds[s] = kind;
        if kind == KIND_RESERVED {
            return Err(WordFault::Reserved { field: KIND[s].name, value: u32::from(kind) });
        }
        if e.kinds[s] & (1 << kind) == 0 {
            return Err(WordFault::Kind { slot, kind });
        }
        let field = w.byte(OPERAND[s]);
        if let Some(o) = decode_operand(e, s, kind, field, w, pool)? {
            if kind == KIND_LIT {
                if field == INLINE_LITERAL {
                    lit_used = true;
                } else {
                    pool_refs[s] = field;
                }
            }
            b = b.operand(slot, o);
        }
    }
    if e.enc.count == CountSource::LitBytes {
        for (s, name) in COUNT_BYTE.into_iter().enumerate() {
            let byte = (lit >> (8 * s)) & 0xFF;
            if kinds[s] != KIND_VEC && byte != 0 {
                return Err(WordFault::NonZero { field: name, value: byte });
            }
        }
    }
    if !lit_used && lit != 0 {
        return Err(WordFault::NonZero { field: "LIT", value: lit });
    }
    check_literals(e, kinds, pool_refs, lit, pool)?;
    let target = (op == Opcode::Bra).then(|| i64::from(pc) + i64::from(lit.cast_signed()));
    let unit = match op {
        Opcode::Xop { unit, .. } => Some(unit.0),
        _ => None,
    };
    Ok(Decoded { builder: b, pool_refs, target, unit })
}

/// The operand of kind `kind` with field `field` in slot `s` of word `w`
/// (spec section 8.5.2); `None` for an empty slot. A pool literal past the
/// pool reads 0 until step 9 reports it.
fn decode_operand(
    e: &Entry,
    s: usize,
    kind: u8,
    field: u8,
    w: Word,
    pool: &[u32],
) -> Result<Option<Operand>, WordFault> {
    let reserved = |value: u32| WordFault::Reserved { field: OPERAND[s].name, value };
    let reg = |f: u8| RegId::new(f).ok_or(reserved(u32::from(f)));
    let lit = w.get(LIT);
    Ok(Some(match kind {
        0 if field != 0 => return Err(WordFault::NonZero { field: OPERAND[s].name, value: u32::from(field) }),
        0 => return Ok(None),
        1 => Operand::Reg(reg(field)?),
        2 => {
            let pred = PredId::new(field & 0x7).filter(|_| field & 0xF0 == 0).ok_or(reserved(u32::from(field)))?;
            Operand::Pred { pred, negated: field & 0x8 != 0 }
        }
        3 => Operand::Sreg(SREG_BY_CODE[usize::from(field)].ok_or(reserved(u32::from(field)))?),
        KIND_LIT if field == INLINE_LITERAL => Operand::Imm(lit),
        KIND_LIT => Operand::Imm(pool.get(usize::from(field)).copied().unwrap_or(0)),
        KIND_MEM => Operand::Mem(MemRef {
            base: if field == NO_BASE { None } else { Some(reg(field)?) },
            offset: lit.cast_signed(),
        }),
        _ => {
            let first = reg(field)?;
            let count = vector_count(e, s, w.get(VN), lit);
            if count > MAX_VECTOR {
                return Err(WordFault::Reserved { field: "vector count", value: count });
            }
            let v = u8::try_from(count).ok().and_then(|c| VecRef::new(first, c));
            Operand::Vec(v.ok_or(WordFault::Reserved { field: "vector end (past r254)", value: count })?)
        }
    }))
}

/// The literal-placement rule of spec section 8.6, rule 4, within one word:
/// the first literal takes LIT when no memory offset does, and a literal
/// equal to LIT refers to it. (The pool's first-use order spans the kernel;
/// the decoder checks it in step 9.)
fn check_literals(e: &Entry, kinds: [u8; 5], pool_refs: [u8; 5], lit: u32, pool: &[u32]) -> Result<(), WordFault> {
    let mut first = true;
    for (s, slot) in Slot::ALL.into_iter().enumerate() {
        if kinds[s] != KIND_LIT {
            continue;
        }
        let in_pool = pool_refs[s] != INLINE_LITERAL;
        if first && in_pool && e.lit == LitUse::FirstLiteral {
            return Err(WordFault::Placement { slot, rule: "the first literal operand takes LIT (field 0xFF)" });
        }
        if in_pool && pool.get(usize::from(pool_refs[s])) == Some(&lit) {
            return Err(WordFault::Placement { slot, rule: "a literal equal to LIT refers to LIT (field 0xFF)" });
        }
        first = false;
    }
    Ok(())
}

/// Sets the checked branch target of a decoded `bra`.
pub(crate) fn with_target(d: &Decoded, target: u32) -> InstrBuilder {
    d.builder.target(Pc(target))
}

#[cfg(test)]
mod tests;
