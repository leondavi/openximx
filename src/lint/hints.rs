// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! W109: a placement hint on a branch that cannot diverge (spec R15.3).
//!
//! A `region` hint (`bra.thin`, `bra.wide`, `.hint L region=...`) only
//! means something on a branch whose lanes can disagree: a hybrid policy
//! uses it where the SG splits. On an unguarded `bra`, or on one whose
//! guard the divergence analysis proves uniform (spec chapter 11), the
//! hint is accepted, kept and has no effect, and the linter says so. The
//! analysis is sound in this direction: it never calls a branch uniform
//! when its lanes can disagree, so the warning is never wrong; it may miss
//! a branch that is uniform for a reason the analysis does not see. A hint
//! in unreachable code gets no W109: the code cannot run at all, which W101
//! already reports (and the analysis starts such code with uniform
//! predicates, so the stated reason would be wrong).
//! O(n) for n instructions, plus the analysis.

use super::Subject;
use crate::analysis::sets::PcSet;
use crate::analysis::Analysis;
use crate::diag::{codes, Diagnostic};
use crate::ir::Hint;

/// W109 at every reachable hinted branch of `s` that `analysis` (of the
/// same kernel) does not prove divergent.
pub(crate) fn without_effect(s: &Subject<'_>, analysis: &Analysis, reachable: &PcSet, out: &mut Vec<Diagnostic>) {
    for &(pc, hint) in s.kernel.hints() {
        let Hint::Region(region) = hint;
        if !reachable.contains(pc) || analysis.divergence().is_divergent_branch(pc) {
            continue;
        }
        let why = if s.kernel.instr(pc).is_some_and(|i| i.guard().is_none()) {
            "the branch is unguarded"
        } else {
            "the divergence analysis proves its guard uniform"
        };
        let (span, line) = s.at(pc);
        let msg = format!("placement hint `{}` on a branch that cannot diverge: {why}", region.name());
        out.push(Diagnostic::warning(codes::W109, msg).at(span, line));
    }
}

#[cfg(test)]
mod tests {
    use crate::lint::{lint, LintOptions};
    use crate::{assemble, AsmOptions, SourceFile};

    /// The W109 warnings of `src`: line and message.
    fn w109(src: &str) -> Vec<(u32, String)> {
        let f = SourceFile::new("k.ximx", src);
        let a = assemble(&f, &AsmOptions::default()).unwrap();
        lint(&a.module, &a.source_map, &LintOptions::default())
            .iter()
            .filter(|d| d.code().as_str() == "W109")
            .map(|d| (d.line().unwrap_or(0), d.message().to_string()))
            .collect()
    }

    /// A hint on a uniform guard and on an unguarded branch warns, each with
    /// its reason; one on a branch whose guard depends on the lane does not,
    /// and neither does one in unreachable code (W101's business).
    #[test]
    fn hints_on_branches_that_cannot_diverge_warn() {
        let src = ".kernel k
    .params buffer
    .hint U region=wide
    mov r0, %lane
    mov r1, %wgid.x
    cmp.lt.u32 p0, r0, 4
    @p0 bra.thin A
A:
    cmp.eq.u32 p1, r1, 0
    @p1 bra.thin B
B:
U:
    bra C
    @p0 bra.thin C
C:
    exit
";
        assert_eq!(
            w109(src),
            [
                (10, "placement hint `thin` on a branch that cannot diverge: the divergence analysis proves its guard uniform".into()),
                (13, "placement hint `wide` on a branch that cannot diverge: the branch is unguarded".into()),
            ]
        );
    }
}
