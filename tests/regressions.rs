// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Regression tests for the front-end bugs found in
//! simpipe's earlier OpenXIMX assembler, one test per bug, each
//! checking the diagnostic code and the line.

use openximx::diag::Code;
use openximx::ir::{Operand, Ty};
use openximx::{assemble, to_text, AsmOptions, SourceFile};

fn asm(src: &str) -> Result<openximx::ir::Module, (Code, u32, String)> {
    assemble(&SourceFile::new("t.ximx", src), &AsmOptions::default())
        .map(|a| a.module)
        .map_err(|e| (e.first().code(), e.first().line().unwrap_or(0), e.first().message().to_string()))
}

fn code(src: &str) -> Option<String> {
    asm(src).err().map(|(c, _, _)| c.to_string())
}

/// The immediate of the first instruction's first source.
fn imm(src: &str) -> Result<u32, String> {
    let m = asm(src).map_err(|(c, _, msg)| format!("{c}: {msg}"))?;
    match m.kernels()[0].instrs()[0].src(0) {
        Some(Operand::Imm(v)) => Ok(v),
        other => Err(format!("not an immediate: {other:?}")),
    }
}

/// `.kernel` must be followed by whitespace and one valid name.
#[test]
fn b3_kernel_directive_needs_a_separate_valid_name() {
    assert_eq!(code(".kernelfoo\n    exit\n").as_deref(), Some("E101"));
    assert_eq!(code(".kernel_v2 x\n    exit\n").as_deref(), Some("E101"));
    assert_eq!(code(".kernel a b\n    exit\n").as_deref(), Some("E105"));
    assert_eq!(code(".kernel 9a\n    exit\n").as_deref(), Some("E105"));
    assert_eq!(code(".kernel\n    exit\n").as_deref(), Some("E105"));
    assert!(asm(".kernel\tk_2\n    exit\n").is_ok());
}

/// One version header per file, and multi-kernel files round-trip.
#[test]
fn b4_one_version_header_and_multi_kernel_round_trip() {
    let two = ".ximx 0.1\n.kernel a\n    exit\n.kernel b\n    nop\n";
    let m = asm(two).unwrap();
    let text = to_text(&m);
    assert_eq!(text.matches(".ximx").count(), 1);
    let back = asm(&text).unwrap();
    assert!(m.eq_except_lines(&back));
    assert_eq!(back.kernels().len(), 2);
    assert_eq!(
        asm(".ximx 0.1\n.ximx 0.1\n.kernel a\n    exit\n").err().map(|e| (e.0.to_string(), e.1)),
        Some(("E102".into(), 2))
    );
    assert_eq!(code(".kernel a\n    exit\n.ximx 0.1\n").as_deref(), Some("E102"));
    // A newer version, minor included, is refused (spec R16.2).
    assert_eq!(code(".ximx 1.1\n.kernel a\n    exit\n").as_deref(), Some("E601"));
}

/// The integer literal grammar.
#[test]
fn b6_integer_literal_grammar() {
    for bad in ["--5", "0x-5", "0x+5", "0b-1", "_1_", "+-5", "1__0", "0x_1"] {
        let src = format!(".kernel k\n    mov.u32 r0, {bad}\n");
        assert_eq!(code(&src).as_deref(), Some("E204"), "{bad}");
    }
    let k = |lit: &str| imm(&format!(".kernel k\n    mov.u32 r0, {lit}\n"));
    assert_eq!(k("-0x5"), Ok(0xffff_fffb));
    assert_eq!(k("1_000"), Ok(1000));
    assert_eq!(k("0b1010"), Ok(10));
    assert_eq!(k("4294967295"), Ok(u32::MAX));
    assert!(k("4294967296").is_err());
}

/// A predicate is `p` and one digit 0-7, in guards and operands.
#[test]
fn b7_predicates_have_one_digit() {
    assert_eq!(code(".kernel k\n    @p+1 bra L\nL:  exit\n").as_deref(), Some("E202"));
    assert_eq!(code(".kernel k\n    @p01 bra L\nL:  exit\n").as_deref(), Some("E202"));
    assert_eq!(code(".kernel k\n    @!p+7 bra L\nL:  exit\n").as_deref(), Some("E202"));
    assert_eq!(code(".kernel k\n    sel.u32 r0, r1, r2, p01\n").as_deref(), Some("E202"));
    assert!(asm(".kernel k\n    @!p7 bra L\nL:  exit\n").is_ok());
}

/// `inf`, `infinity` and `nan` in any case.
#[test]
fn b8_float_specials_in_any_case() {
    let f = |lit: &str| imm(&format!(".kernel k\n    mov.f32 r0, {lit}\n"));
    for lit in ["inf", "INF", "Inf", "Infinity", "INFINITY"] {
        assert_eq!(f(lit), Ok(0x7f80_0000), "{lit}");
    }
    assert_eq!(f("-INF"), Ok(0xff80_0000));
    for lit in ["nan", "NAN", "NaN"] {
        assert!(f(lit).is_ok_and(|b| f32::from_bits(b).is_nan()), "{lit}");
    }
    assert_eq!(code(".kernel k\n    mov.f32 r0, 1e40\n").as_deref(), Some("E204"));
}

/// A `p` operand that is not `p0`-`p7` is a bad predicate (E202), as
/// in a guard, not a bad immediate.
#[test]
fn b9_p9_is_a_bad_predicate() {
    assert_eq!(code(".kernel k\n    mov r0, p9\n").as_deref(), Some("E202"));
    assert_eq!(code(".kernel k\n    @p8 bra L\nL: exit\n").as_deref(), Some("E202"));
    assert_eq!(code(".kernel k\n    cmp.eq.u32 p9, r0, 0\n").as_deref(), Some("E202"));
}

/// One argument per directive; `.local`, `.reg`, `.model` and
/// `.progress` at most once per kernel.
#[test]
fn b10_directive_arguments_and_repeats() {
    assert_eq!(
        asm(".kernel k\n    .local 64 junk\n    exit\n").err().map(|e| (e.0.to_string(), e.1)),
        Some(("E105".into(), 2))
    );
    assert_eq!(code(".kernel k\n    .local 64 128\n    exit\n").as_deref(), Some("E105"));
    assert_eq!(code(".kernel k\n    .local 64\n    .local 128\n    exit\n").as_deref(), Some("E105"));
    assert_eq!(code(".kernel k\n    .reg 8 junk\n    exit\n").as_deref(), Some("E105"));
    assert_eq!(code(".kernel k\n    .reg 8\n    .reg 8\n    exit\n").as_deref(), Some("E105"));
    assert_eq!(code(".kernel k\n    .model its\n    .model mimd\n    exit\n").as_deref(), Some("E105"));
    assert_eq!(code(".kernel k\n    .progress sg\n    .progress sg\n    exit\n").as_deref(), Some("E105"));
    let m = asm(".kernel k\n    .local 64\n    exit\n").unwrap();
    assert_eq!(m.kernels()[0].meta().local_bytes, 64);
}

/// W1: a negation `!` precedes a predicate operand.
#[test]
fn w1_negation_precedes_the_predicate() {
    let m = asm(".kernel k\n    sel.u32 r0, r1, r2, !p3\n").unwrap();
    let neg = matches!(m.kernels()[0].instrs()[0].src(2), Some(Operand::Pred { negated: true, .. }));
    assert!(neg);
    assert_eq!(code(".kernel k\n    sel.u32 r0, r1, r2, p3!\n").as_deref(), Some("E202"));
}

/// The architectural limits are enforced by the text front end.
#[test]
fn m3_architectural_limits() {
    assert_eq!(code(".kernel k\n    mov r255, 1\n").as_deref(), Some("E201"));
    assert_eq!(code(".kernel k\n    .reg 256\n    exit\n").as_deref(), Some("E105"));
    assert_eq!(code(".kernel k\n    .reg 0\n    exit\n").as_deref(), Some("E105"));
    assert_eq!(
        asm(".kernel k\n    .reg 2\n    mov r4, 1\n").err().map(|e| (e.0.to_string(), e.1)),
        Some(("E501".into(), 2))
    );
    let kernel = |n: usize| (0..n).fold(String::from(".kernel k\n"), |s, i| s + &format!("    xop.u{i} r0, r1\n"));
    assert_eq!(code(&kernel(129)).as_deref(), Some("E503"));
    assert!(asm(&kernel(128)).is_ok());
}

/// Narrow immediates fit their type (spec R5.10, rule V-21).
#[test]
fn narrow_immediates_fit_their_type() {
    assert_eq!(code(".kernel k\n    st.global.u8 [r0], 256\n").as_deref(), Some("E204"));
    assert_eq!(code(".kernel k\n    st.global.s16 [r0], 40000\n").as_deref(), Some("E204"));
    assert_eq!(code(".kernel k\n    st.global.f16 [r0], 0x10000\n").as_deref(), Some("E204"));
    let m = asm(".kernel k\n    st.global.s8 [r0], -1\n").unwrap();
    assert_eq!(m.kernels()[0].instrs()[0].src(1), Some(Operand::Imm(u32::MAX)));
    assert_eq!(m.kernels()[0].instrs()[0].ty(), Ty::S8);
}

/// `Module::push_kernel` found duplicate names by a linear search, O(n^2)
/// over a file (about 3 s for 65,535 kernels). It now uses a name index:
/// the last of 65,535 kernels can still be a duplicate of the first, and
/// lookups by name find every kernel.
#[test]
fn kernel_names_are_indexed() {
    use std::fmt::Write as _;
    let mut src = String::new();
    for i in 0..65_534 {
        let _ = write!(src, ".kernel k{i}\n    exit\n");
    }
    let m = asm(&src).expect("65,534 kernels assemble");
    assert!(["k0", "k30000", "k65533"].iter().all(|n| m.kernel(n).is_some_and(|k| k.name() == *n)));
    assert!(m.kernel("k65534").is_none());
    src.push_str(".kernel k0\n    exit\n");
    let (c, line, msg) = asm(&src).expect_err("a duplicate name");
    assert_eq!(
        (c.to_string(), line, msg.as_str()),
        ("E105".to_string(), 2 * 65_534 + 1, "kernel `k0` is defined twice")
    );
}

/// A label may start with `.` (spec R7.3 item 4 and the `label` rule of
/// section 7.3), as compiler-written local labels such as `.L1` do. The
/// front end read every line that starts with `.` as a directive, so
/// `.L1:` was E101, and the canonical text of a module holding such a
/// label (built in code, or decoded from a binary, whose `SYMS` names may
/// be any label) did not assemble again. Directive names are never
/// followed by a colon, so the lines are told apart.
#[test]
fn labels_may_start_with_a_dot() {
    use openximx::{decode, encode, DecodeOptions};
    let src = ".kernel k\n    @p0 bra .L1\n    nop\n.L1: .L2:\n    exit\n.L$end:\n";
    let m = asm(src).expect("`.L1:` is a label");
    let k = &m.kernels()[0];
    let names: Vec<&str> = k.labels().iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, [".L1", ".L2", ".L$end"]);
    assert_eq!(k.instrs()[0].target().map(openximx::ids::Pc::index), Some(2));
    // Text -> IR -> binary -> IR -> text -> IR keeps the labels.
    let back = decode(&encode(&m).unwrap(), DecodeOptions::new()).unwrap();
    let again = asm(&to_text(&back)).expect("the canonical text assembles");
    assert!(again.eq_except_lines(&m));
    // Directives are still directives, and a directive after a label is
    // still refused.
    assert_eq!(code(".kernel k\n    exit\n.reg 4\n"), None);
    assert_eq!(code(".kernel k\n    exit\n.bogus\n").as_deref(), Some("E101"));
    assert_eq!(code(".kernel k\n.L1: .reg 4\n    exit\n").as_deref(), Some("E102"));
    // An instruction after a `.`-label gets the instruction's W106 check.
    let a = assemble(&SourceFile::new("t.ximx", ".kernel k\n.L1: add r1, r1, 0x10#20\n"), &AsmOptions::default());
    assert!(a.unwrap().warnings.iter().any(|w| w.code().to_string() == "W106"));
}

/// A binary whose every instruction breaks a V-rule made stage B build one
/// diagnostic per instruction: a 64 MiB file (2^22 `add.b64`) took 4.3 s
/// and about 1 GB more than a valid one, against 0.7 s to decode it valid
/// (spec R8.37). The validator now reports at most 100 instruction
/// violations, the first by pc.
#[test]
fn stage_b_reports_a_bounded_number_of_violations() {
    use openximx::ids::RegId;
    use openximx::ir::{Instr, Kernel, Module, Opcode, Operand, Slot};
    use openximx::{decode, encode, DecodeOptions, ISA_VERSION};
    let count = 1 << 16;
    let r = Operand::Reg(RegId::new(1).unwrap());
    let add = Instr::build(Opcode::Add).operand(Slot::D, r).operand(Slot::S0, r).operand(Slot::S1, r).finish().unwrap();
    let mut kb = Kernel::build("k");
    for _ in 0..count {
        kb.push(add, 0);
    }
    kb.push(Instr::build(Opcode::Exit).finish().unwrap(), 0);
    let mut m = Module::new(ISA_VERSION);
    m.push_kernel(kb.finish().unwrap()).unwrap();
    let mut file = encode(&m).unwrap();
    // The CODE entry of the section table at offset 64 (spec 8.8.3).
    let entry = (64..64 + 3 * 24).step_by(24).find(|&e| &file[e..e + 4] == b"CODE").unwrap();
    let code = usize::try_from(u64::from_le_bytes(file[entry + 8..entry + 16].try_into().unwrap())).unwrap();
    for i in 0..count {
        file[code + 16 * i + 2] = 12; // TY = b64, which `add` refuses (V-1, E301)
    }
    let crc = {
        let mut c = 0xFFFF_FFFFu32;
        for (i, &b) in file.iter().enumerate() {
            c ^= u32::from(if (20..24).contains(&i) { 0 } else { b });
            for _ in 0..8 {
                c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    };
    file[20..24].copy_from_slice(&crc.to_le_bytes());
    let err = decode(&file, DecodeOptions::new()).unwrap_err();
    assert_eq!(err.diags().len(), 100, "{}", err.first());
    assert!(err.diags().iter().all(|d| d.code().to_string() == "E301"));
    assert!(err.first().message().contains("pc 0"), "{}", err.first());
}
