// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The binary form `.xbin`: [`encode`] an IR module to its canonical file
//! and [`decode`] a file back (DESIGN.md section 7; spec chapter 8).
//!
//! An instruction is one 128-bit word of fixed fields (spec section 8.2):
//! major opcode, a sub-opcode laid out per opcode, type, rounding, guard,
//! vector width, memory flags, five operand slots of a 3-bit kind and an
//! 8-bit field, and one 32-bit literal. A file is a container (section
//! 8.8): a PNG-style signature, versions, a CRC-32, a section table and the
//! sections `STRS`, `KERN`, `CODE` and the optional `LITS`, `PRMS`, `XOPS`,
//! `SYMS`, `LINE`, `HINT`.
//!
//! **Guarantees.** For every module container 1.0 can hold,
//! `decode(encode(m)) == m` (spec R8.1; labels, source lines and hints
//! included). The `.uni` assertions of
//! [`crate::ir::Kernel::uniform_assertions`] are linter input: no section
//! carries them and kernel equality ignores them (R8.2a). Every instruction has
//! one encoding and the decoder rejects every other bit pattern (R8.2), so
//! `encode(decode(b)) == b` for every canonical file. A decoded module
//! passes the same validator as text, with the same diagnostic codes
//! (R8.3): stage A rejects malformed bits with E810-E816, stage B is the
//! IR validator of spec section 6.6.
//!
//! **Single source of truth.** Opcodes, SUB layouts, MEM classes, vector
//! count sources, operand signatures and every code value come from the
//! instruction tables (`src/tables/encoding.rs`, `src/tables/field_codes.rs`);
//! the decode table is built from them in a const, at compile time.
//!
//! **Cost.** Encoding and decoding are linear in the file. Decoding a word
//! is O(1) and allocates nothing; a hostile file cannot make the decoder
//! panic, loop or allocate more than O(`file_size`) (R8.37).
//!
//! | Module | Contents | Spec |
//! |---|---|---|
//! | `word` | the instruction word and its field positions | 8.2 |
//! | `decode_table` | `DECODE`, generated from the tables; the SUB codec | 8.3, 8.9.2 |
//! | `instr` | instruction to word and back; literal placement; stage A | 8.4-8.6, 8.9.2 |
//! | `container` | header, section table, section kinds | 8.8.1-8.8.4 |
//! | `kernel_table` | kernel entries and strings | 8.8.4, 8.8.5 |
//! | `side_tables` | labels, source lines, hints | 8.8.5, 8.8.6 |
//! | `encoder`, `decoder` | the two directions; the validation order | 8.8.7, 8.9 |
//! | `crc32` | the CRC-32 of PNG | 8.8.2 |
//! | `fault` | typed stage-A faults; diagnostic locations | 8.7 |
//! | `limits` | sizes and limits | 8.8.9 |
//!
//! # Example
//!
//! ```
//! use openximx::{assemble, decode, encode, to_text, AsmOptions, DecodeOptions, SourceFile};
//!
//! let src = SourceFile::new("k.ximx", ".ximx 0.1\n.kernel k\n    add.s32 r3, r1, 7\n    exit\n");
//! let module = assemble(&src, &AsmOptions::default())?.module;
//! let bytes = encode(&module)?;
//! assert_eq!(&bytes[..8], b"\x89XBIN\r\n\x1a");
//! let back = decode(&bytes, DecodeOptions::new().check_canonical(true))?;
//! assert_eq!(to_text(&back), to_text(&module));
//! # Ok::<(), openximx::Error>(())
//! ```

pub(crate) mod container;
mod crc32;
mod decode_table;
mod decoder;
mod encoder;
mod fault;
mod instr;
pub(crate) mod kernel_table;
pub(crate) mod limits;
mod side_tables;
mod word;

use crate::error::Result;
use crate::ir::{Module, Version};

/// The `.xbin` container version this crate writes and reads (spec section
/// 8.11): `container_major.container_minor` of the file header.
pub const FORMAT_VERSION: Version = container::CONTAINER_VERSION;

/// The file-size limit [`DecodeOptions::new`] sets: 1 GiB. It admits a
/// kernel at the architectural limit of 2^24 instructions (256 MiB of
/// words) with room to spare, and bounds what a decoder reads by default
/// (spec R8.35 lets an implementation set a lower limit; simpipe uses
/// 256 MiB). Beyond the input, decoding holds the decoded module (an IR
/// instruction is larger than its 16-byte word) and one line number per
/// instruction.
pub const DEFAULT_MAX_FILE_SIZE: u64 = 1 << 30;

/// How [`decode`] checks a file beyond the rules every decoder applies.
///
/// ```
/// use openximx::DecodeOptions;
///
/// let strict = DecodeOptions::new().check_canonical(true).max_file_size(Some(256 << 20));
/// assert!(strict.canonical_check());
/// assert_eq!(strict.max_file_size_limit(), Some(256 << 20));
/// assert_eq!(DecodeOptions::new().max_file_size_limit(), Some(openximx::DEFAULT_MAX_FILE_SIZE));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeOptions {
    check_canonical: bool,
    max_file_size: Option<u64>,
}

impl Default for DecodeOptions {
    fn default() -> DecodeOptions {
        DecodeOptions::new()
    }
}

impl DecodeOptions {
    /// The defaults: any valid file is accepted, canonical or not (spec
    /// R8.33), up to [`DEFAULT_MAX_FILE_SIZE`] bytes.
    #[must_use]
    pub const fn new() -> DecodeOptions {
        DecodeOptions { check_canonical: false, max_file_size: Some(DEFAULT_MAX_FILE_SIZE) }
    }

    /// With `on`, a file must also be canonical (spec R8.32), as
    /// `--check-canonical` asks: byte for byte what [`encode`] writes for
    /// the module it denotes. A valid file that is not is E816.
    #[must_use]
    pub const fn check_canonical(self, on: bool) -> DecodeOptions {
        DecodeOptions { check_canonical: on, ..self }
    }

    /// The implementation's file-size limit (spec R8.35, R8.36 step 1): a
    /// longer file is E804. The default is [`DEFAULT_MAX_FILE_SIZE`];
    /// simpipe uses 256 MiB; `None` sets no limit beyond the input's.
    #[must_use]
    pub const fn max_file_size(self, limit: Option<u64>) -> DecodeOptions {
        DecodeOptions { max_file_size: limit, ..self }
    }

    /// True if [`DecodeOptions::check_canonical`] is on.
    #[must_use]
    pub const fn canonical_check(&self) -> bool {
        self.check_canonical
    }

    /// The file-size limit, if any.
    #[must_use]
    pub const fn max_file_size_limit(&self) -> Option<u64> {
        self.max_file_size
    }
}

/// Encodes `module` as its canonical `.xbin` file (spec R8.21, R8.32).
///
/// # Errors
///
/// E817 if container 1.0 cannot hold the module (spec R8.34, R8.38): it has
/// programs, roles or channels (`.program`, `chan.*`, `%role`, `%rlid`,
/// `%rsize`), or a kernel needs more than 255 distinct pool literals. Every
/// other module encodes.
///
/// # Example
///
/// ```
/// use openximx::{assemble, encode, AsmOptions, SourceFile};
///
/// let src = SourceFile::new("k.ximx", ".ximx 0.1\n.kernel k\n    exit\n");
/// let bytes = encode(&assemble(&src, &AsmOptions::default())?.module)?;
/// assert_eq!(bytes.len() % 8, 0);
/// # Ok::<(), openximx::Error>(())
/// ```
pub fn encode(module: &Module) -> Result<Vec<u8>> {
    encoder::encode_module(module)
}

/// Decodes a `.xbin` file (spec section 8.9).
///
/// The checks run in the order of spec R8.36 and stop at the first failure:
/// the header, CRC and section table (E801-E807), the kernel table and
/// strings (E808, E809), every instruction word (E810-E813, E816), each
/// kernel's references and side tables (E814-E816, E808), then each
/// kernel's IR validation, which reports the text front end's codes
/// (E2xx-E5xx).
///
/// # Errors
///
/// The diagnostics of the first failure; their messages name the byte
/// offset, kernel or instruction at fault.
///
/// # Example
///
/// ```
/// use openximx::diag::codes;
/// use openximx::{decode, DecodeOptions};
///
/// let err = decode(b".ximx 0.1\n.kernel k\n    exit\n.....................................................", DecodeOptions::new());
/// assert_eq!(err.map_err(|e| e.first().code()).err(), Some(codes::E801));
/// ```
pub fn decode(bytes: &[u8], options: DecodeOptions) -> Result<Module> {
    decoder::decode_module(bytes, options)
}
