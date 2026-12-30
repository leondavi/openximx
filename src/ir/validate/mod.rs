// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The IR validator: the validity rules V-1 to V-22 of spec section 6.6,
//! with the diagnostic codes of the text front end.
//!
//! One pass, shared by every form of a module (spec chapter 6,
//! R6.5, and chapter 8, R8.3 and R8.24): the text front end runs it on each
//! instruction it binds (spec section 7.4, step 6) and on each kernel it
//! finishes (step 7), and the binary decoder ([`crate::encoding`]) runs it in
//! its stage B. The builders of [`super::Instr`] and [`super::Kernel`] call
//! it, so no invalid IR value can exist; [`validate_kernel`] can also be run
//! on its own as a check of a whole kernel.
//!
//! Besides the V-rules, [`validate_instr`] checks the operand signature of
//! the instruction's table entry (spec section 6.5) and that fields an
//! instruction does not have hold their defaults, and [`validate_kernel`]
//! checks branch targets, labels (names, uniqueness, source order), hints,
//! `.uni` assertions, the kernel's name and an empty `.params` list (the
//! last three are what the binary form relies on, spec R8.30). Every check is O(1) per
//! instruction except the kernel's label uniqueness check, which sorts the
//! labels: O(n log n) in the number of labels.
//!
//! # Rules, checks and tests
//!
//! The rules and codes of spec section 6.6. "instr" is
//! `validate/instr.rs`, "kernel" is `validate/kernel.rs`.
//!
//! | Rule | Code | Check | Test |
//! |---|---|---|---|
//! | V-1 type set | E301 | instr `check_types` (`allowed_types`) | instr `v1_types` |
//! | V-2 `cvt` class and rounding | E301, E302 | instr `check_types` (tagged V-2), [`CvtClass`](super::CvtClass) | instr `v2_cvt_classes` |
//! | V-3 `dot4`/`tmac` type pairs | E301 | instr `check_types` (tagged V-3) | instr `v03_dot4_and_tmac_pairs` |
//! | V-4 float atomics | E301 | instr `check_types` | instr `v04_float_atomics` |
//! | V-5 vector width | E301, E302, E104 | instr `check_memory_fields` | instr `v5_v7_memory` |
//! | V-6 `st` space | E302 | instr `validate_instr` | instr `v06_v14_spaces_and_operations` |
//! | V-7 orders, scopes, `.cg` | E302 | instr `check_memory_fields` | instr `v5_v7_memory` |
//! | V-8 barrier fence scope | E302 | instr `check_memory_fields` | instr `v08_barrier_fence_scope` |
//! | V-9 `ld.arg` index | E205, E502 | instr `check_operands` (base, sign); kernel `validate_kernel` (declared count) | instr `v09_ld_arg_index`; kernel `v09_declared_parameters` |
//! | V-10 barrier operands | E206 | instr `check_operands` | instr `v10_to_v13_and_v21_operands` |
//! | V-11 shuffle width | E206 | instr `check_operands` | instr `v11_v12_v13_operands` |
//! | V-12 predicate destinations | E202 | instr `check_signature` and `check_operands` | instr `v11_v12_v13_operands`, `v10_to_v13_and_v21_operands` |
//! | V-13 operand presence | E104 | instr `check_operands` | instr `v11_v12_v13_operands`, `v10_to_v13_and_v21_operands` |
//! | V-14 `atom.noret` operations | E302 | instr `validate_instr` | instr `v06_v14_spaces_and_operations` |
//! | V-15 `sgvote` types | E301 | instr `check_types` | instr `v15_ballot` |
//! | V-16 float-only comparisons | E301 | instr `check_types` | instr `v16_float_only_comparisons` |
//! | V-17 unguarded barriers | E404 | instr `validate_instr` | instr `v17_unguarded_barriers` |
//! | V-18 `.reg N` | E501 | kernel `validate_kernel` | kernel `v18_reg_covers_every_register` |
//! | V-19 extension units | E503 | kernel `validate_kernel`, [`valid_unit_name`] | kernel `v19_extension_unit_names`; `literal_ranges` here |
//! | V-20 sizes | E504, E507 | kernel `validate_kernel` (instructions); [`Module::push_kernel`](super::Module::push_kernel) (kernels) | kernel `v20_kernel_size_and_structure` |
//! | V-21 literal fits its slot | E204 | instr `check_operands`, [`literal_fits`], [`imm_type`] | instr `v10_to_v13_and_v21_operands`; `literal_ranges` here |
//! | V-22 final `exit` or `bra` | E508 | kernel `check_final_instr` | kernel `v22_final_exit_or_bra` |
//!
//! The text front end reports two of these conditions before an IR value
//! exists, with the same codes: `r255` (E201) and the 129th extension unit
//! (E503). Integration tests in `tests/regressions.rs` check the codes from
//! text.

mod instr;
mod kernel;

pub use self::instr::validate_instr;
pub use self::kernel::validate_kernel;
pub use super::kernel::{Directive, Site, Violation};

use super::opcode::Opcode;
use super::types::Ty;
use super::{Instr, Slot};

/// The type an immediate in `slot` of `instr` is formed with (spec section
/// 5.7, R5.11): the source type for `cvt`, `u32` for shift amounts,
/// bit-field operands, `perm` selectors, `dot4` operands, shuffle lanes and
/// widths, `wgbcast` ids and barrier operands, else the instruction's type.
#[must_use]
pub fn imm_type(instr: &Instr, slot: Slot) -> Ty {
    use Opcode as O;
    match (instr.opcode(), slot) {
        (O::Cvt, _) => instr.ty2().unwrap_or(instr.ty()),
        (O::Shl | O::Shr | O::WgBcast | O::SgShuffle(_), Slot::S1)
        | (O::SgShuffle(_), Slot::S2)
        | (O::Bfe | O::Bfi | O::Perm | O::Dot4 | O::BarrierWait(_) | O::BarrierArrive(_), _) => Ty::U32,
        _ => instr.ty(),
    }
}

/// True if the 32-bit pattern `bits` is a valid literal of type `ty` (rule
/// V-21): the extension of an in-range value for a narrow integer type,
/// a pattern with bits 31-16 zero for `f16` and `bf16`.
#[must_use]
pub fn literal_fits(bits: u32, ty: Ty) -> bool {
    match ty {
        Ty::U8 => u8::try_from(bits).is_ok(),
        Ty::U16 | Ty::F16 | Ty::Bf16 => u16::try_from(bits).is_ok(),
        Ty::S8 => i8::try_from(bits.cast_signed()).is_ok(),
        Ty::S16 => i16::try_from(bits.cast_signed()).is_ok(),
        _ => true,
    }
}

/// True if `s` is an extension-unit name: 1-16 lower-case letters, digits
/// and `_`, starting with a letter (rule V-19).
#[must_use]
pub fn valid_unit_name(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=16).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

/// True if `s` is a label: `[A-Za-z0-9_.$]+` (spec section 7.2, R7.3 item
/// 4, and the `label` rule of section 7.3). A label may start with a digit
/// and may look like a register; the slot that reads it decides.
#[must_use]
pub fn valid_label(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'$')
}

/// True if `s` is a name (kernels, extension units, channels, roles):
/// `[A-Za-z_][A-Za-z0-9_]*` (spec section 7.2, R7.3 item 3).
#[must_use]
pub fn valid_identifier(s: &str) -> bool {
    let mut c = s.bytes();
    c.next().is_some_and(|f| f.is_ascii_alphabetic() || f == b'_') && c.all(|x| x.is_ascii_alphanumeric() || x == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_ranges() {
        assert!(literal_fits(0xffff_ffff, Ty::S16));
        assert!(!literal_fits(0x8000, Ty::S16));
        assert!(literal_fits(0x7fff, Ty::S16));
        assert!(!literal_fits(0x1_0000, Ty::F16));
        assert!(literal_fits(0xdead_beef, Ty::F16x2));
        assert!(valid_unit_name("mac_2") && !valid_unit_name("2mac") && !valid_unit_name(&"a".repeat(17)));
        assert!(valid_identifier("_L1") && !valid_identifier("1L") && !valid_identifier("a.b"));
        assert!(
            valid_label("1L") && valid_label("L.1$") && valid_label("r0") && !valid_label("") && !valid_label("a-b")
        );
    }
}
