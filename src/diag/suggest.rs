// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: David Leon

//! "Did you mean ...?" suggestions: the candidate closest to a misspelt
//! word, if it is close enough to be a typo.
//!
//! The distance is the optimal string alignment distance, the edit
//! distance in which swapping two neighbouring characters counts as one
//! edit (so `mvo` is one typo away from `mov`, not two): F. J. Damerau, "A
//! technique for computer detection and correction of spelling errors",
//! *Communications of the ACM* 7(3):171-176, 1964,
//! <https://doi.org/10.1145/363958.363994>, in its restricted form as
//! usually implemented. The front end calls [`closest`] where it reports
//! an unknown word, with the vocabulary of the tables or the names the
//! file defines, and puts the result on the diagnostic as its label.
//!
//! Complexity: O(|a| |b|) time and O(|b|) memory per comparison; the
//! vocabularies have at most a few hundred words, and this runs only on
//! the error path.

/// The largest distance accepted as a typo of a word with `chars`
/// characters: one edit for words of up to 3 characters, two up to 7,
/// three for longer ones (short words have too many neighbours).
const fn typo_limit(chars: usize) -> usize {
    match chars {
        0..=3 => 1,
        4..=7 => 2,
        _ => 3,
    }
}

/// The candidate closest to `word`, compared case-insensitively, if it is
/// within the typo limit (one edit up to 3 characters, two up to 7,
/// three beyond) and not `word` itself. Ties go to the shorter
/// candidate, then to the earlier one.
#[must_use]
pub(crate) fn closest<'a>(word: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let w = word.to_ascii_lowercase();
    let limit = typo_limit(w.chars().count());
    candidates
        .into_iter()
        .filter(|c| !c.eq_ignore_ascii_case(word))
        .map(|c| (typo_distance(&w, &c.to_ascii_lowercase()), c))
        .filter(|&(d, _)| d <= limit)
        .min_by_key(|&(d, c)| (d, c.len()))
        .map(|(_, c)| c)
}

/// The optimal string alignment distance between `a` and `b`, counted in
/// characters.
#[must_use]
pub(crate) fn typo_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    // Three rolling rows: i - 2, i - 1 and i.
    let mut before: Vec<usize> = vec![0; b.len() + 1];
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur: Vec<usize> = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut d = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d = d.min(before[j - 2] + 1);
            }
            cur[j] = d;
        }
        std::mem::swap(&mut before, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// The label of a suggestion: "did you mean `x`?".
pub(crate) fn did_you_mean(candidate: &str) -> String {
    format!("did you mean `{candidate}`?")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances() {
        assert_eq!(typo_distance("mvo", "mov"), 1);
        assert_eq!(typo_distance("", "abc"), 3);
        assert_eq!(typo_distance("kitten", "sitting"), 3);
        assert_eq!(typo_distance("ca", "abc"), 3);
        assert_eq!(typo_distance("same", "same"), 0);
    }

    #[test]
    fn suggestions() {
        assert_eq!(closest("LOCALS", ["local", "reg"]), Some("local"));
        assert_eq!(closest("mov", ["mov"]), None);
        assert_eq!(closest("ad", ["add", "and"]), Some("add"));
        assert_eq!(did_you_mean("x"), "did you mean `x`?");
        assert_eq!(closest("mvo", ["mov", "add", "max"]), Some("mov"));
        assert_eq!(closest("frobnicate", ["mov", "add"]), None);
    }
}
