// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! `gen-spec`: regenerates the generated parts of the OpenXIMX
//! specification from the crate's tables: chapter 9
//! (`spec/09-instructions/`), the opcode map of chapter 8 §8.3.1 and its
//! code tables (§8.3.2-§8.8.6), the format-class and type-set tables of
//! chapter 6, and appendix C. The timing columns come from
//! `spec/data/simpipe-timing.json`.
//!
//! ```text
//! cargo run --bin gen-spec              write every generated file that changed
//! cargo run --bin gen-spec -- --check   change nothing; exit 1 if a file is stale
//! cargo run --bin gen-spec -- --root DIR    use the repository at DIR
//! ```
//!
//! Exit status: 0 when everything is (or now is) up to date, 1 when
//! `--check` finds a stale or stray file, 2 on an error.

use openximx::tables::render::{self, Generated};
use openximx::tables::timing::{Timing, DATA_FILE};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs};

/// What to do, from the command line.
struct Options {
    check: bool,
    root: PathBuf,
}

/// The usage line.
const USAGE: &str = "usage: gen-spec [--check] [--root DIR]";

/// Parses the command line: `Ok(None)` for `--help`.
fn parse_args() -> Result<Option<Options>, String> {
    let mut opts = Options { check: false, root: PathBuf::from(env!("CARGO_MANIFEST_DIR")) };
    let mut args = env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--check" => opts.check = true,
            "--root" => opts.root = args.next().map(PathBuf::from).ok_or("--root needs a directory")?,
            "-h" | "--help" => return Ok(None),
            other => return Err(format!("unknown argument `{other}`; {USAGE}")),
        }
    }
    Ok(Some(opts))
}

/// Brings one generated text up to date, or in check mode reports whether
/// it is. Returns true if the file is (or was) stale.
fn update(root: &Path, g: &Generated, check: bool) -> Result<bool, String> {
    let path = root.join(&g.path);
    let current = fs::read_to_string(&path).ok();
    let new = g.apply(current.as_deref()).map_err(|e| e.to_string())?;
    if current.as_deref() == Some(new.as_str()) {
        return Ok(false);
    }
    if check {
        eprintln!("stale: {}", g.path);
    } else {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        fs::write(&path, new).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("wrote {}", g.path);
    }
    Ok(true)
}

/// The files of `dir` (relative to `root`) that the generator
/// does not write.
fn strays(root: &Path, dir: &str, generated: &BTreeSet<&str>) -> Vec<String> {
    let Ok(read) = fs::read_dir(root.join(dir)) else { return Vec::new() };
    let mut out: Vec<String> = read
        .filter_map(|e| e.ok().map(|e| format!("{dir}/{}", e.file_name().to_string_lossy())))
        .filter(|p| !generated.contains(p.as_str()))
        .collect();
    out.sort();
    out
}

/// Brings the specification up to date, or checks it. Returns true if
/// something needs the user: a stale file under `--check`, or a stray file.
fn run(opts: &Options) -> Result<bool, String> {
    let data = opts.root.join(DATA_FILE);
    let text = fs::read_to_string(&data).map_err(|e| format!("{}: {e}", data.display()))?;
    let timing = Timing::from_json(&text).map_err(|e| e.to_string())?;
    let outputs = render::generate(&timing).map_err(|e| e.to_string())?;
    let mut stale = false;
    for g in &outputs {
        stale |= update(&opts.root, g, opts.check)?;
    }
    let generated: BTreeSet<&str> = outputs.iter().map(|g| g.path.as_str()).collect();
    let strays = strays(&opts.root, "spec/09-instructions", &generated);
    for stray in &strays {
        eprintln!("not generated: {stray} (remove it, or add it to the generator)");
    }
    if opts.check && stale {
        eprintln!("gen-spec: the generated specification is out of date; run `cargo run --bin gen-spec`");
    }
    Ok((opts.check && stale) || !strays.is_empty())
}

fn main() -> ExitCode {
    let result = match parse_args() {
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Ok(Some(opts)) => run(&opts),
        Err(e) => Err(e),
    };
    match result {
        Ok(false) => ExitCode::SUCCESS,
        Ok(true) => ExitCode::from(1),
        Err(e) => {
            eprintln!("gen-spec: {e}");
            ExitCode::from(2)
        }
    }
}
