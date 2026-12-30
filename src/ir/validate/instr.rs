// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Per-instruction checks: the operand signature, the fields an instruction
//! does not have, and rules V-1 to V-17 and V-21 of spec section 6.6. Each
//! check is O(1).

use super::super::opcode::Opcode;
use super::super::operand::Operand;
use super::super::types::{
    AtomOp, BarrierFence, Cache, CvtClass, MemOrder, MulPart, Rnd, Scope, Space, Ty, TySet, VecWidth, VoteMode,
};
use super::super::{Instr, Slot};
use super::{imm_type, literal_fits};
use crate::diag::{codes, Code, Diagnostic};
use crate::tables::{self, Kind, KindSet, TypeSuffixes, INT32, T32};

fn err(code: Code, msg: impl Into<String>) -> Result<(), Diagnostic> {
    Err(Diagnostic::error(code, msg))
}

/// The types an instruction allows (rule V-1), refined by sub-field where
/// spec section 6.6's type table says so.
fn allowed_types(instr: &Instr) -> TySet {
    match instr.opcode() {
        Opcode::Mul(MulPart::Hi) => INT32,
        Opcode::Ld(Space::Arg) => T32,
        Opcode::SgVote(VoteMode::Ballot) => TySet::of(&[Ty::B32, Ty::B64]),
        Opcode::SgVote(_) => TySet::of(&[Ty::U32]),
        op => tables::info(op).types,
    }
}

fn type_list(set: TySet) -> String {
    set.iter().map(|t| format!(".{t}")).collect::<Vec<_>>().join(" ")
}

/// The diagnostic code for an operand that is not of an expected kind.
fn kind_code(expected: KindSet) -> Code {
    if expected.has(Kind::Reg) || expected.has(Kind::Vec) {
        codes::E201
    } else if expected.has(Kind::Pred) || expected.has(Kind::PredNeg) {
        codes::E202
    } else if expected.has(Kind::Mem) {
        codes::E205
    } else if expected.has(Kind::Imm) {
        codes::E206
    } else if expected.has(Kind::Chan) {
        codes::E702
    } else {
        codes::E104
    }
}

/// The kind of an operand, for signature checks.
fn kind_of(op: Operand) -> Kind {
    match op {
        Operand::Reg(_) => Kind::Reg,
        Operand::Pred { negated: true, .. } => Kind::PredNeg,
        Operand::Pred { .. } => Kind::Pred,
        Operand::Sreg(_) => Kind::Sreg,
        Operand::Imm(_) => Kind::Imm,
        Operand::Mem(_) => Kind::Mem,
        Operand::Vec(_) => Kind::Vec,
        Operand::Chan(_) => Kind::Chan,
    }
}

/// Checks the operand signature of the instruction's table entry.
fn check_signature(instr: &Instr) -> Result<(), Diagnostic> {
    let info = tables::info(instr.opcode());
    let mn = info.name;
    for slot in Slot::ALL {
        let want = info.signature[slot.index()];
        match instr.operand(slot) {
            None if want.allows_none() => {}
            None => return err(codes::E104, format!("`{mn}` is missing its operand {}", slot.name())),
            Some(_) if want.is_empty_slot() => {
                return err(codes::E104, format!("`{mn}` takes no operand {}", slot.name()));
            }
            Some(op) => {
                let k = kind_of(op);
                // A negated predicate fits a P! slot; a plain one fits both.
                let fits = want.has(k) || (k == Kind::Pred && want.has(Kind::PredNeg));
                if !fits {
                    if k == Kind::PredNeg && want.has(Kind::Pred) {
                        return err(
                            codes::E202,
                            format!("`{mn}`: a predicate destination cannot be negated (rule V-12)"),
                        );
                    }
                    return err(kind_code(want), format!("`{mn}`: operand {} has the wrong kind", slot.name()));
                }
            }
        }
    }
    if (instr.opcode() == Opcode::Bra) != instr.target().is_some() {
        return err(codes::E403, "only `bra` has a branch target, and it needs one");
    }
    Ok(())
}

/// Checks one instruction: its operand signature, the fields it does not
/// have, and rules V-1 to V-17 and V-21 of spec section 6.6.
///
/// # Errors
///
/// The first rule broken, as a diagnostic without a location.
pub fn validate_instr(instr: &Instr) -> Result<(), Diagnostic> {
    use Opcode as O;
    let op = instr.opcode();
    let info = tables::info(op);
    let mn = info.name;
    check_signature(instr)?;
    // V-17: barriers cannot be guarded.
    if instr.guard().is_some() && op.is_barrier() {
        return err(
            codes::E404,
            format!(
                "`{mn}` cannot be guarded: every SG that reaches a barrier takes part in it whatever its \
                 predicate; branch around the barrier instead"
            ),
        );
    }
    // V-6 (`st`), V-14 (`atom.noret`), and the ATOM space rule of spec
    // section 8.3.2: spaces and operations the opcode does not take.
    match op {
        O::St(Space::Arg) => return err(codes::E302, "cannot store to .arg space"),
        O::Atom(Space::Arg, _) | O::AtomNoret(Space::Arg, _) => {
            return err(codes::E302, format!("`{mn}` needs .global or .local"));
        }
        O::AtomNoret(_, AtomOp::Exch | AtomOp::Cas) => {
            return err(codes::E302, "atom.noret takes .add .min .max .and .or .xor (not .exch or .cas)");
        }
        _ => {}
    }
    check_types(instr, mn)?;
    check_memory_fields(instr, mn)?;
    check_operands(instr, mn)?;
    Ok(())
}

/// V-1 to V-4, V-15, V-16 and the second type and rounding fields.
fn check_types(instr: &Instr, mn: &str) -> Result<(), Diagnostic> {
    use Opcode as O;
    let op = instr.opcode();
    let ty = instr.ty();
    let two = tables::info(op).type_suffixes == TypeSuffixes::Two;
    if two != instr.ty2().is_some() {
        return err(codes::E301, format!("`{mn}` needs a type and a second type, e.g. cvt.f32.s32"));
    }
    let allowed = allowed_types(instr);
    if !allowed.contains(ty) {
        // The message of the catalogue's E301 example (`sqrt.u32`) is the one
        // simpipe's front end has always printed for a single-type entry.
        let msg = match allowed.iter().collect::<Vec<_>>().as_slice() {
            [only] => format!("`{mn}` only supports .{only}"),
            _ => format!("type `.{ty}` is not supported by `{mn}`; it takes {}", type_list(allowed)),
        };
        return err(codes::E301, msg);
    }
    if op != O::Cvt && instr.rnd() != Rnd::None {
        return err(codes::E302, format!("`{mn}` takes no rounding modifier"));
    }
    match (op, instr.ty2()) {
        // V-2: the conversion class and its roundings.
        (O::Cvt, Some(src)) => {
            let Some(class) = CvtClass::of(ty, src) else {
                return err(
                    codes::E301,
                    format!("`cvt` cannot convert to .{ty} from .{src}; 16-bit floats convert to and from .f32 only"),
                );
            };
            if !class.allows(instr.rnd()) {
                return err(codes::E302, format!("`cvt.{ty}.{src}` does not take this rounding modifier"));
            }
        }
        // V-3: the type pairs of `dot4` and `tmac`.
        (O::Dot4, Some(src)) if !matches!((ty, src), (Ty::S32, Ty::S8) | (Ty::U32, Ty::U8)) => {
            return err(codes::E301, "`dot4`: types must be .s32.s8 or .u32.u8");
        }
        (O::Tmac(_), Some(src)) if !matches!((ty, src), (Ty::F32, Ty::F16 | Ty::Bf16) | (Ty::S32, Ty::S8 | Ty::U8)) => {
            return err(codes::E301, "`tmac`: types must be .f32.f16, .f32.bf16, .s32.s8 or .s32.u8");
        }
        _ => {}
    }
    // V-4: float atomics.
    if let O::Atom(_, a) | O::AtomNoret(_, a) = op {
        let ok = matches!(a, AtomOp::Add) || (matches!(a, AtomOp::Exch) && matches!(op, O::Atom(..)));
        if ty == Ty::F32 && !ok {
            return err(codes::E301, "only atom.add, atom.exch and atom.noret.add support .f32");
        }
    }
    // V-16: float-only comparisons.
    if let O::Cmp(c) = op {
        if c.float_only() && ty != Ty::F32 {
            return err(codes::E301, format!("`cmp.{c}`: unordered comparisons and .num/.nan need .f32"));
        }
    }
    // V-15: the ballot destination matches its type.
    if op == O::SgVote(VoteMode::Ballot) {
        let ok = match (ty, instr.dst()) {
            (Ty::B32, Some(Operand::Reg(_))) => true,
            (Ty::B64, Some(Operand::Vec(v))) => v.count() == 2,
            _ => false,
        };
        if !ok {
            return err(
                codes::E301,
                "`sgvote.ballot` writes a register with .b32, or a pair of registers `{rN, rN+1}` with .b64",
            );
        }
    } else if matches!(op, O::SgVote(_)) && !matches!(instr.dst(), Some(Operand::Pred { .. })) {
        return err(codes::E202, "`sgvote.any` and `sgvote.all` write a predicate");
    }
    Ok(())
}

/// V-5, V-7, V-8: vector width, memory order, scope and cache hint.
fn check_memory_fields(instr: &Instr, mn: &str) -> Result<(), Diagnostic> {
    use Opcode as O;
    let op = instr.opcode();
    let (order, scope) = (instr.order(), instr.scope());
    // V-5: vector accesses.
    if instr.width() != VecWidth::X1 {
        if !matches!(op, O::Ld(Space::Global | Space::Local) | O::St(Space::Global | Space::Local)) {
            return err(
                codes::E302,
                format!(
                    "vector access `.{}` in `{mn}` is not supported; global and local-memory ld/st take .v2 and .v4",
                    instr.width()
                ),
            );
        }
        if instr.ty().bytes() != 4 {
            return err(
                codes::E301,
                format!("`{mn}`: vector ld/st need a 32-bit type (.u32 .s32 .f32 .b32 .f16x2 .bf16x2)"),
            );
        }
    }
    if matches!(op, O::Ld(_) | O::St(_)) {
        let data = if matches!(op, O::Ld(_)) { instr.dst() } else { instr.src(1) };
        let count = instr.width().count();
        let ok = match data {
            Some(Operand::Vec(v)) => count > 1 && v.count() == count,
            _ => count == 1,
        };
        if !ok {
            return err(codes::E104, format!("`{mn}` needs {count} consecutive registers for its data"));
        }
    }
    // V-7: orders.
    let order_ok = match op {
        O::Ld(Space::Global) => matches!(order, MemOrder::Weak | MemOrder::Relaxed | MemOrder::Acquire),
        O::St(Space::Global) => matches!(order, MemOrder::Weak | MemOrder::Relaxed | MemOrder::Release),
        O::Atom(..) => order != MemOrder::Weak,
        O::AtomNoret(..) => matches!(order, MemOrder::Relaxed | MemOrder::Release),
        O::Fence => !matches!(order, MemOrder::Weak | MemOrder::Relaxed),
        _ => order == MemOrder::Weak,
    };
    if !order_ok {
        let msg = match op {
            O::Ld(_) | O::St(_) => {
                format!("`{mn}`: .relaxed and .acquire are for ld.global, .relaxed and .release for st.global")
            }
            O::AtomNoret(..) => "atom.noret takes the order .relaxed or .release".to_string(),
            O::Fence => "fence takes .acquire, .release, .acq_rel or .sc".to_string(),
            _ => format!("`{mn}` takes no memory order"),
        };
        return err(codes::E302, msg);
    }
    // V-7 and V-8: scopes.
    let has_scope = match op {
        O::Ld(_) | O::St(_) => order != MemOrder::Weak,
        O::Atom(..) | O::AtomNoret(..) | O::Fence => true,
        O::BarrierWait(BarrierFence::Fenced) | O::BarrierArrive(BarrierFence::Fenced) => {
            if scope == Scope::Sg {
                return err(codes::E302, format!("`{mn}`: a barrier's fence scope is .wg, .dev or .sys"));
            }
            true
        }
        _ => false,
    };
    if !has_scope && scope != Scope::Dev {
        let msg = if matches!(op, O::Ld(_) | O::St(_)) {
            format!(
                "`{mn}`: a scope applies to an ordering: write ld.global.acquire.{scope} or st.global.release.{scope}"
            )
        } else {
            format!("`{mn}` takes no scope")
        };
        return err(codes::E302, msg);
    }
    // V-7: the cache hint.
    if instr.cache() != Cache::Default && op != O::Ld(Space::Global) {
        return err(codes::E302, format!("`{mn}`: the cache hint .cg is for ld.global only"));
    }
    Ok(())
}

/// V-9 (instruction part), V-10 to V-13 and V-21.
fn check_operands(instr: &Instr, mn: &str) -> Result<(), Diagnostic> {
    use Opcode as O;
    let op = instr.opcode();
    // V-9: `ld.arg` takes a constant, non-negative index.
    if op == O::Ld(Space::Arg) {
        if let Some(Operand::Mem(m)) = instr.src(0) {
            if m.base.is_some() || m.offset < 0 {
                return err(codes::E205, "ld.arg takes a constant parameter index, e.g. `ld.arg r1, [0]`");
            }
        }
    }
    // V-10: barrier ids and counts.
    if matches!(op, O::BarrierWait(_) | O::BarrierArrive(_)) {
        if let Some(Operand::Imm(id)) = instr.src(0) {
            if id > 15 {
                return err(codes::E206, format!("barrier id {id} out of range 0..15"));
            }
        }
        if let Some(Operand::Imm(n)) = instr.src(1) {
            if !(1..=4096).contains(&n) {
                return err(codes::E206, format!("barrier thread count {n} out of range 1..4096"));
            }
        }
    }
    // V-11: shuffle segment widths.
    if let (O::SgShuffle(_), Some(Operand::Imm(w))) = (op, instr.src(2)) {
        if !w.is_power_of_two() || w > 64 {
            return err(codes::E206, format!("sgshuffle segment width {w} must be a power of two up to 64"));
        }
    }
    // V-12: predicate destinations are never negated (also caught by the
    // signature, which has no P! in those slots).
    let pred_dst = match op {
        O::ChanTryRecv => instr.src(1),
        _ => instr.dst(),
    };
    if let Some(Operand::Pred { negated: true, .. }) = pred_dst {
        return err(codes::E202, format!("`{mn}`: a predicate destination cannot be negated"));
    }
    // V-13: operand presence.
    let present = |k: usize| instr.src(k).is_some();
    let presence_ok = match op {
        O::Atom(_, a) => present(2) == (a == AtomOp::Cas),
        O::Cvt => present(1) == instr.ty().is_packed(),
        O::BarrierWait(_) | O::BarrierArrive(_) => !present(1) || present(0),
        O::Xop { .. } => !present(2) || present(1),
        _ => true,
    };
    if !presence_ok {
        let msg = match op {
            O::Atom(..) => {
                format!("`{mn}`: atom.cas takes a destination, an address and two values; other atomics one value")
            }
            O::Cvt => "a packed cvt takes two sources, other conversions one".to_string(),
            _ => format!("`{mn}` has a later operand without an earlier one"),
        };
        return err(codes::E104, msg);
    }
    // V-21: a literal fits the type its slot reads.
    for slot in Slot::ALL {
        if let Some(Operand::Imm(bits)) = instr.operand(slot) {
            let ty = imm_type(instr, slot);
            if !literal_fits(bits, ty) {
                return err(codes::E204, format!("immediate 0x{bits:08x} does not fit `.{ty}` in `{mn}`"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{PredId, RegId};
    use crate::ir::operand::MemRef;
    use crate::ir::operand::VecRef;
    use crate::ir::types::{Cmp, RedOp};
    use crate::ir::{Guard, ShflMode, Tile, XopUnit};

    fn vec_of(first: u8, count: u8) -> Operand {
        Operand::Vec(VecRef::new(RegId::new(first).unwrap(), count).unwrap())
    }

    fn r(n: u8) -> Operand {
        Operand::Reg(RegId::new(n).unwrap())
    }

    fn code(b: crate::ir::InstrBuilder) -> Option<Code> {
        b.finish().err().map(|d| d.code())
    }

    fn mem() -> Operand {
        Operand::Mem(MemRef { base: RegId::new(1), offset: 0 })
    }

    #[test]
    fn v1_types() {
        let sqrt = Instr::build(Opcode::Sqrt).operand(Slot::D, r(0)).operand(Slot::S0, r(1));
        assert_eq!(code(sqrt.ty(Ty::U32)), Some(codes::E301));
        let and = Instr::build(Opcode::And).ty(Ty::F32).operand(Slot::D, r(0)).operand(Slot::S0, r(1));
        assert_eq!(code(and.operand(Slot::S1, r(2))), Some(codes::E301));
        let hi = Instr::build(Opcode::Mul(MulPart::Hi)).ty(Ty::F32).operand(Slot::D, r(0));
        assert_eq!(code(hi.operand(Slot::S0, r(1)).operand(Slot::S1, r(2))), Some(codes::E301));
    }

    #[test]
    fn v2_cvt_classes() {
        let cvt = |d: Ty, s: Ty, rnd: Rnd| {
            code(Instr::build(Opcode::Cvt).ty(d).ty2(s).rnd(rnd).operand(Slot::D, r(0)).operand(Slot::S0, r(1)))
        };
        assert_eq!(cvt(Ty::F32, Ty::S32, Rnd::Rn), None);
        assert_eq!(cvt(Ty::F32, Ty::S32, Rnd::Rz), Some(codes::E302));
        assert_eq!(cvt(Ty::S32, Ty::F32, Rnd::None), Some(codes::E302));
        assert_eq!(cvt(Ty::S32, Ty::F32, Rnd::Rm), None);
        assert_eq!(cvt(Ty::F16, Ty::S32, Rnd::Rn), Some(codes::E301));
        assert_eq!(cvt(Ty::F32, Ty::F16, Rnd::None), None);
        assert_eq!(CvtClass::of(Ty::F32, Ty::F32).map(CvtClass::default_rnd), Some(Rnd::None));
    }

    #[test]
    fn v5_v7_memory() {
        let ld = |w: VecWidth, d: Operand| {
            Instr::build(Opcode::Ld(Space::Global)).width(w).operand(Slot::D, d).operand(Slot::S0, mem())
        };
        assert_eq!(code(ld(VecWidth::X4, vec_of(4, 4))), None);
        assert_eq!(code(ld(VecWidth::X4, vec_of(4, 2))), Some(codes::E104));
        assert_eq!(code(ld(VecWidth::X1, r(4)).ty(Ty::U8)), None);
        assert_eq!(code(ld(VecWidth::X2, vec_of(4, 2)).ty(Ty::U8)), Some(codes::E301));
        assert_eq!(code(ld(VecWidth::X1, r(4)).order(MemOrder::Release)), Some(codes::E302));
        assert_eq!(code(ld(VecWidth::X1, r(4)).scope(Scope::Wg)), Some(codes::E302));
        assert_eq!(code(ld(VecWidth::X1, r(4)).order(MemOrder::Acquire).scope(Scope::Wg)), None);
        let local = Instr::build(Opcode::Ld(Space::Local)).operand(Slot::D, r(0)).operand(Slot::S0, mem());
        assert_eq!(code(local.cache(Cache::L2Only)), Some(codes::E302));
        assert_eq!(code(local.order(MemOrder::Acquire)), Some(codes::E302));
    }

    #[test]
    fn v10_to_v13_and_v21_operands() {
        let bar = Instr::build(Opcode::BarrierWait(BarrierFence::Plain));
        assert_eq!(code(bar.operand(Slot::S0, Operand::Imm(16))), Some(codes::E206));
        assert_eq!(code(bar.operand(Slot::S1, Operand::Imm(32))), Some(codes::E104));
        let cmp = Instr::build(Opcode::Cmp(Cmp::Lt)).operand(Slot::S0, r(1)).operand(Slot::S1, r(2));
        let neg = Operand::Pred { pred: PredId::new(1).unwrap(), negated: true };
        assert_eq!(code(cmp.operand(Slot::D, neg)), Some(codes::E202));
        let st = Instr::build(Opcode::St(Space::Global)).ty(Ty::U8).operand(Slot::S0, mem());
        assert_eq!(code(st.operand(Slot::S1, Operand::Imm(255))), None);
        assert_eq!(code(st.operand(Slot::S1, Operand::Imm(256))), Some(codes::E204));
        let st8 = st.ty(Ty::S8);
        assert_eq!(code(st8.operand(Slot::S1, Operand::Imm(0xffff_ff80))), None);
        assert_eq!(code(st8.operand(Slot::S1, Operand::Imm(0x80))), Some(codes::E204));
        let red = Instr::build(Opcode::SgReduce(RedOp::Add)).ty(Ty::B32).operand(Slot::D, r(0)).operand(Slot::S0, r(1));
        assert_eq!(code(red), Some(codes::E301));
    }

    #[test]
    fn v15_ballot() {
        let p = Operand::pred(PredId::new(0).unwrap());
        let b = Instr::build(Opcode::SgVote(VoteMode::Ballot)).operand(Slot::S0, p);
        assert_eq!(code(b.ty(Ty::B32).operand(Slot::D, r(4))), None);
        assert_eq!(code(b.ty(Ty::B64).operand(Slot::D, vec_of(4, 2))), None);
        assert_eq!(code(b.ty(Ty::B64).operand(Slot::D, r(4))), Some(codes::E301));
        assert_eq!(code(b.ty(Ty::B32).operand(Slot::D, vec_of(4, 2))), Some(codes::E301));
        let any = Instr::build(Opcode::SgVote(VoteMode::Any)).operand(Slot::S0, p).operand(Slot::D, p);
        assert_eq!(code(any.ty(Ty::B32)), Some(codes::E301));
    }

    #[test]
    fn v03_dot4_and_tmac_pairs() {
        let dot = |a: Ty, b: Ty| {
            let i = Instr::build(Opcode::Dot4).ty(a).ty2(b).operand(Slot::D, r(0));
            code(i.operand(Slot::S0, r(1)).operand(Slot::S1, r(2)).operand(Slot::S2, r(3)))
        };
        assert_eq!(dot(Ty::S32, Ty::S8), None);
        assert_eq!(dot(Ty::U32, Ty::S8), Some(codes::E301));
        let tmac = |a: Ty, b: Ty| {
            let i = Instr::build(Opcode::Tmac(Tile::M8n8k8)).ty(a).ty2(b).operand(Slot::D, vec_of(0, 2));
            code(i.operand(Slot::S0, vec_of(2, 1)).operand(Slot::S1, vec_of(3, 1)).operand(Slot::S2, vec_of(0, 2)))
        };
        assert_eq!(tmac(Ty::F32, Ty::Bf16), None);
        assert_eq!(tmac(Ty::S32, Ty::U8), None);
        assert_eq!(tmac(Ty::F32, Ty::S8), Some(codes::E301));
    }

    #[test]
    fn v04_float_atomics() {
        let atom = |a: AtomOp| {
            let i = Instr::build(Opcode::Atom(Space::Global, a)).ty(Ty::F32).operand(Slot::D, r(0));
            code(i.operand(Slot::S0, mem()).operand(Slot::S1, r(1)))
        };
        assert_eq!(atom(AtomOp::Add), None);
        assert_eq!(atom(AtomOp::Exch), None);
        assert_eq!(atom(AtomOp::Max), Some(codes::E301));
        let red = |a: AtomOp| {
            let i = Instr::build(Opcode::AtomNoret(Space::Global, a)).ty(Ty::F32);
            code(i.operand(Slot::S0, mem()).operand(Slot::S1, r(1)))
        };
        assert_eq!(red(AtomOp::Add), None);
        assert_eq!(red(AtomOp::Min), Some(codes::E301));
    }

    #[test]
    fn v06_v14_spaces_and_operations() {
        let st = Instr::build(Opcode::St(Space::Arg)).operand(Slot::S0, mem()).operand(Slot::S1, r(1));
        assert_eq!(code(st), Some(codes::E302));
        let red = |a: AtomOp| {
            code(Instr::build(Opcode::AtomNoret(Space::Global, a)).operand(Slot::S0, mem()).operand(Slot::S1, r(1)))
        };
        assert_eq!(red(AtomOp::Exch), Some(codes::E302));
        assert_eq!(red(AtomOp::Cas), Some(codes::E302));
        assert_eq!(red(AtomOp::Xor), None);
    }

    #[test]
    fn v08_barrier_fence_scope() {
        let bar = |s: Scope| code(Instr::build(Opcode::BarrierWait(BarrierFence::Fenced)).scope(s));
        assert_eq!(bar(Scope::Sg), Some(codes::E302));
        assert_eq!(bar(Scope::Wg), None);
        assert_eq!(code(Instr::build(Opcode::BarrierWait(BarrierFence::Plain)).scope(Scope::Wg)), Some(codes::E302));
    }

    #[test]
    fn v09_ld_arg_index() {
        let ld = |m: MemRef| {
            code(Instr::build(Opcode::Ld(Space::Arg)).operand(Slot::D, r(0)).operand(Slot::S0, Operand::Mem(m)))
        };
        assert_eq!(ld(MemRef { base: None, offset: 3 }), None);
        assert_eq!(ld(MemRef { base: None, offset: -1 }), Some(codes::E205));
        assert_eq!(ld(MemRef { base: RegId::new(1), offset: 0 }), Some(codes::E205));
    }

    #[test]
    fn v11_v12_v13_operands() {
        let shfl = |w: u32| {
            let i = Instr::build(Opcode::SgShuffle(ShflMode::Idx)).operand(Slot::D, r(0)).operand(Slot::S0, r(1));
            code(i.operand(Slot::S1, Operand::Imm(1)).operand(Slot::S2, Operand::Imm(w)))
        };
        assert_eq!(shfl(16), None);
        assert_eq!(shfl(12), Some(codes::E206));
        assert_eq!(shfl(128), Some(codes::E206));
        let p = Operand::Pred { pred: PredId::new(1).unwrap(), negated: true };
        let vote = Instr::build(Opcode::SgVote(VoteMode::All)).operand(Slot::D, p).operand(Slot::S0, p);
        assert_eq!(code(vote), Some(codes::E202));
        let cas =
            Instr::build(Opcode::Atom(Space::Global, AtomOp::Cas)).operand(Slot::D, r(0)).operand(Slot::S0, mem());
        assert_eq!(code(cas.operand(Slot::S1, r(1))), Some(codes::E104));
        let xop = Instr::build(Opcode::Xop { unit: XopUnit(0), func: 0 }).operand(Slot::D, vec_of(0, 1));
        assert_eq!(code(xop.operand(Slot::S0, vec_of(1, 1)).operand(Slot::S2, vec_of(2, 1))), Some(codes::E104));
    }

    #[test]
    fn v16_float_only_comparisons() {
        let cmp = |c: Cmp, t: Ty| {
            let p = Operand::pred(PredId::new(0).unwrap());
            code(Instr::build(Opcode::Cmp(c)).ty(t).operand(Slot::D, p).operand(Slot::S0, r(1)).operand(Slot::S1, r(2)))
        };
        assert_eq!(cmp(Cmp::Ltu, Ty::F32), None);
        assert_eq!(cmp(Cmp::Ltu, Ty::U32), Some(codes::E301));
        assert_eq!(cmp(Cmp::Nan, Ty::S32), Some(codes::E301));
        assert_eq!(cmp(Cmp::Lt, Ty::S32), None);
    }

    #[test]
    fn v17_unguarded_barriers() {
        let g = Guard { pred: PredId::new(0).unwrap(), negated: false };
        assert_eq!(code(Instr::build(Opcode::GridSync).guard(g)), Some(codes::E404));
        assert_eq!(code(Instr::build(Opcode::BarrierArrive(BarrierFence::Plain)).guard(g)), Some(codes::E404));
        assert_eq!(code(Instr::build(Opcode::Exit).guard(g)), None);
    }
}
