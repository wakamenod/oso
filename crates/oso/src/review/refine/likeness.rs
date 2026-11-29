//! Which of a change block's removed and added lines go together (ADR 0199, step 2): each
//! line paired with the line of the other side most like it, in order on both sides, so that a
//! changed line is beside the line it came from and lines that only look alike by place are not
//! called changed.
//!
//! Must not depend on: `app`, `dispatch` or anything that runs git; this works on bytes, on the
//! thread that reads a review's files or lays a git status out.
//!
//! - Two lines are alike by the words they share, weighted by their bytes: twice the bytes of
//!   the words both have, over the bytes of both lines' words ([`likeness`]). Punctuation and
//!   white space count for nothing, so `fn a(&self) {` and `fn b(&self) {` share only `fn` and
//!   `self`. Lines with no word are alike when their text, white space left out, is the same.
//! - Lines pair when at least [`ALIKE`] alike, and the pairs are the ones, kept in order on both
//!   sides, whose likeness adds up the most: a table of `removed × added` cells, at most
//!   [`MAX_SIDE`] squared.
//! - A block past [`MAX_SIDE`] lines a side, or one the deadline passes in, pairs nothing: its
//!   lines are removed and added, as git's are.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Instant;

use super::{MAX_LINE, MAX_SIDE};

/// How alike two lines must be to pair: two fifths of their words' bytes shared, as delta's
/// `max-line-distance` of 0.6 pairs lines. `名前 = 古い` and `名前 = 新しい` are 0.44 alike;
/// `fn debug_dump(&self) {` and `pub fn total(&self) -> u64 {` 0.36.
pub(crate) const ALIKE: f32 = 0.4;

/// A line's words, as each word's hash and length, sorted, and their bytes in all; `None` for
/// a line past [`MAX_LINE`], which pairs with nothing.
struct Print {
    words: Vec<(u64, u32)>,
    bytes: u32,
    /// The line with no white space, for a line of no word.
    bare: Vec<u8>,
}

impl Print {
    fn of(line: &[u8]) -> Option<Print> {
        if line.len() > MAX_LINE {
            return None;
        }
        let is_word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte >= 0x80;
        let mut words = Vec::new();
        let mut at = 0;
        while at < line.len() {
            if !is_word(line[at]) {
                at += 1;
                continue;
            }
            let start = at;
            while at < line.len() && is_word(line[at]) {
                at += 1;
            }
            let mut hasher = DefaultHasher::new();
            line[start..at].hash(&mut hasher);
            // A line is at most `MAX_LINE` bytes, so a word's length fits.
            words.push((hasher.finish(), (at - start) as u32));
        }
        words.sort_unstable();
        let bytes = words.iter().map(|&(_, len)| len).sum();
        let bare = if words.is_empty() {
            line.iter()
                .copied()
                .filter(|byte| !byte.is_ascii_whitespace())
                .collect()
        } else {
            Vec::new()
        };
        Some(Print { words, bytes, bare })
    }
}

/// How alike two lines are, from 0 to 1, as the module says.
fn likeness(a: &Print, b: &Print) -> f32 {
    if a.bytes == 0 || b.bytes == 0 {
        let same = a.bytes == b.bytes && !a.bare.is_empty() && a.bare == b.bare;
        return if same { 1.0 } else { 0.0 };
    }
    let (mut i, mut j, mut shared) = (0, 0, 0u32);
    while i < a.words.len() && j < b.words.len() {
        match a.words[i].cmp(&b.words[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                shared += a.words[i].1;
                i += 1;
                j += 1;
            }
        }
    }
    2.0 * shared as f32 / (a.bytes + b.bytes) as f32
}

/// The pairs of `removed` and `added` lines, each `(removed, added)` by index, in order on both
/// sides, as the module says; none for a block past [`MAX_SIDE`] or once `deadline` passes.
pub(crate) fn pairs(removed: &[&[u8]], added: &[&[u8]], deadline: Instant) -> Vec<(usize, usize)> {
    let (r, a) = (removed.len(), added.len());
    if r == 0 || a == 0 || r > MAX_SIDE || a > MAX_SIDE {
        return Vec::new();
    }
    let old: Vec<Option<Print>> = removed.iter().map(|line| Print::of(line)).collect();
    let new: Vec<Option<Print>> = added.iter().map(|line| Print::of(line)).collect();
    // `best[i][j]`: the most likeness the first `i` removed and `j` added lines add up to.
    let width = a + 1;
    let mut best = vec![0.0f32; (r + 1) * width];
    let mut took = vec![false; (r + 1) * width];
    for i in 1..=r {
        if Instant::now() >= deadline {
            return Vec::new();
        }
        for j in 1..=a {
            let at = i * width + j;
            let mut score = best[at - width].max(best[at - 1]);
            if let (Some(x), Some(y)) = (&old[i - 1], &new[j - 1]) {
                let alike = likeness(x, y);
                let paired = best[at - width - 1] + alike;
                if alike >= ALIKE && paired > score {
                    score = paired;
                    took[at] = true;
                }
            }
            best[at] = score;
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (r, a);
    while i > 0 && j > 0 {
        let at = i * width + j;
        if took[at] {
            out.push((i - 1, j - 1));
            i -= 1;
            j -= 1;
        } else if best[at - width] >= best[at - 1] {
            i -= 1;
        } else {
            j -= 1;
        }
    }
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use proptest::prelude::*;

    use super::*;

    fn later() -> Instant {
        Instant::now() + Duration::from_secs(10)
    }

    #[test]
    fn a_line_pairs_with_the_one_most_like_it_not_the_one_beside_it() {
        // The review's sample: a method went and another came in its place.
        let removed: [&[u8]; 4] = [
            b"    fn debug_dump(&self) {",
            b"        for (name, count) in &self.items {",
            b"            println!(\"{name}: {count}\");",
            b"        }",
        ];
        let added: [&[u8]; 3] = [
            b"    pub fn total(&self) -> u64 {",
            b"        let off = self.total * u64::from(self.discount) / 100;",
            b"        self.total - off",
        ];
        assert_eq!(pairs(&removed, &added, later()), []);
        let removed: [&[u8]; 2] = [b"    items: HashMap<String, u32>,", b"    total: u32,"];
        let added: [&[u8]; 3] = [
            b"    items: BTreeMap<String, u32>,",
            b"    total: u64,",
            b"    discount: u8,",
        ];
        assert_eq!(pairs(&removed, &added, later()), [(0, 0), (1, 1)]);
    }

    #[test]
    fn pairs_skip_a_line_put_in_between() {
        let removed: [&[u8]; 2] = [b"let a = first();", b"let b = second();"];
        let added: [&[u8]; 3] = [
            b"let a = first(1);",
            b"log::debug!(\"x\");",
            b"let b = second(2);",
        ];
        assert_eq!(pairs(&removed, &added, later()), [(0, 0), (1, 2)]);
    }

    #[test]
    fn lines_of_no_word_pair_only_when_the_same() {
        let removed: [&[u8]; 2] = [b"    }", b""];
        let added: [&[u8]; 2] = [b"}", b""];
        assert_eq!(pairs(&removed, &added, later()), [(0, 0)]);
    }

    #[test]
    fn a_block_too_long_or_out_of_time_pairs_nothing() {
        let line: &[u8] = b"let same = 1;";
        let many = vec![line; MAX_SIDE + 1];
        assert_eq!(pairs(&many, &[line], later()), []);
        assert_eq!(pairs(&[line], &[line], Instant::now()), []);
        let long = vec![b'a'; MAX_LINE + 1];
        assert_eq!(pairs(&[&long], &[&long], later()), []);
    }

    proptest! {
        #[test]
        fn pairs_are_in_order_on_both_sides_and_alike(
            removed in proptest::collection::vec("[a-c ]{0,12}", 0..8),
            added in proptest::collection::vec("[a-c ]{0,12}", 0..8),
        ) {
            let removed: Vec<&[u8]> = removed.iter().map(|line| line.as_bytes()).collect();
            let added: Vec<&[u8]> = added.iter().map(|line| line.as_bytes()).collect();
            let found = pairs(&removed, &added, later());
            for window in found.windows(2) {
                prop_assert!(window[0].0 < window[1].0 && window[0].1 < window[1].1);
            }
            for &(i, j) in &found {
                let (x, y) = (Print::of(removed[i]).unwrap(), Print::of(added[j]).unwrap());
                prop_assert!(likeness(&x, &y) >= ALIKE);
            }
        }
    }
}
