// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The encoder against values computed without it:
//!
//! - the worked examples of spec section 8.10, byte for byte as the spec
//!   prints them (computed there by the independent `spec/tools/enc-examples.py`);
//! - a sample of instructions of every format, hand-encoded here from the
//!   layout table of spec section 8.2.2 and the code tables of sections
//!   8.3-8.5, written as numbers in this file ([`Hand`]), so the crate's
//!   tables cannot validate themselves.
//!
//! Each case also decodes back to the same instruction.

mod support;

use openximx::diag::codes;
use openximx::{decode, encode, to_text, DecodeOptions};
use support::xbin::{encoded, kernel_text, module, pool, set_word, words, Hand};

/// The bytes of word `w` in file order.
fn bytes_of(w: [u32; 4]) -> Vec<u8> {
    w.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// Parses `"04 00 01 00  00 49 ..."`.
fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
}

/// Asserts that instruction `pc` of kernel `t` with `lines` encodes to
/// `want`, and that the file decodes to the same module.
fn assert_word(lines: &str, pc: usize, want: [u32; 4]) {
    let b = encoded(lines);
    let got = words(&b)[pc];
    assert_eq!(got, want, "{lines}\n got {got:08X?}\nwant {want:08X?}");
    let back = decode(&b, DecodeOptions::new().check_canonical(true)).unwrap();
    assert_eq!(to_text(&back), to_text(&module(&kernel_text(lines))));
}

// --- Spec section 8.10 -----------------------------------------------------

#[test]
fn example_1_add() {
    let b = encoded("    add.s32 r3, r1, r2");
    assert_eq!(words(&b)[0], [0x0001_0004, 0x0000_4900, 0x0002_0103, 0]);
    assert_eq!(bytes_of(words(&b)[0]), hex("04 00 01 00  00 49 00 00  03 01 02 00  00 00 00 00"));
}

#[test]
fn example_2_guarded_acquire_load() {
    let b = encoded("    @!p1 ld.global.acquire.wg.u32 r5, [r2+16]");
    assert_eq!(words(&b)[0], [0x0380_0030, 0x0000_2911, 0x0000_0205, 0x10]);
    assert_eq!(bytes_of(words(&b)[0]), hex("30 00 80 03  11 29 00 00  05 02 00 00  10 00 00 00"));
}

#[test]
fn example_3_backward_branch() {
    // `LOOP` at pc 4, `bra LOOP` at pc 10, and the guarded form at pc 10 of
    // a second kernel.
    let body = |guard: &str| {
        let mut s = String::from("    nop\n    nop\n    nop\n    nop\nLOOP:\n");
        s += &"    nop\n".repeat(6);
        s.push_str("    ");
        s.push_str(guard);
        s.push_str("bra LOOP\n    exit");
        s
    };
    let b = encoded(&body(""));
    assert_eq!(words(&b)[10], [0x40, 0, 0, 0xFFFF_FFFA]);
    assert_eq!(bytes_of(words(&b)[10]), hex("40 00 00 00  00 00 00 00  00 00 00 00  FA FF FF FF"));
    assert_eq!(words(&encoded(&body("@p0 ")))[10], [0x0080_0040, 0, 0, 0xFFFF_FFFA]);
}

#[test]
fn example_4_second_literal_in_the_pool() {
    for text in ["    fma.f32 r0, r1, 2.0, 3.0", "    fma.rn.f32 r0, r1, 2.0, 3.0"] {
        let b = encoded(text);
        assert_eq!(words(&b)[0], [0x0002_0008, 0x0009_0900, 0x00FF_0100, 0x4000_0000], "{text}");
        assert_eq!(bytes_of(words(&b)[0]), hex("08 00 02 00  00 09 09 00  00 01 FF 00  00 00 00 40"));
        assert_eq!(pool(&b), [0x4040_0000]);
    }
}

#[test]
fn example_5_all_zero_and_all_ones_words() {
    let mut b = encoded("    exit");
    set_word(&mut b, 0, [0; 4]);
    assert_eq!(decode(&b, DecodeOptions::new()).unwrap_err().first().code(), codes::E810);
    set_word(&mut b, 0, [u32::MAX; 4]);
    assert_eq!(decode(&b, DecodeOptions::new()).unwrap_err().first().code(), codes::E811);
}

#[test]
fn example_6_cvt_round_to_integral() {
    for text in ["    cvt.rni.s32.f32 r2, r1", "    cvt.rn.s32.f32 r2, r1"] {
        let b = encoded(text);
        assert_eq!(words(&b)[0], [0x0021_0203, 0x0000_0900, 0x0000_0102, 0], "{text}");
        assert_eq!(bytes_of(words(&b)[0]), hex("03 02 21 00  00 09 00 00  02 01 00 00  00 00 00 00"));
    }
}

#[test]
fn example_7_ballot_b64() {
    let b = encoded("    sgvote.ballot.b64 {r4, r5}, p1");
    assert_eq!(words(&b)[0], [0x000C_0258, 0x0000_1600, 0x0000_0104, 0]);
    assert_eq!(bytes_of(words(&b)[0]), hex("58 02 0C 00  00 16 00 00  04 01 00 00  00 00 00 00"));
}

#[test]
fn example_8_tmac() {
    let b = encoded("    tmac.m8n8k8.f32.f16 {r8..r9}, {r0}, {r1}, {r8..r9}");
    assert_eq!(words(&b)[0], [0x0002_105C, 0x000D_B600, 0x0801_0008, 0x0100_0001]);
    assert_eq!(bytes_of(words(&b)[0]), hex("5C 10 02 00  00 B6 0D 00  08 00 01 08  01 00 00 01"));
    let b = encoded("    tmac.m8n8k8.f32.bf16 {r8..r9}, r0, r1, {r8..r9}");
    assert_eq!(words(&b)[0][0], 0x0002_125C, "the bf16 form no longer collides");
}

#[test]
fn example_9_fenced_barrier() {
    let b = encoded("    barrier.wait.dev 1");
    assert_eq!(words(&b)[0], [0x0000_0148, 0x0000_2000, 0x0000_FF00, 1]);
    assert_eq!(bytes_of(words(&b)[0]), hex("48 01 00 00  00 20 00 00  00 FF 00 00  01 00 00 00"));
}

#[test]
fn example_10_vector_store() {
    let b = encoded("    st.global.v4.f32 [r8-4], {r4, r5, r6, r7}");
    assert_eq!(words(&b)[0], [0x2002_0031, 0x0001_A800, 0x0004_0800, 0xFFFF_FFFC]);
    assert_eq!(bytes_of(words(&b)[0]), hex("31 00 02 20  00 A8 01 00  00 08 04 00  FC FF FF FF"));
}

// --- Hand-encoded sample ---------------------------------------------------
// Kind codes (spec section 8.5.2): 1 register, 2 predicate, 3 special
// register, 4 literal, 5 memory, 6 vector.

#[test]
fn hand_mov_special_register_and_max_register() {
    let h = Hand { opc: 0x01, kind: [1, 3, 0, 0, 0], field: [1, 0x00, 0, 0, 0], ..Hand::default() };
    assert_word("    mov.u32 r1, %lid.x", 0, h.words());
    let h = Hand { opc: 0x01, kind: [1, 3, 0, 0, 0], field: [254, 0x24, 0, 0, 0], ..Hand::default() };
    assert_word("    mov.u32 r254, %clock", 0, h.words());
    // -0.0 is kept bit for bit (R8.16).
    let h = Hand {
        opc: 0x01,
        ty: 2,
        kind: [1, 4, 0, 0, 0],
        field: [7, 0xFF, 0, 0, 0],
        lit: 0x8000_0000,
        ..Hand::default()
    };
    assert_word("    mov.f32 r7, -0.0", 0, h.words());
}

#[test]
fn hand_sel_with_negated_predicate() {
    let h = Hand {
        opc: 0x02,
        ty: 2,
        kind: [1, 1, 4, 2, 0],
        field: [3, 1, 0xFF, 0x2 | 0x8, 0],
        lit: 0x4020_0000, // 2.5
        ..Hand::default()
    };
    assert_word("    sel.f32 r3, r1, 2.5, !p2", 0, h.words());
}

#[test]
fn hand_mul_hi_and_cmp() {
    let h = Hand { opc: 0x06, sub: 1, ty: 1, kind: [1, 1, 1, 0, 0], field: [4, 5, 6, 0, 0], ..Hand::default() };
    assert_word("    mul.hi.s32 r4, r5, r6", 0, h.words());
    // `ltu` is comparison code 8; the destination is predicate 3.
    let h = Hand { opc: 0x1F, sub: 8, ty: 2, kind: [2, 1, 1, 0, 0], field: [3, 1, 2, 0, 0], ..Hand::default() };
    assert_word("    cmp.ltu.f32 p3, r1, r2", 0, h.words());
}

#[test]
fn hand_cvt_narrow() {
    // f16 <- f32: SUB = SRCTY f32 (2), TY = f16 (8), RND = RN (2).
    let h = Hand { opc: 0x03, sub: 2, ty: 8, rnd: 2, kind: [1, 1, 0, 0, 0], field: [2, 1, 0, 0, 0], ..Hand::default() };
    assert_word("    cvt.rn.f16.f32 r2, r1", 0, h.words());
    // Float -> int without a modifier is RZ (R8.10).
    let h = Hand { opc: 0x03, sub: 2, ty: 0, rnd: 1, kind: [1, 1, 0, 0, 0], field: [2, 1, 0, 0, 0], ..Hand::default() };
    assert_word("    cvt.u32.f32 r2, r1", 0, h.words());
}

#[test]
fn hand_atomics() {
    // cas = operation 4, global = space 0; relaxed is all order bits 0.
    let h = Hand { opc: 0x32, sub: 4, ty: 3, kind: [1, 5, 1, 1, 0], field: [1, 2, 3, 4, 0], lit: 8, ..Hand::default() };
    assert_word("    atom.global.cas.b32 r1, [r2+8], r3, r4", 0, h.words());
    // max = 2, local = 1 in SUB[5:4]; MEM = REL | SCOPE(wg = 2).
    let h = Hand {
        opc: 0x33,
        sub: 2 | 1 << 4,
        ty: 1,
        mem: 0x2 | 2 << 3,
        kind: [0, 5, 1, 0, 0],
        field: [0, 2, 5, 0, 0],
        ..Hand::default()
    };
    assert_word("    atom.noret.local.max.release.wg.s32 [r2], r5", 0, h.words());
}

#[test]
fn hand_memory_forms() {
    // ld.local (SUB 1), .v2 (VN 1), f32; D = vector r4; S0 = memory r1; LIT = 4.
    let h = Hand {
        opc: 0x30,
        sub: 1,
        ty: 2,
        vn: 1,
        kind: [6, 5, 0, 0, 0],
        field: [4, 1, 0, 0, 0],
        lit: 4,
        ..Hand::default()
    };
    assert_word("    ld.local.v2.f32 {r4, r5}, [r1+4]", 0, h.words());
    // ld.arg (SUB 2): no base register (0xFF), LIT is the parameter index.
    let h = Hand { opc: 0x30, sub: 2, kind: [1, 5, 0, 0, 0], field: [0, 0xFF, 0, 0, 0], lit: 3, ..Hand::default() };
    assert_word("    ld.arg.u32 r0, [3]", 0, h.words());
    // .cg is MEM.L2 (bit 2).
    let h = Hand { opc: 0x30, mem: 0x4, kind: [1, 5, 0, 0, 0], field: [1, 2, 0, 0, 0], ..Hand::default() };
    assert_word("    ld.global.cg.u32 r1, [r2]", 0, h.words());
    // A stored literal equal to the offset refers to LIT (rule 4).
    let h = Hand { opc: 0x31, kind: [0, 5, 4, 0, 0], field: [0, 1, 0xFF, 0, 0], lit: 5, ..Hand::default() };
    assert_word("    st.global.u32 [r1+5], 5", 0, h.words());
    // fence.acq_rel.wg: ACQ | REL | SCOPE(wg).
    let h = Hand { opc: 0x34, mem: 0x3 | 2 << 3, ..Hand::default() };
    assert_word("    fence.acq_rel.wg", 0, h.words());
}

#[test]
fn hand_collectives() {
    // min = 1, EXCL = SUB[3].
    let h =
        Hand { opc: 0x5B, sub: 1 | 1 << 3, ty: 1, kind: [1, 1, 0, 0, 0], field: [1, 2, 0, 0, 0], ..Hand::default() };
    assert_word("    sgscan.min.excl.s32 r1, r2", 0, h.words());
    // xor = 3; lane 1 inline, width 16 from pool entry 0.
    let h = Hand { opc: 0x59, sub: 3, kind: [1, 1, 4, 4, 0], field: [1, 2, 0xFF, 0x00, 0], lit: 1, ..Hand::default() };
    let b = encoded("    sgshuffle.xor.u32 r1, r2, 1, 16");
    assert_eq!(words(&b)[0], h.words());
    assert_eq!(pool(&b), [16]);
    let h = Hand { opc: 0x50, sub: 2, kind: [1, 1, 0, 0, 0], field: [1, 2, 0, 0, 0], ..Hand::default() };
    assert_word("    wgreduce.max.u32 r1, r2", 0, h.words());
    // sgvote.any takes no type (TY 0): predicate destination, negated source.
    let h = Hand { opc: 0x58, kind: [2, 2, 0, 0, 0], field: [1, 2 | 8, 0, 0, 0], ..Hand::default() };
    assert_word("    sgvote.any p1, !p2", 0, h.words());
}

#[test]
fn hand_barrier_guard_and_extension() {
    // A plain barrier: SUB 0, MEM 0; the id inline, the count in the pool.
    let h = Hand { opc: 0x49, kind: [0, 4, 4, 0, 0], field: [0, 0xFF, 0x00, 0, 0], lit: 1, ..Hand::default() };
    let b = encoded("    barrier.arrive 1, 64");
    assert_eq!(words(&b)[0], h.words());
    assert_eq!(pool(&b), [64]);
    // @p7 exit: G = 1, GP = 7.
    assert_word("    @p7 exit", 0, Hand { opc: 0x41, g: 1, gp: 7, ..Hand::default() }.words());
    // xop on unit 0 (OPC 0x80), function 7; LIT bytes hold count - 1 of
    // D (4 registers), S0 (1), S1 (2).
    let h =
        Hand { opc: 0x80, sub: 7, kind: [6, 6, 6, 0, 0], field: [0, 4, 5, 0, 0], lit: 3 | 1 << 16, ..Hand::default() };
    assert_word("    xop.mac.7 {r0..r3}, r4, {r5, r6}", 0, h.words());
}

#[test]
fn hand_branch_offsets_at_the_kernel_edges() {
    // A branch to the first instruction from the last, and to the last from
    // the first.
    let b = encoded("TOP:\n    @p0 bra END\n    nop\n    @p1 bra TOP\nEND:\n    exit");
    assert_eq!(words(&b)[0], Hand { opc: 0x40, g: 1, lit: 3, ..Hand::default() }.words());
    assert_eq!(words(&b)[2], Hand { opc: 0x40, g: 1, gp: 1, lit: (-2i32).cast_unsigned(), ..Hand::default() }.words());
}

#[test]
fn encoding_is_a_function_of_the_ir() {
    // Older spellings and dropped modifiers leave no trace (R8.21 rule 3).
    let canonical = encoded("    add.s32 r3, r1, r2\n    ld.global.u32 r1, [r2]\n    exit");
    let older = encoded("    add.s32 r3, r1, r2\n    ld.global.nc.ca.u32 r1, [r2+0]\n    ret");
    assert_eq!(words(&canonical), words(&older));
    assert!(encode(&module(&kernel_text("    exit"))).is_ok());
}
