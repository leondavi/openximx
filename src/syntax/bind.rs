// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Operand binding: one operand's text into an IR [`Operand`] of a kind its
//! slot accepts (spec section 7.4, step 5; section 6.5 for the signatures).
//!
//! The shape of the text decides what it is (`[` a memory reference, `{` a
//! register vector, `%` a special register, `!` or `p` and a digit a
//! predicate, `r` and digits a register, otherwise an immediate or a name),
//! and the slot's [`KindSet`] decides whether that is allowed. Errors carry
//! the codes of appendix C: E201 registers and vectors, E202 predicates,
//! E203 special registers, E204 immediates, E205 memory references, E206
//! small constants, E702 channel names.

use super::lexer::Piece;
use super::literal;
use crate::diag::suggest::{closest, did_you_mean};
use crate::diag::{codes, Code, Diagnostic};
use crate::ids::{PredId, RegId};
use crate::ir::validate::valid_identifier;
use crate::ir::{MemRef, Operand, Sreg, Ty, VecRef};
use crate::tables::{sreg, Kind, KindSet};

/// A binding error: the code and message, located by the caller at the
/// operand's span.
pub(crate) type BindError = (Code, String);

fn fail<T>(code: Code, msg: impl Into<String>) -> Result<T, BindError> {
    Err((code, msg.into()))
}

/// Attaches the span and line of `piece` to a binding error.
///
/// An unknown special register gets the closest known one as a "did you
/// mean" label, and an upper-case register its lower-case spelling, both
/// from the operand's text.
pub(crate) fn locate(err: BindError, piece: Piece<'_>, line: u32) -> Diagnostic {
    let d = Diagnostic::error(err.0, err.1).at(piece.span, line);
    let text = piece.text;
    let label = match err.0 {
        c if c == codes::E203 => {
            let known: Vec<String> = sreg::spellings().collect();
            closest(text, known.iter().map(String::as_str)).map(did_you_mean)
        }
        c if c == codes::E201 && (text.starts_with('R') || text.starts_with("%R")) => {
            Some(format!("{} (registers are lower case)", did_you_mean(&text.to_ascii_lowercase())))
        }
        _ => None,
    };
    match label {
        Some(l) => d.with_label(l),
        None => d,
    }
}

/// A register `r0`-`r254`: `r` (or the older `%r`, spec appendix D) then a
/// decimal number without leading zeros. `Err(())` for text that starts
/// like a register but is not one.
fn register(s: &str) -> Option<Result<RegId, ()>> {
    let digits = s.strip_prefix("%r").or_else(|| s.strip_prefix('r'))?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return digits.bytes().next().is_some_and(|b| b.is_ascii_digit()).then_some(Err(()));
    }
    if digits.len() > 1 && digits.starts_with('0') {
        return Some(Err(()));
    }
    Some(digits.parse::<u8>().ok().and_then(RegId::new).ok_or(()))
}

/// A predicate `p0`-`p7`, optionally preceded by `!`: `p` and exactly one
/// digit. `Err(())` for text that starts like a predicate but is
/// not one (`p8`, `p01`, `p+1`), which is E202 everywhere.
fn predicate(s: &str) -> Option<Result<(PredId, bool), ()>> {
    let (negated, body) = match s.strip_prefix('!') {
        Some(b) => (true, b),
        None => (false, s),
    };
    let rest = body.strip_prefix('p')?;
    let starts_like = negated || rest.bytes().next().is_some_and(|b| b.is_ascii_digit() || b == b'+' || b == b'-');
    if !starts_like {
        return None;
    }
    let pred = match rest.as_bytes() {
        [d @ b'0'..=b'7'] => PredId::new(d - b'0'),
        _ => None,
    };
    Some(pred.map(|p| (p, negated)).ok_or(()))
}

fn reg_or_fail(s: &str) -> Result<RegId, BindError> {
    match register(s) {
        Some(Ok(r)) => Ok(r),
        Some(Err(())) => fail(codes::E201, format!("bad register `{s}` (registers are r0..r254)")),
        None => fail(codes::E201, format!("expected a register r0..r254, found `{s}`")),
    }
}

/// `{r4, r5, r6}` or `{r4..r7}`: consecutive registers, 1 to 64, the last at
/// most `r254`. In a vector-only slot a single register is a vector of one.
fn vector(s: &str) -> Result<VecRef, BindError> {
    if let Some(Ok(r)) = register(s) {
        // A single register is a vector of one, which is always in range.
        return VecRef::new(r, 1).ok_or_else(|| (codes::E201, format!("bad register `{s}`")));
    }
    let bad = || (codes::E201, format!("expected consecutive registers `{{r4, r5}}` or `{{r4..r7}}`, found `{s}`"));
    let inner = s.strip_prefix('{').and_then(|x| x.strip_suffix('}')).ok_or_else(bad)?;
    let (first, last) = if let Some((a, b)) = inner.split_once("..") {
        let a = register(a.trim()).and_then(Result::ok).ok_or_else(bad)?;
        let b = register(b.trim()).and_then(Result::ok).ok_or_else(bad)?;
        (a, b)
    } else {
        let mut regs = inner.split(',').map(|r| register(r.trim()).and_then(Result::ok));
        let first = regs.next().flatten().ok_or_else(bad)?;
        let mut last = first;
        for r in regs {
            let r = r.ok_or_else(bad)?;
            if Some(r) != last.offset(1) {
                return fail(codes::E201, format!("the registers of `{s}` must be consecutive (at most 64)"));
            }
            last = r;
        }
        (first, last)
    };
    let count = last.get().checked_sub(first.get()).map(|d| u16::from(d) + 1);
    count
        .and_then(|n| u8::try_from(n).ok())
        .and_then(|n| VecRef::new(first, n))
        .ok_or_else(|| (codes::E201, format!("the registers of `{s}` must be consecutive (at most 64)")))
}

/// `[rN]`, `[rN+imm]`, `[rN-imm]` or `[imm]`; the offset must fit in 32
/// bits, signed or unsigned (addresses wrap at 32 bits).
fn memory(s: &str) -> Result<MemRef, BindError> {
    let inner: String = s
        .strip_prefix('[')
        .and_then(|x| x.strip_suffix(']'))
        .ok_or_else(|| (codes::E205, format!("expected memory operand `[rN+imm]`, found `{s}`")))?
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let offset = |text: &str| -> Result<i32, BindError> {
        let lit = literal::parse_int(text).ok_or_else(|| (codes::E205, format!("bad offset in `{s}`")))?;
        if lit.value < i128::from(i32::MIN) || lit.value > i128::from(u32::MAX) {
            return fail(codes::E205, format!("offset in `{s}` does not fit in 32 bits"));
        }
        // Offsets wrap in the 32-bit address space: keep the low 32 bits.
        let low = u32::try_from(lit.value & 0xffff_ffff).unwrap_or(0);
        Ok(low.cast_signed())
    };
    if inner.starts_with('r') {
        let split = inner.find(['+', '-']);
        let (base, off) = match split {
            Some(i) => (&inner[..i], Some(&inner[i..])),
            None => (inner.as_str(), None),
        };
        let Some(Ok(base)) = register(base) else {
            return fail(codes::E205, format!("bad memory operand `{s}`"));
        };
        let offset = match off {
            Some(o) if o.starts_with("+-") || o.starts_with("-+") || o.starts_with("++") => {
                return fail(codes::E205, format!("bad offset in `{s}`"));
            }
            Some(o) => offset(o)?,
            None => 0,
        };
        return Ok(MemRef { base: Some(base), offset });
    }
    if literal::parse_int(&inner).is_none() {
        return fail(codes::E205, format!("bad memory operand `{s}`"));
    }
    Ok(MemRef { base: None, offset: offset(&inner)? })
}

/// Binds one operand's text to an operand of a kind in `kinds`. `imm_ty`
/// is the type an immediate in this slot is formed with (spec R5.11);
/// `chan` resolves a channel name to the kernel's channel table.
pub(crate) fn operand(
    s: &str,
    kinds: KindSet,
    imm_ty: Ty,
    chan: &mut dyn FnMut(&str) -> Option<Operand>,
) -> Result<Operand, BindError> {
    if s.is_empty() {
        return fail(codes::E104, "an operand is empty (remove the extra comma)");
    }
    let wants = |k: Kind| kinds.has(k);
    let want_pred = wants(Kind::Pred) || wants(Kind::PredNeg);
    // Memory references.
    if s.starts_with('[') || (wants(Kind::Mem) && !wants(Kind::Reg)) {
        if !wants(Kind::Mem) {
            return fail(codes::E205, format!("`{s}`: a memory operand is not allowed here"));
        }
        return memory(s).map(Operand::Mem);
    }
    // Vectors: a braced list, or any register in a vector-only slot.
    if s.starts_with('{') || (wants(Kind::Vec) && !wants(Kind::Reg) && !want_pred) {
        if !wants(Kind::Vec) {
            return fail(codes::E201, format!("`{s}`: a register vector is not allowed here"));
        }
        return vector(s).map(Operand::Vec);
    }
    // Predicates, in any slot: `p9` is a bad predicate everywhere.
    if let Some(p) = predicate(s) {
        let (pred, negated) = p.map_err(|()| (codes::E202, format!("expected a predicate p0..p7, found `{s}`")))?;
        if !want_pred {
            return fail(
                codes::E202,
                format!("expected a register, special register or immediate, found predicate `{s}`"),
            );
        }
        if negated && !wants(Kind::PredNeg) {
            return fail(
                codes::E202,
                format!("expected a predicate p0..p7, found `{s}` (a destination cannot be negated)"),
            );
        }
        return Ok(Operand::Pred { pred, negated });
    }
    if want_pred && !wants(Kind::Reg) {
        return fail(codes::E202, format!("expected a predicate p0..p7, found `{s}`"));
    }
    // Registers.
    if let Some(r) = register(s) {
        let r = r.map_err(|()| (codes::E201, format!("bad register `{s}` (registers are r0..r254)")))?;
        if !wants(Kind::Reg) {
            return fail(kind_code(kinds), format!("`{s}`: a register is not allowed here"));
        }
        return Ok(Operand::Reg(r));
    }
    if wants(Kind::Reg) && !wants(Kind::Sreg) && !wants(Kind::Imm) {
        return reg_or_fail(s).map(Operand::Reg);
    }
    // Special registers.
    if s.starts_with('%') {
        if !wants(Kind::Sreg) {
            return fail(kind_code(kinds), format!("`{s}`: a special register is not allowed here"));
        }
        return Sreg::parse(s).map(Operand::Sreg).ok_or((codes::E203, format!("unknown special register `{s}`")));
    }
    // Channel names.
    if wants(Kind::Chan) {
        if !valid_identifier(s) {
            return fail(
                codes::E702,
                format!("`{s}` is not a channel name (a name declared by `.channel NAME depth=D`)"),
            );
        }
        return chan(s).ok_or((codes::E702, format!("a kernel may use at most 256 channels; `{s}` is one too many")));
    }
    // Immediates.
    if !wants(Kind::Imm) {
        return fail(kind_code(kinds), format!("unexpected operand `{s}`"));
    }
    if kinds == KindSet::L || kinds == KindSet::L.or(KindSet::NONE) {
        // Small constants (barrier operands) take integers only.
        if literal::parse_int(s).is_none() {
            return fail(codes::E206, format!("`{s}`: expected a constant number"));
        }
    }
    if s.starts_with('r') && !literal::looks_numeric(s) {
        return fail(codes::E201, format!("bad register `{s}` (registers are r0..r254)"));
    }
    literal::immediate(s, imm_ty).map(Operand::Imm).map_err(|m| (codes::E204, m))
}

/// The code for an operand of the wrong kind in a slot accepting `kinds`.
fn kind_code(kinds: KindSet) -> Code {
    if kinds.has(Kind::Mem) {
        codes::E205
    } else if kinds.has(Kind::Reg) || kinds.has(Kind::Vec) {
        codes::E201
    } else if kinds.has(Kind::Pred) || kinds.has(Kind::PredNeg) {
        codes::E202
    } else if kinds.has(Kind::Imm) {
        codes::E204
    } else {
        codes::E104
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bind(s: &str, kinds: KindSet) -> Result<Operand, Code> {
        operand(s, kinds, Ty::U32, &mut |_| None).map_err(|e| e.0)
    }

    fn reg(n: u8) -> Operand {
        Operand::Reg(RegId::new(n).unwrap())
    }

    #[test]
    fn registers() {
        assert_eq!(bind("r254", KindSet::R), Ok(reg(254)));
        assert_eq!(bind("r255", KindSet::R), Err(codes::E201));
        assert_eq!(bind("r01", KindSet::R), Err(codes::E201));
        assert_eq!(bind("R0", KindSet::R), Err(codes::E201));
        assert_eq!(bind("r3", KindSet::VALUE), Ok(reg(3)));
        assert_eq!(bind("rx", KindSet::VALUE), Err(codes::E201));
        assert_eq!(bind("%r7", KindSet::R), Ok(reg(7)));
        assert_eq!(bind("%rlid", KindSet::VALUE), Ok(Operand::Sreg(Sreg::RoleLid)));
    }

    #[test]
    fn predicates_fix_b7_b9_w1() {
        let p = |n, negated| Ok(Operand::Pred { pred: PredId::new(n).unwrap(), negated });
        assert_eq!(bind("p7", KindSet::P), p(7, false));
        assert_eq!(bind("!p3", KindSet::P_NEG), p(3, true));
        assert_eq!(bind("!p3", KindSet::P), Err(codes::E202));
        for bad in ["p8", "p01", "p+1", "p9", "!p", "p3!"] {
            assert_eq!(bind(bad, KindSet::P_NEG), Err(codes::E202), "{bad}");
        }
        assert_eq!(bind("p9", KindSet::VALUE), Err(codes::E202));
        assert_eq!(bind("p1", KindSet::VALUE), Err(codes::E202));
    }

    #[test]
    fn memory_references() {
        let m = |base: Option<u8>, offset| Ok(Operand::Mem(MemRef { base: base.and_then(RegId::new), offset }));
        assert_eq!(bind("[r2]", KindSet::M), m(Some(2), 0));
        assert_eq!(bind("[r2 + 16]", KindSet::M), m(Some(2), 16));
        assert_eq!(bind("[r2-4]", KindSet::M), m(Some(2), -4));
        assert_eq!(bind("[1024]", KindSet::M), m(None, 1024));
        assert_eq!(bind("[0xffffffff]", KindSet::M), m(None, -1));
        assert_eq!(bind("[r2+-4]", KindSet::M), Err(codes::E205));
        assert_eq!(bind("[r0,,4]", KindSet::M), Err(codes::E205));
        assert_eq!(bind("[r2+0x1_0000_0000]", KindSet::M), Err(codes::E205));
        assert_eq!(bind("r2", KindSet::M), Err(codes::E205));
    }

    #[test]
    fn vectors() {
        let v = |f, n| Ok(Operand::Vec(VecRef::new(RegId::new(f).unwrap(), n).unwrap()));
        assert_eq!(bind("{r4, r5, r6, r7}", KindSet::V), v(4, 4));
        assert_eq!(bind("{r4..r7}", KindSet::V), v(4, 4));
        assert_eq!(bind("r9", KindSet::V), v(9, 1));
        assert_eq!(bind("{r4, r6}", KindSet::V), Err(codes::E201));
        assert_eq!(bind("{ , }", KindSet::V), Err(codes::E201));
        assert_eq!(bind("{r0..r64}", KindSet::V), Err(codes::E201));
        assert_eq!(bind("{r250..r254}", KindSet::V), v(250, 5));
        assert_eq!(bind("{r4, r5}", KindSet::R.or(KindSet::V)), v(4, 2));
        assert_eq!(bind("r4", KindSet::R.or(KindSet::V)), Ok(reg(4)));
    }

    #[test]
    fn values_and_constants() {
        assert_eq!(bind("%lane", KindSet::VALUE), Ok(Operand::Sreg(Sreg::Lane)));
        assert_eq!(bind("%lanes", KindSet::VALUE), Err(codes::E203));
        assert_eq!(bind("-1", KindSet::VALUE), Ok(Operand::Imm(u32::MAX)));
        assert_eq!(bind("x", KindSet::VALUE), Err(codes::E204));
        assert_eq!(bind("", KindSet::VALUE), Err(codes::E104));
        assert_eq!(bind("1.5", KindSet::L), Err(codes::E206));
        assert_eq!(bind("%lane", KindSet::L), Err(codes::E204));
    }
}
