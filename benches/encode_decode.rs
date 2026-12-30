// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Throughput of the binary form (spec chapter 8): encoding and decoding,
//! in instructions per second, nanoseconds per instruction and MB/s.
//!
//! A std-only harness (`harness = false`), like `benches/analysis.rs`. The
//! input is one module holding every kernel of the crate's corpus
//! `tests/corpus` (71 kernels, about 6,000 instructions), renamed so the
//! names are unique, and a synthetic kernel of 100,000 instructions. Run
//! with `cargo bench --bench encode_decode`.

#![allow(clippy::cast_precision_loss, reason = "timings and instruction counts far below the precision limits")]

use openximx::ir::Module;
use openximx::{assemble, decode, encode, AsmOptions, DecodeOptions, SourceFile};
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn corpus_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            corpus_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "simt" || e == "ximx") {
            out.push(p);
        }
    }
}

/// Every corpus kernel in one `.ximx 0.1` text, each renamed `k<n>`.
fn corpus_module() -> Module {
    let mut files = Vec::new();
    corpus_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus"), &mut files);
    let mut text = String::from(".ximx 0.1\n");
    let mut n = 0;
    for f in files {
        let src = std::fs::read_to_string(&f).unwrap();
        let m = assemble(&SourceFile::new(f.display().to_string(), src), &AsmOptions::default()).unwrap().module;
        for k in m.kernels() {
            let body = openximx::to_text(&Module::clone(&m));
            // Re-emit just this kernel under a fresh name.
            let start = body.find(&format!(".kernel {}\n", k.name())).unwrap();
            let rest = &body[start..];
            let end = rest[1..].find("\n.kernel ").map_or(rest.len(), |e| e + 1);
            text += &rest[..end].replacen(&format!(".kernel {}", k.name()), &format!(".kernel k{n}"), 1);
            text.push('\n');
            n += 1;
        }
    }
    assemble(&SourceFile::new("corpus", text), &AsmOptions::default()).unwrap().module
}

/// A kernel of `n` instructions mixing every operand kind and both literal
/// placements.
fn synthetic(n: usize) -> Module {
    let lines = [
        "    add.u32 r1, r2, 7",
        "    fma.f32 r3, r4, 1.5, 2.5",
        "    ld.global.acquire.wg.u32 r5, [r6+16]",
        "    @p1 st.global.v2.f32 [r7-8], {r8, r9}",
        "    cmp.lt.s32 p1, r1, %lane",
        "    sgshuffle.xor.u32 r1, r2, 1, 32",
        "    @!p0 bra TOP",
    ];
    let mut text = String::from(".ximx 0.1\n.kernel big\nTOP:\n");
    for i in 0..n {
        text += lines[i % lines.len()];
        text.push('\n');
    }
    assemble(&SourceFile::new("big", text), &AsmOptions::default()).unwrap().module
}

fn bench(name: &str, m: &Module) {
    let instrs: usize = m.kernels().iter().map(|k| k.instrs().len()).sum();
    let bytes = encode(m).unwrap();
    let reps = (2_000_000 / instrs).max(5);
    let t = Instant::now();
    for _ in 0..reps {
        black_box(encode(black_box(m)).unwrap());
    }
    let enc = t.elapsed().as_secs_f64() / reps as f64;
    let t = Instant::now();
    for _ in 0..reps {
        black_box(decode(black_box(&bytes), DecodeOptions::new()).unwrap());
    }
    let dec = t.elapsed().as_secs_f64() / reps as f64;
    let t = Instant::now();
    for _ in 0..reps {
        black_box(decode(black_box(&bytes), DecodeOptions::new().check_canonical(true)).unwrap());
    }
    let canon = t.elapsed().as_secs_f64() / reps as f64;
    let per = |s: f64| s * 1e9 / instrs as f64;
    let mbs = |s: f64| bytes.len() as f64 / s / 1e6;
    println!(
        "{name}: {instrs} instructions, {} bytes\n  encode {:.1} ns/instr ({:.0} MB/s)\n  decode {:.1} ns/instr ({:.0} MB/s, {:.1} M instr/s)\n  decode --check-canonical {:.1} ns/instr",
        bytes.len(),
        per(enc),
        mbs(enc),
        per(dec),
        mbs(dec),
        instrs as f64 / dec / 1e6,
        per(canon),
    );
}

fn main() {
    bench("corpus (71 kernels)", &corpus_module());
    bench("synthetic", &synthetic(100_000));
}
