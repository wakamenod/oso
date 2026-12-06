//! Org's outline visibility (ADR 0228, step 10): the folds that `S-TAB`, `TAB` on a heading and
//! opening a file make, as Org 9.8 makes them, read from a document's [`Outline`].
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.
//!
//! - Written from Org 9.8.10's behaviour and checked against the folds `emacs -Q --batch`
//!   printed for generated documents (`visibility/corpus.txt`, made by `visibility/corpus.el`);
//!   no Org Lisp is copied.
//! - Org keeps three kinds of folds apart: its outline's, its drawers' and its blocks'. Cycling
//!   changes only the outline's, but for the drawers above the first heading, which the
//!   overview and the contents fold, and the blocks `SHOW ALL` shows; a drawer opened stays
//!   open and a block folded stays folded. These functions give the folds of the kinds they
//!   change, and the caller keeps the others by their ranges ([`Container::fold`]).
//! - A heading is every line of stars and a space ([`Outline::headings`]). A fold hides from
//!   the end of a heading's line to the line break before the next heading it shows, or to the
//!   end; then Org's own adjustments: with two blank lines or more before a heading that shows,
//!   one of them shows (`org-cycle-separator-lines`), white space at the end of the text never
//!   hides, and a subtree tagged `ARCHIVE` stays folded.
//! - Folds are byte ranges of hidden text, sorted and apart for each kind; a drawer's fold may
//!   lie inside an outline fold.
//! - The outline notes the blank lines before each heading in its one pass, so the global
//!   functions read only the headings, and the white space at the text's end: O(h log h) for h
//!   headings. [`cycle`] also reads the start of the subtree's body, and the headings of the
//!   subtrees around it, the same at most.

use std::ops::Range;

use super::outline::{Container, Outline};
use crate::rope::Rope;

mod context;
mod cycle;
mod item;
mod spans;

#[cfg(test)]
pub(crate) use context::tests::state_folds;
pub use context::{Detail, Shown, show_context};
pub use cycle::{Cycle, Cycled, Hidden, cycle};
pub use item::cycle_item;
use spans::Spans;

/// How much of an Org buffer shows: a global state of `S-TAB`, or a `#+STARTUP` word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    /// The headings of the first heading's level and above, as `S-TAB`'s OVERVIEW and
    /// `#+STARTUP: overview` show them.
    Overview,
    /// Every heading, their bodies folded: `S-TAB`'s CONTENTS and `#+STARTUP: content`.
    Contents,
    /// Everything but the drawers: `S-TAB`'s SHOW ALL and `#+STARTUP: showall`.
    ShowAll,
    /// Everything, the drawers too: `#+STARTUP: showeverything`.
    ShowEverything,
    /// The headings of this level and above, as `C-u N S-TAB` and `#+STARTUP: showNlevels`
    /// show them; 0 is every heading.
    Levels(usize),
}

/// What a buffer shows when it opens: its `#+STARTUP` words, or the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Startup {
    /// How much of its outline shows.
    pub visibility: Visibility,
    /// Whether its blocks are folded: `hideblocks`; Org's default is not.
    pub hide_blocks: bool,
    /// Whether its drawers are folded: Org's default, and `hidedrawers`; not with
    /// `nohidedrawers`.
    pub hide_drawers: bool,
}

impl Startup {
    /// What the `#+STARTUP` lines of `outline`, a document of `rope`, say, the later words
    /// over the earlier ones, as Org reads them; `visibility` when they name none.
    pub fn read(rope: &Rope, outline: &Outline, visibility: Visibility) -> Self {
        let mut startup = Self {
            visibility,
            hide_blocks: false,
            hide_drawers: true,
        };
        for value in &outline.startup {
            let text: String = rope.chunks_in_range(value.clone()).collect();
            for word in text.split_whitespace() {
                match word {
                    "overview" | "fold" => startup.visibility = Visibility::Overview,
                    "content" => startup.visibility = Visibility::Contents,
                    "showall" | "nofold" => startup.visibility = Visibility::ShowAll,
                    "showeverything" => startup.visibility = Visibility::ShowEverything,
                    "show2levels" => startup.visibility = Visibility::Levels(2),
                    "show3levels" => startup.visibility = Visibility::Levels(3),
                    "show4levels" => startup.visibility = Visibility::Levels(4),
                    "show5levels" => startup.visibility = Visibility::Levels(5),
                    "hideblocks" => startup.hide_blocks = true,
                    "nohideblocks" => startup.hide_blocks = false,
                    "hidedrawers" => startup.hide_drawers = true,
                    "nohidedrawers" => startup.hide_drawers = false,
                    _ => {}
                }
            }
        }
        startup
    }

    /// Whether the `#+STARTUP` lines of `outline`, a document of `rope`, turn
    /// `org-indent-mode` on, `indent`, or off, `noindent`, the later word over the earlier;
    /// `None` when they say neither (ADR 0237).
    pub(crate) fn indented(rope: &Rope, outline: &Outline) -> Option<bool> {
        let mut indented = None;
        for value in &outline.startup {
            let text: String = rope.chunks_in_range(value.clone()).collect();
            for word in text.split_whitespace() {
                match word {
                    "indent" => indented = Some(true),
                    "noindent" => indented = Some(false),
                    _ => {}
                }
            }
        }
        indented
    }

    /// Every fold an Org buffer of `rope`, whose outline is `outline`, has when it opens, of
    /// every kind, as `org-cycle-set-startup-visibility` makes them.
    pub fn folds(&self, rope: &Rope, outline: &Outline) -> Vec<Range<usize>> {
        let mut doc = Doc::new(rope, outline);
        match self.visibility {
            Visibility::Overview => doc.overview(),
            Visibility::Contents => doc.contents(0),
            Visibility::Levels(level) => doc.contents(level),
            Visibility::ShowAll | Visibility::ShowEverything => {}
        }
        if self.visibility != Visibility::ShowEverything {
            if self.hide_blocks {
                doc.other
                    .hide_all(outline.blocks.iter().map(Container::fold).collect());
            }
            if outline.top_visibility.is_some() {
                // Org refuses the document's own `:VISIBILITY:` with an error, which ends
                // its opening here.
                return doc.folds();
            }
            doc.visibility_properties();
            doc.hide_archived(0..doc.len);
            if self.hide_drawers {
                doc.hide_drawers(0..doc.len);
            }
            doc.show_empty_lines(0..doc.len);
            doc.show_end();
        }
        doc.folds()
    }
}

/// The folds `S-TAB` makes for `visibility` over an Org buffer of `rope`, whose outline is
/// `outline`, as `org-cycle-global` does: its outline's, and the drawers' above the first
/// heading for the overview, the contents and [`Visibility::Levels`]. The caller keeps the
/// drawers' folds, and the blocks' but for [`Visibility::ShowAll`], which shows them.
/// [`Visibility::Levels`] is `C-u N S-TAB`, `org-shifttab`'s, which keeps the archived subtrees
/// as they were and shows the blank lines before headings, as the overview does.
pub fn global_folds(rope: &Rope, outline: &Outline, visibility: Visibility) -> Vec<Range<usize>> {
    let mut doc = Doc::new(rope, outline);
    match visibility {
        Visibility::Overview => {
            doc.overview();
            doc.show_empty_lines(0..doc.len);
            doc.show_end();
        }
        Visibility::Contents => {
            doc.contents(0);
            doc.hide_archived(0..doc.len);
            doc.show_empty_lines(0..doc.len);
            doc.show_end();
        }
        Visibility::ShowAll => {
            doc.hide_archived(0..doc.len);
            doc.show_end();
        }
        Visibility::ShowEverything => {}
        Visibility::Levels(level) => {
            doc.contents(level);
            doc.show_empty_lines(0..doc.len);
            doc.show_end();
        }
    }
    doc.folds()
}

/// What hides an offset: an outline fold over a drawer's or a block's, as Org's outline
/// folds are found first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Outline,
    Other,
}

/// A document's text, outline and hidden spans, changed as Org's visibility functions change
/// them.
struct Doc<'a> {
    rope: &'a Rope,
    outline: &'a Outline,
    len: usize,
    /// What the outline's folds hide.
    folded: Spans,
    /// What the drawers' and blocks' folds hide.
    other: Spans,
    /// The bytes the outline's folds changed over, from its first change to its last.
    touched: Option<Range<usize>>,
}

impl<'a> Doc<'a> {
    fn new(rope: &'a Rope, outline: &'a Outline) -> Self {
        Self {
            rope,
            outline,
            len: rope.len(),
            folded: Spans::default(),
            other: Spans::default(),
            touched: None,
        }
    }

    /// Every fold, the outline's and the others', for a caller to fold.
    fn folds(self) -> Vec<Range<usize>> {
        let mut folds = self.folded.ranges().to_vec();
        folds.extend_from_slice(self.other.ranges());
        folds
    }

    fn touch(&mut self, range: &Range<usize>) {
        if range.start >= range.end {
            return;
        }
        let touched = self.touched.get_or_insert(range.clone());
        touched.start = touched.start.min(range.start);
        touched.end = touched.end.max(range.end);
    }

    /// Hides `range` with an outline fold, noting where that changed anything.
    fn hide(&mut self, range: Range<usize>) {
        let held = self
            .folded
            .holding(range.start)
            .is_some_and(|span| span.end >= range.end);
        if !held {
            self.touch(&range);
        }
        self.folded.hide(range);
    }

    /// Shows what outline folds hide of `range`, noting where that changed anything.
    fn show(&mut self, range: Range<usize>) {
        if !self.folded.meeting(range.clone()).is_empty() {
            self.touch(&range);
        }
        self.folded.show(range);
    }

    fn show_all(&mut self, ranges: Vec<Range<usize>>) {
        for range in &ranges {
            if !self.folded.meeting(range.clone()).is_empty() {
                self.touch(range);
            }
        }
        self.folded.show_all(ranges);
    }

    /// What hides the byte at `offset`, if anything does.
    fn kind(&self, offset: usize) -> Option<Kind> {
        if self.folded.holding(offset).is_some() {
            Some(Kind::Outline)
        } else if self.other.holding(offset).is_some() {
            Some(Kind::Other)
        } else {
            None
        }
    }

    fn hidden(&self, offset: usize) -> bool {
        self.kind(offset).is_some()
    }

    /// The first offset past `offset` where what hides the text changes, or the end, as
    /// Emacs's `next-single-char-property-change` finds it.
    fn next_change(&self, offset: usize) -> usize {
        let next_outline = self.folded.next_start(offset).unwrap_or(self.len);
        let change = match self.kind(offset) {
            Some(Kind::Outline) => self.folded.holding(offset).map_or(self.len, |s| s.end),
            Some(Kind::Other) => self
                .other
                .holding(offset)
                .map_or(self.len, |span| span.end)
                .min(next_outline),
            None => next_outline.min(self.other.next_start(offset).unwrap_or(self.len)),
        };
        change.min(self.len).max(offset + 1)
    }

    /// The start of the line after the one `offset` is on, or the end.
    fn next_line(&self, offset: usize) -> usize {
        let row = self.rope.offset_to_point(offset.min(self.len)).row;
        self.rope.line_start(row + 1)
    }

    /// Whether the text in `range` is nothing but white space, read up to its first other
    /// byte.
    fn blank(&self, range: Range<usize>) -> bool {
        self.rope
            .chunks_in_range(range)
            .all(|chunk| chunk.bytes().all(|byte| byte.is_ascii_whitespace()))
    }

    /// Where the text ends before the spaces, tabs and line breaks it ends with.
    fn text_end(&self) -> usize {
        let mut end = self.len;
        while end > 0
            && self
                .rope
                .byte_at(end - 1)
                .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n'))
        {
            end -= 1;
        }
        end
    }

    /// Where the first heading starts, or the end.
    fn first_heading(&self) -> usize {
        self.outline
            .headings
            .first()
            .map_or(self.len, |heading| heading.line.start)
    }

    /// The heading after heading `index` of `level` or above.
    fn next_at_most(&self, index: usize, level: usize) -> Option<usize> {
        (index + 1..self.outline.headings.len()).find(|&next| self.level(next) <= level)
    }

    fn level(&self, index: usize) -> usize {
        self.outline.headings[index].level
    }

    fn line(&self, index: usize) -> Range<usize> {
        self.outline.headings[index].line.clone()
    }

    /// Where the subtree of heading `index` ends: at the next heading of its level or above,
    /// or the end (`org-end-of-subtree` to the heading).
    fn subtree_end(&self, index: usize) -> usize {
        self.next_at_most(index, self.level(index))
            .map_or(self.len, |next| self.line(next).start)
    }

    /// Where the text of heading `index`'s subtree ends, before the line break and the blank
    /// lines it ends with (`org-end-of-subtree`).
    fn subtree_text_end(&self, index: usize) -> usize {
        let mut end = self.subtree_end(index);
        if end > 0 && self.rope.byte_at(end - 1) == Some(b'\n') {
            end -= 1;
            while end > 0
                && self
                    .rope
                    .byte_at(end - 1)
                    .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r'))
            {
                end -= 1;
            }
        }
        end
    }

    /// The end of a fold of heading `index`'s subtree: before the line break before the next
    /// heading of its level or above, or the end.
    fn subtree_fold_end(&self, index: usize) -> usize {
        let end = self.subtree_end(index);
        if end >= self.len { self.len } else { end - 1 }
    }

    /// Folds the drawers whose opening line ends in `range`, as `org-fold--hide-drawers` does.
    fn hide_drawers(&mut self, range: Range<usize>) {
        let folds = self
            .outline
            .drawers
            .iter()
            .filter(|drawer| range.contains(&drawer.opening_end))
            .map(Container::fold)
            .collect();
        self.other.hide_all(folds);
    }

    /// `org-cycle-overview`: the drawers above the first heading fold, and so does all from
    /// the end of the first heading's line but the lines of the headings of its level and
    /// above, each heading of a higher level lowering the level that shows.
    fn overview(&mut self) {
        self.hide_drawers(0..self.first_heading());
        let Some(first) = self.outline.headings.first() else {
            return;
        };
        let (mut last, mut level) = (first.line.end, first.level);
        let mut folds = Vec::new();
        for heading in &self.outline.headings[1..] {
            if heading.level <= level {
                folds.push(last..heading.line.start - 1);
                last = heading.line.end;
                level = heading.level;
            }
        }
        folds.push(last..self.len);
        self.hide_spans(folds);
    }

    /// `org-cycle-content`: the drawers above the first heading fold, and each heading of
    /// `level` or above, every heading for 0, folds its text to the next such heading.
    fn contents(&mut self, level: usize) {
        self.folded = Spans::default();
        self.hide_drawers(0..self.first_heading());
        let mut folds = Vec::new();
        let mut last = self.len;
        for heading in self.outline.headings.iter().rev() {
            if level > 0 && heading.level > level {
                continue;
            }
            folds.push(heading.line.end..last);
            last = heading.line.start.saturating_sub(1);
        }
        self.hide_spans(folds);
    }

    /// `org-cycle-set-visibility-according-to-property`: each heading with a `:VISIBILITY:`
    /// value, in order, folds its subtree, then shows its children (`children`), its headings
    /// (`content`) or all of it (`all`, `showall`); any other value leaves it folded.
    fn visibility_properties(&mut self) {
        for index in 0..self.outline.headings.len() {
            let Some(value) = self.outline.headings[index].visibility.clone() else {
                continue;
            };
            let value: String = self.rope.chunks_in_range(value).collect();
            let line = self.line(index);
            let end = self.subtree_fold_end(index);
            self.hide(line.end..end);
            match value.as_str() {
                "children" => {
                    let mut lines = vec![cycle::entry(self, index)];
                    cycle::children_lines(self, index, &mut lines);
                    self.show_all(lines);
                }
                "content" => self.content_of(index),
                "all" | "showall" => self.show(line.start..self.subtree_end(index)),
                _ => {}
            }
        }
    }

    /// The headings of heading `index`'s subtree, with their bodies folded, as `org-cycle-content`
    /// shows them in the subtree narrowed to.
    fn content_of(&mut self, index: usize) {
        let line = self.line(index);
        let end = self.subtree_fold_end(index);
        self.show(line.start.saturating_sub(1)..line.end);
        self.show(line.start..end);
        let mut folds = Vec::new();
        let mut last = end;
        let below = self.subtree_end(index);
        for heading in self.outline.headings[index..]
            .iter()
            .take_while(|heading| heading.line.start < below)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            folds.push(heading.line.end..last);
            last = heading.line.start.saturating_sub(1);
        }
        self.hide_spans(folds);
    }

    fn hide_spans(&mut self, folds: Vec<Range<usize>>) {
        for fold in &folds {
            self.touch(fold);
        }
        self.folded.hide_all(folds);
    }

    /// `org-cycle-hide-archived-subtrees` over the headings that start in `range`: each
    /// subtree tagged `ARCHIVE` folds, and the headings inside it are passed over.
    fn hide_archived(&mut self, range: Range<usize>) {
        let mut folds = Vec::new();
        let mut index = 0;
        while index < self.outline.headings.len() {
            let heading = &self.outline.headings[index];
            if range.contains(&heading.line.start) && heading.archived {
                folds.push(heading.line.end..self.subtree_fold_end(index));
                let end = self.subtree_text_end(index);
                while index < self.outline.headings.len()
                    && self.outline.headings[index].line.start <= end
                {
                    index += 1;
                }
                continue;
            }
            index += 1;
        }
        self.hide_spans(folds);
    }

    /// `org-cycle-show-empty-lines` over `range`: before each heading that shows with two
    /// blank lines or more before it, the last blank line shows, from the line break that ends
    /// the one before it through the heading's stars.
    fn show_empty_lines(&mut self, range: Range<usize>) {
        let mut shown = Vec::new();
        for heading in &self.outline.headings {
            let Some(separator) = &heading.separator else {
                continue;
            };
            let stars_end = heading.line.start + heading.level;
            // The whole match, from the blank line's start to the space after the stars, lies
            // in the range.
            if separator.start < range.start || stars_end + 1 > range.end {
                continue;
            }
            if !self.hidden(stars_end) {
                shown.push(separator.end..stars_end);
            }
        }
        self.show_all(shown);
    }

    /// White space at the end of the text never hides.
    fn show_end(&mut self) {
        let end = self.text_end();
        self.show(end..self.len);
    }
}

#[cfg(test)]
mod tests;
