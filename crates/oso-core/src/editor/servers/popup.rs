//! The completion popup at point (ADR 0138, Completion in the buffer, step 9), as Corfu's: the
//! completions a server offered for the word before the selected window's primary cursor,
//! matched against that word as it is typed, at most [`COMPLETION_POPUP_ROWS`] shown under or over its
//! row, and the selected one inserted at the cursors that share the word.
//!
//! Must not depend on: `command` or `keymap`, or the host's servers, threads or I/O; the host
//! asks the server and hands over the answer, and the popup's keys are the dispatcher's.
//!
//! - The identifier before the cursor is whole grapheme clusters whose first character is
//!   alphanumeric or `_`; it is what is matched, and the popup closes once the cursor is no
//!   longer at its end. What an item replaces starts where the server's first edit does, if
//!   it is on the cursor's line and near it, else at the identifier.
//! - What is matched is an item's `filterText`, else its label, by ADR 0076's matcher, in the
//!   server's order. A row shows the label, then its kind and detail as its annotation, each
//!   cut to what a row can show, its runs of blanks as one, so that no server's text passes as
//!   oso's own.
//! - An item's range is kept only on the cursor's line, around it, and within
//!   [`WORD_BYTES_MAX`] of it: a server's range elsewhere would edit text out of view.
//! - The word and the ranges follow every edit (`Editor::answers_follow`), each offset once;
//!   a reload closes the popup. An item's edits besides its own are mapped only when it goes in.
//! - Inserting replaces what the item covers at the primary cursor, and the word at each other
//!   cursor whose word before it is the same, with the item's edits besides its own, in one
//!   edit. With no word typed, only the primary's. That is `insert`'s, and those edits, from the
//!   answer or the item's resolve (step 9b), are `extra`'s.
//! - It offers the values of a snippet's stop that is a choice too (`choices`, ADR 0379).
//! - What a closed popup or a dropped answer held is freed on the completion worker.
//! - Nothing of an item reaches a log; `Debug` gives counts.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use crate::buffer::{Buffer, BufferId};
use crate::complete::{Candidate, Candidates};
use crate::frame::{Anchor, FloatRegions, at_px};
use crate::rope::Rope;
use crate::selection::{OffsetEdit, follow_sorted};
use crate::sum_tree::Bias;
use crate::window::{Screen, WindowId};

use super::super::Editor;
use super::jumps::AskAt;

/// The most rows of completions the popup shows.
pub const COMPLETION_POPUP_ROWS: usize = 10;

/// The most columns of text the popup shows, and no more than half the window's.
pub const COMPLETION_POPUP_COLUMNS: usize = 60;

/// The columns of text the popup has at least while a row shown can go in by its name alone, for
/// the row that names the key for that.
const COMPLETION_POPUP_NAMED_COLUMNS: usize = 15;

/// And while a snippet is filled in, for what `TAB` does on that row: `TAB next`, or `TAB insert` once
/// the person moved in the list.
const COMPLETION_POPUP_TAB_COLUMNS: usize = 10;

/// The longest word before the cursor looked at, and the farthest a server's range reaches
/// from the cursor, in bytes.
const WORD_BYTES_MAX: usize = 256;

/// The most bytes of a label or an annotation a row keeps: more than [`COMPLETION_POPUP_COLUMNS`] show.
const SHOWN_BYTES_MAX: usize = 4 * COMPLETION_POPUP_COLUMNS;

/// What a completion is, as far as it changes what goes in (ADR 0379).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompletionPopupKind {
    /// A function, whose name alone goes in after a C or C++ `&` that takes its address.
    Function,
    /// A template, such as a loop, which has no name to go in alone.
    Template,
    #[default]
    Other,
}

/// A completion as the popup shows and inserts it: its label, its kind and detail as one
/// annotation, what is matched, the text it inserts, and the range of the answer's text it
/// replaces, if the server gave one. `Debug` says nothing of it.
#[derive(Default)]
pub struct CompletionPopupItem {
    pub label: Box<str>,
    pub annotation: Box<str>,
    pub filter: Option<Box<str>>,
    pub text: Box<str>,
    /// The stops of `text` if it is a snippet's, each the ranges of `text` it has, the last where it
    /// ends (ADR 0379); none for any other item.
    pub stops: Box<[Vec<Range<usize>>]>,
    /// What those of its stops that are a choice offer, by their place in `stops`, ascending (ADR 0379).
    pub choices: Box<[(usize, Vec<String>)]>,
    /// Whether it is a function's or a template's, which go in by rules of their own (ADR 0379).
    pub kind: CompletionPopupKind,
    /// Whether the lines of `text` go in as they are, not with the indentation of where it goes.
    pub as_is: bool,
    /// Whether it is a snippet of the person's own, not a server's (ADR 0383): it leads the list where its
    /// word starts with what is typed, and is never resolved.
    pub own: bool,
    pub range: Option<Range<usize>>,
    /// Its edits besides its own, in the same text, such as an added `use` line (step 9b).
    pub extra: Vec<(Range<usize>, Box<str>)>,
}

impl fmt::Debug for CompletionPopupItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompletionPopupItem")
            .finish_non_exhaustive()
    }
}

/// What the host hands over of an answer: its ask's serial, by which an item's resolve names
/// it, where it was asked, the revision of the text its items' ranges are in, its items in the
/// server's order, whether the server said the list is incomplete, so that typing asks
/// again (step 9b), and whether `C-M-i` asked, which inserts a sole match or the matches'
/// common prefix first (ADR 0238).
#[derive(Debug)]
pub struct CompletionPopupAnswer {
    pub serial: u64,
    pub at: AskAt,
    pub revision: u64,
    pub items: Vec<CompletionPopupItem>,
    pub incomplete: bool,
    pub invoked: bool,
}

/// An item's edits besides its own, as given, in the text of the revision with them: mapped
/// only when the item goes in, as only one item ever does.
type Extras = Option<(u64, Vec<(Range<usize>, Box<str>)>)>;

/// The open popup. `Debug` gives counts.
pub struct CompletionPopup {
    window: WindowId,
    buffer: BufferId,
    /// The offsets the popup follows through each edit, ascending and each once: where the
    /// identifier and the replaced text start, and the items' ranges' ends.
    followed: Vec<usize>,
    /// Where the identifier starts and where an item with no range of its own replaces from,
    /// as places in `followed`.
    ident: usize,
    start: usize,
    /// What each item inserts, and its range as places in `followed`.
    inserts: Vec<Insert>,
    /// What is matched, by item.
    matched: Candidates,
    /// What each row shows, by item.
    shown: Arc<[Candidate]>,
    /// The answer's ask's serial, and whether the answer said the list is incomplete.
    serial: u64,
    incomplete: bool,
    /// Each item's edits besides its own, by item.
    extras: Vec<Extras>,
    /// The item whose resolve was asked for last.
    resolving: Option<usize>,
    /// The buffer's revision when the person last moved in the list: a word typed on since counts
    /// as not moved.
    moved: Option<u64>,
    /// It offers the values of the stop the cursors are at, and not a server's items ([`choices`]).
    choice: bool,
}

impl fmt::Debug for CompletionPopup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CompletionPopup")
            .field("items", &self.inserts.len())
            .field("matches", &self.matched.len())
            .finish_non_exhaustive()
    }
}

impl CompletionPopup {
    /// How many items match the word.
    pub fn len(&self) -> usize {
        self.matched.len()
    }

    /// Whether none matches.
    pub fn is_empty(&self) -> bool {
        self.matched.is_empty()
    }

    /// Whether the server said its list is incomplete, so that typing asks again.
    pub fn incomplete(&self) -> bool {
        self.incomplete
    }

    /// The rows shown, at most [`COMPLETION_POPUP_ROWS`] from the first in view: each item's label and
    /// annotation, and whether it is selected.
    pub fn rows(&self) -> impl Iterator<Item = (bool, &Candidate)> {
        let selected = self.matched.selected();
        self.matched
            .shown(COMPLETION_POPUP_ROWS)
            .filter_map(move |(place, _)| {
                let item = self.matched.item_at(place)?;
                Some((selected == Some(place), self.shown.get(item)?))
            })
    }

    /// Whether a row shown puts in more than a name it has.
    fn names_a_row(&self) -> bool {
        (self.matched.shown(COMPLETION_POPUP_ROWS))
            .filter_map(|(place, _)| self.inserts.get(self.matched.item_at(place)?))
            .any(Insert::has_name)
    }

    /// The parts of a row's label that matched the word, as byte ranges, into `out`.
    pub fn highlights(&self, row: &Candidate, out: &mut Vec<Range<usize>>) {
        self.matched.query().highlights(row, out);
    }
}

impl Editor {
    /// The completion popup, while one is open.
    pub fn completion_popup(&self) -> Option<&CompletionPopup> {
        self.servers.popup.as_ref()
    }

    /// Opens the popup for `answer`, if nothing moved since it was asked: the selected window
    /// shows its buffer at the revision asked about with the primary cursor where it was, no
    /// prompt is open, and the buffer does not hold secrets. A popup that was open closes.
    /// When no popup was open, it does not open for one match that is the word as typed, as
    /// `corfu-auto` does not and `completion-at-point` says `Sole match` (ADR 0236). An answer
    /// `C-M-i` asked for inserts a sole match, or the matches' common prefix first (ADR 0238).
    ///
    /// # Errors
    ///
    /// `Some("No completions")` with nothing to show, `Some("Sole match")` with only the word
    /// itself, or `None` for a stale answer, which says nothing.
    pub fn open_completion_popup(
        &mut self,
        mut answer: CompletionPopupAnswer,
    ) -> Result<(), Option<&'static str>> {
        let was_open = self.servers.popup.is_some();
        self.close_completion_popup();
        self.servers.resolve_inserted = None;
        let invoked = answer.invoked;
        let (window, buffer) = self.current();
        let cursor = window.selections.primary().cursor;
        let stale = window.buffer() != answer.at.buffer
            || buffer.revision() != answer.at.revision
            || cursor != answer.at.offset
            || self.prompt().is_some()
            || buffer.is_secret();
        if !stale && names_a_member(buffer.text(), cursor) {
            answer.items.retain(|item| !item.own);
        }
        if stale || answer.items.is_empty() {
            self.free_on_the_worker(Box::new(answer.items));
            return Err((!stale).then_some("No completions"));
        }
        let mode = buffer.mode().name();
        let mut popup = popup_of(buffer, (window.id(), cursor), answer);
        let text = buffer.text();
        let word = text_of(text, popup.followed[popup.ident]..cursor);
        popup.matched.set_input_with(&word, None);
        popup.matched.prefix_first();
        chosen_first(&mut popup, &mut self.servers.history, mode);
        if popup.matched.is_empty() {
            self.free_on_the_worker(Box::new(popup));
            return Err(Some("No completions"));
        }
        // An open popup kept its sole exact match as the word was typed on to it; a new one
        // has nothing to complete.
        let sole_exact = popup.matched.len() == 1
            && popup.matched.get(0).is_some_and(|only| only.text() == word);
        // `C-M-i` still puts in what a snippet has after its name (ADR 0379), and the list opens over the
        // whole word of the person's own (ADR 0383).
        let more = (popup.matched.item_at(0))
            .and_then(|item| popup.inserts.get(item))
            .is_some_and(|insert| insert.own || (invoked && insert.has_more()));
        if !was_open && sole_exact && !more {
            self.free_on_the_worker(Box::new(popup));
            return Err(Some("Sole match"));
        }
        self.servers.popup = Some(popup);
        if invoked {
            self.complete_invoked();
        }
        self.fit_completion_preview();
        Ok(())
    }

    /// Moves the popup's selection `by` rows, from the last to the first and back, as
    /// `corfu-cycle` does.
    pub fn completion_popup_move(&mut self, by: isize) {
        let revision = self.current().1.revision();
        let Some(popup) = &mut self.servers.popup else {
            return;
        };
        let len = popup.matched.len();
        if len == 0 {
            return;
        }
        let at = popup.matched.selected().unwrap_or(0);
        let len = isize::try_from(len).unwrap_or(isize::MAX);
        let to = (isize::try_from(at).unwrap_or(0) + by).rem_euclid(len);
        popup.matched.select(usize::try_from(to).unwrap_or(0));
        popup.matched.keep_in_view(COMPLETION_POPUP_ROWS);
        popup.moved = Some(revision);
        self.fit_completion_preview();
    }

    /// Closes the popup, if one is open, and its preview with it, which inserts nothing; what
    /// it held is freed on the completion worker.
    pub fn close_completion_popup(&mut self) {
        self.servers.preview = None;
        if let Some(popup) = self.servers.popup.take() {
            self.free_on_the_worker(Box::new(popup));
        }
    }

    /// After a command: the popup follows the identifier as it is typed, matching it again, and
    /// closes once the cursor is not at its end, another window or buffer shows, a prompt
    /// opened, or nothing matches.
    pub fn follow_completion_popup(&mut self) {
        let Some(popup) = &self.servers.popup else {
            return;
        };
        if popup.choice {
            self.follow_choices();
            return;
        }
        let (window, buffer) = self.current();
        let cursor = window.selections.primary().cursor;
        let ident = popup.followed.get(popup.ident).copied();
        let kept = window.id() == popup.window
            && window.buffer() == popup.buffer
            && self.prompt().is_none()
            && ident.is_some_and(|ident| {
                ident <= cursor
                    && cursor - ident <= WORD_BYTES_MAX
                    && word_start(buffer.text(), cursor) == ident
            });
        let (true, Some(ident)) = (kept, ident) else {
            self.close_completion_popup();
            return;
        };
        let word = text_of(buffer.text(), ident..cursor);
        let mode = buffer.mode().name();
        let Some(popup) = &mut self.servers.popup else {
            return;
        };
        popup.matched.set_input_with(&word, None);
        popup.matched.prefix_first();
        chosen_first(popup, &mut self.servers.history, mode);
        if popup.matched.is_empty() {
            self.close_completion_popup();
        }
        self.fit_completion_preview();
    }

    /// Where the popup goes over the selected window's text area, as `screen` shows the window
    /// ([`Editor::screen`]): under or over the cursor's row, at its pixel edge, its text from where the replaced
    /// text starts while that is on the cursor's row, as many rows as match, at most
    /// [`COMPLETION_POPUP_ROWS`], a row under them ([`FloatRegions::keys_row`]) while one can go in by
    /// its name alone or a snippet is filled in (ADR 0379), and as wide as the rows shown need, at most [`COMPLETION_POPUP_COLUMNS`] and half
    /// the area.
    pub fn completion_popup_regions(&self, screen: &Screen) -> Option<FloatRegions> {
        let popup = self.completion_popup()?;
        let (window, buffer) = self.current();
        let area = self.tiled_regions().text;
        let display = buffer.drawn();
        let cell = |offset| {
            let point = display.offset_to_display_point(offset);
            crate::frame::cursor_rect(area, screen, point, 1)
        };
        let cursor = cell(window.selections.primary().cursor)?;
        let start = popup
            .followed
            .get(popup.start)
            .and_then(|start| cell(*start));
        let column = start
            .filter(|start| start.row == cursor.row)
            .map_or(cursor.column, |start| start.column);
        let widest = popup
            .rows()
            .map(|(_, row)| {
                let label = crate::minibuffer::cells_of(row.text());
                let note = crate::minibuffer::cells_of(row.annotation());
                label + if note > 0 { 2 + note } else { 0 }
            })
            .max()
            .unwrap_or(0);
        let named = popup.names_a_row();
        let filling = self.snippet_filling();
        let least = match (named, filling) {
            (true, true) => COMPLETION_POPUP_TAB_COLUMNS + 2 + COMPLETION_POPUP_NAMED_COLUMNS,
            (true, false) => COMPLETION_POPUP_NAMED_COLUMNS,
            (false, true) => COMPLETION_POPUP_TAB_COLUMNS,
            (false, false) => 1,
        };
        let keys = named || filling;
        let widest = widest.max(least);
        let columns = widest.clamp(1, COMPLETION_POPUP_COLUMNS.min((area.columns / 2).max(1)));
        let rows = popup.len().min(COMPLETION_POPUP_ROWS) + usize::from(keys);
        // At the pixel edges of the cursor's row, as the screen places it (ADR 0246).
        let index = cursor.row - area.row;
        let (top, height) = screen.span_px(index..index + 1)?;
        // Under the cursor's pixels on a scaled line, whose cells are wider.
        let scaled = screen.rows().get(index).is_some_and(|row| row.scaled);
        let cells = self.row_heights().base_cells(column - area.column, scaled);
        let anchor = Anchor {
            top,
            height,
            column: area.column + cells,
        };
        let mut regions = at_px(area, (anchor, self.row_heights().base()), (rows, columns))?;
        // The key's row, where the items leave it one.
        if keys && regions.outer.rows == rows {
            regions.inner.rows -= 1;
        }
        Some(regions)
    }

    /// Moves the popup's word and its items' ranges in `buffer` through an edit's `steps`, as
    /// the cursors move: each offset once a step.
    pub(in crate::editor) fn completion_popup_follows(
        &mut self,
        buffer: BufferId,
        steps: &[Vec<OffsetEdit>],
    ) {
        let Some(popup) = &mut self.servers.popup else {
            return;
        };
        if popup.buffer != buffer {
            return;
        }
        for edits in steps {
            follow_sorted(&mut popup.followed, edits, Bias::Left);
        }
    }

    /// `buffer` was read again: a popup over it no longer knows its word, and closes.
    pub(in crate::editor) fn completion_popup_reloaded(&mut self, buffer: BufferId) {
        if self
            .completion_popup()
            .is_some_and(|popup| popup.buffer == buffer)
        {
            self.close_completion_popup();
        }
    }
}

/// Whether the word before `cursor` names a member of what is before it, `a.b`, `A::b` or `a->b`, where
/// no snippet of the person's own belongs (ADR 0383).
fn names_a_member(text: &Rope, cursor: usize) -> bool {
    let start = word_start(text, cursor);
    let before = text_of(text, start.saturating_sub(2)..start);
    before.ends_with('.') || before.ends_with("::") || before.ends_with("->")
}

/// The ranges of `answer`'s items in `buffer`'s text now, each kept only on the line of
/// `cursor`, around it and near it.
type Spans = Vec<Option<(usize, usize)>>;

fn ranges_now(buffer: &Buffer, cursor: usize, answer: &CompletionPopupAnswer) -> Spans {
    let text = buffer.text();
    let line = text.line_start(text.offset_to_point(cursor).row);
    // A range of the answer's text in the text now, kept only on the cursor's line, around
    // it and near it.
    let near = |range: &Range<usize>| {
        let start = moved_to(buffer, answer.revision, range.start)?;
        let end = moved_to(buffer, answer.revision, range.end)?;
        let around = line <= start
            && start <= cursor
            && cursor <= end
            && cursor - start <= WORD_BYTES_MAX
            && end - cursor <= WORD_BYTES_MAX
            && !text_holds(text, start..end, '\n');
        around.then_some((start, end))
    };
    let ranges: Spans = (answer.items.iter())
        .map(|item| item.range.as_ref().and_then(near))
        .collect();
    ranges
}

/// Puts the items `history` holds for `mode` first in `popup`'s matches (ADR 0295), and before them the
/// person's own snippets that start with the word (ADR 0383).
fn chosen_first(popup: &mut CompletionPopup, history: &mut CompletionHistories, mode: &str) {
    if let Some(scores) = history.scores(mode) {
        let shown = &popup.shown;
        popup
            .matched
            .chosen_first(|item| scores.get(shown.get(item)?.text()).copied());
    }
    let inserts = &popup.inserts;
    popup
        .matched
        .own_first(|item| inserts.get(item).is_some_and(|insert| insert.own));
}

/// The popup over `answer` in `buffer`, shown by the window `window` with its primary cursor at
/// `cursor`: the identifier and the replaced text's start, the items' ranges kept only on the
/// cursor's line, around it and near it, their edits besides their own as given, and what is
/// matched and shown of each.
fn popup_of(
    buffer: &Buffer,
    (window, cursor): (WindowId, usize),
    answer: CompletionPopupAnswer,
) -> CompletionPopup {
    let buffer_id = answer.at.buffer;
    let text = buffer.text();
    let ident = word_start(text, cursor);
    let mut ranges = ranges_now(buffer, cursor, &answer);
    let start = (ranges.iter().flatten().next())
        .map_or(ident, |(start, _)| *start)
        .min(ident);
    let line = text.line_start(text.offset_to_point(ident).row);
    let before = text_of(text, line.max(ident.saturating_sub(WORD_BYTES_MAX))..ident);
    if before.ends_with('-') {
        for (item, range) in answer.items.iter().zip(&mut ranges) {
            let typed = typed_before(&item.label, &before);
            if range.is_none() && typed > 0 {
                *range = Some((ident - typed, cursor));
            }
        }
    }
    let mut followed: Vec<usize> = [ident, start]
        .into_iter()
        .chain(
            ranges
                .iter()
                .flatten()
                .flat_map(|(start, end)| [*start, *end]),
        )
        .collect();
    followed.sort_unstable();
    followed.dedup();
    let place = |offset: usize| followed.binary_search(&offset).unwrap_or(0);
    let mut inserts = Vec::with_capacity(answer.items.len());
    let mut matched = Vec::with_capacity(answer.items.len());
    let mut shown = Vec::with_capacity(answer.items.len());
    let mut extras_at = Vec::with_capacity(answer.items.len());
    for (item, range) in answer.items.into_iter().zip(ranges) {
        let label = shown_text(&item.label);
        matched.push(Candidate::new(item.filter.unwrap_or(item.label), "", ""));
        shown.push(Candidate::unmatched(label, shown_text(&item.annotation)));
        inserts.push(Insert {
            text: item.text,
            stops: item.stops,
            choices: item.choices,
            kind: item.kind,
            as_is: item.as_is,
            own: item.own,
            range: range.map(|(start, end)| (place(start), place(end))),
        });
        // The person's own has none, which is known: no server is asked.
        let known = item.own || !item.extra.is_empty();
        extras_at.push(known.then_some((answer.revision, item.extra)));
    }
    let (ident, start) = (place(ident), place(start));
    CompletionPopup {
        window,
        buffer: buffer_id,
        ident,
        start,
        followed,
        inserts,
        matched: Candidates::in_given_order(matched.into()),
        shown: shown.into(),
        serial: answer.serial,
        incomplete: answer.incomplete,
        moved: None,
        choice: false,
        extras: extras_at,
        resolving: None,
    }
}

mod choices;
mod expand;
mod extra;
mod history;
mod insert;
mod lines;
mod mouse;
mod named;
mod preview;
mod text;
mod typed;
mod value;

use insert::Insert;
use text::{moved_to, others_with_word, shown_text, text_holds, text_of, typed_before, word_start};

pub(in crate::editor) use extra::Inserted;
pub(in crate::editor) use history::CompletionHistories;
pub use history::{
    COMPLETION_HISTORY_LENGTH, COMPLETION_HISTORY_MODES, COMPLETION_LABEL_MAX, CompletionChosen,
    completion_label_kept, completion_mode_kept,
};
pub(in crate::editor) use preview::Preview;
pub use typed::CompletionTyped;

#[cfg(test)]
mod tests;
