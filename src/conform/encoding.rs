// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The `encoding` kind: binary-form cases of spec chapter 8
//! (`conformance/encoding/README.md`; spec R17.2).
//!
//! One file holds several `[[case]]` tables. Each case assembles a module
//! and encodes it, then either compares an instruction's words, bytes and
//! the literal pool with the expected values, or patches the encoded file
//! (through [`super::xbin`], written from chapter 8 alone), decodes it and
//! expects the decoder's first diagnostic code, or acceptance and an exact
//! re-encoding. These run inside the crate: no implementation is needed
//! (spec §17.4).

use super::error::LoadError;
use super::xbin;
use crate::{assemble, decode, encode, AsmOptions, DecodeOptions, SourceFile};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// A file of binary-form cases.
#[derive(Clone, Debug)]
pub struct EncodingFile {
    path: PathBuf,
    id: String,
    spec: Vec<String>,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    format: u32,
    id: String,
    title: String,
    spec: Vec<String>,
    since: String,
    expect: ExpectKind,
    case: Vec<Case>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpectKind {
    kind: String,
}

/// A number written as a TOML integer or a `"0x..."` string (values above
/// `i64::MAX`), or a four-letter section tag.
#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
enum Bits {
    Int(i64),
    Text(String),
}

impl Bits {
    fn value(&self) -> Result<u64, String> {
        match self {
            #[allow(clippy::cast_sign_loss, reason = "a negative integer is written for its two's-complement bits")]
            Bits::Int(i) => Ok(*i as u64),
            Bits::Text(s) if s.starts_with("0x") => {
                u64::from_str_radix(&s[2..].replace('_', ""), 16).map_err(|_| format!("bad hex value `{s}`"))
            }
            Bits::Text(s) if s.len() == 4 => {
                let tag: [u8; 4] = s.as_bytes().try_into().map_err(|_| format!("bad tag `{s}`"))?;
                Ok(u64::from(u32::from_le_bytes(tag)))
            }
            Bits::Text(s) => Err(format!("bad value `{s}`")),
        }
    }

    fn word(&self) -> Result<u32, String> {
        let v = self.value()?;
        u32::try_from(v).map_err(|_| format!("0x{v:x} is wider than a 32-bit word"))
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct FieldPatch {
    pc: usize,
    word: usize,
    lo: u32,
    width: u32,
    value: Bits,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct BytePatch {
    #[serde(default)]
    section: Option<String>,
    #[serde(default)]
    entry: Option<String>,
    at: usize,
    size: usize,
    value: Bits,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Repeat {
    line: String,
    from: usize,
    to: usize,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    spec: Vec<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    kernel: Option<String>,
    #[serde(default)]
    module: Option<String>,
    #[serde(default)]
    repeat: Option<Repeat>,
    #[serde(default)]
    pc: usize,
    #[serde(default)]
    words: Option<Vec<Bits>>,
    #[serde(default)]
    bytes: Option<String>,
    #[serde(default)]
    pool: Option<Vec<Bits>>,
    #[serde(default)]
    pool_len: Option<usize>,
    #[serde(default)]
    set_word: Option<Vec<Bits>>,
    #[serde(default)]
    patch: Vec<FieldPatch>,
    #[serde(default)]
    bytes_patch: Vec<BytePatch>,
    #[serde(default)]
    truncate: Option<usize>,
    #[serde(default)]
    append: Option<String>,
    #[serde(default)]
    fix_file_size: bool,
    #[serde(default)]
    keep_crc: bool,
    #[serde(default)]
    canonical: bool,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    refuse: Option<String>,
}

impl EncodingFile {
    /// Parses a case file; `path` names it in errors.
    ///
    /// # Errors
    ///
    /// [`LoadError`] for an unknown key, a missing field, another format,
    /// kind or version, a case without an anchor, or a case naming both a
    /// module and a kernel.
    pub fn parse(text: &str, path: &Path) -> Result<EncodingFile, LoadError> {
        let field = |field: &str, message: String| LoadError::Field { path: path.into(), field: field.into(), message };
        let h: Header = toml::from_str(text)
            .map_err(|e| LoadError::Toml { path: path.into(), message: e.message().to_string() })?;
        if (h.format, h.expect.kind.as_str(), h.since.as_str()) != (1, "encoding", "0.1") {
            return Err(field("format", "an encoding file is format 1, kind encoding, since 0.1".into()));
        }
        if h.id.is_empty() || h.title.is_empty() || h.spec.is_empty() {
            return Err(field("id", "an encoding file has an id, a title and anchors".into()));
        }
        for c in &h.case {
            if c.spec.is_empty() {
                return Err(field("case.spec", format!("case `{}` cites no anchor", c.id)));
            }
            if c.note.as_deref() == Some("") {
                return Err(field("case.note", format!("case `{}` has an empty note", c.id)));
            }
            if c.module.is_some() && (c.kernel.is_some() || c.repeat.is_some()) {
                return Err(field("case.module", format!("case `{}` gives a module and kernel lines", c.id)));
            }
        }
        Ok(EncodingFile { path: path.to_path_buf(), id: h.id, spec: h.spec, cases: h.case })
    }

    /// The file's id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The number of cases.
    #[must_use]
    pub fn len(&self) -> usize {
        self.cases.len()
    }

    /// Whether the file has no case.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.cases.is_empty()
    }

    /// The case ids, in file order.
    pub fn case_ids(&self) -> impl Iterator<Item = &str> {
        self.cases.iter().map(|c| c.id.as_str())
    }

    /// Every anchor the file and its cases cite (R17.3), in file order.
    pub fn anchors(&self) -> impl Iterator<Item = &str> {
        self.spec.iter().chain(self.cases.iter().flat_map(|c| &c.spec)).map(String::as_str)
    }

    /// The codes the cases expect from the decoder or encoder, in file order.
    pub fn expected_codes(&self) -> impl Iterator<Item = &str> {
        self.cases.iter().flat_map(|c| c.code.iter().chain(&c.refuse)).map(String::as_str)
    }

    /// Runs every case: (case id, its result). A case that panics (a bug
    /// in the crate) is a [`CaseResult::Crash`], never a panic of the run.
    pub(crate) fn run(&self) -> Vec<(String, CaseResult)> {
        self.cases
            .iter()
            .map(|c| {
                let r = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_case(c))) {
                    Ok(Ok(())) => CaseResult::Pass,
                    Ok(Err(m)) => CaseResult::Fail(m),
                    Err(_) => CaseResult::Crash(format!("case `{}` panicked", c.id)),
                };
                (c.id.clone(), r)
            })
            .collect()
    }
}

/// How one binary-form case ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CaseResult {
    Pass,
    Fail(String),
    Crash(String),
}

impl Case {
    /// The module text: `module` as written, or `.ximx 0.1`, kernel `t`
    /// and the `kernel` lines (indented unless labels), then the `repeat`
    /// lines.
    fn text(&self) -> String {
        if let Some(m) = &self.module {
            return m.clone();
        }
        let mut lines: Vec<String> = self.kernel.iter().flat_map(|k| k.lines()).map(str::to_owned).collect();
        if let Some(r) = &self.repeat {
            lines.extend((r.from..r.to).map(|i| r.line.replace("{i}", &i.to_string())));
        }
        let body: Vec<String> =
            lines.iter().map(|l| if l.trim_end().ends_with(':') { l.clone() } else { format!("    {l}") }).collect();
        format!(".ximx 0.1\n.kernel t\n{}\n", body.join("\n"))
    }

    fn patched(&self) -> bool {
        self.set_word.is_some()
            || !self.patch.is_empty()
            || !self.bytes_patch.is_empty()
            || self.truncate.is_some()
            || self.append.is_some()
    }
}

fn hex_bytes(s: &str) -> Result<Vec<u8>, String> {
    s.split_whitespace().map(|b| u8::from_str_radix(b, 16).map_err(|_| format!("bad byte `{b}`"))).collect()
}

fn tag(s: &str) -> Result<[u8; 4], String> {
    s.as_bytes().try_into().map_err(|_| format!("`{s}` is not a four-letter section tag"))
}

/// Compares the encoded file `b` with the case's expected words, bytes
/// and pool.
fn compare(c: &Case, b: &[u8]) -> Result<(), String> {
    let instr = || xbin::words(b).and_then(|w| w.get(c.pc).copied()).ok_or_else(|| format!("no instruction {}", c.pc));
    if let Some(want) = &c.words {
        let want = want.iter().map(Bits::word).collect::<Result<Vec<_>, _>>()?;
        let got = instr()?;
        if got[..] != want[..] {
            return Err(format!("words {got:08x?}, expected {want:08x?}"));
        }
    }
    if let Some(want) = &c.bytes {
        let got: Vec<u8> = instr()?.iter().flat_map(|x| x.to_le_bytes()).collect();
        if got != hex_bytes(want)? {
            return Err(format!("bytes {got:02x?}, expected {want}"));
        }
    }
    if let Some(want) = &c.pool {
        let want = want.iter().map(Bits::word).collect::<Result<Vec<_>, _>>()?;
        if xbin::pool(b) != want {
            return Err(format!("pool {:x?}, expected {want:x?}", xbin::pool(b)));
        }
    }
    if let Some(n) = c.pool_len {
        if xbin::pool(b).len() != n {
            return Err(format!("pool of {} values, expected {n}", xbin::pool(b).len()));
        }
    }
    Ok(())
}

/// Applies the case's changes to `b`, in README order.
fn apply(c: &Case, b: &mut Vec<u8>) -> Result<(), String> {
    if let Some(w) = &c.set_word {
        let w: [u32; 4] = w
            .iter()
            .map(Bits::word)
            .collect::<Result<Vec<_>, _>>()?
            .try_into()
            .map_err(|_| "set_word has four words")?;
        xbin::set_word(b, c.pc, w)?;
    }
    for p in &c.patch {
        xbin::set_field(b, p.pc, p.word, p.lo, p.width, p.value.word()?)?;
    }
    for p in &c.bytes_patch {
        let base = match (&p.section, &p.entry) {
            (Some(s), None) => xbin::section(b, tag(s)?).ok_or_else(|| format!("no {s} section"))?.1,
            (None, Some(e)) => xbin::section(b, tag(e)?).ok_or_else(|| format!("no {e} entry"))?.0,
            (None, None) => 0,
            _ => return Err("a patch names a section or an entry, not both".into()),
        };
        xbin::put(b, base + p.at, p.size, p.value.value()?)?;
    }
    if let Some(n) = c.truncate {
        b.truncate(n);
    }
    if let Some(extra) = &c.append {
        b.extend(hex_bytes(extra)?);
    }
    if c.fix_file_size && b.len() >= xbin::FILE_SIZE_AT + 8 {
        let len = b.len() as u64;
        xbin::put(b, xbin::FILE_SIZE_AT, 8, len)?;
    }
    if c.patched() && !c.keep_crc {
        xbin::fix_crc(b);
    }
    Ok(())
}

fn run_case(c: &Case) -> Result<(), String> {
    let asm = assemble(&SourceFile::new("case.ximx", c.text()), &AsmOptions::default())
        .map_err(|e| format!("the module does not assemble: {e}"))?;
    let encoded = encode(&asm.module);
    if let Some(code) = &c.refuse {
        return match encoded {
            Err(e) if e.first().code().as_str() == code => Ok(()),
            Err(e) => Err(format!("encoder refused with {}, expected {code}", e.first().code())),
            Ok(_) => Err(format!("encoded, expected {code}")),
        };
    }
    let mut b = encoded.map_err(|e| format!("encoder: {e}"))?;
    compare(c, &b)?;
    apply(c, &mut b)?;
    match (&c.code, decode(&b, DecodeOptions::new().check_canonical(c.canonical))) {
        (Some(code), Err(e)) if e.first().code().as_str() == code => Ok(()),
        (Some(code), Err(e)) => Err(format!("decoder reported {} ({e}), expected {code}", e.first().code())),
        (Some(code), Ok(_)) => Err(format!("decoded, expected {code}")),
        (None, Err(e)) => Err(format!("decoder: {e}")),
        (None, Ok(back)) if !c.patched() || c.canonical => match encode(&back) {
            Ok(again) if again == b => Ok(()),
            Ok(_) => Err("encode(decode(b)) differs from b".into()),
            Err(e) => Err(format!("re-encoding: {e}")),
        },
        (None, Ok(_)) => Ok(()),
    }
}
