// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Property and fuzz tests of the binary form (spec chapter 8):
//!
//! - `random_valid_modules_round_trip` (proptest): random valid modules,
//!   built through the IR builders with every opcode, operand kind, guard,
//!   memory field, label, hint, line and declaration, satisfy
//!   `decode(encode(m)) == m` and `encode(decode(b)) == b` (R8.1, R8.33);
//! - `accepted_words_are_canonical` (proptest): a word the decoder accepts
//!   re-encodes to itself, so every instruction has exactly one encoding
//!   (R8.2); words are random fields or bit flips of valid words;
//! - `hostile_files_are_rejected_cleanly`: random and mutated files (bit
//!   flips, extreme header, table and kernel-entry values, truncation,
//!   extension; the file size and CRC fixed most of the time so the
//!   structure behind them is reached) never make the decoder panic, and
//!   none takes long. `OPENXIMX_FUZZ_CASES` sets the number of inputs
//!   (default 20,000; a longer run used 1,000,000 in a
//!   release build). The run prints the codes it saw.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    reason = "a test generator: random values are cut to the field they fill on purpose"
)]

mod support;

use openximx::diag::codes;
use openximx::ids::{Pc, PredId, RegId};
use openximx::ir::{
    AtomOp, BarrierFence, Cache, Cmp, Dim, Guard, Hint, Instr, Kernel, KernelMeta, MemOrder, MemRef, Model, ModelSet,
    Module, MulPart, Opcode, Operand, ParamKind, Progress, RedOp, Region, Rnd, ScanKind, Scope, ShflMode, Slot, Space,
    Sreg, Tile, Ty, VecRef, VecWidth, Version, VoteMode, XopUnit,
};
use openximx::tables::{self, Kind};
use openximx::{decode, encode, DecodeOptions};
use proptest::prelude::*;
use std::collections::BTreeMap;
use std::num::NonZeroU8;
use std::time::{Duration, Instant};
use support::xbin::{fix_crc, put_u32, put_u64, set_word, words};

/// xorshift64* (Vigna 2016): a small deterministic generator.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize]
    }
    fn small_u8(&mut self, max: u8) -> u8 {
        let v = if self.chance(70) { self.below(16) } else { self.below(u64::from(max) + 1) };
        u8::try_from(v.min(u64::from(max))).unwrap()
    }
}

/// Every opcode with every sub-field value, except the channel
/// instructions and `xop`, which the generator adds per kernel.
fn opcodes() -> Vec<Opcode> {
    use Opcode as O;
    let mut ops = vec![
        O::Mov,
        O::Sel,
        O::Cvt,
        O::Add,
        O::Sub,
        O::Mad,
        O::Fma,
        O::Div,
        O::Rem,
        O::Neg,
        O::Abs,
        O::Min,
        O::Max,
        O::And,
        O::Or,
        O::Xor,
        O::Not,
        O::Shl,
        O::Shr,
        O::Popcount,
        O::Clz,
        O::Bitrev,
        O::Bfe,
        O::Bfi,
        O::Perm,
        O::Dot4,
        O::Rcp,
        O::Sqrt,
        O::Rsqrt,
        O::Sin,
        O::Cos,
        O::Exp2,
        O::Log2,
        O::Fence,
        O::Bra,
        O::Exit,
        O::Nop,
        O::GridSync,
        O::WgBcast,
    ];
    ops.extend(MulPart::ALL.iter().map(|&p| O::Mul(p)));
    ops.extend(Cmp::ALL.iter().map(|&c| O::Cmp(c)));
    for &sp in Space::ALL {
        ops.extend([O::Ld(sp), O::St(sp)]);
        ops.extend(AtomOp::ALL.iter().flat_map(|&a| [O::Atom(sp, a), O::AtomNoret(sp, a)]));
    }
    ops.extend(BarrierFence::ALL.iter().flat_map(|&f| [O::BarrierWait(f), O::BarrierArrive(f)]));
    for &r in RedOp::ALL {
        ops.extend([O::WgReduce(r), O::SgReduce(r)]);
        ops.extend(ScanKind::ALL.iter().flat_map(|&k| [O::WgScan(r, k), O::SgScan(r, k)]));
    }
    ops.extend(VoteMode::ALL.iter().map(|&v| O::SgVote(v)));
    ops.extend(ShflMode::ALL.iter().map(|&m| O::SgShuffle(m)));
    ops.extend(Tile::ALL.iter().map(|&t| O::Tmac(t)));
    ops
}

/// The special registers container 1.0 encodes.
fn sregs() -> Vec<Sreg> {
    let mut v = Vec::new();
    for d in [Dim::X, Dim::Y, Dim::Z] {
        v.extend([Sreg::Lid(d), Sreg::WgSize(d), Sreg::WgId(d), Sreg::Nwg(d), Sreg::Gid(d)]);
    }
    v.extend([Sreg::Lane, Sreg::SgId, Sreg::SgSize, Sreg::CuId, Sreg::Clock]);
    v
}

/// A random immediate: often small or from a short list (so literals
/// repeat and share LIT or pool entries), sometimes any pattern.
fn imm(rng: &mut Rng) -> u32 {
    match rng.below(4) {
        0 => rng.below(17) as u32,
        1 => rng.pick(&[1, 2, 0x3F80_0000, 0x8000_0000, 0x7FC0_0001, u32::MAX, 0xFFFF]),
        _ => rng.next() as u32,
    }
}

/// A random operand of `kind` for slot `s` of `op`, or `None` if the
/// generator has no value of that kind.
fn operand(rng: &mut Rng, op: Opcode, s: usize, kind: Kind, width: VecWidth) -> Option<Operand> {
    let reg = |rng: &mut Rng| RegId::new(rng.small_u8(254)).unwrap();
    Some(match kind {
        Kind::Reg => Operand::Reg(reg(rng)),
        Kind::Pred => Operand::Pred { pred: PredId::new(rng.below(8) as u8).unwrap(), negated: false },
        Kind::PredNeg => Operand::Pred { pred: PredId::new(rng.below(8) as u8).unwrap(), negated: rng.chance(50) },
        Kind::Sreg => Operand::Sreg(rng.pick(&sregs())),
        Kind::Imm => Operand::Imm(imm(rng)),
        Kind::Mem => {
            let arg = op == Opcode::Ld(Space::Arg);
            let base = if arg || rng.chance(30) { None } else { Some(reg(rng)) };
            let offset = if arg { rng.below(4) as i32 } else { rng.pick(&[0, 4, -4, 16, i32::MIN, i32::MAX, 1024]) };
            Operand::Mem(MemRef { base, offset })
        }
        Kind::Vec => {
            let count = match op {
                Opcode::Ld(_) | Opcode::St(_) => width.count(),
                Opcode::SgVote(_) => 2,
                _ if s < 4 => 1 + rng.small_u8(63),
                _ => return None,
            };
            let first = rng.small_u8(255 - count);
            Operand::Vec(VecRef::new(RegId::new(first).unwrap(), count)?)
        }
        _ => return None,
    })
}

/// A random valid instruction for a kernel of `n` instructions whose `xop`s
/// may use units `0..units`, or `None` after a few rejected tries.
fn instr(rng: &mut Rng, ops: &[Opcode], n: usize, units: usize) -> Option<Instr> {
    for _ in 0..30 {
        let op = if units > 0 && rng.chance(5) {
            Opcode::Xop { unit: XopUnit(rng.below(units as u64) as u8), func: rng.small_u8(255) }
        } else {
            rng.pick(ops)
        };
        let info = tables::info(op);
        let tys: Vec<Ty> = info.types.iter().collect();
        let mut b = Instr::build(op);
        if !tys.is_empty() && rng.chance(80) {
            b = b.ty(rng.pick(&tys));
        }
        if info.type_suffixes == tables::TypeSuffixes::Two {
            b = b.ty2(rng.pick(Ty::ALL));
        }
        if op == Opcode::Cvt {
            b = b.rnd(rng.pick(Rnd::ALL));
        }
        if rng.chance(40) {
            b = b.order(rng.pick(MemOrder::ALL));
        }
        if rng.chance(40) {
            b = b.scope(rng.pick(Scope::ALL));
        }
        if rng.chance(20) {
            b = b.cache(Cache::L2Only);
        }
        let width = if rng.chance(30) { rng.pick(&[VecWidth::X2, VecWidth::X4]) } else { VecWidth::X1 };
        b = b.width(width);
        if rng.chance(25) {
            b = b.guard(Guard { pred: PredId::new(rng.below(8) as u8).unwrap(), negated: rng.chance(50) });
        }
        for (s, slot) in Slot::ALL.into_iter().enumerate() {
            let sig = info.signature[s];
            if sig.is_empty_slot() || (sig.allows_none() && rng.chance(30)) {
                continue;
            }
            let kinds: Vec<Kind> = [Kind::Reg, Kind::Pred, Kind::PredNeg, Kind::Sreg, Kind::Imm, Kind::Mem, Kind::Vec]
                .into_iter()
                .filter(|&k| sig.has(k))
                .collect();
            let o = if kinds.is_empty() {
                None
            } else {
                let k = rng.pick(&kinds);
                operand(rng, op, s, k, width)
            };
            if let Some(o) = o {
                b = b.operand(slot, o);
            }
        }
        if op == Opcode::Bra {
            b = b.target(Pc(rng.below(n as u64) as u32));
        }
        if let Ok(i) = b.finish() {
            return Some(i);
        }
    }
    None
}

/// A random valid kernel named `name`.
fn kernel(rng: &mut Rng, ops: &[Opcode], name: &str) -> Kernel {
    loop {
        let n = 1 + rng.below(40) as usize;
        // Units are numbered in first-use order (R8.30): an `xop` uses a
        // unit already named or the next one.
        let max_units = rng.below(5) as usize;
        let mut k = Kernel::build(name);
        let mut line = u32::from(!rng.chance(20));
        for _ in 0..n {
            let used = k.xop_unit_count();
            let Some(i) = instr(rng, ops, n, (used + 1).min(max_units)) else { continue };
            if let Opcode::Xop { unit, .. } = i.opcode() {
                if usize::from(unit.0) == used {
                    k.xop_unit(&format!("u{used}"));
                }
            }
            if line > 0 && rng.chance(60) {
                line += 1 + rng.below(3) as u32;
            }
            k.push(i, line);
        }
        let ends =
            k.instrs().last().is_some_and(|i| matches!(i.opcode(), Opcode::Exit | Opcode::Bra) && i.guard().is_none());
        if !ends {
            k.push(Instr::build(Opcode::Exit).finish().unwrap(), line);
        }
        let len = k.len();
        let mut pcs: Vec<u32> = (0..rng.below(6)).map(|_| rng.below(len as u64 + 1) as u32).collect();
        pcs.sort_unstable();
        for (j, pc) in pcs.into_iter().enumerate() {
            k.label(format!("L{j}"), Pc(pc));
        }
        let bras: Vec<usize> =
            k.instrs().iter().enumerate().filter(|(_, i)| i.opcode() == Opcode::Bra).map(|(p, _)| p).collect();
        for pc in bras {
            if rng.chance(50) {
                k.hint(Pc::from_index(pc), Hint::Region(rng.pick(&[Region::Thin, Region::Wide])));
            }
        }
        let mut models = ModelSet::ANY;
        for &m in &Model::ALL {
            if rng.chance(20) {
                models = models.with(m);
            }
        }
        let meta = KernelMeta {
            regs: if rng.chance(50) { NonZeroU8::new(255) } else { None },
            local_bytes: if rng.chance(50) { 0 } else { rng.next() as u32 },
            params: rng.chance(40).then(|| (0..4).map(|_| rng.pick(&ParamKind::ALL)).collect()),
            models,
            progress: if rng.chance(30) { Progress::Sg } else { Progress::Default },
        };
        if let Ok(k) = k.meta(meta).finish() {
            return k;
        }
    }
}

/// A random valid module of 1-4 kernels.
fn random_module(seed: u64) -> Module {
    let mut rng = Rng::new(seed);
    let ops = opcodes();
    let mut m = Module::new(Version { major: 0, minor: 1 });
    for i in 0..=rng.below(4) {
        m.push_kernel(kernel(&mut rng, &ops, &format!("k{i}"))).unwrap();
    }
    m
}

fn same_module(a: &Module, b: &Module) -> bool {
    a.eq_except_lines(b) && a.kernels().iter().zip(b.kernels()).all(|(x, y)| x.lines() == y.lines())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, .. ProptestConfig::default() })]

    #[test]
    fn random_valid_modules_round_trip(seed in any::<u64>()) {
        let m = random_module(seed);
        let bytes = encode(&m).unwrap();
        let back = decode(&bytes, DecodeOptions::new().check_canonical(true)).unwrap();
        prop_assert!(same_module(&m, &back), "seed {seed}");
        prop_assert_eq!(encode(&back).unwrap(), bytes);
    }
}

/// A file whose first instruction can be replaced: kernel `t` with an
/// extension unit `u` used at pc 1, the word at pc 0 and an `exit` last.
fn host() -> Vec<u8> {
    support::xbin::encoded("    exit\n    xop.u {r0}, {r0}\n    exit")
}

/// Words of valid instructions without pool literals, to mutate.
fn valid_words(rng: &mut Rng, count: usize) -> Vec<[u32; 4]> {
    let ops = opcodes();
    let mut out = Vec::new();
    while out.len() < count {
        let Some(i) = instr(rng, &ops, 3, 1) else { continue };
        let mut k = Kernel::build("t");
        if matches!(i.opcode(), Opcode::Xop { .. }) {
            k.xop_unit("u");
        }
        k.push(i, 1);
        k.push(Instr::build(Opcode::Exit).finish().unwrap(), 2);
        let Ok(k) = k.finish() else { continue };
        let mut m = Module::new(Version { major: 0, minor: 1 });
        m.push_kernel(k).unwrap();
        let b = encode(&m).unwrap();
        if support::xbin::pool(&b).is_empty() {
            out.push(words(&b)[0]);
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, .. ProptestConfig::default() })]

    #[test]
    fn accepted_words_are_canonical(seed in any::<u64>()) {
        let mut rng = Rng::new(seed);
        let seeds = valid_words(&mut rng, 8);
        let base = host();
        let mut accepted = 0;
        for i in 0..2_000 {
            let w = if i % 2 == 0 {
                // Bit flips of a valid word.
                let mut w = rng.pick(&seeds);
                for _ in 0..=rng.below(3) {
                    w[rng.below(4) as usize] ^= 1 << rng.below(32);
                }
                w
            } else {
                // Random fields: a real opcode, small values.
                let opc = rng.pick(&[0x01, 0x03, 0x06, 0x08, 0x1F, 0x30, 0x31, 0x32, 0x33, 0x34, 0x40, 0x48, 0x58, 0x59, 0x5B, 0x5C, 0x80]);
                let w0 = opc | (rng.below(32) as u32) << 8 | (rng.below(14) as u32) << 16 | (rng.below(8) as u32) << 20 | (rng.below(16) as u32) << 23 | (rng.below(4) as u32) << 28;
                let w1 = (rng.pick(&[0u32, 1, 2, 0x11, 0x13, 0x18, 0x80, 0x84])) | (rng.below(1 << 15) as u32) << 8 | (rng.below(4) as u32) << 23;
                let w2 = rng.next() as u32 & 0x0303_0303;
                [w0, w1, w2, rng.pick(&[0, 1, 2, 0xFFFF_FFFF, 0x0100_0003])]
            };
            let mut b = base.clone();
            set_word(&mut b, 0, w);
            if let Ok(m) = decode(&b, DecodeOptions::new()) {
                accepted += 1;
                prop_assert_eq!(encode(&m).unwrap(), b, "word {:08X?} is accepted but not canonical", w);
            }
        }
        prop_assert!(accepted > 0);
    }
}

/// Values that break bounds checks.
const HOSTILE_U32: [u32; 10] = [0, 1, 2, 3, 0xFF, 0x100, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_FFFE, u32::MAX];
const HOSTILE_U64: [u64; 8] = [0, 1, 64, 0x7FFF_FFFF, 0xFFFF_FFFF, 1 << 40, u64::MAX - 7, u64::MAX];

/// The seed files: small canonical files covering every section.
fn seeds() -> Vec<Vec<u8>> {
    let mut v = vec![
        host(),
        support::xbin::encoded("    fma.f32 r0, r1, 2.0, 3.0\n    @p0 bra.thin L\nL:\n    exit"),
        encode(&random_module(7)).unwrap(),
        encode(&random_module(11)).unwrap(),
    ];
    let multi = ".ximx 0.1\n.kernel a\n.params buffer, int\n.reg 8\n.local 64\n.model simt, mimd\n.progress sg\n    \
                 ld.arg.u32 r1, [1]\n    xop.mac.3 {r0..r3}, r4\nTOP:\n    @p1 bra.wide TOP\n    exit\n\
                 .kernel b\n    add.f32 r1, r2, 1.5\n    st.global.v2.f32 [r1+8], {r2, r3}\n    exit\n";
    v.push(encode(&support::xbin::module(multi)).unwrap());
    v
}

/// One mutation of `b`.
fn mutate(rng: &mut Rng, b: &mut Vec<u8>) {
    let len = b.len();
    match rng.below(8) {
        0 | 1 => {
            for _ in 0..=rng.below(8) {
                let i = rng.below(len as u64) as usize;
                b[i] ^= 1 << rng.below(8);
            }
        }
        2 | 3 => {
            // A u32 of the header, section table or kernel table.
            let at = (rng.below(len.min(1024) as u64 / 4) * 4) as usize;
            if at + 4 <= len {
                put_u32(b, at, rng.pick(&HOSTILE_U32));
            }
        }
        4 => {
            let at = (rng.below(len.min(512) as u64 / 8) * 8) as usize;
            if at + 8 <= len {
                put_u64(b, at, rng.pick(&HOSTILE_U64));
            }
        }
        5 => b.truncate(rng.below(len as u64) as usize),
        6 => b.extend((0..=rng.below(64)).map(|_| rng.next() as u8)),
        _ => {
            // Overwrite a run with random bytes.
            let at = rng.below(len as u64) as usize;
            for x in b.iter_mut().skip(at).take(1 + rng.below(32) as usize) {
                *x = rng.next() as u8;
            }
        }
    }
}

#[test]
fn hostile_files_are_rejected_cleanly() {
    let cases: u64 = std::env::var("OPENXIMX_FUZZ_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(20_000);
    let seeds = seeds();
    let mut rng = Rng::new(0x005E_ED0F_0E1C);
    let mut seen: BTreeMap<String, u64> = BTreeMap::new();
    let mut slowest = Duration::ZERO;
    let start = Instant::now();
    for i in 0..cases {
        let mut b = if i % 16 == 0 {
            // Random bytes behind a valid signature.
            let mut b: Vec<u8> = (0..rng.below(2048)).map(|_| rng.next() as u8).collect();
            if b.len() >= 8 && rng.chance(80) {
                b[..8].copy_from_slice(b"\x89XBIN\r\n\x1a");
            }
            b
        } else {
            seeds[rng.below(seeds.len() as u64) as usize].clone()
        };
        for _ in 0..=rng.below(3) {
            if !b.is_empty() {
                mutate(&mut rng, &mut b);
            }
        }
        // Most of the time keep the frame consistent, so the checks behind
        // the file size and the CRC are reached.
        if b.len() >= 64 && rng.chance(85) {
            if rng.chance(90) {
                let len = b.len() as u64;
                put_u64(&mut b, 24, len);
            }
            fix_crc(&mut b);
        }
        let t = Instant::now();
        let r = decode(&b, DecodeOptions::new().check_canonical(rng.chance(20)));
        slowest = slowest.max(t.elapsed());
        let key = match &r {
            Ok(_) => "accepted".to_string(),
            Err(e) => e.first().code().to_string(),
        };
        *seen.entry(key).or_default() += 1;
        // A file the decoder accepts re-encodes to a file that decodes to the
        // same module.
        if let Ok(m) = r {
            let again = encode(&m).unwrap();
            assert!(same_module(&decode(&again, DecodeOptions::new()).unwrap(), &m));
        }
    }
    eprintln!(
        "fuzz: {cases} inputs in {:.1} s, slowest decode {:.2} ms; outcomes {seen:?}",
        start.elapsed().as_secs_f64(),
        slowest.as_secs_f64() * 1e3
    );
    assert!(slowest < Duration::from_millis(250), "a decode took {slowest:?}");
    // The structure behind the CRC was reached.
    for code in [codes::E806, codes::E808, codes::E810, codes::E812] {
        assert!(seen.contains_key(&code.to_string()), "no input reached {code}: {seen:?}");
    }
}

#[test]
fn hostile_counts_allocate_nothing_large() {
    // Kernel-table counts and offsets near the integer limits: each is
    // checked against its section before anything is allocated, so these
    // decode to an error at once instead of reserving gigabytes.
    let base = seeds().remove(4);
    let (_, kern, _) = support::xbin::section(&base, *b"KERN").unwrap();
    for field in (8..64).step_by(4) {
        for v in [u32::MAX, 0x8000_0000, 0x00FF_FFFF, 0x0100_0000] {
            let mut b = base.clone();
            put_u32(&mut b, kern + field, v);
            fix_crc(&mut b);
            let t = Instant::now();
            let e = decode(&b, DecodeOptions::new()).unwrap_err();
            assert!(t.elapsed() < Duration::from_millis(50));
            assert!([codes::E808, codes::E809, codes::E810].contains(&e.first().code()), "{field}: {e}");
        }
    }
    // A section table claiming a section of u64::MAX bytes.
    let mut b = base.clone();
    put_u64(&mut b, 64 + 16, u64::MAX);
    fix_crc(&mut b);
    assert_eq!(decode(&b, DecodeOptions::new()).unwrap_err().first().code(), codes::E806);
}
