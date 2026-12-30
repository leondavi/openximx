// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Style notes, reported by strict linting only: N201, an older spelling of
//! spec appendix D (`setp`, `%tid.x`, `.regs`), and N202, a label that no
//! branch and no `.hint` names.
//!
//! Both read what the front end recorded in the source map: the older
//! spellings it mapped, and which labels a `bra` or `.hint` named. So
//! `bra.uni L` uses `L`, and `M: bra L` uses `L` but not `M`, whatever the
//! spacing. O(n) in the records and labels.

use super::Subject;
use crate::diag::{codes, Diagnostic};

/// N201 for every older spelling, at its text.
pub(super) fn older_spellings(s: &Subject<'_>, out: &mut Vec<Diagnostic>) {
    for o in &s.spans.older {
        let msg = format!("`{}` is the older spelling of `{}`", o.older, o.primary);
        out.push(Diagnostic::note(codes::N201, msg).at(o.span, o.line));
    }
}

/// N202 for every label that nothing names, at its definition.
pub(super) fn unused_labels(s: &Subject<'_>, out: &mut Vec<Diagnostic>) {
    let defs = s.spans.labels.iter().zip(&s.spans.label_lines).zip(&s.spans.label_used);
    for (label, (((span, _), &line), &used)) in s.kernel.labels().iter().zip(defs) {
        if !used {
            let msg = format!("label `{}` is never branched to", label.name);
            out.push(Diagnostic::note(codes::N202, msg).at(*span, line));
        }
    }
}
