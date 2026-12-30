// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! OpenXIMX: an open GPU instruction set whose kernels run unchanged under
//! three execution modes, SIMT (a reconvergence stack), ITS (one program
//! counter per lane) and MIMD (one scalar context per thread).
//!
//! This crate is the ISA's own toolchain. It defines and processes OpenXIMX
//! without executing it; execution, timing and sweeps live in the simulator,
//! simpipe, which lowers this crate's IR into its engine (DESIGN.md section
//! 3.1). The specification is in `spec/` of this repository.
//!
//! Licence: GPL-3.0-or-later. To cite OpenXIMX, use the repository's
//! `CITATION.cff`.
//!
//! # Data flow
//!
//! ```text
//! .ximx text --syntax--> ir::Module --emit::to_text--> canonical .ximx text
//! .xbin bytes --encoding::decode--^  \--encoding::encode--> .xbin bytes
//! ```
//!
//! # Modules
//!
//! | Module | Contents | DESIGN / spec |
//! |---|---|---|
//! | [`ids`] | newtypes `Pc`, `RegId`, `PredId`, `ChanId`, `LitIndex`, `KernelId`, `LaneMask` | spec 4 |
//! | `span` | `SourceFile`, byte `Span`, `LineCol`, `SourceMap` | spec 7.4 |
//! | `error` | `Error`, `Result` | DESIGN 3.3 |
//! | [`diag`] | `Diagnostic`, `Severity`, codes, the catalogue (`explain`), renderings, suggestions | spec appendix C |
//! | [`ir`] | OXIR: `Module`, `Kernel`, `Instr`, `Opcode`, `Operand`, types | spec 3, 6 |
//! | `syntax` | the `.ximx` front end: lexer, literals, directives, parser, binding | spec 7 |
//! | `emit` | the canonical text emitter | spec 7.5 |
//! | [`tables`] | the instruction tables (single source of truth), special registers, directives, older spellings, `reference()` | spec 6, 9, appendix D |
//! | `encoding` | the binary form `.xbin`: [`encode`], [`decode`], [`DecodeOptions`], [`FORMAT_VERSION`] | spec 8 |
//! | [`fmt`] | the formatter: canonical layout, comments kept, primary spellings | DESIGN 3.3 |
//! | [`lint`] | the linter over IR and source map: W1xx, N2xx, X3xx; `check` | spec appendix C |
//! | [`analysis`] | CFG, reconvergence, loops, divergence, spin loops, liveness | spec 10, 11 |
//! | [`conform`] | the conformance runner | spec 17 |
//! | [`trace`] | mode events of execution traces | spec 15 |

#![forbid(unsafe_code)]
// No panics reachable from input: library code never unwraps (CONTRIBUTING.md;
// tests may, through clippy.toml's allow-unwrap-in-tests).
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod analysis;
pub mod conform;
pub mod diag;
pub mod fmt;
pub mod ids;
pub mod ir;
pub mod lint;
pub mod tables;
pub mod trace;

mod emit;
mod encoding;
mod error;
mod half;
mod span;
mod syntax;

pub use emit::{instr_texts, to_text};
pub use encoding::{decode, encode, DecodeOptions, DEFAULT_MAX_FILE_SIZE, FORMAT_VERSION};
pub use error::{Error, Result};
pub use span::{LineCol, SourceFile, SourceMap, Span};
pub use syntax::{assemble, AsmOptions, Assembly};

/// The OpenXIMX ISA version this crate implements (spec chapter 16).
pub const ISA_VERSION: ir::Version = ir::Version { major: 0, minor: 1 };

/// The Rust examples of `README.md`, compiled and run by `cargo test` as
/// doctests so that they cannot go stale. The item exists only when
/// rustdoc collects doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

/// The Rust examples of the crate guide, `docs/guides/using-the-crate.md`,
/// compiled and run by `cargo test` as doctests, like the README's.
#[cfg(doctest)]
#[doc = include_str!("../docs/guides/using-the-crate.md")]
pub struct GuideDoctests;
