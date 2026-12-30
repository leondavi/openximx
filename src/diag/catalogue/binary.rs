// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Catalogue entries of the codes of the binary form `.xbin` (spec chapter
//! 8): E801-E816, which the decoder reports in the order of spec R8.36 and
//! R8.22, and E817, which the encoder reports for a module that container
//! 1.0 cannot hold (R8.34, R8.38). The decoder and encoder are in
//! [`crate::encoding`]; the codes and their texts are defined here so that appendix C
//! lists them. A binary file is not text, so each example describes the
//! bytes.

use super::{CodeInfo, Example, Stage};
use crate::diag::codes::{
    Code, E801, E802, E803, E804, E805, E806, E807, E808, E809, E810, E811, E812, E813, E814, E815, E816, E817,
};

/// An entry of a decode-time code.
const fn decode(code: Code, explanation: &'static str, help: &'static str, example: &'static str) -> CodeInfo {
    CodeInfo { code, stage: Stage::Decode, explanation, help, example: Some(Example::Described(example)) }
}

/// The entries, in code order.
pub(super) const ENTRIES: &[CodeInfo] = &[
    decode(
        E801,
        "A `.xbin` file starts with the 8-byte signature `89 58 42 49 4E 0D 0A 1A` (`\\x89XBIN\\r\\n\\x1a`, spec \
         section 8.8.2). A file of at least 64 bytes that starts otherwise is not a binary module (a shorter \
         file is E804, which R8.36 checks first); a byte-swapped signature gets a note that big-endian files \
         are not supported (R8.25).",
        "pass a file written by `simpipe ximx asm -o FILE.xbin`, or assemble the `.ximx` text instead",
        "a `.ximx` text file renamed to `kernel.xbin`: its first bytes are `2E 78 69 6D` (`.xim`)",
    ),
    decode(
        E802,
        "The header's `container_major` is a container version this decoder does not read (R8.36 step 2). A \
         newer container minor version is accepted: it only adds sections that older decoders may ignore or \
         reject by their REQUIRED flag.",
        "re-encode the module with this toolchain's encoder",
        "a file whose bytes 8-9 hold `container_major` = 2",
    ),
    decode(
        E803,
        "The header's `isa_major.isa_minor` is a version this decoder does not read (R8.39, R16.2, \
         R16.2a): while the major version is 0, any version but its own. The file is refused up front, as text \
         with such a `.ximx` header is refused with E601, rather than failing on its first new instruction.",
        "use a toolchain of that OpenXIMX version, or re-encode for this one",
        "a file whose bytes 12-13 hold `isa_major` = 0, `isa_minor` = 2, read by an OpenXIMX 0.1 decoder",
    ),
    decode(
        E804,
        "The header's `file_size` differs from the file's length, the file is shorter than its header, or it \
         exceeds the implementation's size limit (simpipe: 256 MiB; R8.35, R8.36 steps 1 and 3). A truncated \
         download or a concatenated file shows up here.",
        "copy the whole file again; split modules larger than the limit",
        "a 4,096-byte file whose header says `file_size` = 8,192",
    ),
    decode(
        E805,
        "The CRC-32 of the file (computed with the `crc32` field set to 0; the CRC of PNG, spec section 8.8.2) \
         does not match the header. It is checked before any structure is read, so a corrupted section table is \
         reported as corruption (R8.36 step 4).",
        "copy the file again from its source; it was changed after it was written",
        "a file with one byte of its code section flipped",
    ),
    decode(
        E806,
        "The header or the section table is malformed: a non-zero reserved byte or flag, a section-table entry \
         outside the file, misaligned, overlapping another section or the header, a size that is not a multiple of \
         the entry size, more than 64 sections, a missing `STRS`, `KERN` or `CODE` section, or a known section \
         with the wrong REQUIRED flag (R8.26-R8.28, R8.36 steps 5 and 6).",
        "re-encode the module; a conforming encoder writes the canonical layout of section 8.8.7",
        "a file whose `CODE` section starts at an offset that is not a multiple of 16",
    ),
    decode(
        E807,
        "The file has a section kind this decoder does not know, with its REQUIRED flag set (R8.27): it needs a \
         feature the decoder lacks, such as the `PROG` section held for programs. An unknown section without the \
         flag is ignored.",
        "use a decoder that supports the section, or re-encode without the feature",
        "a section-table entry of kind `PROG` with flags = 1 (REQUIRED)",
    ),
    decode(
        E808,
        "A kernel-table entry or a kernel's content breaks the container rules: a range outside its section, a \
         non-zero first index for an empty range, an empty or duplicate kernel name, a reserved field or bit, more \
         than 255 pool literals, 128 extension units, 2^24 instructions or 65,535 kernels, a bad parameter kind, \
         symbols or line entries out of order, or a `region` hint whose pc is not a `bra` (R8.29-R8.31). Two \
         bounds keep decoding O(file size) (R8.37): the kernels' ranges into `CODE`, `PRMS`, `SYMS`, `LINE` \
         and `HINT` hold at most as many entries as the section, and the names copied out of `STRS` total at \
         most 16 bytes per byte of file.",
        "re-encode the module from its text",
        "a kernel entry with `lit_count` = 0 and `lit_first` = 3",
    ),
    decode(
        E809,
        "A string offset points outside `STRS`, the string has no terminating NUL inside the section, or its \
         bytes are not valid UTF-8 (R8.36 step 7).",
        "re-encode the module; names are written NUL-terminated and UTF-8",
        "a kernel name offset equal to the size of the `STRS` section",
    ),
    decode(
        E810,
        "An instruction word's major opcode (OPC, bits [7:0] of word 0) is 0x00, a reserved value, or one held for \
         a later version, such as 0x4B-0x4F (`mbar.*`) or 0x60-0x64 (`chan.*`, not encodable in container 1.0) \
         (R8.6). This makes the all-zero word illegal.",
        "check that the code section was not overwritten; re-encode the module",
        "the 16 bytes `00 00 00 00  00 00 00 00  00 00 00 00  00 00 00 00` as an instruction",
    ),
    decode(
        E811,
        "A reserved bit of an instruction word is set: R0 (word 0, bits [31:30]) or R1 (word 1, bit 31) (R8.22). \
         This makes the all-ones word illegal; R0 is checked before the extension index of an `xop` opcode.",
        "re-encode the module; a later version may give these bits a meaning",
        "the 16 bytes `FF FF FF FF  FF FF FF FF  FF FF FF FF  FF FF FF FF` as an instruction",
    ),
    decode(
        E812,
        "A field the instruction uses holds a reserved code: TY 13-15, RND 5-7 on `cvt`, VN 3, a reserved SUB code \
         (SPACE 3, REDOP 3-7, VOTE 3, CMP 14-15, an atomic space of `arg`, `bra` UNI = 1), MEM order bits that \
         match no order or MEM bit 6, operand kind 7, register 255 in a register or vector field, predicate bits \
         [7:4], an unassigned special-register code, or a vector count above 64 or past `r254` (R8.22). The field \
         is named in the message.",
        "re-encode the module; a later minor version may assign the code",
        "an `add` word whose TY field (word 0, bits [19:16]) is 13",
    ),
    decode(
        E813,
        "An operand slot holds a kind that the instruction's operand signature does not allow (R8.15), for \
         example a memory operand in a slot of `add`. Chapter 9 lists every instruction's signature with the kind \
         codes.",
        "re-encode the module from its text",
        "an `add` word whose K_S0 field (word 1, bits [13:11]) is 5, a memory operand",
    ),
    decode(
        E814,
        "An instruction refers past one of its kernel's tables: a literal-pool field 0x00-0xFE that is not below \
         the kernel's `lit_count`, or an extension-unit index `OPC - 0x80` that is not below its `xop_count` \
         (R8.22). The decoder checks these references once per kernel (R8.36 step 9).",
        "re-encode the module from its text",
        "a literal operand with field 0x02 in a kernel whose pool holds two entries",
    ),
    decode(
        E815,
        "A branch target `pc + sext32(LIT)`, computed without overflow, lies outside its kernel: below 0 or not \
         below the kernel's instruction count (R8.18).",
        "re-encode the module from its text",
        "a `bra` at pc 0 of a 10-instruction kernel with LIT = 10",
    ),
    decode(
        E816,
        "The word departs from the one canonical encoding of its instruction (R8.21): a non-zero field or bit the \
         instruction does not use (a SUB bit outside its layout, RND or VN on an instruction without them, a MEM \
         field outside its class, GN or GP without a guard, the field of an empty slot, an unused LIT), RLX on an \
         atomic, a literal placed in the pool when it belongs in LIT, or pool entries out of first-use order, \
         unused or repeated. Every instruction has exactly one encoding (R8.2). With `--check-canonical` \
         (`DecodeOptions::check_canonical`), a valid container that is not the canonical one of R8.32 is also \
         E816.",
        "re-encode the module; `encode(decode(b))` gives the canonical bytes",
        "an `add` word with LIT = 1 and no literal operand",
    ),
    CodeInfo {
        code: E817,
        stage: Stage::Encode,
        explanation: "The module is valid but container 1.0 cannot hold it (R8.34, R8.38): it has programs, \
                      roles or channels (`.program`, `.role`, `.channel`, `chan.*`, `%role`, `%rlid`, `%rsize`, \
                      a planned feature whose opcodes and section kinds are only held), or a kernel needs a 256th \
                      distinct pool literal. The message names the construct and the limit.",
        help: "keep the module as `.ximx` text, or split the literals over more instructions",
        example: Some(Example::Described(
            "`simpipe ximx asm -o p.xbin` on a file with a `.program` block that declares a channel",
        )),
    },
];
