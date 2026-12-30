// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The `analyze-1` JSON report (spec chapter 17).
//!
//! `simpipe ximx analyze --json` prints this report and the `static`
//! conformance kind reads it; the crate computes it, the CLI only prints
//! it. The committed JSON Schema `conformance/schema/analyze-1.json`
//! describes it, and a test checks every report against the schema.
//!
//! ```text
//! { "format": 1, "isa": "0.1", "file": "x.ximx",
//!   "kernels": [ { "name", "models", "regs", "local_bytes", "instrs",
//!                  "uniform": [bool per PC], "divergent_region": [bool per PC],
//!                  "branches": [ { "pc", "line", "target", "target_pc",
//!                                  "reconv_pc", "reconv_label", "reconv_line",
//!                                  "uniform", "back_edge", "loop_depth",
//!                                  "path_len": [taken, fall-through],
//!                                  "contains": { "barrier", "collective", "channel", "atomic" },
//!                                  "spin_loop", "hints": [ { "key", "value" } ] } ],
//!                  "findings": ["X301@14"] } ] }
//! ```
//!
//! Field by field:
//! - `models`: the declared `.model` list; empty means no declaration
//!   (any model).
//! - `uniform`, `divergent_region`: [`super::Divergence::is_uniform`] and
//!   [`super::Divergence::in_divergent_region`] per PC.
//! - `branches`: one entry per conditional branch (guarded `bra`), in PC
//!   order. `target`, `reconv_label` are label names or `null`;
//!   `reconv_pc`, `reconv_label` and `reconv_line` are `null` when the
//!   reconvergence point is *none* (R10.2). `back_edge`: the branch's
//!   target edge is a back edge of the weak topological order.
//!   `loop_depth`: the loops containing the branch. `path_len`: the
//!   distinct instructions reachable from the target (taken) and from the
//!   next instruction (fall-through) before the reconvergence point.
//!   `contains`: what those instructions include. `spin_loop`: the branch
//!   closes a spin loop ([`super::SpinLoops`]). `hints`: as written in the
//!   source; they have no semantic effect.
//! - `findings`: the portability notes, `CODE@LINE`, or `CODE@pcN` when
//!   the line is unknown, in PC order.
//!
//! Output is deterministic: every array is in PC order and object keys are
//! in the order above. Complexity: O(n) per kernel plus O(b (n + e)) for
//! the branches' paths, with b conditional branches.

use super::sets::PcSet;
use super::{Analysis, CfgView, Effects};
use crate::ids::Pc;
use crate::ir::Version;
use crate::lint::PortabilityNote;
use std::fmt::Write as _;

/// The report format this module writes (`analyze-1`).
pub const FORMAT: u32 = 1;

/// What the report needs to know about a kernel beyond its control flow:
/// its name, declarations, source lines, labels and hints.
pub trait ReportSource: CfgView {
    /// The kernel's name.
    fn name(&self) -> &str;
    /// The declared models (`.model`), by name; empty for none.
    fn models(&self) -> Vec<String>;
    /// The registers the kernel uses.
    fn regs(&self) -> u32;
    /// The local memory per WG, in bytes (`.local`).
    fn local_bytes(&self) -> u32;
    /// The 1-based source line of the instruction at `pc`, if known.
    fn line(&self, pc: Pc) -> Option<u32>;
    /// A label naming `pc`, if any.
    fn label(&self, pc: Pc) -> Option<&str>;
    /// The hints on the instruction at `pc`, as (key, value) pairs.
    fn hints(&self, _pc: Pc) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// An `analyze-1` report of one file, built one kernel at a time.
///
/// # Example
///
/// ```
/// use openximx::analysis::Report;
/// use openximx::ir::Version;
///
/// let report = Report::new("empty.ximx", Version { major: 0, minor: 1 });
/// assert_eq!(report.to_json(), r#"{"format":1,"isa":"0.1","file":"empty.ximx","kernels":[]}"#);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    file: String,
    isa: Version,
    kernels: Vec<String>,
}

impl Report {
    /// An empty report of the file `file` (its name as given to the tool)
    /// written for ISA version `isa`.
    #[must_use]
    pub fn new(file: impl Into<String>, isa: Version) -> Report {
        Report { file: file.into(), isa, kernels: Vec::new() }
    }

    /// Adds the kernel `src`, analysed as `analysis`, with its portability
    /// notes `notes`.
    pub fn add_kernel<S: ReportSource + ?Sized>(&mut self, src: &S, analysis: &Analysis, notes: &[PortabilityNote]) {
        self.kernels.push(kernel_json(src, analysis, notes));
    }

    /// The report as one line of JSON.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        out.push_str("{\"format\":");
        let _ = write!(out, "{FORMAT}");
        out.push_str(",\"isa\":");
        string(&mut out, &self.isa.to_string());
        out.push_str(",\"file\":");
        string(&mut out, &self.file);
        out.push_str(",\"kernels\":[");
        for (k, kernel) in self.kernels.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            out.push_str(kernel);
        }
        out.push_str("]}");
        out
    }
}

fn kernel_json<S: ReportSource + ?Sized>(src: &S, a: &Analysis, notes: &[PortabilityNote]) -> String {
    let n = a.cfg().len();
    let pcs = || a.cfg().pcs();
    let mut out = String::new();
    out.push_str("{\"name\":");
    string(&mut out, src.name());
    out.push_str(",\"models\":[");
    for (k, m) in src.models().iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        string(&mut out, m);
    }
    let _ = write!(out, "],\"regs\":{},\"local_bytes\":{},\"instrs\":{n}", src.regs(), src.local_bytes());
    out.push_str(",\"uniform\":");
    bools(&mut out, pcs().map(|pc| a.divergence().is_uniform(pc)));
    out.push_str(",\"divergent_region\":");
    bools(&mut out, pcs().map(|pc| a.divergence().in_divergent_region(pc)));
    out.push_str(",\"branches\":[");
    let mut paths = Paths::new(n);
    for (k, pc) in pcs().filter(|&pc| src.is_cond_branch(pc)).enumerate() {
        if k > 0 {
            out.push(',');
        }
        branch_json(&mut out, src, a, pc, &mut paths);
    }
    out.push_str("],\"findings\":[");
    for (k, note) in notes.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        let at = match src.line(note.pc()) {
            Some(line) => format!("{}@{line}", note.code()),
            None => format!("{}@pc{}", note.code(), note.pc()),
        };
        string(&mut out, &at);
    }
    out.push_str("]}");
    out
}

fn branch_json<S: ReportSource + ?Sized>(out: &mut String, src: &S, a: &Analysis, pc: Pc, paths: &mut Paths) {
    let super::Flow::Branch { target } = src.flow(pc) else {
        return;
    };
    let reconv = a.reconv().reconvergence(pc);
    let _ = write!(out, "{{\"pc\":{pc},\"line\":");
    opt_num(out, src.line(pc));
    out.push_str(",\"target\":");
    opt_string(out, src.label(target));
    let _ = write!(out, ",\"target_pc\":{target},\"reconv_pc\":");
    opt_num(out, reconv.map(|r| r.0));
    out.push_str(",\"reconv_label\":");
    opt_string(out, reconv.and_then(|r| src.label(r)));
    out.push_str(",\"reconv_line\":");
    opt_num(out, reconv.and_then(|r| src.line(r)));
    let taken = paths.walk(src, a, target, reconv);
    let fall = pc.next().map_or(Contains::default(), |f| paths.walk(src, a, f, reconv));
    let _ = write!(
        out,
        ",\"uniform\":{},\"back_edge\":{},\"loop_depth\":{},\"path_len\":[{},{}]",
        a.divergence().is_uniform_branch(pc),
        a.loops().is_back_edge(pc, target),
        a.loops().depth(pc),
        taken.len,
        fall.len
    );
    let fx = taken.effects | fall.effects;
    let _ = write!(
        out,
        ",\"contains\":{{\"barrier\":{},\"collective\":{},\"channel\":{},\"atomic\":{}}}",
        fx.is_barrier(),
        fx.is_collective(),
        fx.contains(Effects::CHANNEL),
        fx.contains(Effects::ATOMIC)
    );
    let _ = write!(out, ",\"spin_loop\":{},\"hints\":[", a.spin().watch(pc).is_some());
    for (k, (key, value)) in src.hints(pc).iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        out.push_str("{\"key\":");
        string(out, key);
        out.push_str(",\"value\":");
        string(out, value);
        out.push('}');
    }
    out.push_str("]}");
}

/// The instructions on one side of a branch.
#[derive(Clone, Copy, Debug, Default)]
struct Contains {
    len: usize,
    effects: Effects,
}

/// Path searches with reusable buffers.
struct Paths {
    seen: PcSet,
    stack: Vec<u32>,
}

impl Paths {
    fn new(n: usize) -> Self {
        Paths { seen: PcSet::new(n), stack: Vec::new() }
    }

    /// The instructions reachable from `start` (included) without passing
    /// `stop`, and the union of their effects.
    fn walk<S: CfgView + ?Sized>(&mut self, src: &S, a: &Analysis, start: Pc, stop: Option<Pc>) -> Contains {
        let mut c = Contains::default();
        self.seen.clear();
        self.stack.clear();
        self.stack.push(start.0);
        let exit = a.cfg().exit_ix();
        while let Some(v) = self.stack.pop() {
            let pc = Pc(v);
            if v >= exit || Some(pc) == stop || !self.seen.insert(pc) {
                continue;
            }
            c.len += 1;
            c.effects = c.effects | src.effects(pc);
            self.stack.extend_from_slice(a.cfg().succ_of(v));
        }
        c
    }
}

fn bools(out: &mut String, values: impl Iterator<Item = bool>) {
    out.push('[');
    for (k, b) in values.enumerate() {
        if k > 0 {
            out.push(',');
        }
        out.push_str(if b { "true" } else { "false" });
    }
    out.push(']');
}

fn opt_num(out: &mut String, n: Option<u32>) {
    match n {
        Some(n) => {
            let _ = write!(out, "{n}");
        }
        None => out.push_str("null"),
    }
}

fn opt_string(out: &mut String, s: Option<&str>) {
    match s {
        Some(s) => string(out, s),
        None => out.push_str("null"),
    }
}

/// A JSON string literal (RFC 8259 section 7): quotes, backslashes and
/// control characters escaped.
fn string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_strings_are_escaped() {
        let mut s = String::new();
        string(&mut s, "a\"b\\c\n\u{1}é");
        assert_eq!(s, r#""a\"b\\c\n\u0001é""#);
    }
}
