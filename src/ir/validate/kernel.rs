// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Kernel checks: every instruction, branch targets, labels and hints, and
//! rules V-9, V-18, V-19 and V-20 of spec section 6.6. Linear in the
//! kernel's size except the label uniqueness check, O(n log n) in the
//! number of labels, and locating a bad extension-unit name, one scan per
//! bad name.

use super::super::kernel::Kernel;
use super::super::opcode::{Opcode, XopUnit};
use super::super::Instr;
use super::{valid_identifier, valid_label, valid_unit_name, validate_instr, Directive, Site, Violation};
use crate::diag::{codes, short, Code, Diagnostic};
use crate::ids::Pc;

/// The most instruction violations, and separately the most kernel-level
/// violations, that [`validate_kernel`] reports. A kernel decoded from a
/// hostile binary can break a rule at each of its 2^24 instructions or
/// labels; collecting a diagnostic for each would cost gigabytes and many
/// seconds to say what the first ones already say (spec R8.37).
pub(crate) const MAX_VIOLATIONS: usize = 100;

/// Checks a whole kernel: every instruction ([`validate_instr`]), branch
/// targets, labels and hints, and rules V-9, V-18, V-19 and V-20.
///
/// Returns the violations found, in the order: instructions by PC, then
/// targets, labels, hints, declarations, extension units, size. At most
/// [`MAX_VIOLATIONS`] instruction violations (the first by PC) and at most
/// [`MAX_VIOLATIONS`] others are returned; the kernel is valid if and only
/// if the list is empty.
#[must_use]
pub fn validate_kernel(k: &Kernel) -> Vec<Violation> {
    let mut out = Vec::new();
    let mut push = |site: Site, code: Code, msg: String| {
        if out.len() < MAX_VIOLATIONS {
            out.push(Violation { site, diag: Diagnostic::error(code, msg) });
        }
    };
    let mut instr_errors = Vec::new();
    let n = k.instrs().len();
    let name = short(k.name());
    for (pc, ins) in k.instrs().iter().enumerate() {
        let pc = Pc::from_index(pc);
        if instr_errors.len() < MAX_VIOLATIONS {
            if let Err(diag) = validate_instr(ins) {
                instr_errors.push(Violation { site: Site::Instr(pc), diag });
            }
        }
        if let Some(t) = ins.target() {
            if t.index() >= n {
                push(Site::Instr(pc), codes::E403, format!("bad branch target {t}: the kernel has {n} instructions"));
            }
        }
    }
    check_name_and_params(k, &mut push);
    check_labels(k, &mut push);
    // Hints name `bra` instructions (spec section 8.8.6).
    for (i, (pc, _)) in k.hints().iter().enumerate() {
        if k.instr(*pc).map(Instr::opcode) != Some(Opcode::Bra) {
            push(Site::Hint(i), codes::E105, format!("a `region` hint names pc {pc}, which is not a `bra`"));
        }
    }
    // Uniformity assertions name `bra` instructions.
    for &pc in k.uniform_assertions() {
        if k.instr(pc).map(Instr::opcode) != Some(Opcode::Bra) {
            push(Site::Instr(pc), codes::E302, format!("`.uni` names pc {pc}, which is not a `bra`"));
        }
    }
    // V-18: `.reg N` covers every register.
    if let Some(regs) = k.meta().regs {
        let used = k.regs_used();
        if u32::from(regs.get()) < used {
            push(
                Site::Directive(Directive::Reg),
                codes::E501,
                format!("kernel `{name}`: `.reg {regs}` is smaller than the {used} registers used"),
            );
        }
    }
    // V-9: `ld.arg` reads a declared parameter.
    if let Some(kinds) = &k.meta().params {
        let used = k.params_used();
        if usize::try_from(used).unwrap_or(usize::MAX) > kinds.len() {
            push(
                Site::Directive(Directive::Params),
                codes::E502,
                format!("kernel `{name}` reads parameter [{}] but `.params` declares {}", used - 1, kinds.len()),
            );
        }
    }
    // V-19: extension-unit names. Locating a bad name scans the kernel once
    // per bad unit, at most 129 scans (128 units plus the one too many).
    let first_use = |unit: usize| {
        k.instrs()
            .iter()
            .position(|i| matches!(i.opcode(), Opcode::Xop { unit: u, .. } if usize::from(u.0) == unit))
            .map_or(Site::Kernel, |pc| Site::Instr(Pc::from_index(pc)))
    };
    for (i, u) in k.xop_units().iter().enumerate() {
        if !valid_unit_name(u) {
            push(
                first_use(i),
                codes::E503,
                format!(
                    "bad custom unit name `{}` (lowercase letters, digits and `_`, starting with a letter, at most 16)",
                    short(u)
                ),
            );
        }
    }
    if k.xop_units().len() > XopUnit::MAX_UNITS {
        push(
            first_use(XopUnit::MAX_UNITS),
            codes::E503,
            format!("a kernel may name at most {} custom units", XopUnit::MAX_UNITS),
        );
    }
    check_unit_order(k, &mut push);
    // V-20: kernel size.
    if n == 0 {
        push(Site::Kernel, codes::E504, format!("kernel `{name}` has no instructions"));
    }
    check_final_instr(k, &mut push);
    if n > Kernel::MAX_INSTRS {
        push(Site::Kernel, codes::E507, format!("kernel `{name}` has more than 2^24 instructions"));
    }
    instr_errors.append(&mut out);
    instr_errors
}

/// V-22: the kernel ends with an unguarded `exit` or `bra` (the text front
/// end appends an `exit`, spec R7.2).
fn check_final_instr(k: &Kernel, push: &mut impl FnMut(Site, Code, String)) {
    if let Some(last) = k.instrs().last() {
        if !matches!(last.opcode(), Opcode::Exit | Opcode::Bra) || last.guard().is_some() {
            push(
                Site::Instr(Pc::from_index(k.instrs().len() - 1)),
                codes::E508,
                format!("kernel `{}` does not end with an unguarded `exit` or `bra` (rule V-22)", short(k.name())),
            );
        }
    }
}

/// Extension units are numbered in first-use order and every unit is used:
/// the text front end numbers them so, which makes the binary form's `XOPS`
/// unique (spec R8.30). Part of V-19's unit table, with its code.
fn check_unit_order(k: &Kernel, push: &mut impl FnMut(Site, Code, String)) {
    let units = k.xop_units();
    let mut next = 0;
    for (pc, i) in k.instrs().iter().enumerate() {
        if let Opcode::Xop { unit, .. } = i.opcode() {
            let u = usize::from(unit.0);
            if u > next || u >= units.len() {
                let what = units.get(u).map_or_else(|| format!("unit {u}"), |n| format!("unit `{}`", short(n)));
                push(
                    Site::Instr(Pc::from_index(pc)),
                    codes::E503,
                    format!("{what} is used before unit {next}: units are numbered in first-use order"),
                );
                return;
            }
            next += usize::from(u == next);
        }
    }
    if let Some(unused) = units.get(next) {
        push(Site::Kernel, codes::E503, format!("custom unit `{}` is never used", short(unused)));
    }
}

/// Labels: identifiers, unique, at most one past the last instruction, in
/// source order, which never decreases in pc (spec R8.30).
fn check_labels(k: &Kernel, push: &mut impl FnMut(Site, Code, String)) {
    let n = k.instrs().len();
    let mut names: Vec<(&str, usize)> = k.labels().iter().enumerate().map(|(i, l)| (l.name.as_str(), i)).collect();
    names.sort_unstable();
    for w in names.windows(2) {
        if w[0].0 == w[1].0 {
            push(Site::Label(w[1].1), codes::E402, format!("duplicate label `{}`", short(w[1].0)));
        }
    }
    for (i, l) in k.labels().iter().enumerate() {
        if !valid_label(&l.name) {
            push(Site::Label(i), codes::E401, format!("bad label name `{}`", short(&l.name)));
        }
        if l.pc.index() > n {
            push(Site::Label(i), codes::E401, format!("label `{}` is past the end of the kernel", short(&l.name)));
        }
    }
    check_label_order(k, push);
}

/// Labels keep source order, which never decreases in pc (spec R8.30: the
/// binary form's `SYMS` holds them so).
fn check_label_order(k: &Kernel, push: &mut impl FnMut(Site, Code, String)) {
    if let Some(i) = k.labels().windows(2).position(|w| w[1].pc < w[0].pc) {
        let (a, b) = (&k.labels()[i], &k.labels()[i + 1]);
        push(
            Site::Label(i + 1),
            codes::E401,
            format!(
                "label `{}` (pc {}) is defined after `{}` (pc {}): labels are in source order",
                short(&b.name),
                b.pc,
                short(&a.name),
                a.pc
            ),
        );
    }
}

/// The kernel's name and an empty `.params` list: neither can be written in
/// text (spec section 7.2, R7.3; section 7.5), and the binary form cannot
/// hold them either (spec section 8.8.5: names are identifiers, and
/// `param_count` 0 is no `.params`).
fn check_name_and_params(k: &Kernel, push: &mut impl FnMut(Site, Code, String)) {
    if !valid_identifier(k.name()) {
        let name = short(k.name());
        push(Site::Kernel, codes::E105, format!("bad kernel name `{name}`: a name is `[A-Za-z_][A-Za-z0-9_]*`"));
    }
    if k.meta().params.as_ref().is_some_and(Vec::is_empty) {
        push(Site::Directive(Directive::Params), codes::E105, "`.params` declares no parameter kinds".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::RegId;
    use crate::ir::{KernelMeta, MemRef, Operand, ParamKind, Slot, Space};
    use std::num::NonZeroU8;

    fn codes_of(b: crate::ir::KernelBuilder) -> Vec<Code> {
        b.finish().err().map(|v| v.into_iter().map(|x| x.diag.code()).collect()).unwrap_or_default()
    }

    fn exit() -> Instr {
        Instr::build(Opcode::Exit).finish().unwrap()
    }

    fn mov(reg: u8) -> Instr {
        let r = Operand::Reg(RegId::new(reg).unwrap());
        Instr::build(Opcode::Mov).operand(Slot::D, r).operand(Slot::S0, Operand::Imm(1)).finish().unwrap()
    }

    #[test]
    fn v09_declared_parameters() {
        let ld = Instr::build(Opcode::Ld(Space::Arg))
            .operand(Slot::D, Operand::Reg(RegId::new(0).unwrap()))
            .operand(Slot::S0, Operand::Mem(MemRef { base: None, offset: 1 }))
            .finish()
            .unwrap();
        let meta = KernelMeta { params: Some(vec![ParamKind::Buffer]), ..KernelMeta::default() };
        let mut k = Kernel::build("k").meta(meta);
        k.push(ld, 1);
        k.push(exit(), 2);
        assert_eq!(codes_of(k), [codes::E502]);
    }

    #[test]
    fn v18_reg_covers_every_register() {
        let meta = |n| KernelMeta { regs: NonZeroU8::new(n), ..KernelMeta::default() };
        let mut k = Kernel::build("k").meta(meta(4));
        k.push(mov(4), 1);
        k.push(exit(), 2);
        assert_eq!(codes_of(k), [codes::E501]);
        let mut k = Kernel::build("k").meta(meta(5));
        k.push(mov(4), 1);
        k.push(exit(), 2);
        assert!(codes_of(k).is_empty());
    }

    #[test]
    fn v19_extension_unit_names() {
        let mut k = Kernel::build("k");
        let unit = k.xop_unit("Bad");
        let v = Operand::Vec(crate::ir::VecRef::new(RegId::new(0).unwrap(), 1).unwrap());
        k.push(
            Instr::build(Opcode::Xop { unit, func: 0 }).operand(Slot::D, v).operand(Slot::S0, v).finish().unwrap(),
            1,
        );
        k.push(exit(), 2);
        assert_eq!(codes_of(k), [codes::E503]);
    }

    #[test]
    fn v20_kernel_size_and_structure() {
        assert_eq!(codes_of(Kernel::build("k")), [codes::E504]);
        let mut k = Kernel::build("k");
        let bra = Instr::build(Opcode::Bra).target(Pc(7)).finish().unwrap();
        k.push(bra, 1);
        assert_eq!(codes_of(k), [codes::E403]);
        let mut k = Kernel::build("k");
        k.push(exit(), 1);
        k.label("L", Pc(0));
        k.label("L", Pc(1));
        assert_eq!(codes_of(k), [codes::E402]);
        let mut k = Kernel::build("k");
        k.push(exit(), 1);
        k.assert_uniform(Pc(0));
        assert_eq!(codes_of(k), [codes::E302]);
    }

    #[test]
    fn v22_final_exit_or_bra() {
        let mut k = Kernel::build("k");
        k.push(mov(1), 1);
        assert_eq!(codes_of(k), [codes::E508]);
        let mut k = Kernel::build("k");
        k.push(
            Instr::build(Opcode::Exit)
                .guard(crate::ir::Guard { pred: crate::ids::PredId::new(0).unwrap(), negated: false })
                .finish()
                .unwrap(),
            1,
        );
        assert_eq!(codes_of(k), [codes::E508]);
    }

    #[test]
    fn units_in_first_use_order() {
        let xop = |unit| {
            let v = Operand::Vec(crate::ir::VecRef::new(RegId::new(0).unwrap(), 1).unwrap());
            Instr::build(Opcode::Xop { unit, func: 0 }).operand(Slot::D, v).operand(Slot::S0, v).finish().unwrap()
        };
        let mut k = Kernel::build("k");
        let (a, b) = (k.xop_unit("a"), k.xop_unit("b"));
        k.push(xop(b), 1);
        k.push(xop(a), 2);
        k.push(exit(), 3);
        assert_eq!(codes_of(k), [codes::E503]);
        let mut k = Kernel::build("k");
        let a = k.xop_unit("a");
        k.xop_unit("unused");
        k.push(xop(a), 1);
        k.push(exit(), 2);
        assert_eq!(codes_of(k), [codes::E503]);
    }

    /// The kernel rules the binary form relies on (spec R8.30, section 8.8.5).
    #[test]
    fn names_params_and_label_order() {
        let mut k = Kernel::build("not a name");
        k.push(exit(), 1);
        assert_eq!(codes_of(k), [codes::E105]);
        let meta = KernelMeta { params: Some(Vec::new()), ..KernelMeta::default() };
        let mut k = Kernel::build("k").meta(meta);
        k.push(exit(), 1);
        assert_eq!(codes_of(k), [codes::E105]);
        let mut k = Kernel::build("k");
        k.push(exit(), 1);
        k.push(exit(), 2);
        k.label("B", Pc(1));
        k.label("A", Pc(0));
        assert_eq!(codes_of(k), [codes::E401]);
    }
}
