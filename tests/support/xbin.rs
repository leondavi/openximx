// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! `.xbin` helpers for the encoding tests, written from spec chapter 8
//! alone and independent of the crate's encoder: a reader of the section
//! table, a bit-by-bit CRC-32, patching of words and fields with the CRC
//! fixed afterwards, and a hand encoder of instruction words that uses
//! only the layout table of spec section 8.2.2. So a test that compares the
//! crate's output with these cannot pass because the crate agrees with
//! itself.

#![allow(dead_code, reason = "each test binary uses a different part of the support")]
#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test support: a panic is a test failure")]
#![allow(clippy::cast_possible_truncation, reason = "file offsets of small test files")]

use openximx::ir::Module;
use openximx::{assemble, encode, AsmOptions, SourceFile};

// The reader and patcher themselves are the conformance runner's
// (`openximx::conform::xbin`, written from spec chapter 8 alone); these
// wrappers give the tests infallible forms.
use openximx::conform::xbin;

/// The CRC-32 of PNG over `bytes` with the header's `crc32` field read as
/// zero (spec section 8.8.2).
pub fn crc32(bytes: &[u8]) -> u32 {
    xbin::crc32(bytes)
}

/// Rewrites the header's CRC after a patch.
pub fn fix_crc(bytes: &mut [u8]) {
    xbin::fix_crc(bytes);
}

pub fn put_u32(b: &mut [u8], at: usize, v: u32) {
    xbin::put(b, at, 4, u64::from(v)).unwrap();
}

pub fn put_u64(b: &mut [u8], at: usize, v: u64) {
    xbin::put(b, at, 8, v).unwrap();
}

/// The section-table entry of kind `tag`: (entry offset, section offset,
/// size).
pub fn section(b: &[u8], tag: [u8; 4]) -> Option<(usize, usize, usize)> {
    xbin::section(b, tag)
}

/// The instruction words of the file's `CODE` section, each as `[w0, w1,
/// w2, w3]`.
pub fn words(b: &[u8]) -> Vec<[u32; 4]> {
    xbin::words(b).expect("a CODE section")
}

/// The 32-bit values of the file's `LITS` section.
pub fn pool(b: &[u8]) -> Vec<u32> {
    xbin::pool(b)
}

/// Replaces word `i` of `CODE` and fixes the CRC.
pub fn set_word(b: &mut [u8], i: usize, w: [u32; 4]) {
    xbin::set_word(b, i, w).unwrap();
    fix_crc(b);
}

/// Sets bits `[lo + width - 1 : lo]` of 32-bit word `word` of instruction
/// `i` to `value` and fixes the CRC.
pub fn set_field(b: &mut [u8], i: usize, word: usize, lo: u32, width: u32, value: u32) {
    xbin::set_field(b, i, word, lo, width, value).unwrap();
    fix_crc(b);
}

/// The module of `text`, which must assemble.
pub fn module(text: &str) -> Module {
    assemble(&SourceFile::new("t.ximx", text), &AsmOptions::default()).unwrap_or_else(|e| panic!("{e}\n{text}")).module
}

/// `.ximx 0.1` and one kernel `t` with these instruction lines.
pub fn kernel_text(lines: &str) -> String {
    format!(".ximx 0.1\n.kernel t\n{lines}\n")
}

/// The encoded file of a kernel `t` with these instruction lines.
pub fn encoded(lines: &str) -> Vec<u8> {
    encode(&module(&kernel_text(lines))).unwrap_or_else(|e| panic!("{e}\n{lines}"))
}

/// The fields of one instruction word, by their names in spec section
/// 8.2.2. Unset fields are 0.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hand {
    pub opc: u32,
    pub sub: u32,
    pub ty: u32,
    pub rnd: u32,
    pub g: u32,
    pub gn: u32,
    pub gp: u32,
    pub vn: u32,
    pub mem: u32,
    /// `K_D`, `K_S0`-`K_S3`.
    pub kind: [u32; 5],
    /// `F_D`, `F_S0`-`F_S3`.
    pub field: [u32; 5],
    pub lit: u32,
}

impl Hand {
    /// The four words, from the layout of spec section 8.2.2 only.
    pub fn words(self) -> [u32; 4] {
        let w0 = self.opc
            | self.sub << 8
            | self.ty << 16
            | self.rnd << 20
            | self.g << 23
            | self.gn << 24
            | self.gp << 25
            | self.vn << 28;
        let [kd, k0, k1, k2, k3] = self.kind;
        let [fd, f0, f1, f2, f3] = self.field;
        let w1 = self.mem | kd << 8 | k0 << 11 | k1 << 14 | k2 << 17 | k3 << 20 | f3 << 23;
        let w2 = fd | f0 << 8 | f1 << 16 | f2 << 24;
        [w0, w1, w2, self.lit]
    }
}

/// A file of the sections `STRS`, `KERN`, `CODE` and `extra` (tag,
/// REQUIRED flag, contents), each 16-byte aligned, with a valid header and
/// CRC: hostile files whose kernel table is written by hand.
pub fn container(strs: &[u8], kern: &[u8], code: &[u8], extra: &[([u8; 4], u32, &[u8])]) -> Vec<u8> {
    let mut secs: Vec<([u8; 4], u32, &[u8])> = vec![(*b"STRS", 1, strs), (*b"KERN", 1, kern), (*b"CODE", 1, code)];
    secs.extend_from_slice(extra);
    let mut off = 64 + 24 * secs.len() as u64;
    let mut offs = Vec::new();
    for (_, _, d) in &secs {
        off = off.div_ceil(16) * 16;
        offs.push(off);
        off += d.len() as u64;
    }
    let mut b = vec![0u8; off as usize];
    b[..8].copy_from_slice(b"\x89XBIN\r\n\x1a");
    b[8] = 1;
    b[13] = 1;
    put_u32(&mut b, 16, secs.len() as u32);
    put_u64(&mut b, 24, off);
    put_u64(&mut b, 32, 64);
    for (i, ((tag, req, d), o)) in secs.iter().zip(&offs).enumerate() {
        let e = 64 + 24 * i;
        b[e..e + 4].copy_from_slice(tag);
        put_u32(&mut b, e + 4, *req);
        put_u64(&mut b, e + 8, *o);
        put_u64(&mut b, e + 16, d.len() as u64);
        b[*o as usize..*o as usize + d.len()].copy_from_slice(d);
    }
    fix_crc(&mut b);
    b
}

/// A kernel-table entry with a name offset, a `CODE` range and an `XOPS`
/// range; every other field 0.
pub fn kernel_entry(name: u32, code: (u32, u32), xops: (u32, u32)) -> Vec<u8> {
    let mut e = vec![0u8; 96];
    put_u32(&mut e, 0, name);
    put_u32(&mut e, 8, code.0);
    put_u32(&mut e, 12, code.1);
    put_u32(&mut e, 40, xops.0);
    put_u32(&mut e, 44, xops.1);
    e
}

/// The word of an unguarded `exit`.
pub const EXIT_WORD: [u8; 16] = [0x41, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
