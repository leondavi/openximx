// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Unit tests of the table structure: every opcode has an entry, text
//! order, forms and kind sets. The per-entry columns are checked by
//! `consistency.rs`.

use super::*;
use crate::ir::types::*;

/// Every opcode value: every variant with every value of its sub-fields
/// (and three extension units). `variant_guard` makes a new variant a
/// compile error here until this list covers it.
pub(crate) fn every_opcode() -> Vec<Opcode> {
    use crate::ir::opcode::XopUnit;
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
        O::ChanSend,
        O::ChanRecv,
        O::ChanTrySend,
        O::ChanTryRecv,
        O::ChanCount,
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
    ops.extend([0, 1, 127].map(|u| O::Xop { unit: XopUnit(u), func: u }));
    ops.iter().copied().for_each(variant_guard);
    ops
}

/// An exhaustive match over the variants: adding one to `Opcode` breaks
/// the build here, so `every_opcode` cannot silently miss it.
fn variant_guard(op: Opcode) {
    use Opcode as O;
    match op {
        O::Mov
        | O::Sel
        | O::Cvt
        | O::Add
        | O::Sub
        | O::Mul(_)
        | O::Mad
        | O::Fma
        | O::Div
        | O::Rem
        | O::Neg
        | O::Abs
        | O::Min
        | O::Max
        | O::And
        | O::Or
        | O::Xor
        | O::Not
        | O::Shl
        | O::Shr
        | O::Popcount
        | O::Clz
        | O::Bitrev
        | O::Bfe
        | O::Bfi
        | O::Perm
        | O::Dot4
        | O::Cmp(_)
        | O::Rcp
        | O::Sqrt
        | O::Rsqrt
        | O::Sin
        | O::Cos
        | O::Exp2
        | O::Log2
        | O::Ld(_)
        | O::St(_)
        | O::Atom(..)
        | O::AtomNoret(..)
        | O::Fence
        | O::Bra
        | O::Exit
        | O::Nop
        | O::BarrierWait(_)
        | O::BarrierArrive(_)
        | O::GridSync
        | O::WgReduce(_)
        | O::WgScan(..)
        | O::WgBcast
        | O::SgVote(_)
        | O::SgShuffle(_)
        | O::SgReduce(_)
        | O::SgScan(..)
        | O::Tmac(_)
        | O::ChanSend
        | O::ChanRecv
        | O::ChanTrySend
        | O::ChanTryRecv
        | O::ChanCount
        | O::Xop { .. } => {}
    }
}

#[test]
fn tables_cover_every_opcode() {
    let ops = every_opcode();
    for &op in &ops {
        let entry = lookup(op.mnemonic()).unwrap_or_else(|| panic!("{op:?} has no table entry"));
        assert_eq!(info(op).name, entry.name, "{op:?}: `info` and `lookup` disagree");
        assert_eq!(entry.encoding.map(|e| e.class), Some(op.class()), "{op:?}: class in the opcode map");
    }
    // Every entry is some opcode's.
    assert!(entries().all(|e| ops.iter().any(|op| op.mnemonic() == e.name)));
    // The 62 entries of the reference: 60 here plus `ld.arg` and `ret`,
    // which are spellings of `ld` and `exit`.
    assert_eq!(entries().count(), 60);
    let mut names: Vec<_> = entries().map(|e| e.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), 60, "duplicate table entries");
}

#[test]
fn text_order_covers_the_used_slots() {
    for e in entries() {
        let mut order: Vec<Slot> = e.text_slots().collect();
        assert_eq!(order.len(), e.signature.iter().filter(|k| !k.is_empty_slot()).count(), "{}", e.name);
        order.sort();
        order.dedup();
        assert_eq!(order.len(), e.text_slots().count(), "{}", e.name);
    }
    let tryrecv: Vec<Slot> = lookup("chan.tryrecv").map(|e| e.text_slots().collect()).unwrap_or_default();
    assert_eq!(tryrecv, [Slot::S1, Slot::D, Slot::S0]);
    let st: Vec<Slot> = lookup("st").map(|e| e.text_slots().collect()).unwrap_or_default();
    assert_eq!(st, [Slot::S0, Slot::S1]);
}

#[test]
fn every_entry_is_documented() {
    for e in entries() {
        let first = e.forms.first().map(|f| f.name);
        assert_eq!(first, Some(e.name), "{}: the primary form comes first", e.name);
        assert!(e.forms.iter().all(|f| !f.summary.is_empty() && !f.syntax.is_empty()), "{}", e.name);
    }
    // The 62 rows of the reference.
    assert_eq!(entries().map(|e| e.forms.len()).sum::<usize>(), 62);
    let sections: Vec<Section> = entries().map(|e| e.section).collect();
    assert!(Section::ALL.iter().all(|s| sections.contains(s)));
}

#[test]
fn kind_sets() {
    assert!(KindSet::VALUE.has(Kind::Sreg) && !KindSet::VALUE.has(Kind::Mem));
    assert!(KindSet::R.or(KindSet::NONE).allows_none());
    assert!(KindSet::EMPTY.is_empty_slot() && !KindSet::R.allows_none());
}
