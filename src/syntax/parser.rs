// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Instruction lines into IR instructions (spec section 7.4, steps 2-6).
//!
//! In order: read the guard; split the mnemonic into base and modifiers;
//! map older spellings to primary ones and drop the modifiers of table
//! 7.4-B; look up the table entry (E103); bind each modifier to one of the
//! entry's groups (E302 unknown or conflicting, E303 missing) or count it
//! as a type (E301); bind the operands slot by slot ([`super::bind`]); and
//! build the instruction, which runs the validator of spec section 6.6.
//! Branch labels are returned unresolved; the kernel resolves them once it
//! has seen every label. Along with the instruction it returns where each
//! part of the statement is and the older spellings it uses, for the
//! source map.

use super::bind;
use super::lexer::{split_operands, Piece};
use super::modifier::{bind_modifiers, entry, opcode, primary_spelling, Bound, ModValue};
use super::older;
use crate::diag::suggest::{closest, did_you_mean};
use crate::diag::{codes, Diagnostic};
use crate::ids::PredId;
use crate::ir::kernel::KernelBuilder;
use crate::ir::validate::{self, valid_unit_name};
use crate::ir::CvtClass;
use crate::ir::{Cache, Guard, Instr, InstrBuilder, Opcode, Region, Rnd, Space, Ty, VoteMode, XopUnit};
use crate::span::{InstrParts, OlderSpelling, Span};
use crate::tables::{self, spelling, InstrInfo, TypeSuffixes};

/// One instruction line, parsed.
pub(crate) struct Parsed<'a> {
    /// The instruction, valid by rules V-1 to V-17 and V-21; a `bra` has a
    /// placeholder target until `branch` is resolved.
    pub(crate) instr: Instr,
    /// The label a `bra` names, unresolved.
    pub(crate) branch: Option<Piece<'a>>,
    /// The `.thin` or `.wide` hint of a `bra`.
    pub(crate) hint: Option<Region>,
    /// W105 for a trailing comma after the last operand.
    pub(crate) warning: Option<Diagnostic>,
    /// True for a `bra` written with the legacy `.uni` modifier, which the
    /// IR records as a uniformity assertion of the kernel.
    pub(crate) uniform: bool,
    /// Where the guard, mnemonic and operands are.
    pub(crate) parts: InstrParts,
    /// The older spellings of appendix D the statement uses.
    pub(crate) older: Vec<OlderSpelling>,
}

/// The guard of a line, `@p` or `@!p`, and the rest of the line.
fn guard(line: Piece<'_>, lineno: u32) -> Result<(Option<(Guard, Span)>, Piece<'_>), Diagnostic> {
    let line = line.trim();
    if !line.text.starts_with('@') {
        return Ok((None, line));
    }
    let (g, rest) = line.split_word();
    if rest.is_empty() {
        return Err(Diagnostic::error(codes::E104, "guard predicate without instruction").at(g.span, lineno));
    }
    let body = &g.text[1..];
    let (negated, p) = match body.strip_prefix('!') {
        Some(p) => (true, p),
        None => (false, body),
    };
    let pred = match p.as_bytes() {
        [b'p', d @ b'0'..=b'7'] => PredId::new(d - b'0'),
        _ => None,
    };
    let pred = pred.ok_or_else(|| {
        Diagnostic::error(codes::E202, format!("bad guard predicate `{}`", g.text)).at(g.span, lineno)
    })?;
    Ok((Some((Guard { pred, negated }, g.span)), rest))
}

/// Parses the extension part of `xop.<unit>[.<func>]`: the unit's index in
/// the kernel and the function number.
fn xop_unit(mods: &[&str], mn: &str, kernel: &mut KernelBuilder) -> Result<(XopUnit, u8), (crate::diag::Code, String)> {
    const FORM: &str = "xop.<unit>[.<func>] D, A[, B[, C]]";
    let Some(&name) = mods.first() else {
        return Err((codes::E303, format!("xop needs a custom unit name: {FORM}")));
    };
    if !valid_unit_name(name) {
        return Err((
            codes::E503,
            format!("`{mn}`: bad custom unit name `{name}` (lowercase letters, digits and `_`, starting with a letter, at most 16)"),
        ));
    }
    let func = match mods.get(1) {
        None => 0,
        Some(f) => match super::literal::parse_count(f).and_then(|v| u8::try_from(v).ok()) {
            Some(v) => v,
            None => {
                return Err((codes::E206, format!("`{mn}`: the xop function must be a number 0..=255, found `.{f}`")))
            }
        },
    };
    if mods.len() > 2 {
        return Err((codes::E302, format!("`{mn}`: too many modifiers; the form is {FORM}")));
    }
    if kernel.find_xop_unit(name).is_none() && kernel.xop_unit_count() >= XopUnit::MAX_UNITS {
        return Err((codes::E503, format!("a kernel may name at most {} custom units", XopUnit::MAX_UNITS)));
    }
    Ok((kernel.xop_unit(name), func))
}

/// Parses one instruction line (labels already removed) into an
/// instruction of `kernel`'s context.
pub(crate) fn instruction<'a>(
    line: Piece<'a>,
    lineno: u32,
    kernel: &mut KernelBuilder,
) -> Result<Parsed<'a>, Diagnostic> {
    let (guard, rest) = guard(line, lineno)?;
    let (mn_piece, ops_piece) = rest.split_word();
    let mut parts = InstrParts { mnemonic: mn_piece.span, guard: guard.map(|g| g.1), ..InstrParts::default() };
    let mut older = Vec::new();
    let mn = mn_piece.text;
    let here = |code, msg: String| Diagnostic::error(code, msg).at(mn_piece.span, lineno);
    let lower = mn.to_ascii_lowercase();
    let mut words = lower.split('.');
    let base = words.next().unwrap_or_default();
    let raw_mods: Vec<&str> = words.collect();

    // `xop`: unit names may look like types or modifiers (`u8`, `add`).
    let (info, bound, xop) = if base == "xop" {
        let x = xop_unit(&raw_mods, mn, kernel).map_err(|(c, m)| here(c, m))?;
        let info = tables::lookup("xop").ok_or_else(|| here(codes::E000, "no xop entry".into()))?;
        (info, Bound::default(), Some(x))
    } else {
        let mut mods: Vec<String> = raw_mods.iter().map(|m| (*m).to_string()).collect();
        let written_base = base;
        let base = primary_spelling(base, &mut mods);
        let info = entry(&base, &mut mods).map_err(|(c, m)| {
            let d = here(c, m);
            match closest(written_base, spelling::mnemonic_bases()) {
                Some(s) if c == codes::E103 => d.with_label(did_you_mean(s)),
                _ => d,
            }
        })?;
        older::in_mnemonic(mn_piece, lineno, &mut older);
        let bound = bind_modifiers(info, &mods, mn).map_err(|(c, m)| here(c, m))?;
        (info, bound, None)
    };
    let op = opcode(info, &bound, xop).map_err(|m| here(codes::E303, m))?;

    // Types (step 4): one, or exactly two for `cvt`, `dot4` and `tmac`.
    let types = &bound.types;
    match info.type_suffixes {
        TypeSuffixes::Two if types.len() != 2 => {
            let msg = if op == Opcode::Cvt {
                "cvt needs a destination and a source type, e.g. cvt.f32.s32".to_string()
            } else {
                format!("`{0}` needs an accumulator and an input type, e.g. {0}.s32.s8", info.name)
            };
            return Err(here(codes::E301, msg));
        }
        TypeSuffixes::One if types.len() > 1 => {
            return Err(here(codes::E301, format!("`{mn}` takes one type suffix, found {}", types.len())))
        }
        _ => {}
    }
    if matches!(op, Opcode::SgVote(VoteMode::Any | VoteMode::All)) && !types.is_empty() {
        return Err(here(codes::E301, format!("`sgvote.any` and `sgvote.all` do not take a type, found `{mn}`")));
    }
    let ty = match (types.first(), op) {
        (Some(&t), _) => t,
        (None, Opcode::SgVote(VoteMode::Ballot)) => Ty::B32,
        (None, _) => info.default_ty,
    };
    let ty2 = types.get(1).copied();

    let mut b: InstrBuilder = Instr::build(op).ty(ty);
    if let Some(t2) = ty2 {
        b = b.ty2(t2);
    }
    if let Some((g, _)) = guard {
        b = b.guard(g);
    }
    let mut hint = None;
    for v in &bound.values {
        b = match *v {
            ModValue::Order(o) => b.order(o),
            ModValue::Scope(s) => b.scope(s),
            // `.cg` is a hint of global loads; on every other `ld` it is
            // dropped (spec table 7.4-B), so only binary input can carry the
            // L2 bit that V-7 refuses on a non-global `ld`.
            ModValue::Cache if op == Opcode::Ld(Space::Global) => b.cache(Cache::L2Only),
            ModValue::Width(w) => b.width(w),
            ModValue::Hint(r) => {
                hint = Some(r);
                b
            }
            _ => b,
        };
    }
    if op == Opcode::Cvt {
        b = b.rnd(cvt_rounding(ty, ty2, &bound).map_err(|m| here(codes::E302, format!("`{mn}`: {m}")))?);
    }

    // Operands (step 5).
    let (ops, warning) = operand_list(ops_piece, mn, lineno)?;
    let mut branch = None;
    if op == Opcode::Bra {
        match ops.as_slice() {
            [l] if validate::valid_label(l.text) => branch = Some(*l),
            [l] => {
                return Err(Diagnostic::error(codes::E403, format!("bad branch target `{}`", l.text)).at(l.span, lineno))
            }
            _ => return Err(here(codes::E104, format!("`{mn}` expects 1 operand, a label, found {}", ops.len()))),
        }
    } else {
        let span = ops_piece.span.to(mn_piece.span);
        b = bind_operands(b, info, &ops, &Site { mn, span, line: lineno }, kernel, &mut parts)?;
        for op in &ops {
            older::in_operand(*op, lineno, &mut older);
        }
    }
    let span = mn_piece.span.to(ops_piece.span);
    let instr = b.finish().map_err(|d| d.at(span, lineno))?;
    let uniform = op == Opcode::Bra && raw_mods.contains(&"uni");
    Ok(Parsed { instr, branch, hint, warning, uniform, parts, older })
}

/// The operand pieces of an instruction line. A trailing comma after the
/// last operand is dropped with W105 (spec R7.3 item 9), returned as the
/// warning; an empty operand anywhere else is E104. An empty piece is a
/// point just after its comma, or at the next comma, so both diagnostics
/// point at a comma.
fn operand_list<'a>(
    ops_piece: Piece<'a>,
    mn: &str,
    lineno: u32,
) -> Result<(Vec<Piece<'a>>, Option<Diagnostic>), Diagnostic> {
    let mut ops = split_operands(ops_piece);
    let mut warning = None;
    if ops.len() > 1 && ops.last().is_some_and(|p| p.is_empty()) {
        let at = ops.pop().map_or(ops_piece.span.end(), |p| p.span.start());
        let comma = Span::new(at.saturating_sub(1), at);
        warning = Some(Diagnostic::warning(codes::W105, "trailing comma after the last operand").at(comma, lineno));
    }
    if let Some(k) = ops.iter().position(|p| p.is_empty()) {
        let at = ops[k].span.start();
        let msg = format!("operand {} of `{mn}` is empty (remove the extra comma)", k + 1);
        return Err(Diagnostic::error(codes::E104, msg).at(Span::new(at, at.saturating_add(1)), lineno));
    }
    Ok((ops, warning))
}

/// The rounding direction of a `cvt` to `ty` from `ty2` with the bound
/// modifiers, by its conversion class (spec section 5.6, R5.9, and table
/// 7.4-A): the class default without a rounding modifier; an integral
/// spelling (`.rni`) only where the class rounds to an integral value; a
/// plain spelling dropped on a same-format float conversion. A pair with no
/// class keeps what was written, and the validator refuses it (E301).
fn cvt_rounding(ty: Ty, ty2: Option<Ty>, bound: &Bound) -> Result<Rnd, &'static str> {
    let class = ty2.and_then(|s| CvtClass::of(ty, s));
    let written =
        bound.find(|v| if let ModValue::Rounding { dir, integral } = v { Some((dir, integral)) } else { None });
    Ok(match (class, written) {
        (Some(c), None) => c.default_rnd(),
        (Some(c), Some((_, true))) if !c.rounds_to_integral() => {
            return Err(
                "the integral roundings .rzi .rni .rmi .rpi are for float-to-integer and f32-to-f32 conversions",
            );
        }
        (Some(CvtClass::FloatToFloat), Some((_, false))) | (None, None) => Rnd::None,
        (_, Some((dir, _))) => dir,
    })
}

/// Where an instruction is, for operand-count errors.
struct Site<'a> {
    mn: &'a str,
    span: crate::span::Span,
    line: u32,
}

/// Binds the text operands to the entry's slots in text order (spec
/// section 7.4, step 5): E104 for a wrong count, E2xx for a wrong operand.
fn bind_operands(
    mut b: InstrBuilder,
    info: &InstrInfo,
    ops: &[Piece<'_>],
    at: &Site<'_>,
    kernel: &mut KernelBuilder,
    parts: &mut InstrParts,
) -> Result<InstrBuilder, Diagnostic> {
    let total = info.text_slots().count();
    let required = info.text_slots().filter(|s| !info.signature[s.index()].allows_none()).count();
    if ops.len() < required || ops.len() > total {
        let want = if required == total { required.to_string() } else { format!("{required} to {total}") };
        let plural = if want == "1" { "" } else { "s" };
        let msg = format!("`{}` expects {want} operand{plural}, found {}", at.mn, ops.len());
        return Err(Diagnostic::error(codes::E104, msg).at(at.span, at.line));
    }
    // The fields that decide immediate types are bound already.
    let probe = b.peek();
    for (piece, slot) in ops.iter().zip(info.text_slots()) {
        let imm_ty = validate::imm_type(&probe, slot);
        let mut chan = |name: &str| kernel.channel(name).map(crate::ir::Operand::Chan);
        let operand = bind::operand(piece.text, info.signature[slot.index()], imm_ty, &mut chan)
            .map_err(|e| bind::locate(e, *piece, at.line))?;
        b = b.operand(slot, operand);
        parts.operands[slot.index()] = Some(piece.span);
    }
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Instr, (crate::diag::Code, String)> {
        let mut k = crate::ir::Kernel::build("k");
        instruction(Piece::new(text, 0), 1, &mut k).map(|p| p.instr).map_err(|d| (d.code(), d.message().to_string()))
    }

    fn code(text: &str) -> Option<crate::diag::Code> {
        parse(text).err().map(|e| e.0)
    }

    #[test]
    fn older_spellings_map_to_primary_ones() {
        assert_eq!(parse("setp.lt.u32 p1, r0, 4"), parse("cmp.lt.u32 p1, r0, 4"));
        assert_eq!(parse("mad.lo.u32 r1, r2, r3, r4"), parse("mad.u32 r1, r2, r3, r4"));
        assert_eq!(parse("ld.param.u32 r1, [0]"), parse("ld.arg.u32 r1, [0]"));
        assert_eq!(parse("bar.sync 0"), parse("barrier.wait 0"));
        assert_eq!(parse("barrier"), parse("barrier.wait"));
        assert_eq!(parse("red.global.add.u32 [r1], 1"), parse("atom.noret.global.add.u32 [r1], 1"));
        assert_eq!(parse("shfl.bfly.b32 r1, r2, 1"), parse("sgshuffle.xor.b32 r1, r2, 1"));
        assert_eq!(parse("membar.gl"), parse("fence"));
        assert_eq!(parse("fma.rn.f32 r1, r2, r3, r4"), parse("fma.f32 r1, r2, r3, r4"));
        assert_eq!(parse("ld.shared.u32 r1, [r2]"), parse("ld.local.u32 r1, [r2]"));
        assert_eq!(parse("ret"), parse("exit"));
        assert_eq!(parse("atom.global.relaxed.add.u32 r1, [r2], 1"), parse("atom.global.add.u32 r1, [r2], 1"));
        assert_eq!(parse("ADD.U32 r1, r2, r3"), parse("add.u32 r1, r2, r3"));
    }

    #[test]
    fn modifier_errors() {
        assert_eq!(code("mvo r0, 1"), Some(codes::E103));
        assert_eq!(code("add.u32.sat r0, r0, 1"), Some(codes::E302));
        assert_eq!(code("cmp.eq.lt.u32 p0, r0, 1"), Some(codes::E302));
        assert_eq!(code("ld.u32 r1, [r0]"), Some(codes::E303));
        assert_eq!(code("cmp.u32 p0, r0, 1"), Some(codes::E303));
        assert_eq!(code("grid"), Some(codes::E303));
        assert_eq!(code("bra.u32 L"), Some(codes::E301));
        assert_eq!(code("add.u64 r0, r0, 1"), Some(codes::E301));
        assert_eq!(code("add.u32.s32 r0, r0, 1"), Some(codes::E301));
        assert_eq!(code("cvt.f32 r0, r1"), Some(codes::E301));
        assert_eq!(code("sgreduce.and.u32 r0, r1"), Some(codes::E302));
        assert_eq!(code("sgvote.any.b32 p0, p1"), Some(codes::E301));
        assert_eq!(parse("ld.local.cg.u32 r1, [r2]"), parse("ld.local.u32 r1, [r2]"));
        assert!(parse("ld.global.cg.u32 r1, [r2]").is_ok_and(|i| i.cache() == Cache::L2Only));
        assert_eq!(code("st.global.acquire.u32 [r1], r2"), Some(codes::E302));
        assert_eq!(code("ld.global.wg.u32 r1, [r2]"), Some(codes::E302));
    }

    #[test]
    fn cvt_rounding_per_class() {
        let rnd = |t: &str| parse(t).map(|i| i.rnd());
        assert_eq!(rnd("cvt.s32.f32 r0, r1"), Ok(Rnd::Rz));
        assert_eq!(rnd("cvt.rn.s32.f32 r0, r1"), Ok(Rnd::Rn));
        assert_eq!(rnd("cvt.rmi.s32.f32 r0, r1"), Ok(Rnd::Rm));
        assert_eq!(rnd("cvt.f32.s32 r0, r1"), Ok(Rnd::Rn));
        assert_eq!(rnd("cvt.rn.f32.f32 r0, r1"), Ok(Rnd::None));
        assert_eq!(rnd("cvt.rni.f32.f32 r0, r1"), Ok(Rnd::Rn));
        assert_eq!(rnd("cvt.f16.f32 r0, r1"), Ok(Rnd::Rn));
        assert_eq!(rnd("cvt.rz.f16.f32 r0, r1"), Ok(Rnd::Rz));
        assert_eq!(code("cvt.rni.f16.f32 r0, r1"), Some(codes::E302));
        assert_eq!(code("cvt.rz.f32.s32 r0, r1"), Some(codes::E302));
        assert_eq!(code("cvt.rn.u32.s32 r0, r1"), Some(codes::E302));
        assert_eq!(code("cvt.f16.s32 r0, r1"), Some(codes::E301));
        assert!(parse("cvt.rn.f16x2.f32 r0, r1, r2").is_ok());
        assert_eq!(code("cvt.rn.f16x2.f32 r0, r1"), Some(codes::E104));
    }

    #[test]
    fn operands() {
        assert_eq!(code("add.u32 r0, r1"), Some(codes::E104));
        assert_eq!(code("add.u32 r0, r1, r2, r3"), Some(codes::E104));
        assert_eq!(code("add.u32 r0,, r1"), Some(codes::E104));
        assert_eq!(parse("add.u32 r0, r1, 2,"), parse("add.u32 r0, r1, 2"));
        assert_eq!(code("add.u32 r0, r1, 2,,"), Some(codes::E104));
        assert!(parse("atom.global.cas.b32 r1, [r2], r3, r4").is_ok());
        assert_eq!(code("atom.global.add.u32 r1, [r2], r3, r4"), Some(codes::E104));
        assert!(parse("ld.global.v4.f32 {r4..r7}, [r1]").is_ok());
        assert_eq!(code("ld.global.v4.f32 {r4, r5}, [r1]"), Some(codes::E104));
        assert_eq!(code("ld.global.v2.u8 {r4, r5}, [r1]"), Some(codes::E301));
        assert!(parse("st.global.u8 [r1], 255").is_ok());
        assert_eq!(code("st.global.u8 [r1], 256"), Some(codes::E204));
        assert!(parse("sgvote.ballot.b64 {r4, r5}, !p1").is_ok());
        assert!(parse("sgvote.ballot r4, p1").is_ok_and(|i| i.ty() == Ty::B32));
        assert_eq!(code("barrier.wait 16"), Some(codes::E206));
        assert_eq!(code("@p0 barrier.wait"), Some(codes::E404));
        assert_eq!(code("@p8 exit"), Some(codes::E202));
        assert_eq!(code("@p0"), Some(codes::E104));
        assert_eq!(code("bra a b"), Some(codes::E403));
        assert!(parse("xop.mac.3 {r0..r3}, {r4..r7}").is_ok());
        assert_eq!(code("xop.9mac r0, r1"), Some(codes::E503));
        assert_eq!(code("xop.mac.256 r0, r1"), Some(codes::E206));
        assert_eq!(code("cmp.eq.u32 !p1, r0, 0"), Some(codes::E202));
        assert!(parse("chan.tryrecv p2, r4, jobs").is_ok_and(|i| i.dst().is_some() && i.src(1).is_some()));
    }
}
