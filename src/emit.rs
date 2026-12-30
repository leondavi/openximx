// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The canonical text emitter: IR to `.ximx` text (spec section 7.6).
//!
//! [`to_text`] prints the version header, the program blocks, then each
//! kernel with its directives and one instruction per line (no `.end`:
//! a kernel runs to the next `.kernel`, R7.8). Each
//! instruction's spelling is synthesised from its IR fields in the fixed
//! modifier order of R7.9 (the IR keeps no mnemonic), with explicit
//! types and immediates that reassemble to the same bits (R7.8): decimal
//! integers, the shortest round-trip decimal for finite floats, and
//! `0fXXXXXXXX` (or a hexadecimal pattern for the 16-bit types) for NaNs
//! and other patterns no decimal reproduces. So `assemble(to_text(m))`
//! gives `m` back up to source line numbers, and `to_text` is idempotent
//! on its own output (R7.10).
//!
//! The emitter is linear in the module's size: label names are looked up
//! in a per-kernel table built once.

use crate::half;
use crate::ids::Pc;
use crate::ir::validate::imm_type;
use crate::ir::CvtClass;
use crate::ir::{
    BarrierFence, Cache, Hint, Instr, Kernel, MemOrder, Module, MulPart, Opcode, Operand, Program, Rnd, ScanKind,
    Scope, Slot, Ty, VecWidth, VoteMode,
};
use crate::tables::{self, TypeSuffixes};
use std::fmt::Write as _;

/// The indentation of directives and instructions inside a block.
pub(crate) const INDENT: &str = "    ";

/// The module as canonical `.ximx` text.
///
/// # Examples
///
/// ```
/// use openximx::{assemble, to_text, AsmOptions, SourceFile};
///
/// let src = SourceFile::new("k.ximx", ".kernel k\nsetp.lt.u32 p1, r0, 4\n@p1 bra DONE\nDONE: ret\n");
/// let text = to_text(&assemble(&src, &AsmOptions::default())?.module);
/// assert_eq!(
///     text,
///     ".ximx 0.1\n\n.kernel k\n    cmp.lt.u32 p1, r0, 4\n    @p1 bra DONE\nDONE:\n    exit\n"
/// );
/// // The canonical text assembles to the same module, and is a fixed point.
/// let again = assemble(&SourceFile::new("k.ximx", text.as_str()), &AsmOptions::default())?;
/// assert_eq!(to_text(&again.module), text);
/// # Ok::<(), openximx::Error>(())
/// ```
#[must_use]
pub fn to_text(module: &Module) -> String {
    let mut out = format!(".ximx {}\n", module.version());
    for p in module.programs() {
        out.push('\n');
        program(&mut out, p);
    }
    for k in module.kernels() {
        out.push('\n');
        kernel(&mut out, k);
    }
    out
}

/// The canonical text of every instruction of `kernel`, by PC, as it
/// appears in [`to_text`]'s output (labels named the same way). Listings
/// and disassemblers print these, so each listed instruction assembles
/// back to the same instruction. Linear in the kernel's size.
#[must_use]
pub fn instr_texts(kernel: &Kernel) -> Vec<String> {
    let names = LabelNames::new(kernel);
    kernel.instrs().iter().enumerate().map(|(i, ins)| instr(kernel, &names, Pc::from_index(i), ins)).collect()
}

fn program(out: &mut String, p: &Program) {
    let _ = writeln!(out, ".program {}", p.name);
    for r in &p.roles {
        let _ = writeln!(out, "{INDENT}.role {} kernel={} threads={}", r.name, r.kernel, r.threads);
    }
    for c in &p.channels {
        let _ = writeln!(out, "{INDENT}.channel {} depth={}", c.name, c.depth);
    }
    if let Some(n) = p.local_bytes {
        let _ = writeln!(out, "{INDENT}.local {n}");
    }
    out.push_str(".end\n");
}

fn kernel(out: &mut String, k: &Kernel) {
    let _ = writeln!(out, ".kernel {}", k.name());
    let m = k.meta();
    if let Some(kinds) = &m.params {
        let kinds: Vec<&str> = kinds.iter().map(|p| p.name()).collect();
        let _ = writeln!(out, "{INDENT}.params {}", kinds.join(", "));
    }
    if let Some(n) = m.regs {
        let _ = writeln!(out, "{INDENT}.reg {n}");
    }
    if m.local_bytes != 0 {
        let _ = writeln!(out, "{INDENT}.local {}", m.local_bytes);
    }
    if !m.models.is_any() {
        let names: Vec<&str> = m.models.iter().map(crate::ir::Model::name).collect();
        let _ = writeln!(out, "{INDENT}.model {}", names.join(", "));
    }
    if m.progress == crate::ir::Progress::Sg {
        let _ = writeln!(out, "{INDENT}.progress sg");
    }
    let names = LabelNames::new(k);
    for (i, ins) in k.instrs().iter().enumerate() {
        let pc = Pc::from_index(i);
        names.defs_at(pc, |n| {
            let _ = writeln!(out, "{n}:");
        });
        let _ = writeln!(out, "{INDENT}{}", instr(k, &names, pc, ins));
    }
    let end = Pc::from_index(k.instrs().len());
    names.defs_at(end, |n| {
        let _ = writeln!(out, "{n}:");
    });
}

/// The label names of a kernel: its own, in source order, plus `L<pc>` for
/// every branch target without one (a module decoded without symbols).
struct LabelNames<'k> {
    /// (pc, name), sorted by pc, source order within a pc.
    names: Vec<(Pc, std::borrow::Cow<'k, str>)>,
}

impl<'k> LabelNames<'k> {
    fn new(k: &'k Kernel) -> Self {
        let mut names: Vec<(Pc, std::borrow::Cow<'k, str>)> =
            k.labels().iter().map(|l| (l.pc, std::borrow::Cow::Borrowed(l.name.as_str()))).collect();
        let mut taken: std::collections::HashSet<String> = names.iter().map(|(_, n)| n.to_string()).collect();
        let labelled: std::collections::HashSet<Pc> = k.labels().iter().map(|l| l.pc).collect();
        let mut targets: Vec<Pc> = k.instrs().iter().filter_map(Instr::target).collect();
        targets.sort_unstable();
        targets.dedup();
        for t in targets {
            if !labelled.contains(&t) {
                let mut name = format!("L{t}");
                while taken.contains(&name) {
                    name.push('_');
                }
                taken.insert(name.clone());
                names.push((t, std::borrow::Cow::Owned(name)));
            }
        }
        // A stable sort keeps the source order of labels at one PC.
        names.sort_by_key(|(pc, _)| *pc);
        LabelNames { names }
    }

    /// Calls `f` with each label defined at `pc`.
    fn defs_at(&self, pc: Pc, mut f: impl FnMut(&str)) {
        let start = self.names.partition_point(|(p, _)| *p < pc);
        for (_, n) in self.names[start..].iter().take_while(|(p, _)| *p == pc) {
            f(n);
        }
    }

    /// The name branches to `pc` use: its first label.
    fn of(&self, pc: Pc) -> String {
        let i = self.names.partition_point(|(p, _)| *p < pc);
        match self.names.get(i) {
            Some((p, n)) if *p == pc => n.to_string(),
            _ => format!("L{pc}"),
        }
    }
}

/// One instruction's canonical text.
fn instr(k: &Kernel, names: &LabelNames<'_>, pc: Pc, i: &Instr) -> String {
    let mut s = String::new();
    if let Some(g) = i.guard() {
        let _ = write!(s, "@{}{} ", if g.negated { "!" } else { "" }, g.pred);
    }
    s.push_str(&mnemonic(k, pc, i));
    let ops: Vec<String> = if let Some(t) = i.target() {
        vec![names.of(t)]
    } else {
        tables::info(i.opcode())
            .text_slots()
            .filter_map(|slot| i.operand(slot).map(|o| operand(k, i, slot, o)))
            .collect()
    };
    if !ops.is_empty() {
        s.push(' ');
        s.push_str(&ops.join(", "));
    }
    s
}

/// The canonical mnemonic of an instruction (spec R7.9).
fn mnemonic(k: &Kernel, pc: Pc, i: &Instr) -> String {
    use Opcode as O;
    let op = i.opcode();
    let mut m = String::from(op.mnemonic());
    let mut add = |part: &str| {
        m.push('.');
        m.push_str(part);
    };
    // 2. space; 3. operation, comparison, mode, shape, hi, extension unit.
    match op {
        O::Ld(sp) | O::St(sp) => add(sp.name()),
        O::Atom(sp, a) | O::AtomNoret(sp, a) => {
            add(sp.name());
            add(a.name());
        }
        O::Cmp(c) => add(c.name()),
        O::Mul(MulPart::Hi) => add("hi"),
        O::SgReduce(r) | O::WgReduce(r) => add(r.name()),
        O::SgScan(r, kind) | O::WgScan(r, kind) => {
            add(r.name());
            // 4. scan kind.
            if kind == ScanKind::Excl {
                add(kind.name());
            }
        }
        O::SgVote(v) => add(v.name()),
        O::SgShuffle(s) => add(s.name()),
        O::Tmac(t) => add(t.name()),
        O::Xop { unit, func } => {
            add(k.xop_unit_name(unit).unwrap_or("unit"));
            if func != 0 {
                add(&func.to_string());
            }
        }
        _ => {}
    }
    // 5. memory order, unless the instruction's default.
    let default_order = match op {
        O::Atom(..) | O::AtomNoret(..) => MemOrder::Relaxed,
        O::Fence => MemOrder::Sc,
        _ => MemOrder::Weak,
    };
    if i.order() != default_order {
        add(i.order().name());
    }
    // 6. scope: `.dev` is the default, except on a fenced barrier.
    let fenced = matches!(op, O::BarrierWait(BarrierFence::Fenced) | O::BarrierArrive(BarrierFence::Fenced));
    if fenced || i.scope() != Scope::Dev {
        add(i.scope().name());
    }
    // 7. cache hint; 8. vector width.
    if i.cache() == Cache::L2Only {
        add("cg");
    }
    if i.width() != VecWidth::X1 {
        add(i.width().name());
    }
    // 9. rounding, spelled for the conversion class.
    if op == O::Cvt && i.rnd() != Rnd::None {
        let class = i.ty2().and_then(|src| CvtClass::of(i.ty(), src));
        let integral = class.is_some_and(CvtClass::rounds_to_integral);
        add(&format!("{}{}", i.rnd().name(), if integral { "i" } else { "" }));
    }
    // 10. placement hint.
    if let Some(Hint::Region(r)) = k.hint(pc) {
        add(r.name());
    }
    // 11. types, for every instruction that takes a type suffix.
    let typed =
        tables::info(op).type_suffixes != TypeSuffixes::None && !matches!(op, O::SgVote(VoteMode::Any | VoteMode::All));
    if typed {
        add(i.ty().name());
        if let Some(t2) = i.ty2() {
            add(t2.name());
        }
    }
    m
}

/// One operand's text.
fn operand(kernel: &Kernel, instr: &Instr, slot: Slot, op: Operand) -> String {
    match op {
        Operand::Reg(r) => r.to_string(),
        Operand::Pred { pred, negated } => format!("{}{pred}", if negated { "!" } else { "" }),
        Operand::Sreg(s) => s.to_string(),
        Operand::Imm(bits) => immediate(bits, imm_type(instr, slot)),
        Operand::Mem(m) => match (m.base, m.offset) {
            (Some(b), 0) => format!("[{b}]"),
            (Some(b), off) if off < 0 => format!("[{b}-{}]", i64::from(off).unsigned_abs()),
            (Some(b), off) => format!("[{b}+{off}]"),
            (None, off) => format!("[{off}]"),
        },
        Operand::Vec(v) if v.count() == 1 => format!("{{{}}}", v.first()),
        Operand::Vec(v) => format!("{{{}..{}}}", v.first(), v.last()),
        Operand::Chan(c) => kernel.channel_name(c).map_or_else(|| c.to_string(), str::to_string),
    }
}

/// An immediate as text that the front end reads back as `bits` in a slot
/// of type `ty`.
fn immediate(bits: u32, ty: Ty) -> String {
    #[allow(clippy::cast_possible_wrap)]
    let signed = bits as i32;
    if let Some(fmt) = ty.half() {
        let packed = ty.is_packed();
        let lo = bits & 0xffff;
        let hex = || if packed { format!("0x{bits:08x}") } else { format!("0x{bits:04x}") };
        if (packed && bits >> 16 != lo) || (!packed && bits >> 16 != 0) {
            return hex();
        }
        let lo16 = u16::try_from(lo).unwrap_or(0);
        let wide = half::to_f32(lo16, fmt);
        let text = float_text(wide);
        // Prefer the decimal when it rounds back to exactly these bits.
        return match text {
            Some(t) if half::from_f32(wide, fmt) == lo16 => t,
            _ => hex(),
        };
    }
    match ty {
        Ty::F32 => float_text(bits).unwrap_or_else(|| format!("0f{bits:08x}")),
        // Signed slots print the signed value, every other integer slot the
        // unsigned one (spec R7.8 item 4).
        t if t.is_signed() => signed.to_string(),
        _ => bits.to_string(),
    }
}

/// The shortest decimal text that parses back to the binary32 pattern
/// `bits`, `inf` or `-inf`; `None` for a NaN (which needs its pattern).
fn float_text(bits: u32) -> Option<String> {
    let v = f32::from_bits(bits);
    if v.is_nan() {
        None
    } else if v.is_infinite() {
        Some(if v > 0.0 { "inf".into() } else { "-inf".into() })
    } else {
        // `{:?}` is Rust's shortest round-trip representation, and always
        // has a point or an exponent, so the front end reads a float.
        Some(format!("{v:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn immediates_reassemble_to_their_bits() {
        use crate::syntax::literal::immediate as read;
        let cases: &[(u32, Ty)] = &[
            (0, Ty::U32),
            (0xffff_ffff, Ty::U32),
            (0x8000_0000, Ty::S32),
            (0xffff_ff80, Ty::S8),
            (200, Ty::U8),
            (0x3fc0_0000, Ty::F32),
            (0x8000_0000, Ty::F32),
            (0x7f80_0000, Ty::F32),
            (0x7fc0_0001, Ty::F32),
            (0xffc0_0000, Ty::F32),
            (0x0000_0001, Ty::F32),
            (0x3c00, Ty::F16),
            (0x7e01, Ty::F16),
            (0x3c00_3c00, Ty::F16x2),
            (0x3c00_4000, Ty::Bf16x2),
            (0x0001, Ty::Bf16),
        ];
        for &(bits, ty) in cases {
            let text = immediate(bits, ty);
            assert_eq!(read(&text, ty), Ok(bits), "{bits:#x} as {ty}: `{text}`");
        }
        assert_eq!(immediate(0x7fc0_0001, Ty::F32), "0f7fc00001");
        assert_eq!(immediate(0x3fc0_0000, Ty::F32), "1.5");
        assert_eq!(immediate(0xffff_ffff, Ty::U32), "4294967295");
        assert_eq!(immediate(0xffff_ffff, Ty::S32), "-1");
    }
}
