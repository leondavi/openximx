// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The analyses' view of an OXIR kernel: [`CfgView`] and [`ReportSource`]
//! for [`ir::Kernel`](crate::ir::Kernel), following the normative
//! classification table of [`super::facts`].
//!
//! simpipe implements the same two traits for its engine kernels
//! (`ximx/cfg_view.rs`), so `.simt` and OpenCL kernels get the same
//! analyses (DESIGN.md section 3.2, rule 4). Every query is O(1) on the
//! instruction's fields; none allocates.

use super::report::ReportSource;
use super::sets::ValueSet;
use super::{CfgView, Effects, Flow, Guard, ValueSource};
use crate::ids::Pc;
use crate::ir::{Hint, Instr, Kernel, Opcode, Operand, Space, Sreg};

/// The instruction at `pc`.
///
/// # Panics
///
/// If `pc` is out of range: the [`CfgView`] contract lets an
/// implementation panic there, and callers check first.
fn at(kernel: &Kernel, pc: Pc) -> &Instr {
    &kernel.instrs()[pc.index()]
}

/// True for a special register that may differ between the lanes of an
/// SG (spec R4.5, `{#state-sregs}`: not uniform over an SG or wider).
const fn sreg_varies(s: Sreg) -> bool {
    !matches!(s, Sreg::WgSize(_) | Sreg::WgId(_) | Sreg::Nwg(_) | Sreg::SgId | Sreg::SgSize)
}

/// The slot that holds a predicate destination among the sources:
/// `chan.tryrecv p, d, c` keeps its predicate in S1.
fn pred_dst_in_sources(op: Opcode) -> Option<usize> {
    matches!(op, Opcode::ChanTryRecv).then_some(1)
}

fn add_operand(set: &mut ValueSet, o: Operand) {
    if let Operand::Pred { pred, .. } = o {
        set.preds.insert(pred);
    }
    for r in o.regs() {
        set.regs.insert(r);
    }
}

impl CfgView for Kernel {
    fn len(&self) -> usize {
        self.instrs().len()
    }

    fn flow(&self, pc: Pc) -> Flow {
        let i = at(self, pc);
        match i.opcode() {
            Opcode::Bra => i.target().map_or(Flow::Next, |target| Flow::Branch { target }),
            Opcode::Exit => Flow::Exit,
            _ => Flow::Next,
        }
    }

    fn guard(&self, pc: Pc) -> Option<Guard> {
        at(self, pc).guard()
    }

    fn defs(&self, pc: Pc) -> ValueSet {
        let i = at(self, pc);
        let mut set = ValueSet::EMPTY;
        if let Some(d) = i.dst() {
            add_operand(&mut set, d);
        }
        if let Some(Operand::Pred { pred, .. }) = pred_dst_in_sources(i.opcode()).and_then(|k| i.src(k)) {
            set.preds.insert(pred);
        }
        set
    }

    fn uses(&self, pc: Pc) -> ValueSet {
        let i = at(self, pc);
        let skip = pred_dst_in_sources(i.opcode());
        let mut set = ValueSet::EMPTY;
        for k in 0..4 {
            if Some(k) != skip {
                if let Some(o) = i.src(k) {
                    add_operand(&mut set, o);
                }
            }
        }
        set
    }

    fn value_source(&self, pc: Pc) -> ValueSource {
        let i = at(self, pc);
        match i.opcode() {
            Opcode::Ld(Space::Arg) => ValueSource::Uniform,
            Opcode::Ld(_) | Opcode::Atom(..) => ValueSource::Varying,
            Opcode::SgVote(_) | Opcode::SgReduce(_) | Opcode::WgReduce(_) | Opcode::WgBcast => ValueSource::Collective,
            Opcode::SgShuffle(_) | Opcode::SgScan(..) | Opcode::WgScan(..) | Opcode::Tmac(_) | Opcode::Xop { .. } => {
                ValueSource::Varying
            }
            op if op.is_channel() => ValueSource::Varying,
            _ => {
                let varying_sreg =
                    (0..4).filter_map(|k| i.src(k)).any(|o| matches!(o, Operand::Sreg(s) if sreg_varies(s)));
                if varying_sreg {
                    ValueSource::Varying
                } else {
                    ValueSource::Operands
                }
            }
        }
    }

    fn effects(&self, pc: Pc) -> Effects {
        match at(self, pc).opcode() {
            Opcode::Ld(Space::Global | Space::Local) => Effects::MEMORY_READ,
            Opcode::Atom(..) => Effects::MEMORY_READ | Effects::ATOMIC,
            Opcode::AtomNoret(..) => Effects::ATOMIC,
            Opcode::SgVote(_)
            | Opcode::SgShuffle(_)
            | Opcode::SgReduce(_)
            | Opcode::SgScan(..)
            | Opcode::Tmac(_)
            | Opcode::Xop { .. } => Effects::SG_COLLECTIVE,
            Opcode::WgReduce(_) | Opcode::WgScan(..) | Opcode::WgBcast => Effects::WG_COLLECTIVE,
            Opcode::BarrierWait(_) | Opcode::BarrierArrive(_) => Effects::BARRIER,
            Opcode::GridSync => Effects::GRID_SYNC,
            op if op.is_channel() => Effects::CHANNEL,
            _ => Effects::NONE,
        }
    }

    fn barrier_id(&self, pc: Pc) -> Option<u8> {
        let i = at(self, pc);
        match i.opcode() {
            // No id operand means barrier 0 (spec B-1, `{#sync-B-1}`).
            Opcode::BarrierWait(_) | Opcode::BarrierArrive(_) => match i.src(0) {
                Some(Operand::Imm(id)) => u8::try_from(id).ok(),
                _ => Some(0),
            },
            _ => None,
        }
    }

    fn barrier_is_counted(&self, pc: Pc) -> bool {
        let i = at(self, pc);
        matches!(i.opcode(), Opcode::BarrierWait(_) | Opcode::BarrierArrive(_)) && i.src(1).is_some()
    }

    fn asserts_uniform(&self, pc: Pc) -> bool {
        // Sorted by PC (`Kernel::uniform_assertions`); empty for `.xbin`
        // kernels, whose UNI bit is reserved (spec chapter 8).
        self.uniform_assertions().binary_search(&pc).is_ok()
    }

    fn lane_immediate(&self, pc: Pc) -> Option<u32> {
        let i = at(self, pc);
        match (i.opcode(), i.src(1)) {
            (Opcode::SgShuffle(_), Some(Operand::Imm(lane))) => Some(lane),
            _ => None,
        }
    }
}

impl ReportSource for Kernel {
    fn name(&self) -> &str {
        Kernel::name(self)
    }

    fn models(&self) -> Vec<String> {
        self.meta().models.iter().map(|m| m.name().to_string()).collect()
    }

    fn regs(&self) -> u32 {
        self.regs_used()
    }

    fn local_bytes(&self) -> u32 {
        self.meta().local_bytes
    }

    fn line(&self, pc: Pc) -> Option<u32> {
        Kernel::line(self, pc)
    }

    fn label(&self, pc: Pc) -> Option<&str> {
        self.label_at(pc)
    }

    fn hints(&self, pc: Pc) -> Vec<(String, String)> {
        self.hints()
            .iter()
            .filter(|(p, _)| *p == pc)
            .map(|(_, h)| {
                let value = match h {
                    Hint::Region(r) => r.name(),
                };
                (h.key().name().to_string(), value.to_string())
            })
            .collect()
    }
}
