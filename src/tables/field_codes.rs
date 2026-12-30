// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Code tables of the binary form outside the SUB layouts (spec chapter
//! 8): the bits of the MEM field and the IR memory order each pattern of
//! order bits denotes (section 8.4.5), the VN codes (section 8.4.4), the
//! special-register codes (section 8.5.2), and the codes of the kernel
//! table and the `HINT` section (sections 8.8.4-8.8.6).
//!
//! Together with `encoding.rs` (TY, RND, SCOPE, the SUB layouts and the
//! operand-kind codes) these are the only place a code value of the binary
//! form is written down: the encoder and the decode table
//! read them, and each table lists every IR value exactly once (the
//! tests check it). Reverse lookups are 256-entry arrays built in a const,
//! so decoding a code is one array access.

use crate::ir::hint::{HintKey, Region};
use crate::ir::types::{MemOrder, VecWidth};
use crate::ir::{Dim, ParamKind, Progress, Sreg};

/// MEM bit 0, ACQ: acquire ordering (`.acquire`).
pub(crate) const MEM_ACQ: u8 = 1 << 0;
/// MEM bit 1, REL: release ordering (`.release`).
pub(crate) const MEM_REL: u8 = 1 << 1;
/// MEM bit 2, L2: cache at the L2 only (`.cg`, a hint).
pub(crate) const MEM_L2: u8 = 1 << 2;
/// The lowest bit of MEM.SCOPE, bits [4:3].
pub(crate) const MEM_SCOPE_SHIFT: u32 = 3;
/// MEM.SCOPE, bits [4:3]; its codes are [`super::encoding::SCOPE_CODES`].
pub(crate) const MEM_SCOPE: u8 = 0b11 << MEM_SCOPE_SHIFT;
/// MEM bit 5, SC: sequentially consistent (`.sc`).
pub(crate) const MEM_SC: u8 = 1 << 5;
/// MEM bit 6: reserved, 0 (E812, spec R8.13).
pub(crate) const MEM_RESERVED: u8 = 1 << 6;
/// MEM bit 7, RLX: strong and unordered (`.relaxed`).
pub(crate) const MEM_RLX: u8 = 1 << 7;
/// The four order bits ACQ, REL, SC and RLX.
pub(crate) const MEM_ORDER_BITS: u8 = MEM_ACQ | MEM_REL | MEM_SC | MEM_RLX;

/// The IR memory order of each valid pattern of order bits (spec section
/// 8.4.5, the order table). Every other pattern is E812. The atomic MEM
/// class reads the all-zero pattern as relaxed and refuses RLX (R8.14);
/// that refinement is the decoder's, this table is the spec's.
pub(crate) const MEM_ORDER_CODES: &[(u8, MemOrder)] = &[
    (0, MemOrder::Weak),
    (MEM_RLX, MemOrder::Relaxed),
    (MEM_ACQ, MemOrder::Acquire),
    (MEM_REL, MemOrder::Release),
    (MEM_ACQ | MEM_REL, MemOrder::AcqRel),
    (MEM_ACQ | MEM_REL | MEM_SC, MemOrder::Sc),
];

/// The order bits of an IR memory order (the inverse of
/// [`MEM_ORDER_CODES`]).
pub(crate) const fn mem_order_bits(order: MemOrder) -> u8 {
    match order {
        MemOrder::Weak => 0,
        MemOrder::Relaxed => MEM_RLX,
        MemOrder::Acquire => MEM_ACQ,
        MemOrder::Release => MEM_REL,
        MemOrder::AcqRel => MEM_ACQ | MEM_REL,
        MemOrder::Sc => MEM_ACQ | MEM_REL | MEM_SC,
    }
}

/// The IR memory order of the order bits `bits` (only the bits of
/// [`MEM_ORDER_BITS`] are read), or `None` for a pattern that matches no
/// row (E812).
pub(crate) const fn mem_order_of(bits: u8) -> Option<MemOrder> {
    let bits = bits & MEM_ORDER_BITS;
    let mut i = 0;
    while i < MEM_ORDER_CODES.len() {
        if MEM_ORDER_CODES[i].0 == bits {
            return Some(MEM_ORDER_CODES[i].1);
        }
        i += 1;
    }
    None
}

/// The VN code of a vector width (spec section 8.4.4): 0 one register, 1
/// two (`.v2`), 2 four (`.v4`); 3 is reserved (E812).
pub(crate) const fn vn_code(width: VecWidth) -> u8 {
    match width {
        VecWidth::X1 => 0,
        VecWidth::X2 => 1,
        VecWidth::X4 => 2,
    }
}

/// The special-register codes of an operand of kind 3 (spec section
/// 8.5.2). Every code not listed is reserved (E812).
pub(crate) const SREG_CODES: &[(u8, Sreg)] = &[
    (0x00, Sreg::Lid(Dim::X)),
    (0x01, Sreg::Lid(Dim::Y)),
    (0x02, Sreg::Lid(Dim::Z)),
    (0x04, Sreg::WgSize(Dim::X)),
    (0x05, Sreg::WgSize(Dim::Y)),
    (0x06, Sreg::WgSize(Dim::Z)),
    (0x08, Sreg::WgId(Dim::X)),
    (0x09, Sreg::WgId(Dim::Y)),
    (0x0A, Sreg::WgId(Dim::Z)),
    (0x0C, Sreg::Nwg(Dim::X)),
    (0x0D, Sreg::Nwg(Dim::Y)),
    (0x0E, Sreg::Nwg(Dim::Z)),
    (0x10, Sreg::Gid(Dim::X)),
    (0x11, Sreg::Gid(Dim::Y)),
    (0x12, Sreg::Gid(Dim::Z)),
    (0x20, Sreg::Lane),
    (0x21, Sreg::SgId),
    (0x22, Sreg::SgSize),
    (0x23, Sreg::CuId),
    (0x24, Sreg::Clock),
];

/// The code of a special register, or `None` for the program registers,
/// which container 1.0 cannot encode.
pub(crate) const fn sreg_code(s: Sreg) -> Option<u8> {
    const fn d(d: Dim) -> u8 {
        match d {
            Dim::X => 0,
            Dim::Y => 1,
            Dim::Z => 2,
        }
    }
    match s {
        Sreg::Lid(x) => Some(d(x)),
        Sreg::WgSize(x) => Some(0x04 + d(x)),
        Sreg::WgId(x) => Some(0x08 + d(x)),
        Sreg::Nwg(x) => Some(0x0C + d(x)),
        Sreg::Gid(x) => Some(0x10 + d(x)),
        Sreg::Lane => Some(0x20),
        Sreg::SgId => Some(0x21),
        Sreg::SgSize => Some(0x22),
        Sreg::CuId => Some(0x23),
        Sreg::Clock => Some(0x24),
        Sreg::Role | Sreg::RoleLid | Sreg::RoleSize => None,
    }
}

/// The special register of each 8-bit code; `None` for a reserved code.
pub(crate) const SREG_BY_CODE: [Option<Sreg>; 256] = {
    let mut t = [None; 256];
    let mut i = 0;
    while i < SREG_CODES.len() {
        t[SREG_CODES[i].0 as usize] = Some(SREG_CODES[i].1);
        i += 1;
    }
    t
};

/// The code of a parameter kind in `PRMS` (spec section 8.8.4): the
/// position in [`ParamKind::ALL`]; codes 4-255 are E808.
pub(crate) const fn param_kind_code(k: ParamKind) -> u8 {
    match k {
        ParamKind::Buffer => 0,
        ParamKind::Scalar => 1,
        ParamKind::Int => 2,
        ParamKind::Float => 3,
    }
}

/// The `progress` field of a kernel-table entry (spec section 8.8.5): 0
/// none, 1 `.progress sg`; other values are reserved (E808).
pub(crate) const fn progress_code(p: Progress) -> u32 {
    match p {
        Progress::Default => 0,
        Progress::Sg => 1,
    }
}

/// The highest bit of the `models` field that names a model (spec section
/// 8.8.5): bits 0-5; bits 6-31 are reserved (E808).
pub(crate) const MODEL_BITS: u32 = 0b11_1111;

/// The `HINT` key of a hint key (spec section 8.8.6): key 0 and keys
/// 2-0x7FFF are reserved, 0x8000-0xFFFF implementation-defined; a decoder
/// ignores every key it does not know (R8.31).
pub(crate) const fn hint_key_code(k: HintKey) -> u16 {
    match k {
        HintKey::Region => 1,
    }
}

/// The `HINT` value of a `region` hint: 1 `thin`, 2 `wide`; other values
/// are unknown and ignored (R8.31).
pub(crate) const fn region_code(r: Region) -> u16 {
    match r {
        Region::Thin => 1,
        Region::Wide => 2,
    }
}

/// The `region` hint of a `HINT` value, if known.
pub(crate) const fn region_of(code: u16) -> Option<Region> {
    match code {
        1 => Some(Region::Thin),
        2 => Some(Region::Wide),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::types::Scope;

    /// The special-register codes held for programs (spec section 8.8.8):
    /// reserved in container 1.0, so a decoder refuses them (E812) and an
    /// encoder refuses the registers (E817).
    const HELD_SREG_CODES: &[(u8, Sreg)] = &[(0x28, Sreg::Role), (0x29, Sreg::RoleLid), (0x2A, Sreg::RoleSize)];

    #[test]
    fn mem_bits_partition_the_byte() {
        let all = [MEM_ACQ, MEM_REL, MEM_L2, MEM_SCOPE, MEM_SC, MEM_RESERVED, MEM_RLX];
        let mut seen = 0u8;
        for b in all {
            assert_eq!(seen & b, 0);
            seen |= b;
        }
        assert_eq!(seen, 0xFF);
        // Spec section 8.4.5 pins the SCOPE position: `wg` (code 2) is 0x10.
        assert_eq!(super::super::encoding::scope_code(Scope::Wg) << MEM_SCOPE_SHIFT, 0x10);
    }

    #[test]
    fn order_table_is_a_bijection() {
        assert_eq!(MEM_ORDER_CODES.len(), MemOrder::ALL.len());
        for &o in MemOrder::ALL {
            assert_eq!(mem_order_of(mem_order_bits(o)), Some(o), "{o}");
        }
        assert_eq!(mem_order_of(MEM_SC), None);
        assert_eq!(mem_order_of(MEM_ACQ | MEM_RLX), None);
    }

    #[test]
    fn special_register_codes() {
        let mut n = 0;
        for c in 0..=255u8 {
            if let Some(s) = SREG_BY_CODE[usize::from(c)] {
                assert_eq!(sreg_code(s), Some(c), "{s}");
                n += 1;
            }
        }
        assert_eq!(n, SREG_CODES.len());
        for &(c, s) in HELD_SREG_CODES {
            assert_eq!(sreg_code(s), None);
            assert!(SREG_BY_CODE[usize::from(c)].is_none());
        }
        // Every special register of the front end has exactly one code.
        for info in crate::tables::sreg::SREGS {
            let names: Vec<String> = if info.dims {
                ["x", "y", "z"].iter().map(|d| format!("%{}.{d}", info.name)).collect()
            } else {
                vec![format!("%{}", info.name)]
            };
            for name in names {
                let s = Sreg::parse(&name).unwrap();
                let coded = SREG_CODES.iter().chain(HELD_SREG_CODES).filter(|(_, x)| *x == s).count();
                assert_eq!(coded, 1, "{name}");
            }
        }
    }

    #[test]
    fn container_codes() {
        for (i, &k) in ParamKind::ALL.iter().enumerate() {
            assert_eq!(usize::from(param_kind_code(k)), i);
        }
        assert_eq!([VecWidth::X1, VecWidth::X2, VecWidth::X4].map(vn_code), [0, 1, 2]);
        for r in [Region::Thin, Region::Wide] {
            assert_eq!(region_of(region_code(r)), Some(r));
        }
        assert_eq!(region_of(0), None);
        assert_eq!(hint_key_code(HintKey::Region), 1);
        assert_eq!(progress_code(Progress::Sg), 1);
    }
}
