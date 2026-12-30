// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Opcodes, instruction classes and functional units (spec section 6.1 and
//! the opcode map of chapter 8, section 8.3.1).
//!
//! [`Opcode`] has one variant per major opcode of the binary form, and each
//! variant carries the sub-fields of that opcode's SUB layout (space,
//! operation, comparison, mode, shape, high half, scan kind, barrier fence,
//! extension function). So an opcode value is exactly what the OPC and SUB
//! fields of an instruction word denote, and the encoder and decoder
//! map it one to one.

use super::types::{AtomOp, BarrierFence, Cmp, MulPart, RedOp, ScanKind, ShflMode, Space, Tile, VoteMode};
use std::fmt;

/// An extension unit of a kernel: an index into its extension-unit names
/// (spec section 8.3.1, OPC 0x80-0xFF). Any value is a well-formed index; a
/// kernel names at most [`XopUnit::MAX_UNITS`] units, which the kernel check
/// enforces (rule V-19).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct XopUnit(pub u8);

impl XopUnit {
    /// The most extension units one kernel may name (spec section 8.8.9).
    pub const MAX_UNITS: usize = 128;
}

/// The operation of an instruction, with the sub-fields of its SUB layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Opcode {
    /// `mov`: copy.
    Mov,
    /// `sel`: `d = p ? a : b`.
    Sel,
    /// `cvt`: type conversion (the source type is the second type).
    Cvt,
    /// `add`.
    Add,
    /// `sub`.
    Sub,
    /// `mul`, low or high half of the product.
    Mul(MulPart),
    /// `mad`: `d = a * b + c`.
    Mad,
    /// `fma`: fused multiply-add.
    Fma,
    /// `div`.
    Div,
    /// `rem`.
    Rem,
    /// `neg`.
    Neg,
    /// `abs`.
    Abs,
    /// `min`.
    Min,
    /// `max`.
    Max,
    /// `and`.
    And,
    /// `or`.
    Or,
    /// `xor`.
    Xor,
    /// `not`.
    Not,
    /// `shl`.
    Shl,
    /// `shr` (arithmetic for `s32`).
    Shr,
    /// `popcount`.
    Popcount,
    /// `clz`: count leading zeros.
    Clz,
    /// `bitrev`: bit reverse.
    Bitrev,
    /// `bfe`: bit-field extract.
    Bfe,
    /// `bfi`: bit-field insert.
    Bfi,
    /// `perm`: byte permute.
    Perm,
    /// `dot4`: four-way 8-bit dot product (the input type is the second
    /// type).
    Dot4,
    /// `cmp`: compare into a predicate.
    Cmp(Cmp),
    /// `rcp`: reciprocal.
    Rcp,
    /// `sqrt`.
    Sqrt,
    /// `rsqrt`: reciprocal square root.
    Rsqrt,
    /// `sin`.
    Sin,
    /// `cos`.
    Cos,
    /// `exp2`.
    Exp2,
    /// `log2`.
    Log2,
    /// `ld`: load (`ld.arg` reads a launch argument).
    Ld(Space),
    /// `st`: store.
    St(Space),
    /// `atom`: atomic read-modify-write returning the old value.
    Atom(Space, AtomOp),
    /// `atom.noret`: atomic without a result (a reduction to memory).
    AtomNoret(Space, AtomOp),
    /// `fence`: memory fence.
    Fence,
    /// `bra`: branch to the instruction's target.
    Bra,
    /// `exit`: the thread ends.
    Exit,
    /// `nop`.
    Nop,
    /// `barrier.wait`: arrive at a WG barrier and wait for its phase.
    BarrierWait(BarrierFence),
    /// `barrier.arrive`: arrive without waiting.
    BarrierArrive(BarrierFence),
    /// `grid.sync`: grid-wide barrier of a cooperative launch.
    GridSync,
    /// `wgreduce`: WG-wide reduction.
    WgReduce(RedOp),
    /// `wgscan`: WG-wide prefix scan.
    WgScan(RedOp, ScanKind),
    /// `wgbcast`: WG-wide broadcast.
    WgBcast,
    /// `sgvote`: SG-wide vote.
    SgVote(VoteMode),
    /// `sgshuffle`: SG-wide lane exchange.
    SgShuffle(ShflMode),
    /// `sgreduce`: SG-wide reduction.
    SgReduce(RedOp),
    /// `sgscan`: SG-wide prefix scan.
    SgScan(RedOp, ScanKind),
    /// `tmac`: SG-wide tile multiply-accumulate (the input type is the
    /// second type).
    Tmac(Tile),
    /// `chan.send` (programs).
    ChanSend,
    /// `chan.recv` (programs).
    ChanRecv,
    /// `chan.trysend` (programs).
    ChanTrySend,
    /// `chan.tryrecv` (programs).
    ChanTryRecv,
    /// `chan.count` (programs).
    ChanCount,
    /// `xop`: an operation of an implementation-defined extension unit.
    Xop {
        /// The unit, an index into the kernel's extension-unit names.
        unit: XopUnit,
        /// The unit's function, 0-255.
        func: u8,
    },
}

/// The class of an instruction in the opcode map (spec section 8.3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum InstrClass {
    /// Integer and float arithmetic, logic, bits, `cmp`, `sel`, `cvt`.
    Alu,
    /// Special functions.
    Sfu,
    /// Loads, stores, atomics, fences.
    Memory,
    /// Branches, exit, nop.
    Control,
    /// Barriers and `grid.sync`.
    Sync,
    /// WG collectives.
    WgTangled,
    /// SG collectives and `tmac`.
    SgTangled,
    /// Channel operations.
    Channel,
    /// Extension units.
    Extension,
}

/// The functional unit an instruction issues to (informative; chapter 9
/// gives each instruction's unit and pipeline class).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Unit {
    /// Integer and FP32 arithmetic.
    Alu,
    /// Special functions.
    Sfu,
    /// Loads, stores, atomics.
    Ldst,
    /// Control: branches, barriers, exit.
    Ctrl,
    /// The matrix unit.
    Matrix,
    /// An extension unit.
    Custom,
}

impl Unit {
    /// The unit's name in the reference: `ALU`, `SFU`, `LDST`, `CTRL`,
    /// `MATRIX` or `CUSTOM`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Unit::Alu => "ALU",
            Unit::Sfu => "SFU",
            Unit::Ldst => "LDST",
            Unit::Ctrl => "CTRL",
            Unit::Matrix => "MATRIX",
            Unit::Custom => "CUSTOM",
        }
    }
}

impl serde::Serialize for Unit {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl Opcode {
    /// The fixed part of the canonical mnemonic: the base name plus the
    /// modifiers that are part of the instruction's name (`atom.noret`,
    /// `barrier.wait`, `grid.sync`, `chan.send`). Sub-field modifiers
    /// (`.global`, `.add`, `.lt`) are not included; the emitter adds them
    /// in the order of spec section 7.6.
    #[must_use]
    pub const fn mnemonic(self) -> &'static str {
        use Opcode as O;
        match self {
            O::Mov => "mov",
            O::Sel => "sel",
            O::Cvt => "cvt",
            O::Add => "add",
            O::Sub => "sub",
            O::Mul(_) => "mul",
            O::Mad => "mad",
            O::Fma => "fma",
            O::Div => "div",
            O::Rem => "rem",
            O::Neg => "neg",
            O::Abs => "abs",
            O::Min => "min",
            O::Max => "max",
            O::And => "and",
            O::Or => "or",
            O::Xor => "xor",
            O::Not => "not",
            O::Shl => "shl",
            O::Shr => "shr",
            O::Popcount => "popcount",
            O::Clz => "clz",
            O::Bitrev => "bitrev",
            O::Bfe => "bfe",
            O::Bfi => "bfi",
            O::Perm => "perm",
            O::Dot4 => "dot4",
            O::Cmp(_) => "cmp",
            O::Rcp => "rcp",
            O::Sqrt => "sqrt",
            O::Rsqrt => "rsqrt",
            O::Sin => "sin",
            O::Cos => "cos",
            O::Exp2 => "exp2",
            O::Log2 => "log2",
            O::Ld(_) => "ld",
            O::St(_) => "st",
            O::Atom(..) => "atom",
            O::AtomNoret(..) => "atom.noret",
            O::Fence => "fence",
            O::Bra => "bra",
            O::Exit => "exit",
            O::Nop => "nop",
            O::BarrierWait(_) => "barrier.wait",
            O::BarrierArrive(_) => "barrier.arrive",
            O::GridSync => "grid.sync",
            O::WgReduce(_) => "wgreduce",
            O::WgScan(..) => "wgscan",
            O::WgBcast => "wgbcast",
            O::SgVote(_) => "sgvote",
            O::SgShuffle(_) => "sgshuffle",
            O::SgReduce(_) => "sgreduce",
            O::SgScan(..) => "sgscan",
            O::Tmac(_) => "tmac",
            O::ChanSend => "chan.send",
            O::ChanRecv => "chan.recv",
            O::ChanTrySend => "chan.trysend",
            O::ChanTryRecv => "chan.tryrecv",
            O::ChanCount => "chan.count",
            O::Xop { .. } => "xop",
        }
    }

    /// The instruction's class in the opcode map.
    #[must_use]
    pub const fn class(self) -> InstrClass {
        use Opcode as O;
        match self {
            O::Rcp | O::Sqrt | O::Rsqrt | O::Sin | O::Cos | O::Exp2 | O::Log2 => InstrClass::Sfu,
            O::Ld(_) | O::St(_) | O::Atom(..) | O::AtomNoret(..) | O::Fence => InstrClass::Memory,
            O::Bra | O::Exit | O::Nop => InstrClass::Control,
            O::BarrierWait(_) | O::BarrierArrive(_) | O::GridSync => InstrClass::Sync,
            O::WgReduce(_) | O::WgScan(..) | O::WgBcast => InstrClass::WgTangled,
            O::SgVote(_) | O::SgShuffle(_) | O::SgReduce(_) | O::SgScan(..) | O::Tmac(_) => InstrClass::SgTangled,
            O::ChanSend | O::ChanRecv | O::ChanTrySend | O::ChanTryRecv | O::ChanCount => InstrClass::Channel,
            O::Xop { .. } => InstrClass::Extension,
            _ => InstrClass::Alu,
        }
    }

    /// The functional unit (as simpipe's `Instr::unit` assigns it).
    #[must_use]
    pub const fn unit(self) -> Unit {
        use Opcode as O;
        match self {
            O::Div | O::Rem => Unit::Sfu,
            O::Ld(Space::Arg) => Unit::Alu,
            O::Tmac(_) => Unit::Matrix,
            O::Xop { .. } => Unit::Custom,
            _ => match self.class() {
                InstrClass::Sfu => Unit::Sfu,
                InstrClass::Memory | InstrClass::Channel => {
                    if matches!(self, O::Fence) {
                        Unit::Ctrl
                    } else {
                        Unit::Ldst
                    }
                }
                InstrClass::Control | InstrClass::Sync | InstrClass::WgTangled => Unit::Ctrl,
                _ => Unit::Alu,
            },
        }
    }

    /// True for the barriers and `grid.sync`, which cannot be guarded
    /// (rule V-17).
    #[must_use]
    pub const fn is_barrier(self) -> bool {
        matches!(self, Opcode::BarrierWait(_) | Opcode::BarrierArrive(_) | Opcode::GridSync)
    }

    /// True for the channel instructions (programs).
    #[must_use]
    pub const fn is_channel(self) -> bool {
        matches!(self.class(), InstrClass::Channel)
    }
}

impl fmt::Display for Opcode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.mnemonic())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classes_and_units() {
        assert_eq!(Opcode::Ld(Space::Arg).unit(), Unit::Alu);
        assert_eq!(Opcode::Ld(Space::Global).unit(), Unit::Ldst);
        assert_eq!(Opcode::Fence.unit(), Unit::Ctrl);
        assert_eq!(Opcode::Div.unit(), Unit::Sfu);
        assert_eq!(Opcode::WgBcast.unit(), Unit::Ctrl);
        assert_eq!(Opcode::SgVote(VoteMode::Any).unit(), Unit::Alu);
        assert_eq!(Opcode::ChanCount.unit(), Unit::Ldst);
        assert!(Opcode::GridSync.is_barrier());
        assert_eq!(Opcode::AtomNoret(Space::Global, AtomOp::Add).mnemonic(), "atom.noret");
    }
}
