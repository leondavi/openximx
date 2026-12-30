// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! OXIR, the OpenXIMX intermediate representation (DESIGN.md sections 3.2
//! and 3.3; spec chapters 3 and 6).
//!
//! A [`Module`] holds the kernels of one file (and the program blocks);
//! a [`Kernel`] holds its instructions, labels, placement hints, source
//! lines and declarations ([`KernelMeta`]); an [`Instr`] is the tuple of
//! fields of spec R6.1. Both forms of a module produce this IR: `.ximx`
//! text through [`crate::assemble`], `.xbin` bytes through the decoder
//! ([`crate::decode`]). The canonical emitter ([`crate::to_text`]), the encoder
//! and simpipe's lowering consume it.
//!
//! **Validity by construction.** Kernels and instructions have private
//! fields and are made only by builders ([`Kernel::build`],
//! [`Instr::build`]) whose `finish` runs the validator of spec section 6.6
//! (`validate.rs`, spec section 6.6). So every IR value is valid, and a violation has the same
//! diagnostic code whichever front end found it (spec chapter 8,
//! R8.3).
//!
//! | Module | Contents |
//! |---|---|
//! | [`types`] | `Ty`, `Rnd`, `Cmp`, `AtomOp`, `RedOp`, `Space`, `Scope`, `MemOrder`, ... |
//! | [`opcode`] | `Opcode` with its sub-fields, `InstrClass`, `Unit` |
//! | [`operand`] | `Operand`, `MemRef`, `VecRef`, `Sreg` |
//! | [`instr`] | `Instr` and its builder |
//! | [`kernel`] | `Kernel`, `Label` and the kernel builder |
//! | [`hint`] | placement hints |
//! | `validate` | the validity rules V-1 to V-21 (crate-private; the builders run it) |

pub mod hint;
pub mod instr;
pub mod kernel;
pub mod opcode;
pub mod operand;
pub mod types;
pub(crate) mod validate;

pub use self::hint::{Hint, HintKey, Region};
pub use self::instr::{Guard, Instr, InstrBuilder, Slot};
pub use self::kernel::{Directive, Kernel, KernelBuilder, Label, Site, Violation};
pub use self::opcode::{InstrClass, Opcode, Unit, XopUnit};
pub use self::operand::{Dim, MemRef, Operand, Sreg, VecRef};
pub use self::types::{
    AtomOp, BarrierFence, Cache, Cmp, CvtClass, HalfFormat, MemOrder, MulPart, RedOp, Rnd, ScanKind, Scope, ShflMode,
    Space, Tile, Ty, TySet, VecWidth, VoteMode,
};

use crate::diag::{codes, Diagnostic};
use std::collections::HashMap;
use std::fmt;
use std::num::NonZeroU8;

/// An ISA or container version `MAJOR.MINOR` (spec chapter 16).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    /// The major version: a new one may change the meaning of a module.
    pub major: u8,
    /// The minor version: under a major version of 1 or more it only adds;
    /// under 0 it may change meanings too.
    pub minor: u8,
}

impl Version {
    /// Whether an implementation of ISA version `self` reads a module of
    /// ISA version `module` (spec R16.2, R16.2a): the same major version and
    /// no newer minor version, and under major version 0 the same version.
    ///
    /// ```
    /// use openximx::ir::Version;
    ///
    /// let v = |major, minor| Version { major, minor };
    /// assert!(v(1, 2).reads(v(1, 0)) && !v(1, 2).reads(v(1, 3)));
    /// assert!(v(0, 2).reads(v(0, 2)) && !v(0, 2).reads(v(0, 1)));
    /// ```
    #[must_use]
    pub const fn reads(self, module: Version) -> bool {
        self.major == module.major
            && if self.major == 0 { self.minor == module.minor } else { self.minor >= module.minor }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// An execution model a kernel declares it is written for (`.model`;
/// spec chapter 3, R3.8). The declaration order is the bit order of the
/// binary form's `models` field (spec section 8.8.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum Model {
    /// The SIMT column (a reconvergence stack).
    Simt,
    /// The ITS column (one PC per lane).
    Its,
    /// The MIMD column (one scalar context per thread).
    Mimd,
    /// The DualFlow hybrid.
    Dualflow,
    /// The SIMD configuration.
    Simd,
    /// The SISD configuration.
    Sisd,
}

impl Model {
    /// Every model, in bit order.
    pub const ALL: [Model; 6] = [Model::Simt, Model::Its, Model::Mimd, Model::Dualflow, Model::Simd, Model::Sisd];

    /// The name `.model` uses.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Model::Simt => "simt",
            Model::Its => "its",
            Model::Mimd => "mimd",
            Model::Dualflow => "dualflow",
            Model::Simd => "simd",
            Model::Sisd => "sisd",
        }
    }

    /// The model named `s`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Model> {
        Model::ALL.into_iter().find(|m| m.name() == s)
    }
}

/// The set of models a kernel declares; empty means any model (no
/// `.model`, or `.model any`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct ModelSet(u8);

impl ModelSet {
    /// Any model: no declaration.
    pub const ANY: ModelSet = ModelSet(0);

    /// The set with `model` added.
    #[must_use]
    pub const fn with(self, model: Model) -> ModelSet {
        ModelSet(self.0 | 1 << model as u8)
    }

    /// True if the set holds `model`.
    #[must_use]
    pub const fn contains(self, model: Model) -> bool {
        self.0 & (1 << model as u8) != 0
    }

    /// True for no declaration (any model).
    #[must_use]
    pub const fn is_any(self) -> bool {
        self.0 == 0
    }

    /// The models of the set, in bit order.
    pub fn iter(self) -> impl Iterator<Item = Model> {
        Model::ALL.into_iter().filter(move |&m| self.contains(m))
    }

    /// The set of the binary form's `models` field (spec section 8.8.5):
    /// bit `i` is model `Model::ALL[i]`; bits 6 and 7 name no model and are
    /// dropped (the decoder refuses them first, E808).
    #[must_use]
    pub(crate) const fn from_bits(bits: u8) -> ModelSet {
        ModelSet(bits & 0b11_1111)
    }

    /// The set as the binary form's `models` field (spec section 8.8.5).
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }
}

/// The forward-progress declaration of a kernel (spec chapter 3, R3.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum Progress {
    /// No declaration.
    #[default]
    Default,
    /// `.progress sg`: the kernel needs independent forward progress
    /// between the threads of one SG.
    Sg,
}

/// What a kernel parameter holds (`.params`; spec section 3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ParamKind {
    /// A buffer's 32-bit device address.
    Buffer,
    /// A 32-bit value of undeclared type.
    Scalar,
    /// An integer.
    Int,
    /// A 32-bit float.
    Float,
}

impl ParamKind {
    /// Every kind, in the binary form's code order (spec section 8.8.4).
    pub const ALL: [ParamKind; 4] = [ParamKind::Buffer, ParamKind::Scalar, ParamKind::Int, ParamKind::Float];

    /// The name `.params` uses.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            ParamKind::Buffer => "buffer",
            ParamKind::Scalar => "scalar",
            ParamKind::Int => "int",
            ParamKind::Float => "float",
        }
    }

    /// The kind named `s`.
    #[must_use]
    pub fn parse(s: &str) -> Option<ParamKind> {
        ParamKind::ALL.into_iter().find(|k| k.name() == s)
    }
}

/// The declarations of a kernel (its directives, spec section 3.3).
///
/// Plain data with public fields: every value is a valid declaration
/// (`.reg` is 1-255 by its type), and the rules that relate a declaration
/// to the instructions (V-9, V-18) are checked by [`KernelBuilder::finish`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct KernelMeta {
    /// `.reg N`, 1-255: the registers each thread reserves.
    pub regs: Option<NonZeroU8>,
    /// `.local N`: local memory per WG, in bytes.
    pub local_bytes: u32,
    /// `.params KIND, ...`: the parameters' kinds, if declared.
    pub params: Option<Vec<ParamKind>>,
    /// `.model`: the models the kernel is written for.
    pub models: ModelSet,
    /// `.progress`.
    pub progress: Progress,
}

/// A role of a MIMD program. Checked by [`Module::push_program`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Role {
    /// The role's name.
    pub name: String,
    /// The kernel it runs.
    pub kernel: String,
    /// Its number of threads, at least 1.
    pub threads: u32,
}

/// A channel of a MIMD program. Checked by [`Module::push_program`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Channel {
    /// The channel's name.
    pub name: String,
    /// Its depth in words, 1 to [`Channel::MAX_DEPTH`].
    pub depth: u32,
}

impl Channel {
    /// The deepest channel, in 32-bit words.
    pub const MAX_DEPTH: u32 = 65_536;
}

/// A MIMD program block, `.program NAME ... .end` (spec section 3.5).
/// The IR records it so that programs round-trip through text; no
/// OpenXIMX 0.1 implementation runs them, and container 1.0 cannot encode
/// them (spec section 8.8.8).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Program {
    /// The program's name.
    pub name: String,
    /// Its roles, in source order; at least one.
    pub roles: Vec<Role>,
    /// Its channels, in source order.
    pub channels: Vec<Channel>,
    /// `.local N` of the program, if given.
    pub local_bytes: Option<u32>,
}

/// The kernels and programs of one file.
///
/// Kernels are found by name through an index, so adding `n` kernels with
/// [`Module::push_kernel`] costs O(n) expected time in total (the linear
/// duplicate check it replaces took about 3 s for 65,535 kernels), and
/// [`Module::kernel`] is O(1) expected. The index is never iterated, so
/// nothing observable depends on its order.
#[derive(Clone, Debug)]
pub struct Module {
    version: Version,
    kernels: Vec<Kernel>,
    /// The position of each kernel in `kernels`, by name.
    by_name: HashMap<String, usize>,
    programs: Vec<Program>,
}

/// Two modules are equal when their versions, kernels and programs are; the
/// name index is a function of the kernels and takes no part.
impl PartialEq for Module {
    fn eq(&self, other: &Module) -> bool {
        self.version == other.version && self.kernels == other.kernels && self.programs == other.programs
    }
}

impl Eq for Module {}

impl Module {
    /// The most kernels one file may hold (spec section 8.8.9).
    pub const MAX_KERNELS: usize = 65_535;

    /// An empty module of ISA version `version`.
    #[must_use]
    pub fn new(version: Version) -> Module {
        Module { version, kernels: Vec::new(), by_name: HashMap::new(), programs: Vec::new() }
    }

    /// Adds a kernel.
    ///
    /// # Errors
    ///
    /// E105 if a kernel of the same name exists; E507 past
    /// [`Module::MAX_KERNELS`] kernels (rule V-20).
    pub fn push_kernel(&mut self, kernel: Kernel) -> Result<(), Diagnostic> {
        if self.kernels.len() >= Self::MAX_KERNELS {
            return Err(Diagnostic::error(codes::E507, format!("a file holds at most {} kernels", Self::MAX_KERNELS)));
        }
        if self.by_name.contains_key(kernel.name()) {
            return Err(Diagnostic::error(codes::E105, format!("kernel `{}` is defined twice", kernel.name())));
        }
        self.by_name.insert(kernel.name().to_owned(), self.kernels.len());
        self.kernels.push(kernel);
        Ok(())
    }

    /// Adds a program block, after checking it: a valid name, at
    /// least one role, roles and channels with valid, unique names, at least
    /// one thread per role, and channel depths of 1 to
    /// [`Channel::MAX_DEPTH`] words.
    ///
    /// # Errors
    ///
    /// E701 for the first rule broken.
    pub fn push_program(&mut self, program: Program) -> Result<(), Diagnostic> {
        use validate::valid_identifier as name_ok;
        let bad = |msg: String| Err(Diagnostic::error(codes::E701, msg));
        let p = &program;
        if !name_ok(&p.name) {
            return bad(format!("bad program name `{}`", p.name));
        }
        if p.roles.is_empty() {
            return bad(format!("`.program {}` has no `.role`", p.name));
        }
        for (i, r) in p.roles.iter().enumerate() {
            if !name_ok(&r.name) || !name_ok(&r.kernel) || r.threads == 0 {
                return bad(format!(
                    "`.program {}`: role `{}` needs a name, a kernel and threads >= 1",
                    p.name, r.name
                ));
            }
            if p.roles[..i].iter().any(|o| o.name == r.name) {
                return bad(format!("`.program {}` has two roles named `{}`", p.name, r.name));
            }
        }
        for (i, c) in p.channels.iter().enumerate() {
            if !name_ok(&c.name) || !(1..=Channel::MAX_DEPTH).contains(&c.depth) {
                return bad(format!(
                    "`.program {}`: channel `{}` needs a name and a depth of 1 to {}",
                    p.name,
                    c.name,
                    Channel::MAX_DEPTH
                ));
            }
            if p.channels[..i].iter().any(|o| o.name == c.name) {
                return bad(format!("`.program {}` has two channels named `{}`", p.name, c.name));
            }
        }
        self.programs.push(program);
        Ok(())
    }

    /// The ISA version of the source.
    #[must_use]
    pub const fn version(&self) -> Version {
        self.version
    }

    /// The kernels, in source order.
    #[must_use]
    pub fn kernels(&self) -> &[Kernel] {
        &self.kernels
    }

    /// The kernel named `name`.
    #[must_use]
    pub fn kernel(&self, name: &str) -> Option<&Kernel> {
        self.by_name.get(name).map(|&i| &self.kernels[i])
    }

    /// The program blocks, in source order.
    #[must_use]
    pub fn programs(&self) -> &[Program] {
        &self.programs
    }

    /// True if the two modules are equal except for source information
    /// (line numbers and uniformity assertions, [`Kernel::eq_except_lines`]):
    /// the round-trip identity of spec R7.10 (`assemble(to_text(m))` gives
    /// `m` back with the lines of the emitted text).
    #[must_use]
    pub fn eq_except_lines(&self, other: &Module) -> bool {
        self.version == other.version
            && self.programs == other.programs
            && self.kernels.len() == other.kernels.len()
            && self.kernels.iter().zip(&other.kernels).all(|(a, b)| a.eq_except_lines(b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_sets_iterate_in_bit_order() {
        let s = ModelSet::ANY.with(Model::Mimd).with(Model::Simt);
        assert_eq!(s.iter().collect::<Vec<_>>(), [Model::Simt, Model::Mimd]);
        assert_eq!(s.bits(), 0b101);
        assert!(ModelSet::ANY.is_any());
        assert_eq!(Model::parse("dualflow"), Some(Model::Dualflow));
    }

    #[test]
    fn param_kinds() {
        assert_eq!(ParamKind::parse("float"), Some(ParamKind::Float));
        assert_eq!(ParamKind::parse("ptr"), None);
    }
}
