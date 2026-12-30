// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The entry of every opcode in O(1): one *template* per table entry (the
//! entry's [`Opcode`] variant with its sub-fields at their first code) and
//! the entry of each template, built in a const.
//!
//! The templates are listed once, in the `templates!` invocation, which
//! generates both the list and an exhaustive match from an opcode to its
//! template, so a new `Opcode` variant fails to build until it is listed.
//! [`INFO`] is computed at compile time and checks the link both ways: a
//! table entry without a template, or a template whose mnemonic names no
//! entry, stops the build. [`super::info`] reads it, and so does the binary
//! form's decode table (spec section 8.9.2), so both name the same entry.

use super::{InstrInfo, GROUPS};
use crate::ir::opcode::{Opcode, XopUnit};
use crate::ir::types::{AtomOp, BarrierFence, Cmp, MulPart, RedOp, ScanKind, ShflMode, Space, Tile, VoteMode};

/// Declares the templates: for each table entry, the pattern of its
/// `Opcode` variant and the variant with its sub-fields at code 0.
macro_rules! templates {
    ($($id:ident: $pat:pat => $template:expr,)*) => {
        /// A table entry, as the position of its template in [`TEMPLATES`].
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        enum TemplateId { $($id,)* }

        /// One opcode per table entry, its sub-fields at code 0.
        pub(crate) const TEMPLATES: &[Opcode] = &[$($template,)*];

        /// The position of an opcode's template in [`TEMPLATES`]: an
        /// exhaustive match, so a new variant is a build error here until
        /// it is listed.
        pub(crate) const fn template_index(op: Opcode) -> usize {
            (match op { $($pat => TemplateId::$id,)* }) as usize
        }
    };
}

templates! {
    Mov: Opcode::Mov => Opcode::Mov,
    Sel: Opcode::Sel => Opcode::Sel,
    Cvt: Opcode::Cvt => Opcode::Cvt,
    Add: Opcode::Add => Opcode::Add,
    Sub: Opcode::Sub => Opcode::Sub,
    Mul: Opcode::Mul(_) => Opcode::Mul(MulPart::Lo),
    Mad: Opcode::Mad => Opcode::Mad,
    Fma: Opcode::Fma => Opcode::Fma,
    Div: Opcode::Div => Opcode::Div,
    Rem: Opcode::Rem => Opcode::Rem,
    Neg: Opcode::Neg => Opcode::Neg,
    Abs: Opcode::Abs => Opcode::Abs,
    Min: Opcode::Min => Opcode::Min,
    Max: Opcode::Max => Opcode::Max,
    And: Opcode::And => Opcode::And,
    Or: Opcode::Or => Opcode::Or,
    Xor: Opcode::Xor => Opcode::Xor,
    Not: Opcode::Not => Opcode::Not,
    Shl: Opcode::Shl => Opcode::Shl,
    Shr: Opcode::Shr => Opcode::Shr,
    Popcount: Opcode::Popcount => Opcode::Popcount,
    Clz: Opcode::Clz => Opcode::Clz,
    Bitrev: Opcode::Bitrev => Opcode::Bitrev,
    Bfe: Opcode::Bfe => Opcode::Bfe,
    Bfi: Opcode::Bfi => Opcode::Bfi,
    Perm: Opcode::Perm => Opcode::Perm,
    Dot4: Opcode::Dot4 => Opcode::Dot4,
    Cmp: Opcode::Cmp(_) => Opcode::Cmp(Cmp::Eq),
    Rcp: Opcode::Rcp => Opcode::Rcp,
    Sqrt: Opcode::Sqrt => Opcode::Sqrt,
    Rsqrt: Opcode::Rsqrt => Opcode::Rsqrt,
    Sin: Opcode::Sin => Opcode::Sin,
    Cos: Opcode::Cos => Opcode::Cos,
    Exp2: Opcode::Exp2 => Opcode::Exp2,
    Log2: Opcode::Log2 => Opcode::Log2,
    Ld: Opcode::Ld(_) => Opcode::Ld(Space::Global),
    St: Opcode::St(_) => Opcode::St(Space::Global),
    Atom: Opcode::Atom(..) => Opcode::Atom(Space::Global, AtomOp::Add),
    AtomNoret: Opcode::AtomNoret(..) => Opcode::AtomNoret(Space::Global, AtomOp::Add),
    Fence: Opcode::Fence => Opcode::Fence,
    Bra: Opcode::Bra => Opcode::Bra,
    Exit: Opcode::Exit => Opcode::Exit,
    Nop: Opcode::Nop => Opcode::Nop,
    BarrierWait: Opcode::BarrierWait(_) => Opcode::BarrierWait(BarrierFence::Plain),
    BarrierArrive: Opcode::BarrierArrive(_) => Opcode::BarrierArrive(BarrierFence::Plain),
    GridSync: Opcode::GridSync => Opcode::GridSync,
    WgReduce: Opcode::WgReduce(_) => Opcode::WgReduce(RedOp::Add),
    WgScan: Opcode::WgScan(..) => Opcode::WgScan(RedOp::Add, ScanKind::Incl),
    WgBcast: Opcode::WgBcast => Opcode::WgBcast,
    SgVote: Opcode::SgVote(_) => Opcode::SgVote(VoteMode::Any),
    SgShuffle: Opcode::SgShuffle(_) => Opcode::SgShuffle(ShflMode::Idx),
    SgReduce: Opcode::SgReduce(_) => Opcode::SgReduce(RedOp::Add),
    SgScan: Opcode::SgScan(..) => Opcode::SgScan(RedOp::Add, ScanKind::Incl),
    Tmac: Opcode::Tmac(_) => Opcode::Tmac(Tile::M8n8k8),
    ChanSend: Opcode::ChanSend => Opcode::ChanSend,
    ChanRecv: Opcode::ChanRecv => Opcode::ChanRecv,
    ChanTrySend: Opcode::ChanTrySend => Opcode::ChanTrySend,
    ChanTryRecv: Opcode::ChanTryRecv => Opcode::ChanTryRecv,
    ChanCount: Opcode::ChanCount => Opcode::ChanCount,
    Xop: Opcode::Xop { .. } => Opcode::Xop { unit: XopUnit(0), func: 0 },
}

/// Byte-wise string equality, usable in a const.
const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The table entry with the fixed mnemonic `name`, if any.
const fn entry_named(name: &str) -> Option<&'static InstrInfo> {
    let mut g = 0;
    while g < GROUPS.len() {
        let mut i = 0;
        while i < GROUPS[g].len() {
            if same(GROUPS[g][i].name, name) {
                return Some(&GROUPS[g][i]);
            }
            i += 1;
        }
        g += 1;
    }
    None
}

const fn build_info() -> [&'static InstrInfo; TEMPLATES.len()] {
    let mut g = 0;
    while g < GROUPS.len() {
        let mut i = 0;
        while i < GROUPS[g].len() {
            let mut t = 0;
            let mut found = false;
            while t < TEMPLATES.len() {
                found |= same(TEMPLATES[t].mnemonic(), GROUPS[g][i].name);
                t += 1;
            }
            assert!(found, "a table entry has no template in tables/index.rs");
            i += 1;
        }
        g += 1;
    }
    let mut out = [&GROUPS[0][0]; TEMPLATES.len()];
    let mut t = 0;
    while t < TEMPLATES.len() {
        assert!(template_index(TEMPLATES[t]) == t, "templates out of order");
        let Some(info) = entry_named(TEMPLATES[t].mnemonic()) else {
            panic!("a template names no table entry");
        };
        out[t] = info;
        t += 1;
    }
    out
}

/// The table entry of each template, in template order.
pub(crate) static INFO: [&InstrInfo; TEMPLATES.len()] = build_info();

/// The table entry of an opcode: two array accesses.
#[inline]
pub(crate) fn info_of(op: Opcode) -> &'static InstrInfo {
    INFO[template_index(op)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_opcode_finds_its_entry() {
        for op in super::super::tests::every_opcode() {
            assert_eq!(info_of(op).name, op.mnemonic(), "{op:?}");
            assert_eq!(super::super::lookup(op.mnemonic()).map(|e| e.name), Some(info_of(op).name));
        }
        assert_eq!(TEMPLATES.len(), super::super::entries().count());
    }
}
