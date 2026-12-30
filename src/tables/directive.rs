// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The directives of the text form (spec sections 7.1, 7.3 and 7.5), with
//! the older directive names the front end still accepts. The front end
//! maps names through [`primary_name`]; the table documents them.

use serde::Serialize;

/// Where a directive may stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Scope {
    /// At file level.
    File,
    /// Inside a kernel.
    Kernel,
    /// Inside a `.program` block.
    Program,
}

/// One directive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct DirectiveInfo {
    /// The directive without its dot.
    pub name: &'static str,
    /// Where it may stand.
    pub scope: Scope,
    /// Its syntax.
    pub syntax: &'static str,
    /// What it does.
    pub summary: &'static str,
}

const fn directive(name: &'static str, scope: Scope, syntax: &'static str, summary: &'static str) -> DirectiveInfo {
    DirectiveInfo { name, scope, syntax, summary }
}

/// Every directive of OpenXIMX 0.1.
pub const DIRECTIVES: &[DirectiveInfo] = &[
    directive(
        "ximx",
        Scope::File,
        ".ximx MAJOR.MINOR",
        "Declares the OpenXIMX version of the file: optional, 0.1 when absent, and if present the first statement, \
         once. A version this implementation does not read, a newer minor version included, is refused (E601).",
    ),
    directive(
        "kernel",
        Scope::File,
        ".kernel NAME",
        "Starts a kernel, which extends to the next `.kernel` or `.program`, an `.end`, or the end of the file. A \
         file may hold several, each with its own name.",
    ),
    directive("end", Scope::File, ".end", "Closes the open `.kernel` or `.program`."),
    directive(
        "params",
        Scope::Kernel,
        ".params KIND, ... | .params N",
        "Declares the parameters' kinds in order (`buffer`, `int`, `float`, or `scalar` for an untyped 32-bit word), \
         so buffers and scalars bind by kind and a scalar is converted to its parameter's type. The count form \
         declares nothing and is kept for older files.",
    ),
    directive(
        "reg",
        Scope::Kernel,
        ".reg N",
        "Reserves `N` registers per thread (1 to 255, at least the highest register used plus one), to study \
         occupancy.",
    ),
    directive(
        "local",
        Scope::Kernel,
        ".local BYTES",
        "Reserves local memory per work-group (also inside a `.program`, for memory shared by all its roles).",
    ),
    directive(
        "model",
        Scope::Kernel,
        ".model M[, M...] | .model any",
        "The execution models the kernel is written for (`simt its mimd dualflow simd sisd`); a launch under \
         another model is refused (E603).",
    ),
    directive(
        "progress",
        Scope::Kernel,
        ".progress sg",
        "Declares that the kernel needs forward progress between the threads of one sub-group, as a spin lock \
         does; a configuration without it refuses the launch (E603).",
    ),
    directive(
        "hint",
        Scope::Kernel,
        ".hint LABEL region=thin|wide",
        "A placement hint for the `bra` that `LABEL` labels, the same as `bra.thin` or `bra.wide`. Hints never \
         change results; an unknown key is dropped with W108.",
    ),
    directive(
        "program",
        Scope::File,
        ".program NAME ... .end",
        "Starts a program: roles that run different kernels in one launch, and the channels between them.",
    ),
    directive(
        "role",
        Scope::Program,
        ".role NAME kernel=K threads=N",
        "Binds kernel `K` to the next `N` threads of every work-group of the program.",
    ),
    directive(
        "channel",
        Scope::Program,
        ".channel NAME depth=D",
        "Declares a FIFO of `D` 32-bit words per work-group (1 to 65,536) that the roles reach with `chan.*`.",
    ),
];

/// Older names of directives (spec appendix D): (older, primary).
pub const OLDER_NAMES: &[(&str, &str)] = &[("shared", "local"), ("regs", "reg"), ("param", "params")];

/// The primary name of the directive `name` (without its dot).
#[must_use]
pub fn primary_name(name: &str) -> &str {
    OLDER_NAMES.iter().find(|(old, _)| *old == name).map_or(name, |(_, new)| new)
}

/// Every directive name, primary and older, without the dot: the
/// vocabulary of "did you mean" suggestions.
pub fn names() -> impl Iterator<Item = &'static str> {
    DIRECTIVES.iter().map(|d| d.name).chain(OLDER_NAMES.iter().map(|(old, _)| *old))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_names_map_to_directives() {
        assert!(OLDER_NAMES.iter().all(|(_, new)| DIRECTIVES.iter().any(|d| d.name == *new)));
        assert_eq!(primary_name("regs"), "reg");
        assert_eq!(primary_name("kernel"), "kernel");
        assert_eq!(names().count(), 15);
    }
}
