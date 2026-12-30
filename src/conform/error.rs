// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Why a test file, points file or suite was refused (spec R17.2).
//!
//! Loading stops at the first bad file: a malformed test is a bug in the
//! suite, never a result, so it is not reported as FAIL or SKIP.

use std::fmt;
use std::path::PathBuf;

/// A suite or points file that cannot be loaded.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoadError {
    /// A file or directory could not be read.
    Io {
        /// The path.
        path: PathBuf,
        /// The operating system's message.
        message: String,
    },
    /// A file is not valid TOML.
    Toml {
        /// The file.
        path: PathBuf,
        /// The parser's message.
        message: String,
    },
    /// A field is missing, has the wrong type or value, or is unknown.
    Field {
        /// The file.
        path: PathBuf,
        /// The dotted field path (`expect.out`, `launch.grid`).
        field: String,
        /// What is wrong.
        message: String,
    },
    /// A `.ximx` without its `.toml`, or a test `.toml` without its `.ximx`.
    Unpaired {
        /// The file whose partner is missing.
        path: PathBuf,
    },
    /// Two tests share an id (ids are unique and stable forever, R17.2).
    DuplicateId {
        /// The id.
        id: String,
        /// The first file that uses it.
        first: PathBuf,
        /// The second.
        second: PathBuf,
    },
}

impl LoadError {
    pub(crate) fn field(path: &std::path::Path, (field, message): (String, String)) -> LoadError {
        LoadError::Field { path: path.to_path_buf(), field, message }
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Io { path, message } => write!(f, "{}: {message}", path.display()),
            LoadError::Toml { path, message } => write!(f, "{}: not valid TOML: {message}", path.display()),
            LoadError::Field { path, field, message } => write!(f, "{}: `{field}`: {message}", path.display()),
            LoadError::Unpaired { path } => {
                write!(f, "{}: a test is a NAME.ximx plus NAME.toml pair; the other file is missing", path.display())
            }
            LoadError::DuplicateId { id, first, second } => {
                write!(f, "test id `{id}` is used by both {} and {}", first.display(), second.display())
            }
        }
    }
}

impl std::error::Error for LoadError {}
