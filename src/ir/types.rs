// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Data types and modifier groups of the IR (spec chapter 5 and sections
//! 6.1, 6.4).
//!
//! Each enum is one modifier group or one sub-field of chapter 8's SUB
//! layouts, so an instruction holds exactly one value per group, and
//! invalid combinations are unrepresentable where the type system allows it
//! (for example [`RedOp`] has only the three reductions of the specification, not the
//! eight atomic operations). Every enum has its primary text spelling
//! (`name()`) and a parser of that spelling (`parse()`); older spellings
//! are mapped by the front end (spec section 7.4, table 7.4-A).

/// Declares a modifier enum with its text spellings: `name()` gives the
/// primary spelling, `parse()` reads it back, `ALL` lists the values in
/// declaration order.
macro_rules! spelled {
    (
        $(#[$meta:meta])*
        pub enum $name:ident { $( $(#[$vmeta:meta])* $variant:ident = $text:literal, )* }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[non_exhaustive]
        pub enum $name { $( $(#[$vmeta])* $variant, )* }

        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant),*];

            /// The primary text spelling.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $($name::$variant => $text,)* }
            }

            /// The value spelled `s` (primary spelling only), if any.
            #[must_use]
            pub fn parse(s: &str) -> Option<$name> {
                match s { $($text => Some($name::$variant),)* _ => None }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.name())
            }
        }
    };
}

spelled! {
    /// The type of an instruction (spec section 5.1).
    ///
    /// Registers are 32 bits wide: narrower types use the low bits, the
    /// packed types hold two 16-bit values (element 0 in bits 0-15), and
    /// [`Ty::B64`] (two registers, low word first) exists only for
    /// `sgvote.ballot.b64`.
    pub enum Ty {
        /// Unsigned 32-bit integer.
        U32 = "u32",
        /// Signed (two's complement) 32-bit integer.
        S32 = "s32",
        /// IEEE 754 binary32.
        F32 = "f32",
        /// Untyped 32 bits.
        B32 = "b32",
        /// Unsigned 8-bit integer (memory accesses and `cvt`).
        U8 = "u8",
        /// Signed 8-bit integer.
        S8 = "s8",
        /// Unsigned 16-bit integer.
        U16 = "u16",
        /// Signed 16-bit integer.
        S16 = "s16",
        /// IEEE 754 binary16, in the low half of a register.
        F16 = "f16",
        /// bfloat16, in the low half of a register.
        Bf16 = "bf16",
        /// Two binary16 values packed in one register.
        F16x2 = "f16x2",
        /// Two bfloat16 values packed in one register.
        Bf16x2 = "bf16x2",
        /// Untyped 64 bits in two consecutive registers (`sgvote.ballot`).
        B64 = "b64",
    }
}

/// A 16-bit floating-point format, as used by the 16-bit and packed types.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HalfFormat {
    /// IEEE 754 binary16: 5 exponent and 10 fraction bits.
    F16,
    /// bfloat16: 8 exponent and 7 fraction bits.
    Bf16,
}

impl Ty {
    /// The size of one value in memory, in bytes.
    #[must_use]
    pub const fn bytes(self) -> u32 {
        match self {
            Ty::U8 | Ty::S8 => 1,
            Ty::U16 | Ty::S16 | Ty::F16 | Ty::Bf16 => 2,
            Ty::B64 => 8,
            _ => 4,
        }
    }

    /// True for the signed integer types.
    #[must_use]
    pub const fn is_signed(self) -> bool {
        matches!(self, Ty::S32 | Ty::S16 | Ty::S8)
    }

    /// True for the integer types (`b32` included, `b64` excluded).
    #[must_use]
    pub const fn is_integer(self) -> bool {
        matches!(self, Ty::U32 | Ty::S32 | Ty::B32 | Ty::U8 | Ty::S8 | Ty::U16 | Ty::S16)
    }

    /// The 16-bit float format of a scalar or packed 16-bit float type.
    #[must_use]
    pub const fn half(self) -> Option<HalfFormat> {
        match self {
            Ty::F16 | Ty::F16x2 => Some(HalfFormat::F16),
            Ty::Bf16 | Ty::Bf16x2 => Some(HalfFormat::Bf16),
            _ => None,
        }
    }

    /// True for the packed types `f16x2` and `bf16x2`.
    #[must_use]
    pub const fn is_packed(self) -> bool {
        matches!(self, Ty::F16x2 | Ty::Bf16x2)
    }

    /// True if an immediate of this type is read as a floating-point value:
    /// `f32` and the 16-bit float types.
    #[must_use]
    pub const fn is_float_like(self) -> bool {
        matches!(self, Ty::F32) || self.half().is_some()
    }
}

/// A set of types, such as an instruction's allowed types (spec section
/// 6.6, rule V-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct TySet(u16);

impl TySet {
    /// No type.
    pub const EMPTY: TySet = TySet(0);

    /// The set of the given types.
    #[must_use]
    pub const fn of(tys: &[Ty]) -> TySet {
        let mut bits = 0u16;
        let mut i = 0;
        while i < tys.len() {
            bits |= 1 << tys[i] as u16;
            i += 1;
        }
        TySet(bits)
    }

    /// The union of two sets.
    #[must_use]
    pub const fn union(self, other: TySet) -> TySet {
        TySet(self.0 | other.0)
    }

    /// True if `ty` is in the set.
    #[must_use]
    pub const fn contains(self, ty: Ty) -> bool {
        self.0 & (1 << ty as u16) != 0
    }

    /// True if the set has no type.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The types of the set, in declaration order.
    pub fn iter(self) -> impl Iterator<Item = Ty> {
        Ty::ALL.iter().copied().filter(move |&t| self.contains(t))
    }
}

spelled! {
    /// A rounding direction (spec section 8.4.2). Only `cvt` rounds; whether
    /// it rounds to an integral value or to the destination format follows
    /// from its conversion class (spec chapter 8, R8.10).
    pub enum Rnd {
        /// No rounding: the value is copied, extended or truncated.
        None = "none",
        /// Toward zero.
        Rz = "rz",
        /// To nearest, ties to even.
        Rn = "rn",
        /// Toward minus infinity.
        Rm = "rm",
        /// Toward plus infinity.
        Rp = "rp",
    }
}

spelled! {
    /// The comparison of `cmp` (spec section 6.4). With `f32` the plain
    /// comparisons are ordered except `ne`; the `u` forms are unordered;
    /// `num` and `nan` test for NaN operands. The `u` forms, `num` and
    /// `nan` need `f32` (rule V-16).
    pub enum Cmp {
        /// Equal.
        Eq = "eq",
        /// Not equal.
        Ne = "ne",
        /// Less than.
        Lt = "lt",
        /// Less than or equal.
        Le = "le",
        /// Greater than.
        Gt = "gt",
        /// Greater than or equal.
        Ge = "ge",
        /// Equal or unordered.
        Equ = "equ",
        /// Not equal or unordered.
        Neu = "neu",
        /// Less than or unordered.
        Ltu = "ltu",
        /// Less than or equal, or unordered.
        Leu = "leu",
        /// Greater than or unordered.
        Gtu = "gtu",
        /// Greater than or equal, or unordered.
        Geu = "geu",
        /// Neither operand is NaN.
        Num = "num",
        /// Either operand is NaN.
        Nan = "nan",
    }
}

impl Cmp {
    /// True for the comparisons that exist only for `f32` (rule V-16).
    #[must_use]
    pub const fn float_only(self) -> bool {
        !matches!(self, Cmp::Eq | Cmp::Ne | Cmp::Lt | Cmp::Le | Cmp::Gt | Cmp::Ge)
    }
}

spelled! {
    /// The operation of `atom` and `atom.noret` (spec section 6.4).
    pub enum AtomOp {
        /// Add.
        Add = "add",
        /// Minimum.
        Min = "min",
        /// Maximum.
        Max = "max",
        /// Exchange (`atom` only, rule V-14).
        Exch = "exch",
        /// Compare and swap (`atom` only, rule V-14).
        Cas = "cas",
        /// Bitwise and.
        And = "and",
        /// Bitwise or.
        Or = "or",
        /// Bitwise exclusive or.
        Xor = "xor",
    }
}

spelled! {
    /// The operation of the reductions and scans `sgreduce`, `sgscan`,
    /// `wgreduce` and `wgscan` (spec section 6.4).
    pub enum RedOp {
        /// Sum.
        Add = "add",
        /// Minimum.
        Min = "min",
        /// Maximum.
        Max = "max",
    }
}

spelled! {
    /// Inclusive or exclusive prefix scan (spec section 6.4).
    pub enum ScanKind {
        /// Each lane receives the scan up to and including itself (default).
        Incl = "incl",
        /// Each lane receives the scan of the lanes before it.
        Excl = "excl",
    }
}

spelled! {
    /// A memory space (spec section 4.5).
    pub enum Space {
        /// Device memory.
        Global = "global",
        /// Work-group local memory.
        Local = "local",
        /// The launch's argument space, read by `ld.arg`.
        Arg = "arg",
    }
}

spelled! {
    /// A memory scope (spec section 13.2): `sg` within `wg` within `dev`
    /// within `sys`. The default is `dev`.
    pub enum Scope {
        /// The threads of one SG.
        Sg = "sg",
        /// The threads of one WG.
        Wg = "wg",
        /// Every thread of the device (default).
        Dev = "dev",
        /// The device and the host.
        Sys = "sys",
    }
}

spelled! {
    /// A memory order (spec sections 6.1 and 13.3). `Weak` is the spec's
    /// "none": a plain `ld` or `st`. Defaults (R6.2): weak for `ld` and
    /// `st`, relaxed for `atom` and `atom.noret`, sc for `fence`, weak (and
    /// unused) everywhere else.
    pub enum MemOrder {
        /// A weak (plain) access (spec: order none).
        Weak = "weak",
        /// Strong and unordered.
        Relaxed = "relaxed",
        /// Acquire.
        Acquire = "acquire",
        /// Release.
        Release = "release",
        /// Acquire and release.
        AcqRel = "acq_rel",
        /// Sequentially consistent.
        Sc = "sc",
    }
}

spelled! {
    /// The cache hint of `ld.global` (spec section 8.4.5).
    pub enum Cache {
        /// No hint.
        Default = "default",
        /// Cache at the L2 only (`.cg`); never makes an access strong.
        L2Only = "cg",
    }
}

spelled! {
    /// The number of consecutive registers an `ld` or `st` moves.
    pub enum VecWidth {
        /// One register (scalar).
        X1 = "v1",
        /// Two registers (`.v2`).
        X2 = "v2",
        /// Four registers (`.v4`).
        X4 = "v4",
    }
}

impl VecWidth {
    /// The number of registers.
    #[must_use]
    pub const fn count(self) -> u8 {
        match self {
            VecWidth::X1 => 1,
            VecWidth::X2 => 2,
            VecWidth::X4 => 4,
        }
    }
}

spelled! {
    /// The mode of `sgvote` (spec section 6.4).
    pub enum VoteMode {
        /// True for every participant if any participant's predicate is true.
        Any = "any",
        /// True if every participant's predicate is true.
        All = "all",
        /// The mask of participants whose predicate is true.
        Ballot = "ballot",
    }
}

spelled! {
    /// The mode of `sgshuffle` (spec section 6.4).
    pub enum ShflMode {
        /// From the lane given by the operand.
        Idx = "idx",
        /// From the lane `delta` below.
        Up = "up",
        /// From the lane `delta` above.
        Down = "down",
        /// From the lane whose index is xor-ed with the operand.
        Xor = "xor",
    }
}

spelled! {
    /// The tile shape of `tmac`: M x N x K.
    pub enum Tile {
        /// 8 x 8 x 8.
        M8n8k8 = "m8n8k8",
        /// 16 x 16 x 16.
        M16n16k16 = "m16n16k16",
    }
}

impl Tile {
    /// The dimensions (M, N, K).
    #[must_use]
    pub const fn dims(self) -> (u32, u32, u32) {
        match self {
            Tile::M8n8k8 => (8, 8, 8),
            Tile::M16n16k16 => (16, 16, 16),
        }
    }
}

spelled! {
    /// Which half of the 64-bit product `mul` keeps.
    pub enum MulPart {
        /// The low 32 bits (default; `.lo` is a dropped legacy modifier).
        Lo = "lo",
        /// The high 32 bits (`.hi`).
        Hi = "hi",
    }
}

spelled! {
    /// Whether a barrier is also a memory fence at its scope (spec section
    /// 12.1, rule B-7; chapter 8's BAR layout).
    pub enum BarrierFence {
        /// A plain barrier.
        Plain = "plain",
        /// A barrier that is also a fence at the instruction's scope
        /// (`barrier.wait.dev`).
        Fenced = "fenced",
    }
}

/// The conversion class of a `cvt` (spec section 5.6, R5.9; chapter 8,
/// R8.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CvtClass {
    /// Integer to integer.
    IntToInt,
    /// Integer to `f32`.
    IntToFloat,
    /// `f32` to integer.
    FloatToInt,
    /// `f32` to `f32`.
    FloatToFloat,
    /// `f16` or `bf16` to `f32`.
    Widen,
    /// `f32` to a 16-bit or packed 16-bit float type.
    Narrow,
}

impl CvtClass {
    /// The class of the conversion to `dst` from `src`, or `None` for a
    /// pair no class has (E301).
    #[must_use]
    pub fn of(dst: Ty, src: Ty) -> Option<CvtClass> {
        Some(match (dst, src) {
            (d, s) if d.is_integer() && s.is_integer() => CvtClass::IntToInt,
            (Ty::F32, s) if s.is_integer() => CvtClass::IntToFloat,
            (d, Ty::F32) if d.is_integer() => CvtClass::FloatToInt,
            (Ty::F32, Ty::F32) => CvtClass::FloatToFloat,
            (Ty::F32, Ty::F16 | Ty::Bf16) => CvtClass::Widen,
            (Ty::F16 | Ty::Bf16 | Ty::F16x2 | Ty::Bf16x2, Ty::F32) => CvtClass::Narrow,
            _ => return None,
        })
    }

    /// True if the class allows rounding direction `rnd`.
    #[must_use]
    pub const fn allows(self, rnd: Rnd) -> bool {
        match self {
            CvtClass::IntToInt | CvtClass::Widen => matches!(rnd, Rnd::None),
            CvtClass::IntToFloat => matches!(rnd, Rnd::Rn),
            CvtClass::FloatToInt | CvtClass::Narrow => !matches!(rnd, Rnd::None),
            CvtClass::FloatToFloat => true,
        }
    }

    /// The direction a `cvt` of this class has when its text gives none.
    #[must_use]
    pub const fn default_rnd(self) -> Rnd {
        match self {
            CvtClass::IntToFloat | CvtClass::Narrow => Rnd::Rn,
            CvtClass::FloatToInt => Rnd::Rz,
            _ => Rnd::None,
        }
    }

    /// True if the class rounds to an integral value, so its canonical
    /// spellings are `.rzi .rni .rmi .rpi`.
    #[must_use]
    pub const fn rounds_to_integral(self) -> bool {
        matches!(self, CvtClass::FloatToInt | CvtClass::FloatToFloat)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spellings_round_trip() {
        for &t in Ty::ALL {
            assert_eq!(Ty::parse(t.name()), Some(t));
        }
        for &c in Cmp::ALL {
            assert_eq!(Cmp::parse(c.name()), Some(c));
        }
        assert_eq!(MemOrder::parse("acq_rel"), Some(MemOrder::AcqRel));
        assert_eq!(Ty::parse("u64"), None);
    }

    #[test]
    fn type_sets() {
        let s = TySet::of(&[Ty::U32, Ty::B64]);
        assert!(s.contains(Ty::B64) && s.contains(Ty::U32) && !s.contains(Ty::F32));
        assert_eq!(s.iter().collect::<Vec<_>>(), [Ty::U32, Ty::B64]);
        assert_eq!(Ty::ALL.len(), 13);
    }

    #[test]
    fn type_properties() {
        assert_eq!(Ty::F16x2.half(), Some(HalfFormat::F16));
        assert!(Ty::S8.is_integer() && Ty::S8.is_signed());
        assert!(Ty::Bf16.is_float_like() && !Ty::B32.is_float_like());
        assert!(Cmp::Num.float_only() && !Cmp::Ge.float_only());
    }
}
