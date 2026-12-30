// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! Regression tests of the decoder's cost bounds (spec R8.37) on hostile
//! files built by hand.

mod support;

use openximx::diag::codes;
use openximx::{decode, DecodeOptions};
use std::time::{Duration, Instant};
use support::xbin::{container, kernel_entry, EXIT_WORD};

/// 128 extension-unit names that are suffixes of one long string.
/// The duplicate check used to rescan every name for every earlier one,
/// about 0.3 s per MiB of file; names are now refused past 16 bytes before
/// any comparison.
#[test]
fn long_unit_names_are_refused_without_rescanning() {
    let file = 1 << 20;
    let mut strs = b"\0k\0".to_vec();
    let long_at = u32::try_from(strs.len()).unwrap();
    strs.extend(std::iter::repeat_n(b'a', file / 9));
    strs.push(0);
    strs.resize(file, 0);
    let xops: Vec<u8> = (0..128u32).flat_map(|i| (long_at + i).to_le_bytes()).collect();
    let b = container(&strs, &kernel_entry(1, (0, 1), (0, 128)), &EXIT_WORD, &[(*b"XOPS", 1, &xops)]);
    let t = Instant::now();
    let e = decode(&b, DecodeOptions::new()).unwrap_err();
    let took = t.elapsed();
    assert_eq!(e.first().code(), codes::E808, "{e}");
    assert!(took < Duration::from_millis(50), "decode took {took:?}");
}

/// 65,535 kernels of one instruction each decode in linear time.
#[test]
fn the_most_kernels_decode_quickly() {
    let n = 65_535u32;
    let mut strs = vec![0u8];
    let mut kern = Vec::new();
    let mut code = Vec::new();
    for i in 0..n {
        let at = u32::try_from(strs.len()).unwrap();
        strs.extend(format!("k{i}").bytes());
        strs.push(0);
        kern.extend(kernel_entry(at, (i, 1), (0, 0)));
        code.extend_from_slice(&EXIT_WORD);
    }
    let b = container(&strs, &kern, &code, &[]);
    let t = Instant::now();
    let m = decode(&b, DecodeOptions::new()).unwrap();
    assert_eq!(m.kernels().len(), 65_535);
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
}

/// A message quotes at most 64 bytes of a name, however long the
/// name a binary carries.
#[test]
fn messages_quote_long_names_cut_short() {
    let label = "A".repeat(100_000);
    let mut b = support::xbin::encoded(&format!("{label}:\n    exit"));
    let (_, strs, _) = support::xbin::section(&b, *b"STRS").unwrap();
    b[strs + 3 + 50_000] = b'-';
    support::xbin::fix_crc(&mut b);
    let e = decode(&b, DecodeOptions::new()).unwrap_err();
    assert_eq!(e.first().code(), codes::E401);
    assert!(e.first().message().len() < 200, "{} bytes", e.first().message().len());
}
