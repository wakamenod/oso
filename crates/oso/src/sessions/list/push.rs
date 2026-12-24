//! How the list's rows go into its text: each line with its faces, and the marks it placed,
//! which are drawn as images (ADR 0131, ADR 0231).
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data.

use std::ops::Range;

use oso_core::syntax::{Highlight, Highlights};

use super::{Line, MARKS, Rendered};

/// The faces of a right edge that says `right`, at `range` of its row: what is only looked up,
/// `looked_up`, faint with the dot before it, and a word before that quiet (ADR 0354).
pub(super) fn edge_faces(
    range: Range<usize>,
    right: &str,
    looked_up: &str,
) -> [(Range<usize>, Highlight); 2] {
    let word = match right.strip_suffix(looked_up) {
        Some(word) => word.strip_suffix(" · ").unwrap_or(word),
        // Too narrow a row for the age, as `old?` alone.
        None => right,
    };
    let split = range.start + word.len();
    [
        (range.start..split, Highlight::SessionQuiet),
        (split..range.end, Highlight::SessionFaint),
    ]
}

impl Rendered {
    /// What each part of the text is drawn as, whole. The faces are in order, so they go in at
    /// once: one by one, they cost a spinner's tick several times what rendering does.
    pub fn faces(&self) -> Highlights {
        let mut at = 0;
        let runs = self.highlights.iter().flat_map(|(range, highlight)| {
            debug_assert!(at <= range.start, "faces in order: {range:?}");
            let plain = (range.start - at, None);
            at = range.end;
            [plain, (range.len(), Some(*highlight))]
        });
        let mut faces = Highlights::new(self.text.len());
        faces.replace(0..self.text.len(), runs);
        faces
    }

    /// Parts the group whose heading comes next from what is above it: by a blank row under the
    /// pane's header, and by room below the last line anywhere else (ADR 0354, step 6).
    pub(super) fn part(&mut self) {
        match self.lines.len().checked_sub(1) {
            Some(last) => self.rooms.push(last),
            None => self.push_drawn("", Line::Blank, &[]),
        }
    }

    /// Pushes `text` as [`Rendered::push_drawn`] does, and draws as images the marks in `own`:
    /// the ranges of its bytes, in order, that the list wrote itself, as a row's head and its
    /// right edge are (ADR 0231). Text cut to its width keeps what came before its `…`, so a
    /// range there still holds the list's own characters, and only those.
    pub(super) fn push_marked(
        &mut self,
        text: &str,
        line: Line,
        spans: &[(Range<usize>, Highlight)],
        own: &[Range<usize>],
    ) {
        let base = self.text.len();
        let kept = text.trim_end();
        let floor = |at: usize| {
            (0..=at.min(kept.len()))
                .rev()
                .find(|&at| kept.is_char_boundary(at))
                .unwrap_or(0)
        };
        for range in own {
            let (start, end) = (floor(range.start), floor(range.end));
            let Some(own) = kept.get(start..end) else {
                continue;
            };
            let marks = own.char_indices().filter(|(_, c)| MARKS.contains(*c));
            (self.bands.marks).extend(marks.map(|(at, _)| base + start + at));
        }
        self.push_drawn(text, line, spans);
    }

    /// Pushes `text` as a line, with `spans` of it, by its bytes, drawn as each says. A span
    /// is cut to the whole characters of the text kept.
    pub(super) fn push_drawn(
        &mut self,
        text: &str,
        line: Line,
        spans: &[(Range<usize>, Highlight)],
    ) {
        let text = text.trim_end();
        let base = self.text.len();
        // A span cut with the text keeps whole characters only: a cut may put its `…` where
        // a span began, and a part of it would be no character's face.
        let ceil =
            |at: usize| (at.min(text.len())..=text.len()).find(|&at| text.is_char_boundary(at));
        let floor = |at: usize| {
            (0..=at.min(text.len()))
                .rev()
                .find(|&at| text.is_char_boundary(at))
        };
        for (range, highlight) in spans {
            let (Some(start), Some(end)) = (ceil(range.start), floor(range.end)) else {
                continue;
            };
            let range = start..end;
            if !range.is_empty() {
                self.highlights
                    .push((base + range.start..base + range.end, *highlight));
            }
        }
        self.text.push_str(text);
        self.text.push('\n');
        self.lines.push(line);
    }
}
