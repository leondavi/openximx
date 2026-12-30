// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Kernels for the analysis tests, assembled by the crate's front end, so
//! the tests exercise the crate's own `CfgView` for OXIR end to end.

#![allow(dead_code, reason = "each test binary uses a different part of the support")]
#![allow(clippy::expect_used, clippy::unwrap_used, reason = "test support: a panic is a test failure")]

use openximx::ir::Kernel;
use openximx::{assemble, AsmOptions, SourceFile};

/// Assembles the kernels of `src`.
pub fn kernels(src: &str) -> Vec<Kernel> {
    assemble(&SourceFile::new("t.ximx", src), &AsmOptions::default())
        .unwrap_or_else(|e| panic!("refused: {e}\n{src}"))
        .module
        .kernels()
        .to_vec()
}

/// Assembles the one kernel of `src`.
pub fn kernel(src: &str) -> Kernel {
    kernels(src).into_iter().next().expect("a kernel")
}
