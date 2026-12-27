//! A call's questions' float in the app (ADR 0310, ADR 0315): `*questions: NAME*`, a buffer float
//! over the session's window, in a request's anchor. This opens it, writes it as the picks change,
//! notes what of it was read, and hides and closes it. Its text is
//! `sessions::native::request::float`'s; its keys are `picking`'s.
//!
//! Must not depend on: key presses or how a frame is drawn; the float's commands ask, and this and
//! `picking` carry out.
//!
//! - It opens only as the person goes to the questions, by `C-c C-j` or a key of their line: never
//!   by itself as they come.
//! - Its buffer is internal, read-only, withheld from agents, and does not wrap: its rows are the
//!   float's text's, written at the float's width, which is fixed as it opens.
//! - A question is read once each of its rows was in the float's view, in a frame that was presented,
//!   oso's window in front, with nothing open over the float and nothing drawn over the row's text ([`read::under`]).
//! - Hidden, by `q` or `C-g`, it keeps the picks; the request going closes it.
//! - It shows a question taller than it from the question's first row as it opens and as `M-n`, `M-p` or a
//!   refused send goes there: its options are below then, and the mark is on the first.

use std::ops::Range;

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::frame::{Bound, FloatPlace, Percent};
use oso_core::minibuffer::cells_of;
use oso_core::syntax::Highlights;
use oso_core::window::DockSlot;

use super::{read, runs};
use crate::app::App;
use crate::app::sessions::hosting::native::NativeSessions;
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::sessions::driver::Driver;
use crate::sessions::native::request::float::{Float, Says, float};
use crate::sessions::native::request::picks::{Picks, Spot};
use crate::sessions::worker::SessionKey;

/// The most columns of the float's text, its padding aside: 80 in all (ADR 0310).
const COLUMNS: usize = 78;

/// A call's questions' float, as the app holds it while the questions wait.
#[derive(Debug, Default)]
pub(super) struct Floated {
    /// Each question was read: its rows were all in view.
    read: Vec<bool>,
    /// Each of its rows, as written now, was in view.
    seen: Vec<bool>,
    /// What it was written for and as: what it says, its width, and its rows.
    drawn: Option<(Says, usize, Float)>,
    /// It is to be written again, whatever it says; what of its rows was in view is then forgotten.
    stale: bool,
    /// Its first row's words, which do not scroll: what its block's title says (ADR 0353).
    title: String,
    /// How many of its questions have an answer, of how many, and whether each was read as well.
    left: (usize, usize, bool),
}

impl Floated {
    /// Whether every one of `count` questions was read.
    pub(super) fn all_read(&self, count: usize) -> bool {
        (0..count).all(|question| self.read(question))
    }

    /// The first of `count` questions not read yet.
    pub(super) fn unread(&self, count: usize) -> Option<usize> {
        (0..count).find(|&question| !self.read(question))
    }

    /// Whether `question` was read.
    pub(super) fn read(&self, question: usize) -> bool {
        self.read.get(question).copied().unwrap_or(false)
    }

    /// The float is written again at the next chance.
    pub(super) fn write_again(&mut self) {
        self.stale = true;
    }

    /// The float as written last.
    pub(super) fn drawn(&self) -> Option<&Float> {
        self.drawn.as_ref().map(|(_, _, float)| float)
    }

    /// Whether it is written for `says` at `width` with the mark on `spot`, as its `›` and the band
    /// behind it are part of what is written.
    fn says(&self, says: Says, width: usize, spot: Spot) -> bool {
        let same = (self.drawn.as_ref()).is_some_and(|(said, wide, float)| {
            (*said, *wide) == (says, width) && float.spot_at(float.marked.start) == Some(spot)
        });
        same && !self.stale
    }

    /// The float was written as `written`, for `says` at `width`: what was seen of it is forgotten
    /// if it was stale, or if a row says another thing than before. The mark's move changes no row.
    pub(super) fn wrote(&mut self, says: Says, width: usize, written: Float) {
        let same = (self.drawn()).is_some_and(|before| says_the_same(before, &written));
        if self.stale || !same {
            self.seen = vec![false; written.rows.len()];
        }
        self.stale = false;
        self.drawn = Some((says, width, written));
    }

    /// Rows `top..top + rows` of the float as written last are in view, oso's window in front, but
    /// those `under` something, given which in view and how many cells its text takes: each of
    /// `count` questions all of whose rows have been in view is read. Whether one came to be.
    pub(super) fn look(
        &mut self,
        (top, rows): (usize, usize),
        count: usize,
        under: impl Fn(usize, usize) -> bool,
    ) -> bool {
        if let Some((_, _, drawn)) = &self.drawn {
            let shown = drawn.shown.text.split('\n').skip(top).take(rows);
            for (at, row) in shown.enumerate() {
                if let Some(seen) = self.seen.get_mut(top + at)
                    && !*seen
                {
                    *seen = !under(at, cells_of(row));
                }
            }
        }
        self.read.resize(count, false);
        let mut came = false;
        for question in 0..count {
            let rows = self.drawn().map(|drawn| drawn.rows_of(question));
            let seen = rows.is_some_and(|rows| {
                !rows.is_empty()
                    && (self.seen.get(rows)).is_some_and(|rows| rows.iter().all(|s| *s))
            });
            if seen && !self.read[question] {
                self.read[question] = true;
                came = true;
            }
        }
        came
    }

    /// Writes the float in its `buffer`, which the selected window shows, if it says another thing
    /// than as written last. Point goes to the mark's row if `to_mark`, or if the float's width or
    /// rows are not those it had, as point's row may be another option's then; else it stays on its row. The
    /// view stays, but as far as it takes to show point; a call's float written first is at its
    /// start, and one whose rows changed while it was at its question's first row still is. Whether it was
    /// written.
    fn write(
        &mut self,
        (editor, buffer): (&mut Editor, BufferId),
        picks: &Picks,
        to_mark: bool,
    ) -> Option<bool> {
        let width = editor.buffer_float_layout()?.inner.columns;
        if editor.window().buffer() != buffer {
            return None;
        }
        let says = Says {
            unread: !self.all_read(picks.asked().len()),
        };
        if self.says(says, width, picks.spot()) {
            if to_mark {
                let drawn = self.drawn()?;
                go_to_row(editor, &drawn.shown.text, drawn.row_of(picks.spot())?);
            }
            return Some(false);
        }
        let written = float(picks, says, width);
        let same = (self.drawn.as_ref())
            .map(|(_, wide, before)| *wide == width && before.rows == written.rows);
        let window = editor.window();
        let shown = editor.shown(window);
        let top = window.top_row(&shown.drawn());
        let cursor = window.selections.primary().cursor;
        let row = shown.text().offset_to_point(cursor).row;
        let question = picks.spot().question();
        let at_first = (self.drawn().zip(question))
            .is_some_and(|(before, question)| before.rows_of(question).start == top);
        let row = match written.row_of(picks.spot()) {
            Some(mark) if to_mark || same != Some(true) => mark,
            _ => row,
        };
        let text = &written.shown.text;
        editor.set_internal_text(buffer, text);
        let mut highlights = Highlights::new(text.len());
        highlights.replace(0..text.len(), runs(&written.shown));
        let _ = editor.set_internal_highlights(buffer, highlights);
        // The new text shows from its start: the view goes back to where it was, then to point.
        if same.is_some() {
            editor.scroll_buffer_float(top.cast_signed());
        }
        go_to_row(editor, text, row);
        self.wrote(says, width, written);
        let unread = question.is_some_and(|question| !self.read(question));
        if (same.is_none() && unread) || (same == Some(false) && at_first) {
            self.show_first_row(editor, picks);
        }
        Some(true)
    }

    /// Brings the first row of the question the mark is in back into view, if the mark is on its first
    /// option: the question is read from there. Where both have no room, point is on that row, so that
    /// nothing takes the view from it, and the mark stays.
    fn show_first_row(&self, editor: &mut Editor, picks: &Picks) {
        let spot = picks.spot();
        let (
            Some(drawn),
            Spot::Option {
                question,
                option: 0,
            },
        ) = (self.drawn(), spot)
        else {
            return;
        };
        let first = drawn.rows_of(question).start;
        let window = editor.window();
        let top = window.top_row(&editor.shown(window).drawn());
        if first >= top {
            return;
        }
        editor.scroll_buffer_float(first.cast_signed() - top.cast_signed());
        if self.out_of_view(editor, spot) {
            go_to_row(editor, &drawn.shown.text, first);
        }
    }

    /// Whether the first row of `spot`, which has its mark and its first words, is out of the view of
    /// the float the selected window shows.
    fn out_of_view(&self, editor: &Editor, spot: Spot) -> bool {
        let row = self.drawn().and_then(|drawn| drawn.row_of(spot));
        let (Some(row), Some(layout)) = (row, editor.buffer_float_layout()) else {
            return false;
        };
        let window = editor.window();
        let top = window.top_row(&editor.shown(window).drawn());
        !(top..top + layout.inner.rows).contains(&row)
    }

    /// Point, whatever put it there, goes off a blank row; and the mark of `picks` goes to the row
    /// point is on, if that is one it goes to. Whether point was on a blank row.
    fn follow_point(&mut self, editor: &mut Editor, picks: &mut Picks) -> bool {
        let Some(drawn) = self.drawn() else {
            return false;
        };
        let left = leave_blank(editor, drawn);
        let window = editor.window();
        let cursor = window.selections.primary().cursor;
        let row = editor.shown(window).text().offset_to_point(cursor).row;
        // It is written again for its mark, and what was seen of it stays, as no row says another thing.
        if let Some(spot) = drawn.spot_at(row) {
            picks.mark(spot);
        }
        left
    }
}

/// Point of the selected window, which shows `text`, goes to `row`, and the view as far as it takes
/// to show it.
fn go_to_row(editor: &mut Editor, text: &str, row: usize) {
    let (window, _) = editor.current_mut();
    window.selections.keep_primary();
    window.selections.move_primary(row_start(text, row));
    editor.follow_cursor();
}

/// Where the float goes, `rows` rows of text tall at most.
fn place(rows: usize) -> FloatPlace {
    FloatPlace::Centred {
        columns: Bound {
            max: COLUMNS,
            share: Percent::new(100),
            least: 1,
        },
        rows: Bound {
            max: rows.max(1),
            share: Percent::new(100),
            least: 1,
        },
    }
}

/// Whether each row of `one` is of what the same row of `other` is, and says the same after its first
/// column, which holds the mark and nothing else.
fn says_the_same(one: &Float, other: &Float) -> bool {
    let mut rows = (one.shown.text.split('\n')).zip(other.shown.text.split('\n'));
    let after = |row: &'_ str| row.chars().next().map_or(0, char::len_utf8);
    one.rows == other.rows && rows.all(|(one, other)| one[after(one)..] == other[after(other)..])
}

/// The byte where row `row` of `text` starts, its end past its last.
fn row_start(text: &str, row: usize) -> usize {
    (text.split_inclusive('\n').take(row)).map(str::len).sum()
}

/// A questions' float's title, the rows its mark is on, and how many of how many are answered and
/// whether all were read and are.
type QuestionsLook<'a> = (&'a str, Range<usize>, (usize, usize, bool));

/// Point of the float that shows `drawn` goes off a blank row, to the row beside it that is in view;
/// the view stays. Whether it was on one.
fn leave_blank(editor: &mut Editor, drawn: &Float) -> bool {
    let Some(rows) = editor.buffer_float_layout().map(|at| at.inner.rows) else {
        return false;
    };
    let window = editor.window();
    let shown = editor.shown(window);
    let cursor = window.selections.primary().cursor;
    let row = shown.text().offset_to_point(cursor).row;
    let top = window.top_row(&shown.drawn());
    let Some(to) = drawn.off_blank(row, &(top..top + rows)) else {
        return false;
    };
    let at = row_start(&drawn.shown.text, to);
    editor.current_mut().0.selections.move_primary(at);
    true
}

#[cfg(test)]
#[path = "float_tests.rs"]
mod tests;

impl NativeSessions {
    /// The questions' float that shows `buffer`, if one does.
    fn floated(&self, buffer: BufferId) -> Option<&Floated> {
        let key = (self.map.iter())
            .find_map(|(key, native)| (native.questions == Some(buffer)).then_some(*key))?;
        self.permissions.requests.of(key)?.floated.as_ref()
    }

    /// What a frame draws of the questions' float that shows `buffer` beside its text, as it was
    /// written last: its title, the rows of the spot the mark is on, and how many questions have an
    /// answer, of how many, and whether each was read too (ADR 0353). `None` for another buffer.
    pub(in crate::app) fn questions_look(&self, buffer: BufferId) -> Option<QuestionsLook<'_>> {
        let floated = self.floated(buffer)?;
        Some((
            &floated.title,
            floated.drawn()?.marked.clone(),
            floated.left,
        ))
    }

    /// Whether the float that shows in `editor` is of questions whose agent ends its turn once they are
    /// declined: opencode does (probe 8.0), and Claude Code goes on.
    pub(in crate::app) fn decline_ends_turn(&self, editor: &Editor) -> bool {
        editor.buffer_float().is_some_and(|id| {
            let mut of = self
                .map
                .values()
                .filter(|native| native.questions == Some(id));
            of.any(|native| native.driver == Driver::Opencode)
        })
    }

    /// The bytes where the arrow and the boxes of the questions' float that shows `buffer` start, as
    /// it was written last, for a frame to draw them as images (ADR 0310, as amended): none for another
    /// buffer.
    pub(in crate::app) fn question_boxes(&self, buffer: BufferId) -> &[usize] {
        let float = self.floated(buffer).and_then(Floated::drawn);
        float.map_or(&[], |float| &float.boxes[..])
    }
}

impl App {
    /// Session `key`'s questions' float's buffer, made the first time.
    fn questions_buffer(&mut self, key: SessionKey) -> Option<BufferId> {
        let native = self.hosting.natives.map.get(&key)?;
        if let Some(id) = native
            .questions
            .filter(|&id| self.editor.buffer(id).is_some())
        {
            return Some(id);
        }
        let name = self.hosting.table.get(key).map_or("", |s| s.name.as_str());
        let id = self
            .editor
            .add_internal_buffer(format!("*questions: {name}*"), Mode::Questions);
        if let Some(buffer) = self.editor.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        self.editor.set_wraps(id, false);
        self.hosting.natives.map.get_mut(&key)?.questions = Some(id);
        Some(id)
    }

    /// The session whose questions' float's buffer `buffer` is.
    pub(in crate::app::sessions::hosting::native) fn questions_session(
        &self,
        buffer: BufferId,
    ) -> Option<SessionKey> {
        (self.hosting.natives.map.iter())
            .find_map(|(key, native)| (native.questions == Some(buffer)).then_some(*key))
    }

    /// Whether session `key`'s questions' float shows, and so takes the keys.
    pub(in crate::app::sessions::hosting::native) fn questions_shown(
        &self,
        key: SessionKey,
    ) -> bool {
        let questions = self.hosting.natives.map.get(&key).and_then(|n| n.questions);
        questions.is_some_and(|id| self.editor.buffer_float() == Some(id))
            && self.editor.buffer_float_layout().is_some()
    }

    /// `C-c C-j` to session `key`'s questions: their float opens over the session's window, or
    /// shows again as it was. Whether it shows.
    pub(super) fn open_questions(&mut self, key: SessionKey) -> bool {
        if !self.asks_question(key) {
            return false;
        }
        if self.questions_shown(key) {
            self.went_to_request();
            return true;
        }
        let Some(transcript) = self.hosting.natives.map.get(&key).map(|n| n.buffer) else {
            return false;
        };
        // The window it is about is the one beneath it, whose anchor it takes.
        if let Some((window, _)) = carrier(&self.editor, transcript, DockSlot::Request) {
            self.editor.select_window(window);
        }
        let Some(buffer) = self.questions_buffer(key) else {
            return false;
        };
        // Its width is known once it is open; then it is as tall as its rows, as there is room.
        if let Err(why) = self.editor.open_request_float(buffer, place(1)) {
            self.editor.error(why.to_string());
            return false;
        }
        let rows = self.write_questions(key, true).unwrap_or(1);
        if let Err(why) = self.editor.open_request_float(buffer, place(rows)) {
            self.editor.error(why.to_string());
            return false;
        }
        if let Some(floated) = self.hosting.natives.permissions.requests.floated(key) {
            floated.drawn = None;
        }
        self.draw_questions(key);
        self.went_to_request();
        true
    }

    /// Writes session `key`'s questions' float, if it shows, as [`Floated::write`] says. Its rows, if
    /// it shows.
    fn write_questions(&mut self, key: SessionKey, to_mark: bool) -> Option<usize> {
        let buffer = self.hosting.natives.map.get(&key)?.questions?;
        let permissions = &mut self.hosting.natives.permissions;
        let asking = permissions.asks.shown(key)?.asking()?;
        let floated = permissions.requests.floated(key)?;
        let wrote = floated.write((&mut self.editor, buffer), asking.picks(), to_mark)?;
        let (_, width, drawn) = floated.drawn.as_ref()?;
        let rows = drawn.rows.len();
        if wrote {
            let (picks, count) = (asking.picks(), asking.picks().asked().len());
            floated.title = asking.request().block.titled(picks, *width);
            let answered = picks.answered_count();
            floated.left = (
                answered,
                count,
                answered == count && floated.all_read(count),
            );
            self.request_redraw();
        }
        Some(rows)
    }

    /// Writes session `key`'s questions' float again, if it shows, its cursor on the mark's row, as
    /// a key moved the mark or changed the picks.
    pub(super) fn draw_questions(&mut self, key: SessionKey) {
        if !self.questions_shown(key) {
            return;
        }
        self.write_questions(key, true);
    }

    /// Writes session `key`'s questions' float again, if it shows, as the mark went to another question: from
    /// that one's first row on.
    pub(super) fn draw_question(&mut self, key: SessionKey) {
        self.draw_questions(key);
        let permissions = &mut self.hosting.natives.permissions;
        let picks = (permissions.asks.shown(key)).and_then(|ask| Some(ask.asking()?.picks()));
        if let (Some(picks), Some(floated)) = (picks, permissions.requests.floated(key))
            && self.editor.buffer_float_layout().is_some()
        {
            floated.show_first_row(&mut self.editor, picks);
        }
    }

    /// Whether `spot` of session `key`'s questions is out of its float's view.
    pub(super) fn question_out_of_view(&self, key: SessionKey, spot: Spot) -> bool {
        let floated = self.hosting.natives.permissions.requests.of(key);
        let floated = floated.and_then(|waiting| waiting.floated.as_ref());
        self.questions_shown(key) && floated.is_some_and(|f| f.out_of_view(&self.editor, spot))
    }

    /// After each event: point goes off a blank row of session `key`'s questions' float, whatever put
    /// it there; the mark goes to the row point is on, as a press put it there, if that row is one the
    /// mark goes to; and the float is written again if it says another thing, point left where it is.
    pub(super) fn sync_questions_float(&mut self, key: SessionKey) {
        if !self.questions_shown(key) {
            return;
        }
        let permissions = &mut self.hosting.natives.permissions;
        let picks =
            (permissions.asks.shown_mut(key)).and_then(|ask| Some(ask.asking_mut()?.picks_mut()));
        if let (Some(picks), Some(floated)) = (picks, permissions.requests.floated(key))
            && floated.follow_point(&mut self.editor, picks)
        {
            self.request_redraw();
        }
        self.write_questions(key, false);
    }

    /// A frame was presented: what it showed of session `key`'s questions' float is seen, and the float
    /// is written again if it says another thing.
    pub(super) fn look_again_at_questions(&mut self, key: SessionKey) {
        if self.look_at_questions(key) {
            self.write_questions(key, false);
        }
    }

    /// The rows of session `key`'s questions' float in view are seen, while oso's window is in
    /// front with nothing open over the float, but those the last frame drew something over: each
    /// question whose rows all were is read. Whether one came to be read.
    fn look_at_questions(&mut self, key: SessionKey) -> bool {
        if !self.questions_shown(key) || !self.rows_are_seen(true) {
            return false;
        }
        let Some(inner) = self.editor.buffer_float_layout().map(|l| l.inner) else {
            return false;
        };
        let window = self.editor.window();
        let top = window.top_row(&self.editor.shown(window).drawn());
        let count = (self.hosting.natives.permissions.asks.shown(key))
            .and_then(|ask| Some(ask.asking()?.picks().asked().len()))
            .unwrap_or(0);
        // Those of the last frame, which what is said of the float now is compared with.
        let over = self.drawn_over().to_vec();
        let Some(floated) = self.hosting.natives.permissions.requests.floated(key) else {
            return false;
        };
        let came = floated.look((top, inner.rows), count, |at, cells| {
            read::under(&over, (inner.row + at, inner.column, cells), true).is_some()
        });
        // Its Send row says so: it is written again.
        if came {
            floated.write_again();
        }
        came
    }

    /// `q` or `C-g` in session `key`'s questions' float: it hides, the picks kept, and point is
    /// in the window beneath it. `C-c C-j` shows it again.
    pub(super) fn hide_questions(&mut self, key: SessionKey) {
        let questions = self.hosting.natives.map.get(&key).and_then(|n| n.questions);
        if questions.is_some_and(|id| self.editor.buffer_float() == Some(id)) {
            self.editor.close_buffer_float();
        }
        self.note_current_request();
        self.request_redraw();
    }

    /// Session `key`'s questions went: their float closes, and its buffer is emptied.
    pub(super) fn close_questions(&mut self, key: SessionKey) {
        let Some(id) = self.hosting.natives.map.get(&key).and_then(|n| n.questions) else {
            return;
        };
        if self.editor.buffer_float() == Some(id) {
            self.editor.close_buffer_float();
        }
        self.editor.set_internal_text(id, "");
    }

    /// Scrolls the questions' float that shows by `pages` of its rows, toward its end if more than
    /// 0: what is below comes in view to be read.
    pub(super) fn scroll_questions(&mut self, pages: isize) {
        let Some(rows) = self.editor.buffer_float_layout().map(|l| l.inner.rows) else {
            return;
        };
        let rows = isize::try_from(rows)
            .unwrap_or(isize::MAX)
            .saturating_mul(pages);
        if !self.editor.scroll_buffer_float(rows) {
            self.editor.message("No more rows that way");
        }
        self.request_redraw();
    }
}
