// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The typed failures of the binary form and their diagnostics (spec
//! section 8.7, R8.22; appendix C, E801-E817).
//!
//! Stage A (spec section 8.9.2) reports a [`WordFault`]: a small `Copy`
//! value with the field and the value at fault and no location, so decoding
//! a word allocates nothing even when it fails. The decoder adds where the
//! word is (kernel, PC, file offset) when it turns the fault into a
//! [`Diagnostic`] with [`WordFault::diagnostic`]. Container failures (E801
//! to E809, E814, E815) are rare, one per file, and are built as
//! diagnostics directly by [`Locus::diag`].

use crate::diag::{codes, short, Code, Diagnostic};
use crate::ir::Slot;
use std::fmt;

/// A word that stage A rejects (spec R8.22), without its location.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WordFault {
    /// E810: OPC is 0x00, reserved, or held for a later version.
    Opcode(u8),
    /// E811: a reserved bit, R0 (`w0[31:30]`) or R1 (`w1[31]`), is set.
    ReservedBits,
    /// E812: a field the instruction uses holds a reserved code.
    Reserved {
        /// The field, as the spec's layout tables name it.
        field: &'static str,
        /// The value found.
        value: u32,
    },
    /// E813: a slot holds a kind its signature does not allow.
    Kind {
        /// The slot.
        slot: Slot,
        /// The kind code found, 0-6.
        kind: u8,
    },
    /// E816: a field the instruction does not use is not 0.
    NonZero {
        /// The field.
        field: &'static str,
        /// The value found.
        value: u32,
    },
    /// E816: a literal is not where the canonical form puts it (spec
    /// section 8.6, rule 4).
    Placement {
        /// The literal's slot.
        slot: Slot,
        /// Which rule it breaks.
        rule: &'static str,
    },
}

impl WordFault {
    /// The diagnostic code (spec R8.22).
    pub(crate) const fn code(self) -> Code {
        match self {
            WordFault::Opcode(_) => codes::E810,
            WordFault::ReservedBits => codes::E811,
            WordFault::Reserved { .. } => codes::E812,
            WordFault::Kind { .. } => codes::E813,
            WordFault::NonZero { .. } | WordFault::Placement { .. } => codes::E816,
        }
    }

    /// The fault as a diagnostic at `at`.
    pub(crate) fn diagnostic(self, at: &Locus<'_>) -> Diagnostic {
        at.diag(self.code(), self)
    }
}

impl fmt::Display for WordFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            WordFault::Opcode(opc) => write!(f, "OPC 0x{opc:02X} is illegal, reserved or held for a later version"),
            WordFault::ReservedBits => f.write_str("a reserved bit is set: R0 (w0[31:30]) or R1 (w1[31]) must be 0"),
            WordFault::Reserved { field, value } => write!(f, "{field} holds the reserved value {value}"),
            WordFault::Kind { slot, kind } => {
                write!(f, "slot {} holds operand kind {kind}, which the instruction does not take", slot.name())
            }
            WordFault::NonZero { field, value } => {
                write!(f, "{field} is {value:#x} but the instruction does not use it; the canonical value is 0")
            }
            WordFault::Placement { slot, rule } => {
                write!(f, "the literal in slot {} is not canonical: {rule}", slot.name())
            }
        }
    }
}

/// Where in a `.xbin` file a diagnostic points: the file as a whole, a
/// byte offset, a kernel, or an instruction of a kernel. Rendered as the
/// prefix of the diagnostic's message, since a binary has no source line.
/// Names are cut to 64 bytes (a binary can carry a name of megabytes).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Locus<'a> {
    /// The file as a whole.
    File,
    /// A byte offset of the file (header and section-table fields).
    Byte(u64),
    /// Kernel number `index` (named `name`, when its name is known).
    Kernel {
        /// The kernel's position in the kernel table.
        index: usize,
        /// Its name, once read.
        name: Option<&'a str>,
    },
    /// The instruction at `pc` of a kernel, stored at file offset `offset`.
    Instr {
        /// The kernel's name.
        kernel: &'a str,
        /// The instruction's PC in its kernel.
        pc: u32,
        /// The file offset of its first byte.
        offset: u64,
    },
}

impl Locus<'_> {
    /// A diagnostic with `code` and the message `what`, prefixed by the
    /// place.
    pub(crate) fn diag(&self, code: Code, what: impl fmt::Display) -> Diagnostic {
        Diagnostic::error(code, format!("{self}{what}"))
    }
}

impl fmt::Display for Locus<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Locus::File => Ok(()),
            Locus::Byte(at) => write!(f, "byte {at}: "),
            Locus::Kernel { index, name: Some(name) } => write!(f, "kernel `{}` (entry {index}): ", short(name)),
            Locus::Kernel { index, name: None } => write!(f, "kernel entry {index}: "),
            Locus::Instr { kernel, pc, offset } => {
                write!(f, "kernel `{}`, pc {pc} (byte {offset:#x}): ", short(kernel))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_messages() {
        let at = Locus::Instr { kernel: "k", pc: 3, offset: 0x120 };
        let d = WordFault::Reserved { field: "TY", value: 13 }.diagnostic(&at);
        assert_eq!(d.code(), codes::E812);
        assert_eq!(d.message(), "kernel `k`, pc 3 (byte 0x120): TY holds the reserved value 13");
        assert_eq!(WordFault::Opcode(0).code(), codes::E810);
        assert_eq!(WordFault::Kind { slot: Slot::S0, kind: 5 }.code(), codes::E813);
        assert_eq!(WordFault::Placement { slot: Slot::S1, rule: "x" }.code(), codes::E816);
        assert_eq!(Locus::Byte(16).diag(codes::E806, "bad").message(), "byte 16: bad");
        assert_eq!(Locus::Kernel { index: 2, name: None }.diag(codes::E808, "x").message(), "kernel entry 2: x");
    }
}
