//! Edits of a [`Rope`]: replacing text, and grafting another rope's chunks in
//! (ADR 0035, ADR 0277).
//!
//! Must not depend on: `decode`, `display_map`, cells or display rows.

use std::ops::Range;

use unicode_segmentation::{GraphemeCursor, GraphemeIncomplete};

use super::{Chunk, MAX_BOUNDARY_CHUNKS, MAX_CHUNK_BYTES, Rope, RopeEdit, chunk};
use crate::sum_tree::{Bias, SumTree};

/// The fewest bytes [`Rope::graft`] shares rather than copies: below a few chunks, a copy
/// costs no more than finding the chunks to share.
const GRAFT_BYTES: usize = 4 * MAX_CHUNK_BYTES;

impl Rope {
    /// The chunks before `offset`, nearest first. `offset` must be a chunk
    /// boundary.
    fn chunks_before(&self, offset: usize) -> impl Iterator<Item = &str> + '_ {
        let mut cursor = self.tree.cursor::<usize>();
        cursor.seek(&offset, Bias::Right);
        std::iter::from_fn(move || {
            if *cursor.start() == 0 || !cursor.prev() {
                return None;
            }
            cursor.item().map(Chunk::as_str)
        })
    }

    /// [`Rope::replace`]'s work.
    #[expect(
        clippy::too_many_lines,
        reason = "predates the 80-line limit (ADR 0038); split it when it next changes"
    )]
    pub(super) fn replace_text(&mut self, range: Range<usize>, text: &str) -> RopeEdit {
        let (start, end) = self.clip_range(range);
        if start == end && text.is_empty() {
            return RopeEdit {
                old: start..start,
                new: start..start,
            };
        }

        // Rebuild the chunks that the edit touches: from the chunk that ends
        // at or contains `start` to the chunk that contains `end`.
        let mut cursor = self.tree.cursor::<usize>();
        cursor.seek(&start, Bias::Left);
        let mut window_start = *cursor.start();
        cursor.seek(&end, Bias::Right);
        let mut window_end = cursor.end();

        let mut core = String::with_capacity(window_end - window_start + text.len());
        core.extend(self.chunks_in_range(window_start..start));
        core.push_str(text);
        core.extend(self.chunks_in_range(end..window_end));

        // The edit may join grapheme clusters across the window's edges, for
        // example a combining mark inserted after a chunk that ends in its
        // base letter. Take in neighbors until both edges are boundaries:
        // first on the right, then on the left, so that an emptied window is
        // checked where its neighbors now meet.
        let mut suffix: Vec<&str> = Vec::new();
        for _ in 0..MAX_BOUNDARY_CHUNKS {
            let mut cursor = self.tree.cursor::<usize>();
            cursor.seek(&window_end, Bias::Right);
            let Some(next) = cursor.item().map(Chunk::as_str) else {
                break;
            };
            let edge =
                window_start + core.len() + suffix.iter().map(|text| text.len()).sum::<usize>();
            let before = suffix
                .iter()
                .rev()
                .copied()
                .chain(std::iter::once(core.as_str()))
                .chain(self.chunks_before(window_start));
            if is_grapheme_boundary(edge, next, before) {
                break;
            }
            suffix.push(next);
            window_end += next.len();
        }
        let mut prefix: Vec<&str> = Vec::new();
        for _ in 0..MAX_BOUNDARY_CHUNKS {
            let after = prefix
                .last()
                .copied()
                .into_iter()
                .chain(std::iter::once(core.as_str()))
                .chain(suffix.iter().copied())
                .find(|text| !text.is_empty())
                .unwrap_or_default();
            let mut before = self.chunks_before(window_start);
            let Some(previous) = before.next() else {
                break;
            };
            if is_grapheme_boundary(window_start, after, std::iter::once(previous).chain(before)) {
                break;
            }
            prefix.push(previous);
            window_start -= previous.len();
        }
        // Keep chunks from shrinking under repeated small edits.
        let len = prefix
            .iter()
            .chain(&suffix)
            .map(|text| text.len())
            .sum::<usize>()
            + core.len();
        if len < MAX_CHUNK_BYTES / 2 {
            let mut cursor = self.tree.cursor::<usize>();
            cursor.seek(&window_end, Bias::Right);
            if let Some(next) = cursor.item() {
                suffix.push(next.as_str());
                window_end += next.as_str().len();
            } else if let Some(previous) = self.chunks_before(window_start).next() {
                prefix.push(previous);
                window_start -= previous.len();
            }
        }

        let mut middle = String::with_capacity(len + MAX_CHUNK_BYTES);
        middle.extend(prefix.iter().rev().copied());
        middle.push_str(&core);
        middle.extend(suffix.iter().copied());

        self.tree.replace_items(
            window_start..window_end,
            SplitChunks::new(&middle).map(chunk).collect(),
        );
        RopeEdit {
            old: window_start..window_end,
            new: window_start..window_start + middle.len(),
        }
    }

    /// Replaces the text in `range` with `text`, sharing `text`'s chunks rather than copying
    /// them (ADR 0277). O(log n) plus the chunks at `text`'s two ends, which are rebuilt with
    /// their new neighbors as [`Rope::replace`] rebuilds an edit's. A `text` of a few chunks,
    /// or one whose inner chunk boundaries would not be grapheme cluster boundaries here, is
    /// copied instead.
    ///
    /// The range is clamped as in [`Rope::slice`]. The returned edit covers `text`'s shared
    /// chunks too, so a display layer that measures `edit.new` still measures all of it.
    pub(crate) fn graft(&mut self, range: Range<usize>, text: &Rope) -> RopeEdit {
        let ends = (text.len() >= GRAFT_BYTES).then(|| text.ends()).flatten();
        let Some((head, middle, tail)) = ends else {
            return self.replace(range, &text.to_string());
        };
        let before = self.tree.clone();
        let (start, _) = self.clip_range(range.clone());
        // The two ends go in as an edit, then the middle's chunks between them. Side by side,
        // the ends may make clusters that the result does not have: one longer than a chunk,
        // which is split between characters, or flags paired another way. The check below may
        // then fail and `text` is copied. Only odd text does this, so it is not avoided.
        let mut edges = String::with_capacity(head.len() + tail.len());
        edges.push_str(head);
        edges.push_str(tail);
        let edit = self.replace(range.clone(), &edges);
        let seam = start + head.len();
        let shared = middle.summary().bytes;
        self.insert_chunks(seam, middle);
        let end = edit.new.end + shared;
        if !self.boundaries_hold(edit.new.start..seam) || !self.boundaries_hold(seam + shared..end)
        {
            self.tree = before;
            return self.replace(range, &text.to_string());
        }
        RopeEdit {
            old: edit.old,
            new: edit.new.start..end,
        }
    }

    /// The text of the first and last chunks, and the whole chunks between them, or `None` if
    /// there are fewer than three chunks.
    fn ends(&self) -> Option<(&str, SumTree<Chunk>, &str)> {
        let head = self.tree.iter().next()?.as_str();
        let mut cursor = self.tree.cursor::<usize>();
        cursor.seek(&self.len(), Bias::Left);
        let tail = cursor.item()?.as_str();
        let between = self.len().checked_sub(head.len() + tail.len())?;
        let (_, rest) = self.tree.split(&head.len(), Bias::Right);
        let (middle, _) = rest.split(&between, Bias::Right);
        (!middle.is_empty()).then_some((head, middle, tail))
    }

    /// Puts `chunks` in at `offset`, splitting the chunk it falls inside. `offset` must be a
    /// character boundary. O(log n).
    fn insert_chunks(&mut self, offset: usize, chunks: SumTree<Chunk>) {
        let (mut left, mut right) = self.tree.split(&offset, Bias::Right);
        let cut = offset - left.summary().bytes;
        if cut > 0
            && let Some(inside) = right.iter().next().map(|chunk| chunk.text().clone())
        {
            let (_, rest) = right.split(&inside.len(), Bias::Right);
            left.push(chunk(&inside[..cut]));
            right = rest;
            if cut < inside.len() {
                let mut after = SumTree::from_item(chunk(&inside[cut..]));
                after.append(right);
                right = after;
            }
        }
        left.append(chunks);
        left.append(right);
        self.tree = left;
    }

    /// Whether every chunk boundary in `range` (both ends included) is a grapheme cluster
    /// boundary, as far as [`is_grapheme_boundary`] looks.
    fn boundaries_hold(&self, range: Range<usize>) -> bool {
        let mut cursor = self.tree.cursor::<usize>();
        cursor.seek(&range.start, Bias::Left);
        while let Some(item) = cursor.item() {
            let offset = *cursor.start();
            if offset > range.end {
                break;
            }
            if offset >= range.start
                && !is_grapheme_boundary(offset, item.as_str(), self.chunks_before(offset))
            {
                return false;
            }
            cursor.next();
        }
        true
    }
}

/// Whether `offset` is a grapheme cluster boundary in the text formed by
/// the chunks in `before` (nearest first, ending at `offset`) followed by
/// `after`. Looks back at most `MAX_BOUNDARY_CHUNKS` chunks, and treats a
/// longer context as a boundary.
fn is_grapheme_boundary<'a>(
    offset: usize,
    after: &str,
    before: impl Iterator<Item = &'a str>,
) -> bool {
    if offset == 0 || after.is_empty() {
        return true;
    }
    let mut cursor = GraphemeCursor::new(offset, offset + after.len(), true);
    let mut context_start = offset;
    let mut before = before
        .filter(|text| !text.is_empty())
        .take(MAX_BOUNDARY_CHUNKS);
    loop {
        match cursor.is_boundary(after, offset) {
            Ok(is_boundary) => return is_boundary,
            Err(GraphemeIncomplete::PreContext(end)) if end == context_start => {
                let Some(previous) = before.next() else {
                    return true;
                };
                let Some(start) = context_start.checked_sub(previous.len()) else {
                    return true;
                };
                cursor.provide_context(previous, start);
                context_start = start;
            }
            Err(_) => return true,
        }
    }
}

/// Splits text into chunks of at most `MAX_CHUNK_BYTES`, as even in size as
/// grapheme cluster boundaries allow.
pub(super) struct SplitChunks<'a> {
    text: &'a str,
    position: usize,
    target: usize,
}

impl<'a> SplitChunks<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        let count = text.len().div_ceil(MAX_CHUNK_BYTES).max(1);
        Self {
            text,
            position: 0,
            target: text.len().div_ceil(count),
        }
    }
}

impl<'a> Iterator for SplitChunks<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let (text, start) = (self.text, self.position);
        if start >= text.len() {
            return None;
        }
        let end = if text.len() - start <= MAX_CHUNK_BYTES {
            text.len()
        } else {
            chunk_end(text, start, self.target)
        };
        self.position = end;
        Some(&text[start..end])
    }
}

/// Where the chunk that starts at `start` ends: the last grapheme cluster
/// boundary at most `target` bytes on, or failing that the first one within
/// `MAX_CHUNK_BYTES`, or failing that a character boundary.
fn chunk_end(text: &str, start: usize, target: usize) -> usize {
    let limit = text.floor_char_boundary(start + MAX_CHUNK_BYTES);
    let want = text.floor_char_boundary(start + target.min(MAX_CHUNK_BYTES));
    // Look only at a window around the chunk, so that a long cluster or run
    // of flags costs O(chunk) per chunk, not O(text). A boundary the window
    // cannot decide counts as none.
    let from = text.floor_char_boundary(start.saturating_sub(MAX_CHUNK_BYTES));
    let to = text.ceil_char_boundary((limit + 4).min(text.len()));
    let window = &text[from..to];
    let at = |offset| GraphemeCursor::new(offset, text.len(), true);
    if at(want).is_boundary(window, from) == Ok(true) {
        return want;
    }
    if let Ok(Some(previous)) = at(want).prev_boundary(window, from)
        && previous > start
    {
        return previous;
    }
    if let Ok(Some(next)) = at(want).next_boundary(window, from)
        && next <= limit
    {
        return next;
    }
    // One cluster longer than a chunk: split it between characters.
    limit
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use proptest::prelude::*;
    use unicode_segmentation::UnicodeSegmentation;

    use super::super::tests::{
        cases, check_against, floor_boundary, has_long_cluster, text_strategy,
    };
    use super::*;

    /// Where each chunk's text lives, to tell a shared chunk from a copy.
    fn addresses(rope: &Rope) -> HashSet<*const u8> {
        rope.tree()
            .iter()
            .map(|chunk| chunk.as_str().as_ptr())
            .collect()
    }

    /// Kills `range` of `text` and grafts it back, as undoing the kill does. Returns the rope,
    /// the killed rope and the edit the graft gave.
    fn kill_and_graft(text: &str, range: Range<usize>) -> (Rope, Rope, RopeEdit) {
        let mut rope = Rope::from(text);
        let killed = rope.slice(range.clone());
        rope.delete(range.clone());
        let edit = rope.graft(range.start..range.start, &killed);
        (rope, killed, edit)
    }

    /// Whether grafting `killed`, which is `range` of `text`, back may split a cluster of
    /// `text`. Before the middle goes in, the killed text's first and last chunks are side by
    /// side where the kill was. That may make a cluster longer than a chunk, which is split
    /// between characters, or pair a run of flags another way than `text` does.
    fn ends_may_split_a_cluster(text: &str, range: Range<usize>, killed: &Rope) -> bool {
        let (head, middle, tail) = killed.ends().expect("three chunks or more");
        let joined = [&text[..range.start], head, tail, &text[range.end..]].concat();
        let seam = range.start + head.len();
        let starts: HashSet<usize> = text.grapheme_indices(true).map(|(at, _)| at).collect();
        has_long_cluster(&joined)
            || joined.grapheme_indices(true).any(|(at, _)| {
                let shift = if at < seam { 0 } else { middle.summary().bytes };
                !starts.contains(&(at + shift))
            })
    }

    #[test]
    fn a_kill_grafted_back_shares_all_but_its_end_chunks() {
        let text = "日本語 text\r\n👨\u{200d}👩\u{200d}👧 e\u{301}\t🇯🇵".repeat(40);
        let range = floor_boundary(&text, 37)..floor_boundary(&text, text.len() - 41);
        let (rope, killed, edit) = kill_and_graft(&text, range.clone());
        check_against(&rope, &text);
        assert!(edit.new.start <= range.start && range.end <= edit.new.end);
        assert_eq!(edit.old.len() + range.len(), edit.new.len());
        let chunks = killed.tree().iter().count();
        let shared = addresses(&killed).intersection(&addresses(&rope)).count();
        assert!(chunks > 10, "the test needs a middle to share");
        assert_eq!(shared, chunks - 2, "only the end chunks are copied");
    }

    #[test]
    fn a_short_text_is_copied() {
        let text = "abcdefgh".repeat(20);
        let (rope, killed, _) = kill_and_graft(&text, 10..10 + GRAFT_BYTES - 1);
        check_against(&rope, &text);
        assert!(addresses(&killed).is_disjoint(&addresses(&rope)));
    }

    #[test]
    fn clusters_that_meet_at_a_seam_stay_whole() {
        // A combining mark, the second half of a line break and of a flag, each first in what
        // goes in, after what it joins.
        for (before, starts) in [("e", "\u{301}"), ("\r", "\n"), ("🇯", "🇵")] {
            let inserted = format!("{starts}{}", "abc日本語\t".repeat(30));
            let source = Rope::from(inserted.as_str());
            let mut rope =
                Rope::from(format!("{}{before}|{}", "x".repeat(50), "y".repeat(50)).as_str());
            let at = 50 + before.len();
            rope.graft(at..at + 1, &source);
            let expected = format!("{}{before}{inserted}{}", "x".repeat(50), "y".repeat(50));
            check_against(&rope, &expected);
        }
    }

    #[test]
    fn flags_that_would_pair_differently_here_are_copied() {
        // A run of flags whole chunks long, put after half a flag: every pair moves by one.
        let inserted = format!("{}{}", "🇯🇵".repeat(24), "b".repeat(40));
        let source = Rope::from(inserted.as_str());
        let mut rope = Rope::from(format!("{}🇯{}", "a".repeat(40), "c".repeat(40)).as_str());
        let at = 40 + "🇯".len();
        rope.graft(at..at, &source);
        check_against(
            &rope,
            &format!("{}🇯{inserted}{}", "a".repeat(40), "c".repeat(40)),
        );
        assert!(addresses(&source).is_disjoint(&addresses(&rope)));
    }

    #[test]
    fn a_kill_that_splits_a_long_cluster_at_a_seam_is_copied_back() {
        // The input proptest shrank to. A family emoji with tag characters, longer than a
        // chunk, is split between two tags, and that split is where the killed text's first
        // chunk ends.
        let text = concat!(
            "日本語aa👍a\r\n日本語\r\naa日本語a日本語aaaaaa👍🏽a日本語aaaa日本語a\r\n\r\n\r\n",
            "日本語aa日本語aaa日本語a👍👍🏽a👍",
            "👨\u{200d}👩\u{200d}👧\u{e0041}\u{200c}\u{e0041}\u{e0041}",
            "日本語🇯🇵\u{e0041}👍日本語aa\r\n👍🏽a日本語👍日本語a日本語aaaaa日本語aaaa👍🏽a👍a\r\n",
            "日本語👨\u{200d}👩\u{200d}👧aa👨\u{200d}👩\u{200d}👧",
        );
        let range = 144..272;
        assert!(has_long_cluster(&text[range.clone()]));
        let (rope, killed, edit) = kill_and_graft(text, range.clone());
        check_against(&rope, text);
        assert!(edit.new.start <= range.start && range.end <= edit.new.end);
        assert!(killed.tree().iter().count() >= 3);
        assert!(addresses(&killed).is_disjoint(&addresses(&rope)));
    }

    #[test]
    fn a_kill_whose_ends_make_a_long_cluster_side_by_side_is_copied_back() {
        // The input proptest shrank to. The killed text's first chunk ends in a family emoji
        // with a tag character, and its last chunk is two more tags. No cluster of the text is
        // longer than a chunk, but the two ends joined have one.
        let text = concat!(
            "の👍🏽a日本語aのの👨\u{200d}👩\u{200d}👧\u{200b}a🇯🇵a\r\n日本語日本語\u{7f}aaaaaaaa",
            "日本語❤\u{fe0f}日本語のa日本語aa\u{200b}\r\nの日本語",
            "\u{200b}👨\u{200d}👩\u{200d}👧\u{200c}\u{e0041}",
            "\u{200b}aのaのa日本語a\r\na\u{202e}の\u{7f}aの日本語aの日本語🇯🇵のaa\u{200b}a\u{7f}",
            "\u{e0041}aの\u{7f}\r\n❤\u{fe0f}\r\nの\r\n\r\n❤\u{fe0f}❤\u{fe0f}a\u{7f}",
            "\u{e0041}\u{e0041}",
        );
        let range = 144..296;
        let (rope, killed, edit) = kill_and_graft(text, range.clone());
        assert!(!has_long_cluster(text));
        assert!(ends_may_split_a_cluster(text, range.clone(), &killed));
        check_against(&rope, text);
        assert!(edit.new.start <= range.start && range.end <= edit.new.end);
        assert!(addresses(&killed).is_disjoint(&addresses(&rope)));
    }

    #[test]
    fn a_kill_whose_ends_pair_flags_another_way_side_by_side_is_copied_back() {
        // The killed text's first chunk ends in half a flag, and its last chunk is all flags.
        // Side by side the pairs move by one, and the split between two of those pairs is in
        // the middle of a flag of the text.
        let text = format!("{}🇯{}{}", "a".repeat(28), "b".repeat(96), "🇯🇵".repeat(4));
        let range = 0..text.len();
        let (rope, killed, edit) = kill_and_graft(&text, range.clone());
        assert!(!has_long_cluster(&text));
        assert!(ends_may_split_a_cluster(&text, range.clone(), &killed));
        check_against(&rope, &text);
        assert_eq!(edit.new, range);
        assert!(addresses(&killed).is_disjoint(&addresses(&rope)));
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: cases(), ..ProptestConfig::default() })]

        /// Grafting a piece of any rope anywhere gives the text a string splice gives, with
        /// the chunk invariants, and an edit that covers it.
        #[test]
        fn grafting_matches_a_string(
            text in text_strategy(60),
            source in text_strategy(120),
            (a, b, c, d) in (0usize..400, 0usize..400, 0usize..800, 0usize..800),
        ) {
            let start = floor_boundary(&text, a.min(b));
            let end = floor_boundary(&text, a.max(b));
            let from = floor_boundary(&source, c.min(d));
            let to = floor_boundary(&source, c.max(d));
            let piece = Rope::from(source.as_str()).slice(from..to);
            let mut rope = Rope::from(text.as_str());
            let snapshot = rope.clone();
            let edit = rope.graft(start..end, &piece);
            let mut model = text.clone();
            model.replace_range(start..end, &source[from..to]);
            check_against(&rope, &model);
            prop_assert_eq!(snapshot.to_string(), text);
            prop_assert!(edit.old.start == edit.new.start && edit.old.start <= start);
            prop_assert!(end <= edit.old.end);
            prop_assert_eq!(edit.old.len() + (to - from), edit.new.len() + (end - start));
        }

        /// A kill grafted back is the text again, sharing every chunk but the killed text's
        /// two ends.
        #[test]
        fn a_kill_grafted_back_is_the_text_again(
            text in text_strategy(150),
            (a, b) in (0usize..1200, 0usize..1200),
        ) {
            let range = floor_boundary(&text, a.min(b))..floor_boundary(&text, a.max(b));
            let (rope, killed, _) = kill_and_graft(&text, range.clone());
            check_against(&rope, &text);
            let chunks = killed.tree().iter().count();
            let shared = addresses(&killed).intersection(&addresses(&rope)).count();
            // A cluster longer than a chunk is split between characters, and a seam there is
            // no cluster boundary, so such a kill may be copied back whole instead. So may one
            // whose two ends make other clusters side by side than the text has.
            if range.len() >= GRAFT_BYTES && chunks >= 3 && shared != chunks - 2 {
                prop_assert_eq!(shared, 0);
                prop_assert!(
                    has_long_cluster(&text) || ends_may_split_a_cluster(&text, range, &killed)
                );
            }
        }
    }
}
