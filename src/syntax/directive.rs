// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Directives (spec sections 7.1, 7.3 and 7.5): the file's version header
//! `.ximx`, a kernel's declarations `.local`, `.reg`, `.params`, `.model`,
//! `.progress` and `.hint`, and the program blocks `.program`, `.role`,
//! `.channel`, `.end`.
//!
//! Every directive takes exactly its arguments, and `.local`, `.reg`,
//! `.params`, `.model` and `.progress` appear at most once per kernel
//! (R7.5, E105), so that neither an extra argument nor a second `.local` is
//! dropped silently. Directive names are
//! whole words, so `.kernelfoo` is an unknown directive rather than a
//! kernel named `foo`.

use super::lexer::{words, Piece};
use super::literal::parse_count;
use crate::diag::suggest::{closest, did_you_mean};
use crate::diag::{codes, Code, Diagnostic};
use crate::ir::validate::valid_identifier;
use crate::ir::{Channel, KernelMeta, Model, ModelSet, ParamKind, Program, Progress, Region, Role, Version};
use crate::span::Span;
use std::num::NonZeroU8;

use crate::ISA_VERSION;

pub(crate) use crate::tables::directive::primary_name;

fn error(code: Code, msg: impl Into<String>, span: Span, line: u32) -> Diagnostic {
    Diagnostic::error(code, msg).at(span, line)
}

/// Parses the argument of `.ximx MAJOR.MINOR`. Any version that
/// this crate does not read (R16.2, R16.2a) is E601.
pub(crate) fn version(name: Piece<'_>, args: Piece<'_>, line: u32) -> Result<Version, Diagnostic> {
    let w = words(args);
    let bad = || {
        error(
            codes::E105,
            format!("`.ximx` needs a version MAJOR.MINOR, such as 0.1; found `{}`", args.text),
            args.span.to(name.span),
            line,
        )
    };
    let [arg] = w.as_slice() else { return Err(bad()) };
    let parse =
        |s: &str| (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u8>().ok()).flatten();
    let v = arg.text.split_once('.').and_then(|(a, b)| Some(Version { major: parse(a)?, minor: parse(b)? }));
    match v {
        Some(v) if ISA_VERSION.reads(v) => Ok(v),
        Some(v) => Err(error(
            codes::E601,
            format!("OpenXIMX {v} is not supported: this implementation reads OpenXIMX {ISA_VERSION}"),
            arg.span,
            line,
        )),
        None => Err(bad()),
    }
}

/// The name argument of `.kernel` or `.program`: exactly one identifier.
pub(crate) fn name_arg<'a>(
    directive: &str,
    name: Piece<'a>,
    args: Piece<'a>,
    line: u32,
) -> Result<Piece<'a>, Diagnostic> {
    match words(args).as_slice() {
        [n] if valid_identifier(n.text) => Ok(*n),
        [] => Err(error(codes::E105, format!("`.{directive}` needs a name"), name.span, line)),
        _ => Err(error(
            codes::E105,
            format!("`.{directive}` takes one name (letters, digits and `_`), found `{}`", args.text),
            args.span,
            line,
        )),
    }
}

/// A `.hint` directive, kept until the kernel's labels are known.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HintDecl<'a> {
    /// The label of the `bra` it applies to.
    pub(crate) label: Piece<'a>,
    /// The region it gives.
    pub(crate) region: Region,
    /// The source line.
    pub(crate) line: u32,
}

/// The declarations of one kernel as they are read, with the place of each
/// directive for later diagnostics.
#[derive(Default)]
pub(crate) struct Decls<'a> {
    /// The declarations so far.
    pub(crate) meta: KernelMeta,
    /// The `.reg` directive's span and line.
    pub(crate) reg_at: Option<(Span, u32)>,
    /// The `.params` directive's span and line.
    pub(crate) params_at: Option<(Span, u32)>,
    local_seen: bool,
    model_seen: bool,
    progress_seen: bool,
    /// The `.hint` directives, in source order.
    pub(crate) hints: Vec<HintDecl<'a>>,
}

impl<'a> Decls<'a> {
    /// Reads one kernel directive. `name` is the directive word with its
    /// dot; unknown keys of `.hint` add a W108 warning to `warnings`.
    pub(crate) fn read(
        &mut self,
        name: Piece<'a>,
        args: Piece<'a>,
        line: u32,
        warnings: &mut Vec<Diagnostic>,
    ) -> Result<(), Diagnostic> {
        let d = primary_name(&name.text[1..]);
        let w = words(args);
        let whole = name.span.to(args.span);
        let once = |seen: &mut bool| {
            if std::mem::replace(seen, true) {
                Err(error(codes::E105, format!("`.{d}` is given twice"), whole, line))
            } else {
                Ok(())
            }
        };
        let one_number = |w: &[Piece<'_>]| match w {
            [n] => parse_count(n.text)
                .ok_or_else(|| error(codes::E105, format!("`.{d}` needs a non-negative number"), n.span, line)),
            [] => Err(error(codes::E105, format!("`.{d}` needs a non-negative number"), whole, line)),
            _ => Err(error(codes::E105, format!("`.{d}` takes one argument, found {}", w.len()), args.span, line)),
        };
        match d {
            "local" => {
                once(&mut self.local_seen)?;
                self.meta.local_bytes = one_number(&w)?;
            }
            "reg" => {
                if self.reg_at.is_some() {
                    return Err(error(codes::E105, "`.reg` is given twice", whole, line));
                }
                let n = one_number(&w)?;
                let regs = u8::try_from(n).ok().and_then(NonZeroU8::new).ok_or_else(|| {
                    error(
                        codes::E105,
                        format!("`.reg` needs a register count from 1 to 255, found {n}"),
                        args.span,
                        line,
                    )
                })?;
                self.meta.regs = Some(regs);
                self.reg_at = Some((whole, line));
            }
            "params" => {
                if self.params_at.is_some() {
                    return Err(error(codes::E105, "`.params` is given twice", whole, line));
                }
                self.params_at = Some((whole, line));
                // `.params N` is an older form that declares nothing.
                if w.first().is_some_and(|f| f.text.bytes().next().is_some_and(|b| b.is_ascii_digit())) {
                    one_number(&w)?;
                    return Ok(());
                }
                if w.is_empty() {
                    return Err(error(codes::E105, "`.params` needs a count or the parameters' kinds", whole, line));
                }
                let kinds = w
                    .iter()
                    .map(|k| {
                        ParamKind::parse(k.text).ok_or_else(|| {
                            error(
                                codes::E105,
                                format!("`.params` takes a count or the parameters' kinds (buffer, int, float, scalar), found `{}`", k.text),
                                k.span,
                                line,
                            )
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                self.meta.params = Some(kinds);
            }
            "model" => {
                if std::mem::replace(&mut self.model_seen, true) {
                    return Err(error(
                        codes::E105,
                        "`.model` is given twice; list every model in one `.model`",
                        whole,
                        line,
                    ));
                }
                self.meta.models = models(&w, whole, line)?;
            }
            "progress" => {
                once(&mut self.progress_seen)?;
                match w.as_slice() {
                    [p] if p.text == "sg" => self.meta.progress = Progress::Sg,
                    _ => return Err(error(codes::E105, "`.progress` takes one argument: `.progress sg`", whole, line)),
                }
            }
            "hint" => self.hint(&w, whole, line, warnings)?,
            _ => return Err(error(codes::E101, format!("unknown directive `{}`", name.text), name.span, line)),
        }
        Ok(())
    }

    /// `.hint LABEL region=thin|wide` (spec R7.7); other keys give W108.
    fn hint(
        &mut self,
        w: &[Piece<'a>],
        whole: Span,
        line: u32,
        warnings: &mut Vec<Diagnostic>,
    ) -> Result<(), Diagnostic> {
        let bad =
            || error(codes::E105, "`.hint` takes a label and one key=value: `.hint LABEL region=thin`", whole, line);
        let [label, kv] = w else { return Err(bad()) };
        let Some((key, value)) = kv.text.split_once('=') else { return Err(bad()) };
        if !crate::ir::validate::valid_label(label.text) {
            return Err(bad());
        }
        if key != "region" {
            warnings.push(
                Diagnostic::warning(codes::W108, format!("unknown hint key `{key}`; the hint is dropped"))
                    .at(kv.span, line),
            );
            return Ok(());
        }
        let region = Region::parse(value).ok_or_else(|| {
            error(codes::E105, format!("`.hint`: region is `thin` or `wide`, found `{value}`"), kv.span, line)
        })?;
        self.hints.push(HintDecl { label: *label, region, line });
        Ok(())
    }
}

/// The list of a `.model` directive, as a set; `any` alone is no
/// declaration (dropped, spec table 7.4-B).
fn models(w: &[Piece<'_>], whole: Span, line: u32) -> Result<ModelSet, Diagnostic> {
    let names: Vec<&str> = Model::ALL.iter().map(|m| m.name()).collect();
    if w.is_empty() {
        return Err(error(
            codes::E602,
            format!("`.model` needs one or more models ({}) or `any`", names.join(", ")),
            whole,
            line,
        ));
    }
    if w.iter().any(|m| m.text == "any") {
        if w.len() > 1 {
            return Err(error(codes::E602, "`.model any` cannot be combined with other models", whole, line));
        }
        return Ok(ModelSet::ANY);
    }
    w.iter().try_fold(ModelSet::ANY, |set, m| {
        Model::parse(m.text).map(|model| set.with(model)).ok_or_else(|| {
            let d = error(
                codes::E602,
                format!("unknown model `{}` in `.model` ({} or any)", m.text, names.join(", ")),
                m.span,
                line,
            );
            match closest(m.text, names.iter().copied().chain(["any"])) {
                Some(s) => d.with_label(did_you_mean(s)),
                None => d,
            }
        })
    })
}

/// A program block being read.
pub(crate) struct ProgramDecl {
    /// The program so far.
    pub(crate) program: Program,
    /// The `.program` line's span and line.
    pub(crate) at: (Span, u32),
}

/// The `key=value` pairs of a `.role` or `.channel` line after its name
/// (`arg_words[1..]`), each key at most once and only from `keys`.
fn key_values(
    arg_words: &[Piece<'_>],
    what: &str,
    keys: &[&str],
    line: u32,
) -> Result<Vec<(String, String)>, Diagnostic> {
    let mut out: Vec<(String, String)> = Vec::new();
    for kv in arg_words.iter().skip(1) {
        match kv.text.split_once('=') {
            Some((k, v)) if keys.contains(&k) && !out.iter().any(|(o, _)| o == k) => {
                out.push((k.to_string(), v.to_string()));
            }
            _ => {
                let want: Vec<String> = keys.iter().map(|k| format!("{k}=...")).collect();
                let msg = format!("`{what}` takes {}; found `{}`", want.join(" and "), kv.text);
                return Err(error(codes::E701, msg, kv.span, line));
            }
        }
    }
    Ok(out)
}

impl ProgramDecl {
    /// Starts a program named `name`.
    pub(crate) fn new(name: &str, span: Span, line: u32) -> ProgramDecl {
        ProgramDecl {
            program: Program { name: name.to_string(), roles: Vec::new(), channels: Vec::new(), local_bytes: None },
            at: (span, line),
        }
    }

    /// Reads one line inside the block; true at its `.end`.
    pub(crate) fn line(&mut self, text: Piece<'_>, line: u32) -> Result<bool, Diagnostic> {
        let prog = &mut self.program;
        let (word, args) = text.split_word();
        let arg_words = words(args);
        let err = |msg: String, span: Span| error(codes::E701, msg, span, line);
        let bad = || {
            err(
                format!("`.program {}` may contain .role, .channel and .local; found `{}`", prog.name, word.text),
                word.span,
            )
        };
        let Some(directive) = word.text.strip_prefix('.') else { return Err(bad()) };
        match primary_name(directive) {
            "end" if arg_words.is_empty() => {
                if prog.roles.is_empty() {
                    return Err(error(
                        codes::E701,
                        format!("`.program {}` has no `.role`", prog.name),
                        self.at.0,
                        self.at.1,
                    ));
                }
                return Ok(true);
            }
            "role" => {
                let name = arg_words.first().filter(|n| valid_identifier(n.text)).ok_or_else(|| {
                    err(
                        "`.role` needs a name (letters, digits and `_`): `.role NAME kernel=K threads=N`".into(),
                        text.span,
                    )
                })?;
                let what = format!(".role {}", name.text);
                let kv = key_values(&arg_words, &what, &["kernel", "threads"], line)?;
                let get = |k: &str| kv.iter().find(|(o, _)| o == k).map(|(_, v)| v.as_str());
                let kernel = get("kernel")
                    .filter(|k| valid_identifier(k))
                    .ok_or_else(|| err(format!("`{what}` needs the kernel it runs: kernel=NAME"), text.span))?;
                let threads = get("threads").ok_or_else(|| err(format!("`{what}` needs threads=N"), text.span))?;
                let threads = parse_count(threads).filter(|&n| n >= 1).ok_or_else(|| {
                    err(format!("`{what}`: threads must be a whole number of at least 1, found `{threads}`"), text.span)
                })?;
                if prog.roles.iter().any(|r| r.name == name.text) {
                    return Err(err(
                        format!("`.program {}` has two roles named `{}`", prog.name, name.text),
                        name.span,
                    ));
                }
                prog.roles.push(Role { name: name.text.to_string(), kernel: kernel.to_string(), threads });
            }
            "channel" => {
                let name = arg_words.first().filter(|n| valid_identifier(n.text)).ok_or_else(|| {
                    err("`.channel` needs a name (letters, digits and `_`): `.channel NAME depth=D`".into(), text.span)
                })?;
                let what = format!(".channel {}", name.text);
                let kv = key_values(&arg_words, &what, &["depth"], line)?;
                let depth = kv
                    .first()
                    .map(|(_, v)| v.as_str())
                    .ok_or_else(|| err(format!("`{what}` needs depth=D"), text.span))?;
                let depth = parse_count(depth)
                    .filter(|directive| (1..=Channel::MAX_DEPTH).contains(directive))
                    .ok_or_else(|| {
                        err(
                            format!("`{what}`: depth must be in 1..={} words, found `{depth}`", Channel::MAX_DEPTH),
                            text.span,
                        )
                    })?;
                if prog.channels.iter().any(|c| c.name == name.text) {
                    return Err(err(
                        format!("`.program {}` has two channels named `{}`", prog.name, name.text),
                        name.span,
                    ));
                }
                prog.channels.push(Channel { name: name.text.to_string(), depth });
            }
            "local" if prog.local_bytes.is_none() => match arg_words.as_slice() {
                [n] => {
                    prog.local_bytes = Some(
                        parse_count(n.text)
                            .ok_or_else(|| err("`.local` needs a non-negative number of bytes".into(), n.span))?,
                    );
                }
                _ => return Err(err("`.local` takes one argument".into(), text.span)),
            },
            _ => return Err(bad()),
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(lines: &[&str]) -> Result<(KernelMeta, Vec<Diagnostic>), Code> {
        let mut d = Decls::default();
        let mut warnings = Vec::new();
        for l in lines {
            let (name, args) = Piece::new(l, 0).split_word();
            d.read(name, args, 1, &mut warnings).map_err(|e| e.code())?;
        }
        Ok((d.meta, warnings))
    }

    #[test]
    fn directives_take_exactly_their_arguments_b10() {
        assert_eq!(read(&[".local 64 junk"]).err(), Some(codes::E105));
        assert_eq!(read(&[".local 64 128"]).err(), Some(codes::E105));
        assert_eq!(read(&[".local 64", ".local 128"]).err(), Some(codes::E105));
        assert_eq!(read(&[".reg 8 junk"]).err(), Some(codes::E105));
        assert_eq!(read(&[".reg 8", ".reg 8"]).err(), Some(codes::E105));
        assert_eq!(read(&[".model its", ".model mimd"]).err(), Some(codes::E105));
        assert_eq!(read(&[".progress sg", ".progress sg"]).err(), Some(codes::E105));
        assert_eq!(read(&[".progress sg wg"]).err(), Some(codes::E105));
        assert_eq!(read(&[".params buffer", ".params 1"]).err(), Some(codes::E105));
        assert_eq!(read(&[".params 3 4"]).err(), Some(codes::E105));
    }

    #[test]
    fn directive_values() {
        assert_eq!(read(&[".reg 0"]).err(), Some(codes::E105));
        assert_eq!(read(&[".reg 256"]).err(), Some(codes::E105));
        let (m, _) =
            read(&[".shared 16", ".regs 255", ".params buffer, int", ".model mimd, simt", ".progress sg"]).unwrap();
        assert_eq!(m.local_bytes, 16);
        assert_eq!(m.regs.map(NonZeroU8::get), Some(255));
        assert_eq!(m.params, Some(vec![ParamKind::Buffer, ParamKind::Int]));
        assert_eq!(m.models.iter().collect::<Vec<_>>(), [Model::Simt, Model::Mimd]);
        assert_eq!(m.progress, Progress::Sg);
        assert_eq!(read(&[".params 3"]).map(|(m, _)| m.params), Ok(None));
        assert_eq!(read(&[".model any"]).map(|(m, _)| m.models), Ok(ModelSet::ANY));
        assert_eq!(read(&[".model any, simt"]).err(), Some(codes::E602));
        assert_eq!(read(&[".model smit"]).err(), Some(codes::E602));
        assert_eq!(read(&[".locals 64"]).err(), Some(codes::E101));
    }

    #[test]
    fn hints() {
        let (_, w) = read(&[".hint L merge=early"]).unwrap();
        assert_eq!(w.first().map(Diagnostic::code), Some(codes::W108));
        assert_eq!(read(&[".hint L region=narrow"]).err(), Some(codes::E105));
        assert_eq!(read(&[".hint L"]).err(), Some(codes::E105));
        assert!(read(&[".hint L region=thin"]).is_ok());
    }

    #[test]
    fn versions() {
        let v = |s: &str| {
            let (n, a) = Piece::new(s, 0).split_word();
            version(n, a, 1).map_err(|e| e.code())
        };
        assert_eq!(v(".ximx 0.1"), Ok(ISA_VERSION));
        for other in ["0.0", "0.2", "1.0", "1.1"] {
            assert_eq!(v(&format!(".ximx {other}")), Err(codes::E601), "{other}");
        }
        assert_eq!(v(".ximx 1"), Err(codes::E105));
        assert_eq!(v(".ximx 0.1 0.1"), Err(codes::E105));
        assert_eq!(v(".ximx +0.1"), Err(codes::E105));
    }
}
