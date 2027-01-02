//! A native session's call, questions or plan that wait for the person, in the app (ADR 0182): its block,
//! the last text of its session's transcript, and its line, `*request: NAME*`, docked under it, right
//! above the composer's float while that shows (ADR 0353); a call's questions' float is `float`'s, and its keys `picking`'s (ADR 0310).
//! Their texts are `sessions::native::request`'s; this puts them in, draws them again and takes them
//! away.
//!
//! Must not depend on: key presses or how a frame is drawn; the line's commands ask, and this and
//! its parts carry out.
//!
//! - The block's text under its title is put in once, and does not change until it goes; the title
//!   alone is drawn again, as the window's width or the count changes. But a plan's, which `plan` draws
//!   anew for another width or as the person asks (ADR 0353).
//! - The line is written again as what its keys do, or what was read, changes.
//! - When point goes to the line is `point`'s and `next`'s, and the head of a block taller than its
//!   window `head`'s. The blank room above it in a short conversation is `above`'s.
//! - Why a key did not answer is said by `refused`.
//! - What of the block was read is `read`'s, whether an answer counts `gate`'s, the keys `keys`',
//!   and the question before a call not all read runs `ask`'s.

mod above;
mod ask;
mod float;
pub(in crate::app::sessions::hosting::native) mod gate;
mod head;
pub(super) mod keys;
mod next;
mod picking;
mod plan;
mod point;
mod read;
mod refused;

pub(in crate::app::sessions::hosting::native) use head::to_end;
use std::time::Instant;

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::syntax::Highlights;
use oso_core::window::DockSlot;

use crate::app::App;
use crate::app::sessions::hosting::native::{Native, NativeSessions, put_tail};
use crate::sessions::native::asks::Ask;
use crate::sessions::native::render::Rendered;
use crate::sessions::native::request::Block;
use crate::sessions::native::request::line::{Line, Says, line};
use crate::sessions::native::rows::UNSHOWN_WIDTH;
use crate::sessions::native::tail::{Part, Run};
use crate::sessions::worker::SessionKey;

/// The requests shown in their sessions' conversations, and the question asked last.
#[derive(Debug, Default)]
pub(super) struct Requests {
    waiting: Vec<Waiting>,
    /// The question before a call not all read runs, while it is open.
    asked: Option<ask::Asked>,
    /// Room for what a window shows.
    room: read::Room,
    /// The event under way drew a frame, and what it showed was looked at.
    drawn_now: bool,
    /// The session whose answered request had point on its line or in its questions' float, as
    /// the one that waited behind it is to show.
    kept: Option<SessionKey>,
}

/// The request session `key` shows: what is drawn of it, whether point goes to it by itself, the
/// windows looked at for its block's head, and a call's questions' float.
#[derive(Debug)]
struct Waiting {
    key: SessionKey,
    /// When its block came, or, of a plan, when it was last drawn anew or for another width.
    came: Instant,
    /// The width a plan is drawn for.
    width: usize,
    drawn: Drawn,
    /// The windows looked at for its block's head.
    heads: head::Heads,
    /// A call's questions' float: none of a call.
    floated: Option<float::Floated>,
    /// Why a key did not answer it, in few words, and when the person had typed last then.
    refused: Option<(&'static str, Option<Instant>)>,
}

impl Waiting {
    /// Session `key`'s request, whose title is drawn as `title`, just shown, a question's or not.
    fn new(key: SessionKey, title: ((usize, usize), usize), question: bool) -> Self {
        Self {
            key,
            came: Instant::now(),
            width: title.1,
            drawn: Drawn {
                title,
                line: None,
                stale: false,
            },
            heads: head::Heads::default(),
            floated: question.then(float::Floated::default),
            refused: None,
        }
    }

    /// Whether its line, as written last, says why a key did not answer.
    fn says_refusal(&self) -> bool {
        (self.drawn.line.as_ref()).is_some_and(|(_, _, line)| line.refused)
    }

    /// What its line is written as: its width and rows.
    pub(super) fn written(&self) -> Option<(usize, usize)> {
        (self.drawn.line.as_ref()).map(|(_, width, line)| (*width, line.rows))
    }
}

/// What a request's block's title and its line are drawn as.
#[derive(Debug)]
struct Drawn {
    /// Its title's place among the session's requests, and width.
    title: ((usize, usize), usize),
    /// What its line says, its width, and the line as written.
    line: Option<(Says, usize, Line)>,
    /// What was read changed since.
    stale: bool,
}

impl Requests {
    fn waiting(&mut self, key: SessionKey) -> Option<&mut Waiting> {
        self.waiting.iter_mut().find(|waiting| waiting.key == key)
    }

    /// Session `key`'s request, as [`Requests::waiting`], to read.
    fn of(&self, key: SessionKey) -> Option<&Waiting> {
        self.waiting.iter().find(|waiting| waiting.key == key)
    }

    /// When session `key`'s request's block came, or was last drawn anew.
    pub(super) fn came(&self, key: SessionKey) -> Option<Instant> {
        self.of(key).map(|waiting| waiting.came)
    }

    /// Session `key`'s questions' float, if it shows a call's questions.
    fn floated(&mut self, key: SessionKey) -> Option<&mut float::Floated> {
        self.waiting(key)?.floated.as_mut()
    }
}

/// `rendered`'s faces as runs that cover its text.
fn runs(rendered: &Rendered) -> Vec<Run> {
    let mut runs = rendered.runs();
    let covered: usize = runs.iter().map(|run| run.0).sum();
    runs.push((rendered.text.len() - covered, None));
    runs
}

/// Puts `block`'s title in `native`'s tail, as its `place` among the session's requests and `width`
/// cells wide, under the row that stands between it and what is above.
fn put_title(
    editor: &mut Editor,
    native: &mut Native,
    block: &Block,
    (place, width): ((usize, usize), usize),
) {
    let title = block.title(place, width);
    let its = [(1, None)].into_iter().chain(runs(&title)).collect();
    put_tail(
        editor,
        native,
        Part::Title,
        format!("\n{}", title.text),
        its,
    );
}

/// Puts `block` in `native`'s tail, its title as its `place` among the session's requests and `width`
/// cells wide, and `body` under it, in place of what was there.
fn put_block(
    editor: &mut Editor,
    native: &mut Native,
    (block, body): (&Block, &Rendered),
    title: ((usize, usize), usize),
) {
    // The rows in view wrap within a budget of their own (ADR 0103).
    editor.refill_wraps();
    put_title(editor, native, block, title);
    put_tail(editor, native, Part::Body, body.text.clone(), runs(body));
}

impl App {
    /// Session `key`'s request, just found, shows: its block and its line.
    pub(super) fn show_request(&mut self, key: SessionKey) {
        let place = (1, self.hosting.natives.permissions.asks.count(key));
        let NativeSessions {
            map, permissions, ..
        } = &mut self.hosting.natives;
        let Some(native) = map.get_mut(&key) else {
            return;
        };
        let title = (place, native.rows.width());
        // A plan is drawn for the width it shows at, before anything of it is read.
        if let Some(plan) = permissions.asks.shown_mut(key).and_then(Ask::plan_mut) {
            plan.draw(title.1, self.editor.font_lock());
        }
        let Some(shown) = permissions.asks.shown(key).and_then(Ask::in_block) else {
            return;
        };
        put_block(&mut self.editor, native, (shown.block, shown.body), title);
        let question = (permissions.asks.shown(key)).is_some_and(|ask| ask.asking().is_some());
        permissions
            .requests
            .waiting
            .retain(|waiting| waiting.key != key);
        (permissions.requests.waiting).push(Waiting::new(key, title, question));
        self.draw_line(key);
        let line = self.line_buffer(key);
        if let (Some(line), Some(native)) = (line, self.hosting.natives.map.get(&key)) {
            (self.editor).set_dock(native.buffer, DockSlot::Request, Some(line));
        }
        // Its width is known once it is docked.
        self.draw_line(key);
        // And the rows the person sees of what is above it.
        self.fit_rooms_above();
        // Point goes there only as the person goes, unless they were answering (ADR 0315).
        self.point_kept(key);
        self.show_heads(key);
        self.request_redraw();
    }

    /// Before the loop waits: each line is lit, if its wait is over.
    pub(in crate::app::sessions::hosting::native) fn requests_due(&mut self) {
        for at in 0..self.hosting.natives.permissions.requests.waiting.len() {
            let waiting = self.hosting.natives.permissions.requests.waiting.get(at);
            if let Some(key) = waiting.map(|waiting| waiting.key) {
                self.draw_line(key);
            }
        }
    }

    /// After each event: each shown call's title as its place and its window's width are, what its
    /// window shows looked at, and its line as both leave it.
    pub(in crate::app) fn sync_requests(&mut self) {
        let requests = &mut self.hosting.natives.permissions.requests;
        // A frame just drawn was looked at as it was.
        let drawn_now = std::mem::take(&mut requests.drawn_now);
        let requests = &self.hosting.natives.permissions.requests;
        if requests.waiting.is_empty() {
            return;
        }
        self.note_current_request();
        for at in 0..self.hosting.natives.permissions.requests.waiting.len() {
            let Some(waiting) = self.hosting.natives.permissions.requests.waiting.get(at) else {
                break;
            };
            let (key, before) = (waiting.key, waiting.drawn.title);
            self.lay_plan(key);
            let place = (1, self.hosting.natives.permissions.asks.count(key));
            let NativeSessions {
                map, permissions, ..
            } = &mut self.hosting.natives;
            let shown = permissions.asks.shown(key).and_then(Ask::in_block);
            if let (Some(native), Some(shown)) = (map.get_mut(&key), shown) {
                let title = (place, native.rows.width());
                if title != before {
                    put_title(&mut self.editor, native, shown.block, title);
                    if let Some(waiting) = permissions.requests.waiting(key) {
                        waiting.drawn.title = title;
                    }
                    self.request_redraw();
                }
            }
            self.sync_questions_float(key);
            // Before what is in view is looked at.
            self.fit_rooms_above();
            self.show_heads(key);
            if !drawn_now {
                self.look_at_request(key);
            }
            self.draw_line(key);
        }
    }

    /// Writes session `key`'s line, if it says another thing than as drawn last.
    fn draw_line(&mut self, key: SessionKey) {
        let Some(buffer) = self.line_buffer(key) else {
            return;
        };
        let says = self.line_says(key, buffer);
        let width = self.line_width(key);
        let permissions = &mut self.hosting.natives.permissions;
        let Some(shown) = permissions.asks.shown(key).and_then(Ask::in_block) else {
            return;
        };
        let Some(drawn) = permissions
            .requests
            .waiting(key)
            .map(|waiting| &mut waiting.drawn)
        else {
            return;
        };
        let before = drawn.line.as_ref();
        // Out of sight it keeps the width it had.
        let width = width.or(before.map(|(_, width, _)| *width));
        let width = width.unwrap_or(UNSHOWN_WIDTH);
        if !drawn.stale && before.is_some_and(|before| (before.0, before.1) == (says, width)) {
            return;
        }
        let line = line(shown.block, shown.reading, says, width);
        drawn.stale = false;
        let same = before.is_some_and(|(_, _, before)| *before == line);
        let lit = (self.editor.buffer(buffer)).is_some_and(|b| b.highlights().is_some());
        let kept = drawn.line.insert((says, width, line));
        if same && lit {
            return;
        }
        let shown = &kept.2.shown;
        self.editor.set_internal_text(buffer, &shown.text);
        let mut highlights = Highlights::new(shown.text.len());
        highlights.replace(0..shown.text.len(), runs(shown));
        let _ = self.editor.set_internal_highlights(buffer, highlights);
        self.request_redraw();
    }

    /// Session `key`'s line's buffer, made the first time.
    fn line_buffer(&mut self, key: SessionKey) -> Option<BufferId> {
        let native = self.hosting.natives.map.get(&key)?;
        if let Some(id) = native.line.filter(|&id| self.editor.buffer(id).is_some()) {
            return Some(id);
        }
        let name = self.hosting.table.get(key).map_or("", |s| s.name.as_str());
        let id = self
            .editor
            .add_internal_buffer(format!("*request: {name}*"), Mode::Request);
        if let Some(buffer) = self.editor.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        self.hosting.natives.map.get_mut(&key)?.line = Some(id);
        Some(id)
    }

    /// Session `key`'s request was answered, by the person or not (`by_person`), or went: its block
    /// and its line go, unless the session's next request is to show in their place, with point at
    /// that one where it was at this one, if the person answered this one, else in the composer.
    /// An edit of a plan the person never changed goes with it.
    pub(super) fn close_request(&mut self, key: SessionKey, by_person: bool) {
        self.close_block(key, by_person);
        self.plan_gone(key);
    }

    /// [`App::close_request`], but for a plan's edit.
    fn close_block(&mut self, key: SessionKey, by_person: bool) {
        // Point in its questions' float goes back to the window beneath it as the float closes, and
        // so does point in the person's own answer's prompt over it, once that prompt closes.
        let in_answer = (self.hosting.natives.map.get(&key))
            .and_then(|native| native.questions)
            .is_some_and(|id| self.editor.buffer_float() == Some(id));
        self.close_questions(key);
        let selected = self.editor.tiled().0.buffer();
        let on_line =
            (self.hosting.natives.map.get(&key)).is_some_and(|n| n.line == Some(selected));
        self.forget_request(key);
        let next = (self.hosting.natives.permissions.asks.unshown()).any(|ask| ask.key == key);
        // Its block and its line take their place as it shows, which the caller does next, and point
        // that was at this one is at that one.
        if next {
            let requests = &mut self.hosting.natives.permissions.requests;
            requests.kept = (by_person && (in_answer || on_line)).then_some(key);
            // Gone otherwise, point goes to the composer, so that no key meant for this one is
            // the next one's.
            if !by_person && (in_answer || on_line) {
                self.composer_back(key);
                self.point_moved_by_oso();
            }
            return;
        }
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let (transcript, line) = (native.buffer, native.line);
        let heads = head::in_block(&self.editor, native);
        for part in [Part::Title, Part::Body] {
            put_tail(&mut self.editor, native, part, String::new(), Vec::new());
        }
        head::to_end(&mut self.editor, transcript, &heads);
        let was_in = line.is_some_and(|line| self.editor.tiled().0.buffer() == line);
        self.editor.set_dock(transcript, DockSlot::Request, None);
        if let Some(line) = line {
            self.editor.set_internal_text(line, "");
        }
        if was_in || in_answer {
            self.composer_back(key);
            self.point_moved_by_oso();
        }
        self.request_redraw();
    }

    /// Session `key`'s request, `tool`'s, went otherwise than by an answer of the person's: a
    /// notice if its `claude` stopped waiting `by_itself`, and else a message, which stays.
    pub(super) fn request_gone(&mut self, key: SessionKey, tool: &str, by_itself: bool) {
        let name = (self.hosting.table.get(key)).map_or_else(String::new, |s| s.name.clone());
        let said = format!("{tool} no longer waits for you in session {name}");
        match by_itself {
            true => self.editor.notice(said),
            false => self.editor.message(said),
        }
        self.close_request(key, false);
    }

    /// Nothing of session `key`'s call is asked any more: its question, and what is written for it.
    fn forget_request(&mut self, key: SessionKey) {
        let permissions = &mut self.hosting.natives.permissions;
        permissions
            .requests
            .waiting
            .retain(|waiting| waiting.key != key);
        if (permissions.writing.as_ref()).is_some_and(|(writing, _)| writing.session() == key) {
            permissions.writing = None;
        }
        self.drop_unread_question(key);
    }

    /// Whether session `key` shows a call's questions, of its `AskUserQuestion`.
    pub(super) fn asks_question(&self, key: SessionKey) -> bool {
        let shown = self.hosting.natives.permissions.asks.shown(key);
        shown.is_some_and(|ask| ask.asking().is_some())
    }

    /// Whether `buffer` is a request's line, and whose.
    pub(in crate::app::sessions::hosting::native) fn line_session(
        &self,
        buffer: BufferId,
    ) -> Option<SessionKey> {
        (self.hosting.natives.map.iter())
            .find_map(|(key, native)| (native.line == Some(buffer)).then_some(*key))
    }
}

#[cfg(test)]
mod measure_tests;
#[cfg(test)]
mod tail_tests;
