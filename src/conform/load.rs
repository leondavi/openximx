// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Walking, pairing and validating a suite directory (spec R17.2,
//! `conformance/FORMAT.md` §1).
//!
//! A test is `NAME.ximx` plus `NAME.toml` in the same directory. A `.toml`
//! with `[expect] kind = "encoding"` and no `.ximx` is a file of binary-form
//! cases (`conformance/encoding/README.md`). The directories `points/`,
//! `schema/` and `tools/` hold no tests. Files are visited in sorted path
//! order, so a suite always loads, runs and reports in the same order.
//! Complexity: O(f log f) in the number of files, plus parsing.

use super::encoding::EncodingFile;
use super::error::LoadError;
use super::format::{is_encoding_file, Test};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Directories of a suite that hold no tests.
const NOT_TESTS: [&str; 3] = ["points", "schema", "tools"];

/// A loaded suite: its tests and binary-form case files, in path order.
#[derive(Clone, Debug)]
pub struct Suite {
    root: PathBuf,
    tests: Vec<Test>,
    encoding: Vec<EncodingFile>,
}

impl Suite {
    /// The directory the suite was loaded from.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The tests, in path order.
    #[must_use]
    pub fn tests(&self) -> &[Test] {
        &self.tests
    }

    /// The binary-form case files, in path order.
    #[must_use]
    pub fn encoding_files(&self) -> &[EncodingFile] {
        &self.encoding
    }

    /// The number of binary-form cases over every file.
    #[must_use]
    pub fn encoding_cases(&self) -> usize {
        self.encoding.iter().map(EncodingFile::len).sum()
    }
}

/// Loads every test under `dir`.
///
/// # Errors
///
/// The first [`LoadError`]: an unreadable file, invalid TOML, a bad field,
/// a file without its partner, or a repeated test id.
///
/// # Example
///
/// ```
/// let suite = openximx::conform::load(&openximx::conform::suite_dir())?;
/// assert!(suite.tests().iter().any(|t| t.id() == "control.cfg.if_else"));
/// # Ok::<(), openximx::conform::LoadError>(())
/// ```
pub fn load(dir: &Path) -> Result<Suite, LoadError> {
    let mut files = Vec::new();
    walk(dir, &mut files)?;
    files.sort();
    let mut tests = Vec::new();
    let mut encoding = Vec::new();
    let mut ids: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut claim = |id: &str, path: &Path| -> Result<(), LoadError> {
        if let Some(first) = ids.insert(id.to_string(), path.to_path_buf()) {
            return Err(LoadError::DuplicateId { id: id.to_string(), first, second: path.to_path_buf() });
        }
        Ok(())
    };
    for path in &files {
        match path.extension().and_then(|e| e.to_str()) {
            Some("ximx") if !path.with_extension("toml").is_file() => {
                return Err(LoadError::Unpaired { path: path.clone() })
            }
            Some("toml") => {
                let text = read(path)?;
                let source_path = path.with_extension("ximx");
                if source_path.is_file() {
                    let test = Test::parse(&text, path, read(&source_path)?)?;
                    claim(test.id(), path)?;
                    tests.push(test);
                    continue;
                }
                let table: toml::Table = toml::from_str(&text)
                    .map_err(|e| LoadError::Toml { path: path.clone(), message: e.message().to_string() })?;
                if !is_encoding_file(&table) {
                    return Err(LoadError::Unpaired { path: path.clone() });
                }
                let file = EncodingFile::parse(&text, path)?;
                claim(file.id(), path)?;
                for case in file.case_ids() {
                    claim(case, path)?;
                }
                encoding.push(file);
            }
            _ => {}
        }
    }
    Ok(Suite { root: dir.to_path_buf(), tests, encoding })
}

fn read(path: &Path) -> Result<String, LoadError> {
    std::fs::read_to_string(path).map_err(|e| LoadError::Io { path: path.to_path_buf(), message: e.to_string() })
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), LoadError> {
    let entries =
        std::fs::read_dir(dir).map_err(|e| LoadError::Io { path: dir.to_path_buf(), message: e.to_string() })?;
    for entry in entries {
        let entry = entry.map_err(|e| LoadError::Io { path: dir.to_path_buf(), message: e.to_string() })?;
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if !NOT_TESTS.contains(&name) && !name.starts_with('.') {
                walk(&path, out)?;
            }
        } else {
            out.push(path);
        }
    }
    Ok(())
}
