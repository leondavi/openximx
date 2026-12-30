// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! No input makes the front end panic, and whatever it accepts round-trips.
//!
//! Each corpus file is mutated many times (a byte deleted, duplicated or
//! replaced by one of the characters the grammar cares about) with a fixed
//! xorshift32 sequence (G. Marsaglia, "Xorshift RNGs", Journal of
//! Statistical Software 8(14), 2003, doi:10.18637/jss.v008.i14), so the test
//! is deterministic. Every mutant either assembles, and then satisfies the
//! round trip of spec section 7.6, or fails with a located diagnostic.

use openximx::{assemble, to_text, AsmOptions, SourceFile};
use std::path::Path;

/// Characters that exercise the lexer and parser.
const ALPHABET: &[u8] = b" \t\n.,:;@!%[]{}+-_0123456789abcdefpPrRxX/'\"\\#\xc3\xa9";

struct XorShift32(u32);

impl XorShift32 {
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next()).unwrap() % n.max(1)
    }
}

fn check(name: &str, bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    match assemble(&SourceFile::new(name, text.as_ref()), &AsmOptions::default()) {
        Ok(a) => {
            let canon = to_text(&a.module);
            let back = assemble(&SourceFile::new("canonical", canon.as_str()), &AsmOptions::default())
                .unwrap_or_else(|e| panic!("{name}: canonical text of an accepted mutant fails: {e}\n{text}"));
            assert!(a.module.eq_except_lines(&back.module), "{name}: round trip of an accepted mutant differs");
        }
        Err(e) => {
            let d = e.first();
            assert!(!d.message().is_empty());
            // Every error but "no instructions" points at the source.
            if d.code().as_str() != "E504" {
                assert!(d.span().is_some() && d.line().is_some(), "{name}: unlocated {}: {d}", d.code());
            }
        }
    }
}

#[test]
fn mutated_corpus_never_panics() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus/simpipe/examples/gpu");
    let mut files: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "simt"))
        .collect();
    files.sort();
    let mut rng = XorShift32(0x2545_f491);
    for path in &files {
        let src = std::fs::read(path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        for _ in 0..300 {
            let mut m = src.clone();
            for _ in 0..=rng.below(3) {
                let at = rng.below(m.len());
                match rng.below(3) {
                    0 if !m.is_empty() => {
                        m.remove(at);
                    }
                    1 if !m.is_empty() => {
                        let b = m[at];
                        m.insert(at, b);
                    }
                    _ => {
                        let c = ALPHABET[rng.below(ALPHABET.len())];
                        if at < m.len() {
                            m[at] = c;
                        } else {
                            m.push(c);
                        }
                    }
                }
            }
            check(&name, &m);
        }
    }
}

#[test]
fn pathological_inputs() {
    for src in [
        "",
        "\n\n\n",
        ".",
        ". ",
        ".kernel",
        ".kernel k",
        ".kernel k\n@",
        ".kernel k\n@!",
        ".kernel k\n:",
        ".kernel k\nL:",
        ".kernel k\nadd.",
        ".kernel k\nadd..u32 r0, r0, r0",
        ".kernel k\nld.global.u32 r0, [",
        ".kernel k\nld.global.u32 r0, []",
        ".kernel k\nld.global.u32 r0, [r0+]",
        ".kernel k\nld.global.u32 r0, [+]",
        ".kernel k\nxop. r0, r0",
        ".kernel k\nxop.a.b.c r0, r0",
        ".kernel k\ntmac.m8n8k8.f32.f16 {}, {}, {}, {}",
        ".kernel k\nmov.u32 r0, 0x",
        ".kernel k\nmov.f32 r0, 0f",
        ".kernel k\nmov.f32 r0, -",
        ".kernel k\nmov.f32 r0, e",
        ".kernel k\nmov.u32 r0, 99999999999999999999999999999999999999999",
        ".kernel k\nmov.u32 r0, \u{e9}",
        ".kernel \u{e9}\nexit",
        ".program\n",
        ".program p\n.role\n.end",
        ".program p\n.channel c depth=0\n.end",
        ".program p\n.end",
        ".hint",
        ".kernel k\n.hint L region=thin\nexit",
        ".kernel k\n.hint\nexit",
        ".ximx\n",
        ".ximx 255.255\n",
        ".ximx 0.1\r\n.kernel k\r\nexit\r\n",
    ] {
        check("pathological", src.as_bytes());
    }
}
