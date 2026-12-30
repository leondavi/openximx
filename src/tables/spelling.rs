// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! The older spellings of instructions and modifiers that the front end
//! accepts (spec appendix D, section D.3), as documentation and as the
//! vocabulary of the style note N201, the formatter's primary option and
//! suggestions. Older names of special registers and directives are in
//! [`super::sreg`] and [`super::directive`].
//!
//! The front end's mapping lives in the parser (spec section 7.4, step 2);
//! a test assembles every spelling here and checks that it gives the same
//! instruction as its primary spelling, so the two cannot drift apart.

/// Older instruction spellings: (older, primary). An older spelling with a
/// dot (`bar.sync`) is matched on the base and that modifier.
pub const OLDER_MNEMONICS: &[(&str, &str)] = &[
    ("setp", "cmp"),
    ("selp", "sel"),
    ("mad.lo", "mad"),
    ("ld.param", "ld.arg"),
    ("bar.sync", "barrier.wait"),
    ("bar.arrive", "barrier.arrive"),
    ("bar", "barrier.wait"),
    ("membar", "fence"),
    ("red", "atom.noret"),
    ("vote", "sgvote"),
    ("shfl", "sgshuffle"),
    ("ex2", "exp2"),
    ("lg2", "log2"),
    ("popc", "popcount"),
    ("brev", "bitrev"),
    ("ret", "exit"),
];

/// Older modifier spellings: (older, primary).
pub const OLDER_MODIFIERS: &[(&str, &str)] =
    &[("shared", "local"), ("param", "arg"), ("cta", "wg"), ("gl", "dev"), ("bfly", "xor")];

/// The older spelling a written mnemonic (`setp.eq.u32`, `bar.sync`,
/// `ret`, in any letter case) starts with, as (older, primary). The
/// longest match wins, so `bar.arrive` is `bar.arrive`, not `bar`.
#[must_use]
pub fn older_mnemonic(written: &str) -> Option<(&'static str, &'static str)> {
    let lower = written.to_ascii_lowercase();
    let mut words = lower.split('.');
    let base = words.next().unwrap_or("");
    let first_mod = words.next();
    OLDER_MNEMONICS
        .iter()
        .filter(|(old, _)| match old.split_once('.') {
            Some((b, m)) => b == base && first_mod == Some(m),
            None => *old == base,
        })
        .max_by_key(|(old, _)| old.len())
        .copied()
}

/// Every base mnemonic the front end accepts, primary and older, sorted
/// and without duplicates (`add`, `bar`, `barrier`, `chan`, ...): the
/// vocabulary of "did you mean" suggestions for an unknown instruction.
#[must_use]
pub fn mnemonic_bases() -> Vec<&'static str> {
    let base = |name: &'static str| name.split('.').next().unwrap_or(name);
    let primary = super::entries().flat_map(|e| e.forms.iter()).map(|f| base(f.name));
    let mut all: Vec<&'static str> = primary.chain(OLDER_MNEMONICS.iter().map(|(old, _)| base(old))).collect();
    all.sort_unstable();
    all.dedup();
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longest_older_spelling_wins() {
        assert_eq!(older_mnemonic("SETP.eq.u32"), Some(("setp", "cmp")));
        assert_eq!(older_mnemonic("bar.arrive"), Some(("bar.arrive", "barrier.arrive")));
        assert_eq!(older_mnemonic("bar"), Some(("bar", "barrier.wait")));
        assert_eq!(older_mnemonic("mad.u32"), None);
        assert_eq!(older_mnemonic("mad.lo.u32"), Some(("mad.lo", "mad")));
        assert_eq!(older_mnemonic("barrier.wait"), None);
    }

    #[test]
    fn bases() {
        let b = mnemonic_bases();
        assert!(b.contains(&"barrier") && b.contains(&"setp") && b.contains(&"chan"));
        assert!(b.windows(2).all(|w| w[0] < w[1]));
    }
}
