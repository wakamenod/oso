//! A review's two panes on its view thread (ADR 0122, step 11): each file's section laid out
//! as an old pane and a new one in step, so that row `n` of one is beside row `n` of the other,
//! and both panes' whole texts, built only while the UI shows them or is about to.
//!
//! Must not depend on: `app`, `dispatch`, git or the file system; this lays out what the view
//! thread holds.
//!
//! - The panes show whole files (ADR 0201): each file's header and notes go in both panes, then
//!   every unchanged line and the hunks' lines, with no hunk header and no gap row; a file with
//!   no unchanged lines to show (one whose open buffer may hold secrets, or whose new side has
//!   fewer lines than its hunks) keeps its hunks' headers, to tell them apart. Each pane shows
//!   its own side's lines, with the sign the unified text has: a hunk's paired lines, as
//!   refinement pairs them by likeness (ADR 0199), each beside its pair, and the lines between
//!   two pairs beside each other in order.
//! - A card goes in the pane of its side, under its line, and a hunk's or an outdated one in the
//!   new pane: the other pane holds filler rows as tall, so that the panes stay in step.
//! - The text is cut at the same file in both panes, by both panes' bytes together, so that the
//!   two hold about what the unified text does.
//! - Unchanged lines go in both panes row for row, each pane's numbered and highlighted by its
//!   own side.
//! - Each pane's lines take their sides' runs as the unified text's do (step 9), and when only
//!   those changed, a paint of both lays out nothing.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use oso_core::load::Reloaded;
use oso_core::review::{Hunk, RowKind, Rows, Shape, Side};
use oso_core::rope::Rope;
use oso_core::syntax::{Highlight, Highlights};

use super::State;
use super::assemble::assemble;
use super::cards::{Cards, Placing, Plan};
use super::context::{self, Around};
use super::file::{Laidout, section_in};
use super::listed;
use super::project::{self, Run};
use super::section::{self, Rendered, Shown, Writer};
use crate::review::refine::Refined;
use crate::review::{Content, Entry, Reading};

/// A pane's whole text, with what each of its lines is and its highlights.
pub(crate) type PaneText = (Reloaded, Rows, Highlights);

/// A file's section as the two panes show it: the old pane's, then the new one's.
pub(crate) struct Sides {
    pub(crate) old: Rendered,
    pub(crate) new: Rendered,
}

impl Sides {
    fn of(old: Writer, new: Writer) -> Sides {
        Sides {
            old: old.done(),
            new: new.done(),
        }
    }
}

impl Laidout for Sides {
    fn cards(&self) -> bool {
        self.old.cards || self.new.cards
    }

    fn cut(&self) -> bool {
        self.old.cut || self.new.cut
    }

    /// The bytes both panes hold, which the review's text limit counts together, so that the
    /// panes hold no more than the unified text does.
    fn len(&self) -> usize {
        self.old.held() + self.new.held()
    }
}

/// What the view keeps of the panes: whether it builds them, whether it must build them though
/// nothing else changed, and the texts it built last, which the next are compared with. A pane's
/// text always goes to the UI whole, so whether it held invalid bytes needs no keeping.
#[derive(Default)]
pub(super) struct Panes {
    on: bool,
    dirty: bool,
    pub(super) texts: [Rope; 2],
    /// The last texts' rows and highlights, old pane then new, for a paint (step 9).
    last: Option<[(Rows, Highlights); 2]>,
    /// Each file's panes in the last texts that show lines, with where each pane's section
    /// starts in decoded bytes.
    placed: Vec<Placed>,
}

/// A file's panes in the last texts: its path, where each pane's section starts, and both.
type Placed = (Box<[u8]>, [usize; 2], Arc<Sides>);

/// Both panes' rows and highlights, old then new, for texts that did not change.
pub(crate) type PanePaint = [(Rows, Highlights); 2];

/// Writes a filler row into whichever of `old` and `new` has fewer, until they have as many.
fn pad(old: &mut Writer, new: &mut Writer) {
    while old.rows() < new.rows() {
        old.line(RowKind::Filler, &[]);
    }
    while new.rows() < old.rows() {
        new.line(RowKind::Filler, &[]);
    }
}

/// Writes `note` into both panes.
fn note(old: &mut Writer, new: &mut Writer, note: &str) {
    old.note(note);
    new.note(note);
}

/// Writes a side's line, a run of its lines numbered from its own first line, which a card or
/// a filler row before it ends.
struct SideLines {
    side: Side,
    hunk: usize,
    first: u32,
    /// The pane's rows just after its last line of this side, if none came after it since.
    after: Option<usize>,
    /// Whether its last line was paired with the other side's (ADR 0199).
    paired: bool,
}

impl SideLines {
    fn write(
        &mut self,
        writer: &mut Writer,
        (number, paired): (u32, bool),
        line: &[u8],
        refined: &[Range<u32>],
    ) {
        if self.after != Some(writer.rows()) || self.paired != paired {
            self.first = number;
        }
        self.paired = paired;
        let (sign, highlight) = match self.side {
            Side::Old => (b"-", Highlight::DiffRemoved),
            Side::New => (b"+", Highlight::DiffAdded),
        };
        let (text, _) = section::without_ending(line);
        let kind = RowKind::Lines {
            hunk: self.hunk,
            side: self.side,
            first: self.first,
            paired,
        };
        writer.side_line(
            kind,
            (self.side, number),
            (sign, text),
            Some(highlight),
            refined,
        );
        self.after = Some(writer.rows());
    }
}

/// The rows a hunk's lines take in the panes, each a removed line's index or none, an added
/// line's or none, and whether the two are paired (ADR 0199): each pair on a row of its own,
/// and the lines between two pairs, which pair with nothing, beside each other in order, the
/// shorter side's run padded with filler rows.
fn rows_of(
    hunk: &Hunk,
    pairs: impl Iterator<Item = (usize, usize)>,
) -> Vec<(Option<usize>, Option<usize>, bool)> {
    let (removed, added) = (hunk.removed.len(), hunk.added.len());
    let mut rows = Vec::with_capacity(removed.max(added));
    let (mut old, mut new) = (0, 0);
    let ends = pairs
        .filter(|&(i, j)| i < removed && j < added)
        .map(Some)
        .chain([None]);
    for pair in ends {
        let (to_old, to_new) = pair.unwrap_or((removed, added));
        let (to_old, to_new) = (to_old.max(old), to_new.max(new));
        for at in 0..(to_old - old).max(to_new - new) {
            let side = |from: usize, to: usize| Some(from + at).filter(|&line| line < to);
            rows.push((side(old, to_old), side(new, to_new), false));
        }
        if let Some((i, j)) = pair.filter(|&(i, j)| i >= old && j >= new) {
            rows.push((Some(i), Some(j), true));
            (old, new) = (i + 1, j + 1);
        } else {
            (old, new) = (to_old, to_new);
        }
    }
    rows
}

/// A hunk's header in both panes when `said` is given, what was decided of it, then its removed
/// and added lines beside each other, each line's cards under it in its own pane, and the
/// hunk's cards in the new pane.
fn hunk(
    (old, new): (&mut Writer, &mut Writer),
    plan: &mut Plan,
    (index, hunk): (usize, &Hunk),
    (said, refined): (Option<&str>, &Refined),
) {
    if let Some(said) = said {
        let header = crate::review::hunk_header(hunk);
        for writer in [&mut *old, &mut *new] {
            writer.line(
                RowKind::Hunk { hunk: index },
                &[
                    (header.as_bytes(), Some(Highlight::DiffHunkHeader)),
                    (said.as_bytes(), Some(Highlight::Decided)),
                ],
            );
        }
    }
    let mut sides = [Side::Old, Side::New].map(|side| SideLines {
        side,
        hunk: index,
        first: 0,
        after: None,
        paired: false,
    });
    let [old_lines, new_lines] = &mut sides;
    for (at_old, at_new, paired) in rows_of(hunk, refined.pairs(index)) {
        let number =
            |start: u32, at: usize| start.saturating_add(u32::try_from(at).unwrap_or(u32::MAX));
        if let Some(at) = at_old {
            let spans = refined.line(index, Side::Old, at);
            let line = &hunk.removed[at];
            old_lines.write(old, (number(hunk.old_start, at), paired), line, spans);
        }
        if let Some(at) = at_new {
            let spans = refined.line(index, Side::New, at);
            let line = &hunk.added[at];
            new_lines.write(new, (number(hunk.new_start, at), paired), line, spans);
        }
        pad(old, new);
        if let Some(at) = at_old {
            plan.after_line(old, Side::Old, number(hunk.old_start, at));
        }
        if let Some(at) = at_new {
            plan.after_line(new, Side::New, number(hunk.new_start, at));
        }
        pad(old, new);
    }
    plan.after_hunk(new, index);
    pad(old, new);
}

/// The unchanged lines before hunk `index`, or after the last, in both panes: each pane's
/// numbered and highlighted by its own side, row for row.
fn context_in_both((old, new): (&mut Writer, &mut Writer), at: (&[Hunk], usize), around: &Around) {
    context::write(old, at, around, Side::Old);
    context::write(new, at, around, Side::New);
    pad(old, new);
}

/// The shape of a text reading.
fn shape_of(reading: &Reading) -> Option<&Arc<Shape>> {
    match &reading.content {
        Content::Text { shape, .. } => Some(shape),
        _ => None,
    }
}

/// The panes of `reading` with its comments, given the bytes the review's text has `room` for,
/// as [`section::render`] lays out its section.
pub(crate) fn render(reading: &Reading, room: usize, shown: &Shown) -> Sides {
    let entry = &reading.entry;
    let cards = shown.cards;
    let (mut old, mut new) = (Writer::new(&entry.path), Writer::new(&entry.path));
    for writer in [&mut old, &mut new] {
        section::header(writer, entry, reading.counts(), cards, shape_of(reading));
    }
    let shape = shape_of(reading);
    let placing = Placing::of(shape, cards, shown.placed);
    let shape = shape.map(|shape| &**shape);
    let mut plan = Plan::new(&cards.comments, shape, placing, shown.folded, room);
    if room == 0 {
        note(
            &mut old,
            &mut new,
            "not shown: the review's text is past its limit",
        );
        if !matches!(reading.content, Content::Withheld) {
            plan.rest(&mut new);
        }
        pad(&mut old, &mut new);
        return Sides::of(old, new);
    }
    match (&reading.content, shape_of(reading)) {
        (Content::Text { refined, .. }, Some(shape)) => {
            for writer in [&mut old, &mut new] {
                section::ending_notes(writer, shape.hunks());
            }
            if let Some(dropped) = section::dropped_note(cards) {
                note(&mut old, &mut new, &dropped);
            }
            if shown.cut_short {
                note(
                    &mut old,
                    &mut new,
                    "comments not carried in time: some show as outdated",
                );
            }
            plan.outdated(&mut new);
            pad(&mut old, &mut new);
            let hunks = shape.hunks();
            // Whole files: every unchanged line, and no hunk header between, which only a file
            // with no unchanged lines to show keeps, to tell its hunks apart (ADR 0201).
            let whole = (shown.context).map(|around| Around {
                whole: true,
                ..around
            });
            for (index, at) in hunks.iter().enumerate() {
                if let Some(around) = &whole {
                    context_in_both((&mut old, &mut new), (hunks, index), around);
                }
                let said = cards.decided(shape, index);
                let header = whole.is_none().then_some(said.as_str());
                hunk(
                    (&mut old, &mut new),
                    &mut plan,
                    (index, at),
                    (header, refined),
                );
            }
            if let Some(around) = &whole {
                context_in_both((&mut old, &mut new), (hunks, hunks.len()), around);
            }
            plan.rest(&mut new);
        }
        (content, _) => {
            if let Some(text) = section::content_note(entry, content) {
                note(&mut old, &mut new, &text);
            }
            // A file that may hold secrets shows only how many comments it has.
            if !matches!(content, Content::Withheld) {
                plan.rest(&mut new);
            }
        }
    }
    pad(&mut old, &mut new);
    Sides::of(old, new)
}

/// The panes of a file listed and not read yet: its header and a note in both.
pub(crate) fn unread(entry: &Entry, cards: &Cards) -> Sides {
    Sides {
        old: section::unread(entry, cards),
        new: section::unread(entry, cards),
    }
}

/// The panes of a file that left the review with comments on it: its header in both, and its
/// cards, outdated, in the new pane, as [`section::gone`] lays it out.
pub(crate) fn gone(path: &[u8], cards: &Cards, room: usize, folded: bool, withheld: bool) -> Sides {
    let new = section::gone(path, cards, room, folded, withheld);
    let mut old = Writer::new(path);
    let header = (new.bytes.split(|byte| *byte == b'\n').next()).unwrap_or_default();
    old.line(RowKind::File, &[(header, Some(Highlight::DiffFileHeader))]);
    let lines = new.section.lines();
    for _ in 1..lines {
        old.line(RowKind::Filler, &[]);
    }
    Sides {
        old: old.done(),
        new,
    }
}

impl State {
    /// Builds the panes from now on, or no more: the first text after it is told to build them,
    /// the first time or again, holds them whatever else changed.
    pub(super) fn show_panes(&mut self, on: bool) {
        // Asked for again, as the UI dropped them: the next text holds them too.
        if on {
            self.panes.dirty = true;
        }
        if !on && self.panes.on {
            // What they were laid out from goes too: the panes are kept only while built.
            self.panes = Panes::default();
            let files = self.files.values_mut().map(|file| &mut file.rendered.panes);
            let gone = self.gone.values_mut().map(|gone| &mut gone.rendered.panes);
            for kept in files.chain(gone) {
                *kept = None;
            }
        }
        let was = self.panes.on;
        self.panes.on = on;
        // The old pane shows the old side's context, whose runs are wanted only while it shows.
        if was != on {
            for path in self.order.clone() {
                self.context_shown(&path);
            }
        }
    }

    /// Whether the panes are built.
    pub(super) fn panes_on(&self) -> bool {
        self.panes.on
    }

    /// Both panes' rows and highlights with the runs of the files in `changed` laid over them
    /// again, the rest shared: a paint that lays out nothing (step 9). `None` while the panes
    /// are not built, when they will be laid out anew, or when nothing in them changed.
    pub(super) fn panes_paint(&mut self, changed: &HashSet<Box<[u8]>>) -> Option<Box<PanePaint>> {
        if !self.panes.on || self.dirty || self.panes.dirty || changed.is_empty() {
            return None;
        }
        let last = self.panes.last.as_mut()?;
        let mut painted = false;
        for (path, starts, pair) in &self.panes.placed {
            if changed.contains(path) {
                let sides = self.highlighting.sides(path);
                project::paint(&mut last[0].1, starts[0], &pair.old, sides);
                project::paint(&mut last[1].1, starts[1], &pair.new, sides);
                painted = true;
            }
        }
        painted.then(|| Box::new(last.clone()))
    }

    /// Both panes' whole texts, laid out from each file's panes, those changed laid out again:
    /// `None` while the panes are not built, or when nothing in them changed.
    pub(super) fn panes_text(&mut self) -> Option<Box<[PaneText; 2]>> {
        if !self.panes.on || !(self.dirty || self.panes.dirty) {
            return None;
        }
        self.panes.dirty = false;
        let said = self.said_now();
        let title = Arc::new(Sides {
            old: section::title(&self.title, self.message.as_deref(), &said),
            new: section::title(&self.title, self.message.as_deref(), &said),
        });
        let mut size = title.len();
        let mut pairs = vec![title];
        let mut paths = vec![None];
        let folded = self.folded;
        for path in &self.order {
            let Some(file) = self.files.get_mut(path) else {
                continue;
            };
            if self.filtering.leaves_out(path, &file.judged) {
                continue;
            }
            let room = self.max_text.saturating_sub(size);
            let mut kept = file.rendered.panes.take();
            let pair = section_in(&mut kept, room, || file.render_panes(room, folded));
            file.rendered.panes = kept;
            size += pair.len();
            pairs.push(pair);
            paths.push(Some(path.clone()));
        }
        for (path, gone) in listed::in_order(&mut self.gone) {
            if self.filtering.leaves_out(path, &gone.judged) {
                continue;
            }
            let room = self.max_text.saturating_sub(size);
            let (cards, withheld) = (&gone.cards, gone.withheld);
            let pair = section_in(&mut gone.rendered.panes, room, || {
                self::gone(path, cards, room, folded, withheld)
            });
            size += pair.len();
            pairs.push(pair);
        }
        let runs = self.lay_pane_runs(&pairs, paths);
        let olds: Vec<&Rendered> = pairs.iter().map(|pair| &pair.old).collect();
        let news: Vec<&Rendered> = pairs.iter().map(|pair| &pair.new).collect();
        let mut texts =
            [olds, news]
                .into_iter()
                .zip(runs)
                .enumerate()
                .map(|(side, (sections, runs))| {
                    let built = assemble(&sections, &runs, &self.panes.texts[side]);
                    self.panes.texts[side] = built.rope;
                    (built.text, built.rows, built.highlights)
                });
        let (Some(old), Some(new)) = (texts.next(), texts.next()) else {
            return None;
        };
        self.panes.last = Some([
            (old.1.clone(), old.2.clone()),
            (new.1.clone(), new.2.clone()),
        ]);
        Some(Box::new([old, new]))
    }

    /// Each pane's sections' runs with their file's sides' merged in, or none for one that
    /// keeps its own, and where each file's panes that show lines start, for a paint.
    fn lay_pane_runs(
        &mut self,
        pairs: &[Arc<Sides>],
        paths: Vec<Option<Box<[u8]>>>,
    ) -> [Vec<Option<Vec<Run>>>; 2] {
        self.panes.placed.clear();
        let mut runs = [Vec::new(), Vec::new()];
        let mut starts = [0, 0];
        let paths = paths.into_iter().chain(std::iter::repeat_with(|| None));
        for (pair, path) in pairs.iter().zip(paths) {
            let panes = [&pair.old, &pair.new];
            let lines = panes.iter().any(|pane| !pane.slots.is_empty());
            let sides = match &path {
                Some(path) if lines => self.highlighting.sides(path),
                _ => [None, None],
            };
            for (side, pane) in panes.into_iter().enumerate() {
                runs[side].push(project::section_runs(pane, sides));
            }
            if let Some(path) = path.filter(|_| lines) {
                self.panes.placed.push((path, starts, Arc::clone(pair)));
            }
            starts[0] += pair.old.decoded;
            starts[1] += pair.new.decoded;
        }
        runs
    }
}

#[cfg(test)]
#[path = "panes_tests.rs"]
mod tests;
