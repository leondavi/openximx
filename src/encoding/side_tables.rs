// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! A kernel's side tables in the binary form: labels (`SYMS`), source lines
//! (`LINE`) and placement hints (`HINT`), with the content rules of spec
//! R8.30 and R8.31 (step 9 of R8.36, E808) and their canonical writers.
//!
//! Each reader is linear in its range, plus a sort of the label names for
//! the uniqueness check.

use super::container::u32_at;
use super::fault::Locus;
use super::kernel_table::Strings;
use crate::diag::{codes, short, Diagnostic};
use crate::ids::Pc;
use crate::ir::{Hint, HintKey, Kernel};
use crate::tables::field_codes::{hint_key_code, region_code, region_of};

/// The `HINT` key of a `region` hint (spec section 8.8.6).
const KEY_REGION: u16 = hint_key_code(HintKey::Region);

/// Reads a kernel's labels, `{ u32 name, u32 pc }` each, in source order
/// (spec R8.30): names non-empty and unique, PCs non-decreasing and at most
/// `code_count`.
///
/// # Errors
///
/// E808 for the first entry that breaks a rule.
pub(crate) fn read_labels<'a>(
    raw: &[u8],
    strings: &Strings<'a>,
    code_count: usize,
    at: &Locus<'_>,
) -> Result<Vec<(&'a str, Pc)>, Diagnostic> {
    let mut out = Vec::with_capacity(raw.len() / 8);
    let mut last = 0;
    for (i, e) in raw.chunks_exact(8).enumerate() {
        let (name, pc) = (strings.get(u32_at(e, 0)), u32_at(e, 4));
        if name.is_empty() || pc < last || pc as usize > code_count {
            return Err(at.diag(
                codes::E808,
                format_args!(
                    "label {i} (`{}` at pc {pc}): labels are non-empty, in non-decreasing pc order and at \
                     most `code_count` ({code_count})",
                    short(name)
                ),
            ));
        }
        last = pc;
        out.push((name, Pc(pc)));
    }
    let mut names: Vec<&str> = out.iter().map(|&(n, _)| n).collect();
    names.sort_unstable();
    if let Some(&[name, _]) = names.windows(2).find(|w| w[0] == w[1]) {
        return Err(at.diag(codes::E808, format_args!("label `{}` is defined twice", short(name))));
    }
    Ok(out)
}

/// Reads a kernel's line table, `{ u32 pc, u32 line }` each, into one line
/// per instruction (spec R8.30): the first entry at pc 0, PCs strictly
/// increasing and below `code_count`; each line holds until the next entry.
/// An empty table gives 0 (unknown) for every instruction.
///
/// # Errors
///
/// E808 for the first entry that breaks a rule.
pub(crate) fn read_lines(raw: &[u8], code_count: usize, at: &Locus<'_>) -> Result<Vec<u32>, Diagnostic> {
    let mut lines = Vec::with_capacity(code_count);
    let mut current = 0;
    let mut prev: Option<usize> = None;
    for (i, e) in raw.chunks_exact(8).enumerate() {
        let (pc, line) = (u32_at(e, 0) as usize, u32_at(e, 4));
        let ordered = prev.map_or(pc == 0, |p| pc > p);
        if !ordered || pc >= code_count {
            return Err(at.diag(
                codes::E808,
                format_args!(
                    "line entry {i} (pc {pc}): the first entry has pc 0 and pcs strictly increase below \
                     `code_count` ({code_count})"
                ),
            ));
        }
        lines.resize(pc, current);
        current = line;
        prev = Some(pc);
    }
    lines.resize(code_count, current);
    Ok(lines)
}

/// Reads a kernel's hints, `{ u32 pc, u16 key, u16 value }` each (spec
/// section 8.8.6, R8.31): entries sorted by (pc, key) with at most one per
/// pair; a `region` hint names a `bra` (`is_bra(pc)`); entries with an
/// unknown key or value are dropped.
///
/// # Errors
///
/// E808 for an entry out of order or a `region` hint off a `bra`.
pub(crate) fn read_hints(
    raw: &[u8],
    is_bra: impl Fn(usize) -> bool,
    at: &Locus<'_>,
) -> Result<Vec<(Pc, Hint)>, Diagnostic> {
    let mut out = Vec::with_capacity(raw.len() / 8);
    let mut last: Option<(u32, u16)> = None;
    for (i, e) in raw.chunks_exact(8).enumerate() {
        let pc = u32_at(e, 0);
        let key = u16::from_le_bytes([e[4], e[5]]);
        let value = u16::from_le_bytes([e[6], e[7]]);
        if last.is_some_and(|l| l >= (pc, key)) {
            return Err(at.diag(
                codes::E808,
                format_args!("hint entry {i}: entries are sorted by (pc, key), at most one per pair"),
            ));
        }
        last = Some((pc, key));
        if key != KEY_REGION {
            continue;
        }
        if !is_bra(pc as usize) {
            return Err(
                at.diag(codes::E808, format_args!("hint entry {i}: a `region` hint names pc {pc}, not a `bra`"))
            );
        }
        if let Some(r) = region_of(value) {
            out.push((Pc(pc), Hint::Region(r)));
        }
    }
    Ok(out)
}

/// The canonical `SYMS` entries of a kernel: `(name offset, pc)` per label,
/// in source order. `name` gives a label's string offset.
pub(crate) fn write_labels(out: &mut Vec<u8>, k: &Kernel, mut name: impl FnMut(&str) -> u32) {
    for l in k.labels() {
        out.extend_from_slice(&name(&l.name).to_le_bytes());
        out.extend_from_slice(&l.pc.0.to_le_bytes());
    }
}

/// The canonical `LINE` entries of a kernel (spec R8.30): one at pc 0 and
/// one at every pc whose line differs from the previous instruction's;
/// none when every line is unknown (0), so a kernel built without source
/// lines decodes to the same lines. Returns the number of entries.
pub(crate) fn write_lines(out: &mut Vec<u8>, k: &Kernel) -> usize {
    let lines = k.lines();
    if lines.iter().all(|&l| l == 0) {
        return 0;
    }
    let mut n = 0;
    for (pc, &line) in lines.iter().enumerate() {
        if pc == 0 || lines[pc - 1] != line {
            out.extend_from_slice(&Pc::from_index(pc).0.to_le_bytes());
            out.extend_from_slice(&line.to_le_bytes());
            n += 1;
        }
    }
    n
}

/// The canonical `HINT` entries of a kernel, sorted by (pc, key).
pub(crate) fn write_hints(out: &mut Vec<u8>, k: &Kernel) {
    for &(pc, hint) in k.hints() {
        let (key, value) = match hint {
            Hint::Region(r) => (hint_key_code(hint.key()), region_code(r)),
        };
        out.extend_from_slice(&pc.0.to_le_bytes());
        out.extend_from_slice(&key.to_le_bytes());
        out.extend_from_slice(&value.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(pairs: &[(u32, u32)]) -> Vec<u8> {
        pairs.iter().flat_map(|&(a, b)| a.to_le_bytes().into_iter().chain(b.to_le_bytes())).collect()
    }

    #[test]
    fn line_tables() {
        let at = Locus::File;
        assert_eq!(read_lines(&[], 3, &at), Ok(vec![0, 0, 0]));
        assert_eq!(read_lines(&entries(&[(0, 5), (2, 9)]), 4, &at), Ok(vec![5, 5, 9, 9]));
        let code = |pairs: &[(u32, u32)], n| read_lines(&entries(pairs), n, &at).err().map(|d| d.code());
        assert_eq!(code(&[(1, 5)], 4), Some(codes::E808), "first entry at pc 0");
        assert_eq!(code(&[(0, 5), (0, 6)], 4), Some(codes::E808), "strictly increasing");
        assert_eq!(code(&[(0, 5), (2, 6), (1, 7)], 4), Some(codes::E808), "strictly increasing");
        assert_eq!(code(&[(0, 5), (4, 6)], 4), Some(codes::E808), "below code_count");
    }

    #[test]
    fn hint_tables() {
        let at = Locus::File;
        let hint = |pc: u32, key: u16, value: u16| {
            let mut v = pc.to_le_bytes().to_vec();
            v.extend(key.to_le_bytes());
            v.extend(value.to_le_bytes());
            v
        };
        let bra = |pc: usize| pc == 1;
        let raw: Vec<u8> = [hint(1, 1, 1), hint(1, 7, 0), hint(2, 0x8000, 3), hint(5, 9, 9)].concat();
        assert_eq!(read_hints(&raw, bra, &at), Ok(vec![(Pc(1), Hint::Region(crate::ir::Region::Thin))]));
        assert_eq!(read_hints(&hint(1, 1, 3), bra, &at), Ok(vec![]), "unknown values are dropped");
        let code = |raw: &[u8]| read_hints(raw, bra, &at).err().map(|d| d.code());
        assert_eq!(code(&hint(0, 1, 1)), Some(codes::E808), "region hints name a bra");
        assert_eq!(code(&[hint(1, 1, 1), hint(1, 1, 2)].concat()), Some(codes::E808), "one per (pc, key)");
        assert_eq!(code(&[hint(2, 5, 1), hint(1, 5, 2)].concat()), Some(codes::E808), "sorted");
    }
}
