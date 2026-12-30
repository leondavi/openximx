// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Reachability: W101, instructions no path from the entry reaches, and
//! W104, local memory accessed by a kernel that reserves none.
//!
//! Reachability follows execution, not the reconvergence CFG of the
//! analyses: a guarded `bra` to an `exit` keeps both edges here, while the
//! reconvergence CFG drops the taken one (spec R10.1, rule E1), which
//! would make that `exit` look unreachable. O(n) for n instructions.

use super::{pc_at, Subject};
use crate::analysis::PcSet;
use crate::diag::{codes, Diagnostic};
use crate::ids::Pc;
use crate::ir::{Kernel, Opcode, Space};

/// The successors of `pc` under execution: an unguarded `bra` goes to its
/// target, a guarded one to its target or the next instruction, an
/// unguarded `exit` nowhere, and every other instruction to the next.
fn successors(kernel: &Kernel, pc: Pc) -> [Option<Pc>; 2] {
    let Some(ins) = kernel.instr(pc) else { return [None, None] };
    let next = pc.next().filter(|n| n.index() < kernel.instrs().len());
    let guarded = ins.guard().is_some();
    match ins.opcode() {
        Opcode::Bra => [ins.target(), next.filter(|_| guarded)],
        Opcode::Exit if !guarded => [None, None],
        _ => [next, None],
    }
}

/// The successors of `pc` under execution, as an iterator.
pub(crate) fn successors_of(kernel: &Kernel, pc: Pc) -> impl Iterator<Item = Pc> {
    successors(kernel, pc).into_iter().flatten()
}

/// The instructions a path from the entry (PC 0) reaches.
pub(crate) fn reachable(kernel: &Kernel) -> PcSet {
    let mut seen = PcSet::new(kernel.instrs().len());
    let mut work = vec![Pc(0)];
    while let Some(pc) = work.pop() {
        if pc.index() < kernel.instrs().len() && seen.insert(pc) {
            work.extend(successors(kernel, pc).into_iter().flatten());
        }
    }
    seen
}

/// W101 for each run of unreachable instructions, at its first. The
/// implicit `exit` the front end appends is not the user's code and is
/// never counted.
pub(super) fn unreachable(s: &Subject<'_>, reachable: &PcSet, out: &mut Vec<Diagnostic>) {
    let n = s.kernel.instrs().len();
    let user = |pc: usize| s.spans.implicit_exit != Some(pc_at(pc));
    let mut pc = 0;
    while pc < n {
        let at = pc_at(pc);
        if reachable.contains(at) || !user(pc) {
            pc += 1;
            continue;
        }
        let first = at;
        let mut count = 0;
        while pc < n && !reachable.contains(pc_at(pc)) {
            count += usize::from(user(pc));
            pc += 1;
        }
        let (plural, them) = if count == 1 { ("", "it") } else { ("s", "them") };
        let msg = format!(
            "{count} instruction{plural} from here on can never run (no path from the kernel's entry reaches {them})"
        );
        let (span, line) = s.at(first);
        out.push(Diagnostic::warning(codes::W101, msg).at(span, line));
    }
}

/// W104 at the first local access of a kernel that reserves no local
/// memory.
pub(super) fn local_without_reserve(s: &Subject<'_>, out: &mut Vec<Diagnostic>) {
    if s.kernel.meta().local_bytes != 0 {
        return;
    }
    let local = |op: Opcode| {
        matches!(
            op,
            Opcode::Ld(Space::Local)
                | Opcode::St(Space::Local)
                | Opcode::Atom(Space::Local, _)
                | Opcode::AtomNoret(Space::Local, _)
        )
    };
    if let Some(pc) = s.kernel.instrs().iter().position(|i| local(i.opcode())) {
        let (span, line) = s.at(pc_at(pc));
        let msg = format!("kernel `{}` accesses local memory but reserves none (`.local 0`)", s.kernel.name());
        out.push(Diagnostic::warning(codes::W104, msg).at(span, line));
    }
}
