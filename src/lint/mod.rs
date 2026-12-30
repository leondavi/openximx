// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The `.ximx` linter: code that assembles but is probably not what was
//! meant (W1xx), style (N2xx) and mode-portability notes (X3xx), over a
//! module and its source map (DESIGN.md section 3.3; spec appendix C).
//!
//! The linter reads the IR and the [`SourceMap`] the front end built; it
//! never reads or re-parses the source text, so its findings point at the
//! exact operand, label or spelling. Each check is exact and
//! conservative: it reports only what is certain on some path.
//!
//! | Module | Codes |
//! |---|---|
//! | `reach` | W101 unreachable instructions, W104 local memory without `.local` |
//! | `definite` | W102, W103 reads before writes |
//! | `hints` | W109 a placement hint on a branch that cannot diverge |
//! | `style` | N201 older spellings, N202 unused labels (strict only) |
//! | [`mod@portability`] | X301-X305 mode-portability notes (on request) |
//!
//! The front end itself reports the warnings that need the text: W105
//! (trailing comma), W106 (`#` inside an operand) and W108 (unknown hint
//! key), in [`crate::Assembly::warnings`]. [`check`] runs both.
//!
//! Complexity: O(n) per kernel for reachability, the style notes and the
//! local-memory check; O(n d) for the definite-assignment data flow, with d
//! the loop-nesting depth plus two (the passes to a fixed point); the
//! analyses of [`Analysis`] once for a kernel with hints (W109) or when
//! the portability notes are on.

mod barriers;
pub(crate) mod definite;
pub(crate) mod hints;
pub mod portability;
pub(crate) mod reach;
pub(crate) mod style;

pub use portability::{portability, PortabilityContext, PortabilityNote};

use crate::analysis::Analysis;
use crate::diag::Diagnostic;
use crate::ids::{KernelId, Pc};
use crate::ir::Module;
use crate::span::{KernelSpans, SourceFile, SourceMap, Span};
use crate::syntax::{assemble, AsmOptions};

/// What [`lint`] reports besides the W1xx warnings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct LintOptions {
    /// Also report the style notes N2xx (strict linting): older spellings
    /// and unused labels. Off by default, because generated code labels
    /// every basic block.
    pub strict: bool,
    /// Also report the mode-portability notes X3xx.
    pub portability: bool,
}

impl LintOptions {
    /// The options with strict linting on or off.
    #[must_use]
    pub const fn strict(mut self, on: bool) -> LintOptions {
        self.strict = on;
        self
    }

    /// The options with the portability notes on or off.
    #[must_use]
    pub const fn portability(mut self, on: bool) -> LintOptions {
        self.portability = on;
        self
    }
}

/// The PC of instruction index `i`. A kernel holds at most 2^24
/// instructions (spec V-20), so the index always fits.
pub(crate) fn pc_at(i: usize) -> Pc {
    Pc(u32::try_from(i).unwrap_or(u32::MAX))
}

/// One kernel as the checks see it: its IR and the spans of its source.
pub(crate) struct Subject<'a> {
    pub(crate) kernel: &'a crate::ir::Kernel,
    pub(crate) spans: &'a KernelSpans,
}

impl Subject<'_> {
    /// The source statement and line of instruction `pc`.
    pub(crate) fn at(&self, pc: Pc) -> (Span, u32) {
        let span = self.spans.instrs.get(pc.index()).copied().unwrap_or(self.spans.whole);
        (span, self.kernel.line(pc).unwrap_or(0))
    }
}

/// Lints every kernel of `module`, whose source spans are `map` (both from
/// one [`crate::assemble`] call), and returns the findings in source order.
///
/// # Examples
///
/// ```
/// use openximx::lint::{lint, LintOptions};
/// use openximx::{assemble, AsmOptions, SourceFile};
///
/// let f = SourceFile::new("k.ximx", ".kernel k\n    add.u32 r1, r1, 1\nL:\n    exit\n");
/// let a = assemble(&f, &AsmOptions::default())?;
/// let found = lint(&a.module, &a.source_map, &LintOptions::default().strict(true));
/// let codes: Vec<&str> = found.iter().map(|d| d.code().as_str()).collect();
/// assert_eq!(codes, ["W102", "N202"]);
/// # Ok::<(), openximx::Error>(())
/// ```
#[must_use]
pub fn lint(module: &Module, map: &SourceMap, options: &LintOptions) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for (i, kernel) in module.kernels().iter().enumerate() {
        let id = KernelId(u32::try_from(i).unwrap_or(u32::MAX));
        let Some(spans) = map.spans(id) else { continue };
        let s = Subject { kernel, spans };
        let reachable = reach::reachable(kernel);
        reach::unreachable(&s, &reachable, &mut out);
        reach::local_without_reserve(&s, &mut out);
        definite::reads_before_writes(&s, &reachable, &mut out);
        let hinted = !kernel.hints().is_empty();
        let analysis = (hinted || options.portability).then(|| Analysis::new(kernel));
        if let Some(analysis) = analysis.as_ref().filter(|_| hinted) {
            hints::without_effect(&s, analysis, &reachable, &mut out);
        }
        if options.strict {
            style::older_spellings(&s, &mut out);
            style::unused_labels(&s, &mut out);
        }
        if let Some(analysis) = analysis.as_ref().filter(|_| options.portability) {
            let ctx = PortabilityContext::for_kernel(kernel);
            for note in portability(kernel, analysis, &ctx) {
                let (span, line) = s.at(note.pc());
                out.push(note.into_diagnostic().at(span, line));
            }
        }
    }
    sort(&mut out);
    out
}

/// Assembles `file` and lints it: the front end's warnings and the
/// linter's findings, in source order.
///
/// # Errors
///
/// The assembly error, if the file does not assemble.
///
/// # Examples
///
/// ```
/// use openximx::lint::{check, LintOptions};
/// use openximx::SourceFile;
///
/// let f = SourceFile::new("k.ximx", ".kernel k\n    mov r0, 1,\n    exit\n    nop\n");
/// let found = check(&f, &LintOptions::default())?;
/// let codes: Vec<&str> = found.iter().map(|d| d.code().as_str()).collect();
/// assert_eq!(codes, ["W105", "W101"]);
/// # Ok::<(), openximx::Error>(())
/// ```
pub fn check(file: &SourceFile, options: &LintOptions) -> crate::Result<Vec<Diagnostic>> {
    let asm = assemble(file, &AsmOptions::default())?;
    let mut out = asm.warnings;
    out.extend(lint(&asm.module, &asm.source_map, options));
    sort(&mut out);
    Ok(out)
}

/// Source order: by position, then code; diagnostics without a span first.
fn sort(diags: &mut [Diagnostic]) {
    diags.sort_by_key(|d| (d.span().map(Span::start), d.code()));
}
