// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The `.ximx` front end: source text to IR (spec chapter 7).
//!
//! [`assemble`] reads a file line by line in the decode order of spec
//! section 7.4: lex the line ([`lexer`]); read directives ([`directive`]);
//! parse an instruction line ([`parser`]), binding modifiers and operands
//! ([`modifier`], [`bind`]) and forming immediates ([`literal`]); validate each
//! instruction; and, at the end of each kernel, resolve labels and hints,
//! add the implicit `exit`, and run the kernel rules. It stops at the first
//! error, whose diagnostic carries its code and the byte span and line of
//! the text at fault.
//!
//! The front end is linear in the size of the source: each line is lexed
//! once, and labels are found through a hash index (used for lookups only,
//! never iterated, so nothing observable depends on its order). Measured
//! on an Apple M-series host (release build): the 851-line `lud.simt` of the
//! corpus assembles in 0.74 ms, about 1.1 million lines per second, and
//! `to_text` prints it in 0.38 ms.

pub(crate) mod bind;
pub(crate) mod directive;
pub(crate) mod lexer;
pub(crate) mod literal;
pub(crate) mod modifier;
pub(crate) mod older;
pub(crate) mod parser;

use self::directive::{Decls, ProgramDecl};
use self::lexer::{strip_comment, take_label, Piece};
use crate::diag::suggest::{closest, did_you_mean};
use crate::diag::{codes, Diagnostic};
use crate::error::{Error, Result};
use crate::ids::Pc;
use crate::ir::validate::valid_label;
use crate::ir::{Directive, Site, Violation};
use crate::ir::{Hint, Instr, Kernel, KernelBuilder, Module, Opcode, Operand, Region, Version};
use crate::span::{InstrParts, KernelSpans, OlderSpelling, SourceFile, SourceMap, Span};
use std::collections::HashMap;

/// The name of the kernel that lines before the first `.kernel` form
/// (spec section 7.1, R7.1).
const IMPLICIT_KERNEL: &str = "kernel";

/// Options of [`assemble`]. There are none in OpenXIMX 0.1; the type keeps
/// the signature stable when options are added.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct AsmOptions {}

/// The result of assembling a source file.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Assembly {
    /// The module.
    pub module: Module,
    /// Where each kernel, instruction and label came from.
    pub source_map: SourceMap,
    /// Warnings about input that was accepted (W108).
    pub warnings: Vec<Diagnostic>,
}

/// Assembles an OpenXIMX source file into a module (spec chapter 7).
///
/// # Errors
///
/// The first problem found, as an [`Error`] whose diagnostic carries its
/// code (spec appendix C), byte span and line; its `Display` is
/// `line N: message`.
///
/// # Examples
///
/// ```
/// use openximx::{assemble, AsmOptions, SourceFile};
///
/// let src = SourceFile::new("add.ximx", ".kernel k\n    add.u32 r1, r2, 3\n.end\n");
/// let asm = assemble(&src, &AsmOptions::default())?;
/// let k = &asm.module.kernels()[0];
/// assert_eq!(k.name(), "k");
/// // The front end appends the implicit `exit`.
/// assert_eq!(k.instrs().len(), 2);
///
/// let bad = SourceFile::new("bad.ximx", ".kernel k\n    mvo r0, 1\n");
/// let err = assemble(&bad, &AsmOptions::default()).unwrap_err();
/// assert_eq!(err.to_string(), "line 2: unknown instruction `mvo`");
/// assert_eq!(err.first().code().as_str(), "E103");
/// # Ok::<(), openximx::Error>(())
/// ```
pub fn assemble(file: &SourceFile, options: &AsmOptions) -> Result<Assembly> {
    let AsmOptions {} = options;
    if file.text().len() > SourceFile::MAX_LEN {
        return Err(Diagnostic::error(
            codes::E507,
            "the source file is 4 GiB or larger; spans are 32-bit byte offsets",
        )
        .into());
    }
    let mut asm = Assembler::default();
    let mut offset = 0u32;
    for (i, raw) in file.text().split_inclusive('\n').enumerate() {
        let lineno = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let text = raw.strip_suffix('\n').unwrap_or(raw);
        let text = text.strip_suffix('\r').unwrap_or(text);
        asm.line(Piece::new(text, offset), lineno)?;
        offset = offset.saturating_add(u32::try_from(raw.len()).unwrap_or(u32::MAX));
    }
    asm.finish()
}

fn fail<T>(code: crate::diag::Code, msg: impl Into<String>, span: Span, line: u32) -> Result<T> {
    Err(Diagnostic::error(code, msg).at(span, line).into())
}

/// A kernel being read.
struct KernelState<'a> {
    builder: KernelBuilder,
    decls: Decls<'a>,
    name: Piece<'a>,
    name_line: u32,
    /// From the `.kernel` line to the last line read so far.
    whole: Span,
    last_line: u32,
    /// The span and line of each instruction's source, by PC.
    instr_at: Vec<(Span, u32)>,
    /// The parts of each instruction's statement, by PC.
    parts: Vec<InstrParts>,
    /// The span and line of each label definition, in definition order.
    label_at: Vec<(Span, u32)>,
    /// Label name to its PC and its index in `label_at`, for duplicate
    /// checks, branch resolution and the labels' use.
    label_index: HashMap<&'a str, (Pc, usize)>,
    /// The older spellings the kernel uses, in source order.
    older: Vec<OlderSpelling>,
    /// Each `bra`: its PC, its label and the line.
    branches: Vec<(Pc, Piece<'a>, u32)>,
    /// `bra.thin` and `bra.wide`.
    branch_hints: Vec<(Pc, Region)>,
}

impl<'a> KernelState<'a> {
    fn new(name: Piece<'a>, line_span: Span, lineno: u32) -> Self {
        KernelState {
            builder: Kernel::build(name.text),
            decls: Decls::default(),
            name,
            name_line: lineno,
            whole: line_span,
            last_line: lineno,
            instr_at: Vec::new(),
            parts: Vec::new(),
            label_at: Vec::new(),
            label_index: HashMap::new(),
            older: Vec::new(),
            branches: Vec::new(),
            branch_hints: Vec::new(),
        }
    }

    /// Notes that the line at `span` belongs to the kernel.
    fn extend(&mut self, span: Span, lineno: u32) {
        self.whole = self.whole.to(span);
        self.last_line = lineno;
    }

    /// The place of a violation.
    fn site(&self, site: Site) -> (Span, u32) {
        let kernel = (self.name.span, self.name_line);
        match site {
            Site::Instr(pc) => self.instr_at.get(pc.index()).copied().unwrap_or(kernel),
            Site::Label(i) => self.label_at.get(i).copied().unwrap_or(kernel),
            Site::Directive(Directive::Reg) => self.decls.reg_at.unwrap_or(kernel),
            Site::Directive(Directive::Params) => self.decls.params_at.unwrap_or(kernel),
            _ => kernel,
        }
    }

    /// The error for violations of the kernel rules, each at its place.
    fn locate(&self, violations: Vec<Violation>) -> Error {
        let diags = violations
            .into_iter()
            .map(|v| {
                let (span, line) = self.site(v.site);
                v.diag.at(span, line)
            })
            .collect();
        Error::from_diags(diags).unwrap_or_else(|| Diagnostic::error(codes::E000, "kernel check failed").into())
    }
}

/// The state of the front end across lines.
#[derive(Default)]
struct Assembler<'a> {
    version: Option<Version>,
    seen_any: bool,
    kernel: Option<KernelState<'a>>,
    program: Option<ProgramDecl>,
    /// Finished kernels, with their spans and the span and line of their
    /// name.
    kernels: Vec<(Kernel, KernelSpans, (Span, u32))>,
    programs: Vec<ProgramDecl>,
    warnings: Vec<Diagnostic>,
}

impl<'a> Assembler<'a> {
    fn line(&mut self, raw: Piece<'a>, lineno: u32) -> Result<()> {
        let code = strip_comment(raw);
        let line = code.trim();
        if line.is_empty() {
            return Ok(());
        }
        if let Some(w) = hash_in_operand(raw, code, lineno) {
            self.warnings.push(w);
        }
        if let Some(p) = &mut self.program {
            if p.line(line, lineno)? {
                self.programs.extend(self.program.take());
            }
            return Ok(());
        }
        // A label may start with `.` (spec R7.3 item 4, `.L1:`); a
        // directive name is never followed by a colon.
        if line.text.starts_with('.') && take_label(line).is_none() {
            return self.directive(line, lineno);
        }
        self.seen_any = true;
        let k = open_kernel(&mut self.kernel, line, lineno);
        k.extend(line.span, lineno);
        let mut rest = line;
        while let Some((label, after)) = take_label(rest) {
            if !valid_label(label.text) {
                return fail(
                    codes::E401,
                    format!("bad label name `{}` (labels are letters, digits, `_`, `.` and `$`)", label.text),
                    label.span,
                    lineno,
                );
            }
            let pc = k.builder.next_pc();
            if k.label_index.insert(label.text, (pc, k.label_at.len())).is_some() {
                return fail(codes::E402, format!("duplicate label `{}`", label.text), label.span, lineno);
            }
            k.builder.label(label.text, pc);
            k.label_at.push((label.span, lineno));
            rest = after;
        }
        if rest.is_empty() {
            return Ok(());
        }
        if rest.text.starts_with('.') {
            return fail(codes::E102, "a directive cannot follow a label on the same line", rest.span, lineno);
        }
        if k.builder.len() >= Kernel::MAX_INSTRS {
            return fail(
                codes::E507,
                format!("kernel `{}` has more than 2^24 instructions", k.name.text),
                rest.span,
                lineno,
            );
        }
        let parsed = parser::instruction(rest, lineno, &mut k.builder)?;
        self.warnings.extend(parsed.warning);
        let pc = k.builder.push(parsed.instr, lineno);
        k.instr_at.push((rest.span, lineno));
        k.parts.push(parsed.parts);
        k.older.extend(parsed.older);
        if let Some(label) = parsed.branch {
            k.branches.push((pc, label, lineno));
        }
        if let Some(r) = parsed.hint {
            k.branch_hints.push((pc, r));
        }
        if parsed.uniform {
            k.builder.assert_uniform(pc);
        }
        Ok(())
    }

    fn directive(&mut self, line: Piece<'a>, lineno: u32) -> Result<()> {
        let (name, args) = line.split_word();
        let d = directive::primary_name(&name.text[1..]);
        match d {
            "ximx" => {
                if self.version.is_some() {
                    return fail(
                        codes::E102,
                        "`.ximx` is given twice; the version header appears once",
                        line.span,
                        lineno,
                    );
                }
                if self.seen_any {
                    return fail(
                        codes::E102,
                        "`.ximx` must come first in the file, before any kernel or program",
                        line.span,
                        lineno,
                    );
                }
                self.version = Some(directive::version(name, args, lineno)?);
            }
            "kernel" => {
                self.close_kernel()?;
                let n = directive::name_arg("kernel", name, args, lineno)?;
                self.seen_any = true;
                self.kernel = Some(KernelState::new(n, line.span, lineno));
            }
            "end" => {
                let Some(k) = &mut self.kernel else {
                    return fail(
                        codes::E102,
                        "`.end` closes a `.kernel` or `.program`, and none is open",
                        line.span,
                        lineno,
                    );
                };
                if !args.is_empty() {
                    return fail(codes::E105, "`.end` takes no argument", args.span, lineno);
                }
                k.extend(line.span, lineno);
                self.close_kernel()?;
            }
            "program" => {
                self.close_kernel()?;
                let n = directive::name_arg("program", name, args, lineno)?;
                self.seen_any = true;
                self.program = Some(ProgramDecl::new(n.text, line.span, lineno));
            }
            "role" | "channel" => {
                return fail(
                    codes::E102,
                    format!("`{}` belongs inside a `.program` ... `.end` block", line.text),
                    line.span,
                    lineno,
                );
            }
            "local" | "reg" | "params" | "model" | "progress" | "hint" => {
                self.seen_any = true;
                let k = open_kernel(&mut self.kernel, line, lineno);
                k.extend(line.span, lineno);
                older::in_directive(name, lineno, &mut k.older);
                k.decls.read(name, args, lineno, &mut self.warnings)?;
            }
            _ => {
                let d =
                    Diagnostic::error(codes::E101, format!("unknown directive `{}`", name.text)).at(name.span, lineno);
                let names = crate::tables::directive::names();
                let suggestion = closest(&name.text[1..], names).map(|n| did_you_mean(&format!(".{n}")));
                return Err(match suggestion {
                    Some(l) => d.with_label(l),
                    None => d,
                }
                .into());
            }
        }
        Ok(())
    }

    /// Finishes the open kernel, if any (spec section 7.4, step 7).
    fn close_kernel(&mut self) -> Result<()> {
        let Some(mut k) = self.kernel.take() else { return Ok(()) };
        // The implicit `exit`, so control never falls off the end (spec
        // R7.2). After a final unguarded `exit` or `bra` nothing is added: a
        // label written after it names `code_count`, no instruction, and a
        // `bra` to it is E403.
        let ends = k
            .builder
            .instrs()
            .last()
            .is_some_and(|l| matches!(l.opcode(), Opcode::Exit | Opcode::Bra) && l.guard().is_none());
        let mut implicit_exit = None;
        if !ends {
            let exit = Instr::build(Opcode::Exit).finish()?;
            implicit_exit = Some(k.builder.push(exit, k.last_line));
            k.instr_at.push((k.whole, k.last_line));
            k.parts.push(InstrParts { mnemonic: k.whole, ..InstrParts::default() });
        }
        let mut label_used = vec![false; k.label_at.len()];
        for &(pc, label, line) in &k.branches {
            let Some(&(target, i)) = k.label_index.get(label.text) else {
                return Err(undefined_label(&k, label, line).into());
            };
            k.builder.set_target(pc, target);
            label_used[i] = true;
        }
        for &(pc, r) in &k.branch_hints {
            k.builder.hint(pc, Hint::Region(r));
        }
        for h in &k.decls.hints {
            let Some(&(pc, i)) = k.label_index.get(h.label.text) else {
                return Err(undefined_label(&k, h.label, h.line).into());
            };
            label_used[i] = true;
            if k.builder.instrs().get(pc.index()).map(Instr::opcode) != Some(Opcode::Bra) {
                return fail(
                    codes::E105,
                    format!("`.hint`: label `{}` does not label a `bra`", h.label.text),
                    h.label.span,
                    h.line,
                );
            }
            k.builder.hint(pc, Hint::Region(h.region));
        }
        let meta = std::mem::take(&mut k.decls.meta);
        let builder = std::mem::replace(&mut k.builder, Kernel::build(""));
        let kernel = builder.meta(meta).finish().map_err(|v| k.locate(v))?;
        let labels = kernel.labels().iter().zip(&k.label_at).map(|(l, &(s, _))| (s, l.pc)).collect();
        let spans = KernelSpans {
            whole: k.whole,
            instrs: k.instr_at.iter().map(|&(s, _)| s).collect(),
            parts: std::mem::take(&mut k.parts),
            labels,
            label_lines: k.label_at.iter().map(|&(_, line)| line).collect(),
            label_used,
            implicit_exit,
            older: std::mem::take(&mut k.older),
        };
        self.kernels.push((kernel, spans, (k.name.span, k.name_line)));
        Ok(())
    }

    fn finish(mut self) -> Result<Assembly> {
        if let Some(p) = &self.program {
            return fail(codes::E701, format!("`.program {}` has no `.end`", p.program.name), p.at.0, p.at.1);
        }
        self.close_kernel()?;
        if self.kernels.is_empty() && self.programs.is_empty() {
            return Err(Diagnostic::error(codes::E504, "no instructions found").into());
        }
        let mut module = Module::new(self.version.unwrap_or(crate::ISA_VERSION));
        let mut map = SourceMap::default();
        for p in self.programs {
            module.push_program(p.program).map_err(|d| d.at(p.at.0, p.at.1))?;
        }
        for (kernel, spans, (name_span, name_line)) in self.kernels {
            check_channels(&module, &kernel, &spans)?;
            module.push_kernel(kernel).map_err(|d| d.at(name_span, name_line))?;
            map.push_kernel(spans);
        }
        Ok(Assembly { module, source_map: map, warnings: self.warnings })
    }
}

/// E401 for `label`, with the closest label the kernel defines as a
/// suggestion.
fn undefined_label(k: &KernelState<'_>, label: Piece<'_>, line: u32) -> Diagnostic {
    let d = Diagnostic::error(codes::E401, format!("undefined label `{}`", label.text)).at(label.span, line);
    // Sorted, so that the suggestion does not depend on hash order.
    let mut names: Vec<&str> = k.label_index.keys().copied().collect();
    names.sort_unstable();
    match closest(label.text, names) {
        Some(s) => d.with_label(did_you_mean(s)),
        None => d,
    }
}

/// W106 when a `#` comment starts inside an instruction's operand
/// (`0x10#20`): `code` is `raw` without its comment, and the `#` follows
/// code with no blank in between (spec section 7.4, item 1).
fn hash_in_operand(raw: Piece<'_>, code: Piece<'_>, line: u32) -> Option<Diagnostic> {
    let rest = raw.text.get(code.text.len()..)?;
    let directive = code.text.trim_start().starts_with('.') && take_label(code).is_none();
    let instruction = !directive && !code.text.trim().is_empty();
    let glued = code.text.chars().next_back().is_some_and(|c| !c.is_whitespace());
    if !(rest.starts_with('#') && instruction && glued) {
        return None;
    }
    let at = code.span.end();
    let msg = format!("`#` starts a comment here, so `{}` is ignored", rest.trim_end());
    Some(Diagnostic::warning(codes::W106, msg).at(Span::new(at, at.saturating_add(1)), line))
}

/// The open kernel; lines outside every kernel open one named `kernel`
/// (spec section 7.1, R7.1).
fn open_kernel<'k, 'a>(slot: &'k mut Option<KernelState<'a>>, line: Piece<'a>, lineno: u32) -> &'k mut KernelState<'a> {
    slot.get_or_insert_with(|| KernelState::new(Piece::new(IMPLICIT_KERNEL, line.span.start()), line.span, lineno))
}

/// Every channel a kernel names is declared by a program of the file
/// (E702). O(channels x declared channels), plus one scan of the kernel
/// for the first undeclared channel; a kernel names at most 256 channels,
/// and programs are rare.
fn check_channels(module: &Module, kernel: &Kernel, spans: &KernelSpans) -> Result<()> {
    for (i, ch) in kernel.channels().iter().enumerate() {
        if module.programs().iter().any(|p| p.channels.iter().any(|c| &c.name == ch)) {
            continue;
        }
        let uses =
            |ins: &Instr| ins.slots().iter().flatten().any(|o| matches!(o, Operand::Chan(c) if usize::from(c.0) == i));
        let pc = kernel.instrs().iter().position(uses).unwrap_or(0);
        let span = spans.instrs.get(pc).copied().unwrap_or(spans.whole);
        let line = kernel.lines().get(pc).copied().unwrap_or(0);
        let d = Diagnostic::error(codes::E702, format!("channel `{ch}` is declared by no `.program` in this file"))
            .at(span, line);
        let declared = module.programs().iter().flat_map(|p| p.channels.iter().map(|c| c.name.as_str()));
        return Err(match closest(ch, declared) {
            Some(s) => d.with_label(did_you_mean(s)),
            None => d,
        }
        .into());
    }
    Ok(())
}
