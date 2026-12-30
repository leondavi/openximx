// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Unit tests of stage A and the instruction encoder: one test per check of
//! the pseudocode of spec section 8.9.2, in its order, and the canonical
//! form of R8.21.

use super::*;
use crate::diag::{codes, Code};
use crate::ir::{AtomOp, Space};

/// The word of `add.u32 r1, r2, r3`, a starting point for patches.
fn add() -> Word {
    let mut w = Word::default();
    w.set(OPC, 0x04);
    w.set(KIND[0], 1);
    w.set(KIND[1], 1);
    w.set(KIND[2], 1);
    w.set(OPERAND[0], 1);
    w.set(OPERAND[1], 2);
    w.set(OPERAND[2], 3);
    w
}

/// `add()` with `f` set to `v`.
fn add_with(f: super::super::word::Field, v: u32) -> Word {
    let mut w = add();
    w.set(f, v);
    w
}

fn code(w: Word, pool: &[u32]) -> Option<Code> {
    decode_word(w, 0, pool).err().map(WordFault::code)
}

fn fault(w: Word) -> Option<WordFault> {
    decode_word(w, 0, &[]).err()
}

#[test]
fn a_valid_word_decodes() {
    let d = decode_word(add(), 0, &[]).unwrap();
    let i = d.builder.finish().unwrap();
    assert_eq!(i.opcode(), Opcode::Add);
    assert_eq!(d.pool_refs, [INLINE_LITERAL; 5]);
    assert_eq!((d.target, d.unit), (None, None));
}

#[test]
fn opcodes_reserved_bits_and_sub() {
    for opc in [0x00u8, 0x0F, 0x1D, 0x27, 0x35, 0x43, 0x4B, 0x53, 0x5D, 0x60, 0x64, 0x65, 0x7F] {
        assert_eq!(fault(add_with(OPC, u32::from(opc))), Some(WordFault::Opcode(opc)), "{opc:#x}");
    }
    assert_eq!(code(add_with(R0, 1), &[]), Some(codes::E811));
    assert_eq!(code(add_with(R1, 1), &[]), Some(codes::E811));
    // R0 is checked before the extension index (spec 8.10, example 5).
    let mut w = add_with(OPC, 0xFF);
    w.set(R0, 3);
    assert_eq!(code(w, &[]), Some(codes::E811));
    // SUB: layout 0 has no fields (E816); CMP 14 is reserved (E812).
    assert_eq!(code(add_with(SUB, 1), &[]), Some(codes::E816));
    let mut cmp = add_with(OPC, 0x1F);
    cmp.set(KIND[0], 2);
    cmp.set(SUB, 14);
    assert_eq!(fault(cmp), Some(WordFault::Reserved { field: "comparison", value: 14 }));
    // BRA UNI = 1 is a reserved code of a field (R8.7), not a stray bit.
    let mut bra = Word::default();
    bra.set(OPC, 0x40);
    bra.set(SUB, 1);
    assert_eq!(code(bra, &[]), Some(codes::E812));
    // A reserved code in a field is reported before a stray bit.
    let mut atom = Word::default();
    atom.set(OPC, 0x32);
    atom.set(SUB, 0b1110_0000);
    assert_eq!(fault(atom), Some(WordFault::Reserved { field: "space", value: 2 }));
}

#[test]
fn type_rounding_and_vector_width_fields() {
    assert_eq!(fault(add_with(TY, 13)), Some(WordFault::Reserved { field: "TY", value: 13 }));
    assert_eq!(fault(add_with(RND, 1)), Some(WordFault::NonZero { field: "RND", value: 1 }));
    assert_eq!(fault(add_with(VN, 1)), Some(WordFault::NonZero { field: "VN", value: 1 }));
    let mut cvt = add_with(OPC, 0x03);
    cvt.set(KIND[2], 0);
    cvt.set(OPERAND[2], 0);
    cvt.set(SUB, 2);
    cvt.set(RND, 5);
    assert_eq!(fault(cvt), Some(WordFault::Reserved { field: "RND", value: 5 }));
    let mut ld = Word::default();
    ld.set(OPC, 0x30);
    ld.set(VN, 3);
    assert_eq!(fault(ld), Some(WordFault::Reserved { field: "VN", value: 3 }));
}

#[test]
fn mem_classes() {
    let mem = |opc: u32, sub: u32, m: u32| {
        let mut w = Word::default();
        w.set(OPC, opc);
        w.set(SUB, sub);
        w.set(MEM, m);
        decode_word(w, 0, &[]).err().map(WordFault::code)
    };
    // Bit 6 and order patterns with no row are E812 in every class.
    assert_eq!(mem(0x04, 0, 0x40), Some(codes::E812));
    assert_eq!(mem(0x30, 0, 0x20), Some(codes::E812), "SC alone");
    assert_eq!(mem(0x30, 0, 0x81), Some(codes::E812), "ACQ with RLX");
    // Fields the class does not have are E816.
    assert_eq!(mem(0x04, 0, 0x01), Some(codes::E816), "class none");
    assert_eq!(mem(0x31, 0, 0x04), Some(codes::E816), "L2 on a store");
    assert_eq!(mem(0x32, 0, 0x80), Some(codes::E816), "RLX on an atomic (R8.14)");
    assert_eq!(mem(0x48, 0, 0x08), Some(codes::E816), "scope on a plain barrier");
    assert_eq!(mem(0x48, 1, 0x01), Some(codes::E816), "order on a fenced barrier");
    // The atomic class reads all order bits 0 as relaxed.
    let atom = Opcode::Atom(Space::Global, AtomOp::Add);
    assert_eq!(decode_mem(MemClass::Atomic, atom, 0), Ok((MemOrder::Relaxed, Scope::Dev, Cache::Default)));
    assert_eq!(
        decode_mem(MemClass::Barrier, Opcode::BarrierWait(BarrierFence::Fenced), 0x18),
        Ok((MemOrder::Weak, Scope::Sys, Cache::Default))
    );
}

#[test]
fn guard_fields() {
    assert_eq!(code(add_with(GN, 1), &[]), Some(codes::E816));
    assert_eq!(code(add_with(GP, 5), &[]), Some(codes::E816));
    let mut w = add_with(G, 1);
    w.set(GP, 7);
    w.set(GN, 1);
    let g = decode_word(w, 0, &[]).unwrap().builder.finish().unwrap().guard().unwrap();
    assert_eq!((g.pred.get(), g.negated), (7, true));
}

#[test]
fn operand_slots() {
    // Kind 7 is reserved (E812) even though no signature has it.
    assert_eq!(fault(add_with(KIND[3], 7)), Some(WordFault::Reserved { field: "K_S2", value: 7 }));
    // A memory operand in a slot of `add` (E813).
    assert_eq!(fault(add_with(KIND[1], 5)), Some(WordFault::Kind { slot: Slot::S0, kind: 5 }));
    // A missing operand is E813 too (kind 0 is not in the signature).
    assert_eq!(fault(add_with(KIND[2], 0)).map(WordFault::code), Some(codes::E813));
    // An empty slot with a non-zero field (E816).
    assert_eq!(fault(add_with(OPERAND[4], 9)), Some(WordFault::NonZero { field: "F_S3", value: 9 }));
    // Register 255 (E812).
    assert_eq!(fault(add_with(OPERAND[1], 255)), Some(WordFault::Reserved { field: "F_S0", value: 255 }));
    // Special-register codes not assigned, or held for programs.
    let mut sreg = add_with(KIND[1], 3);
    for c in [0x03, 0x25, 0x28, 0x2A, 0xFF] {
        sreg.set(OPERAND[1], c);
        assert_eq!(code(sreg, &[]), Some(codes::E812), "{c:#x}");
    }
    // Predicate bits [7:4].
    let mut sel = Word::default();
    sel.set(OPC, 0x02);
    for (s, k) in [1, 1, 1, 2].into_iter().enumerate() {
        sel.set(KIND[s], k);
    }
    sel.set(OPERAND[3], 0x10);
    assert_eq!(code(sel, &[]), Some(codes::E812));
    sel.set(OPERAND[3], 0x0F);
    assert!(decode_word(sel, 0, &[]).is_ok(), "p7, negated");
}

#[test]
fn vector_counts() {
    // xop: D = r0 with LIT byte 0 = 63 (64 registers) is the maximum.
    let mut x = Word::default();
    x.set(OPC, 0x80);
    x.set(KIND[0], 6);
    x.set(KIND[1], 6);
    x.set(LIT, 63);
    assert!(decode_word(x, 0, &[]).is_ok());
    x.set(LIT, 64);
    assert_eq!(fault(x), Some(WordFault::Reserved { field: "vector count", value: 65 }));
    // r200 + 64 registers runs past r254.
    x.set(LIT, 63);
    x.set(OPERAND[0], 200);
    assert_eq!(fault(x).map(WordFault::code), Some(codes::E812));
    // A count byte of an absent slot must be 0.
    x.set(OPERAND[0], 0);
    x.set(LIT, 1 << 24);
    assert_eq!(fault(x), Some(WordFault::NonZero { field: "LIT[31:24]", value: 1 }));
}

#[test]
fn literal_word_and_placement() {
    // An unused LIT (E816).
    assert_eq!(fault(add_with(LIT, 1)), Some(WordFault::NonZero { field: "LIT", value: 1 }));
    // `add r1, r2, <pool 0>` with LIT 0: the first literal must take LIT.
    let mut w = add_with(KIND[2], 4);
    w.set(OPERAND[2], 0);
    assert_eq!(fault(w).map(WordFault::code), Some(codes::E816));
    assert_eq!(code(w, &[7]), Some(codes::E816));
    // `fma r0, r1, LIT, <pool 0>` where the pool value equals LIT.
    let mut fma = Word::default();
    fma.set(OPC, 0x08);
    fma.set(TY, 2);
    for (s, k) in [1, 1, 4, 4].into_iter().enumerate() {
        fma.set(KIND[s], k);
    }
    fma.set(OPERAND[2], 0xFF);
    fma.set(OPERAND[3], 0);
    fma.set(LIT, 9);
    assert_eq!(code(fma, &[9]), Some(codes::E816));
    let d = decode_word(fma, 0, &[10]).unwrap();
    assert_eq!(d.pool_refs, [0xFF, 0xFF, 0xFF, 0, 0xFF]);
    // A pool index past the pool decodes; step 9 reports it (E814).
    fma.set(OPERAND[3], 5);
    assert_eq!(decode_word(fma, 0, &[10]).unwrap().pool_refs[3], 5);
}

#[test]
fn branch_targets_and_units_are_left_to_step_9() {
    let mut bra = Word::default();
    bra.set(OPC, 0x40);
    bra.set(LIT, (-7i32).cast_unsigned());
    assert_eq!(decode_word(bra, 3, &[]).unwrap().target, Some(-4));
    bra.set(LIT, i32::MAX.cast_unsigned());
    assert_eq!(decode_word(bra, u32::MAX, &[]).unwrap().target, Some(i64::from(u32::MAX) + i64::from(i32::MAX)));
    let mut x = Word::default();
    x.set(OPC, 0xC5);
    x.set(KIND[0], 6);
    x.set(KIND[1], 6);
    assert_eq!(decode_word(x, 0, &[]).unwrap().unit, Some(0x45));
}

#[test]
fn encoder_refusals() {
    let mut pool = Vec::new();
    let chan = Instr::build(Opcode::ChanCount);
    assert_eq!(encode_instr(&chan.peek(), 0, 0, &mut pool), Err(Refusal::Channel));
    let x = Instr::build(Opcode::Xop { unit: crate::ir::XopUnit(3), func: 0 });
    assert_eq!(encode_instr(&x.peek(), 0, 3, &mut pool), Err(Refusal::XopUnit(3)));
    pool.extend(0..255);
    assert_eq!(pool_index(&mut pool, 254), Ok(254));
    assert_eq!(pool_index(&mut pool, 999), Err(Refusal::PoolFull));
    let role = Operand::Sreg(Sreg::Role);
    assert_eq!(operand_code(role, None, &mut pool), Err(Refusal::ProgramSreg(Sreg::Role)));
}
