//! A native session's call or question that waits for the person, in the app (ADR 0182): its block,
//! the last text of its session's transcript, and its line, `*request: NAME*`, docked between that
//! and the composer; a question's choices and answer input are `answer`'s, and their keys `choose`'s.
//! Their texts are `sessions::native::request`'s; this puts them in, draws them again and takes them
//! away.
//!
//! Must not depend on: key presses or how a frame is drawn; the line's commands ask, and this and
//! its parts carry out.
//!
//! - The block's text under its title is put in once, and does not change until it goes; the title
//!   alone is drawn again, as the window's width or the count changes.
//! - The line is written again as what its keys do, or what was read, changes.
//! - When point goes to the line by itself is `point`'s, the composer's place there `place`'s, and the
//!   head of a block taller than its window `head`'s.
//! - What of the block was read is `read`'s, whether an answer counts `gate`'s, the keys `keys`',
//!   and the question before a call not all read runs `ask`'s.

mod answer;
mod ask;
mod choose;
pub(in crate::app::sessions::hosting::native) mod gate;
mod head;
mod keys;
mod place;
mod point;
mod read;

pub(in crate::app) use point::Typing;

use std::time::Instant;

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::syntax::Highlights;
use oso_core::window::DockSlot;

use crate::app::App;
use crate::app::sessions::hosting::native::{Native, NativeSessions, put_tail};
use crate::sessions::native::render::Rendered;
use crate::sessions::native::request::Block;
use crate::sessions::native::request::line::{Line, Says, line};
use crate::sessions::native::tail::{Part, Run};
use crate::sessions::worker::SessionKey;

/// What the shown calls' blocks and lines are drawn as, and the question asked last.
#[derive(Debug, Default)]
pub(super) struct Requests {
    drawn: Vec<Drawn>,
    /// The question before a call not all read runs, while it is open.
    asked: Option<ask::Asked>,
    /// Room for what a window shows.
    room: read::Room,
    /// The event under way drew a frame, and what it showed was looked at.
    drawn_now: bool,
    /// Where point is, and what it came from.
    point: point::Point,
}

/// What session `key`'s block and line are drawn as.
#[derive(Debug)]
struct Drawn {
    key: SessionKey,
    /// Its title's place among the session's requests, and width.
    title: ((usize, usize), usize),
    /// What its line says, its width, and the line as written.
    line: Option<(Says, usize, Line)>,
    /// What was read changed since.
    stale: bool,
    /// Whether point goes to its line by itself.
    goes: point::Goes,
    /// The windows looked at for its block's head.
    heads: head::Heads,
    /// When its block came: a question's next one comes as the one before it is answered.
    came: Instant,
    /// A question's choices, as drawn, while its answer input has the composer's place.
    chosen: answer::Chosen,
    /// A walk of the session's own answers, in the answer input.
    walk: Option<choose::Walk>,
    /// The answer input's revision as last looked at: a change is the person typing.
    typed: Option<u64>,
    /// Where the composer's window was in the draft as the answer input took its place.
    draft: Option<answer::Place>,
}

impl Requests {
    fn drawn(&mut self, key: SessionKey) -> Option<&mut Drawn> {
        self.drawn.iter_mut().find(|drawn| drawn.key == key)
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
/// cells wide, and its body under it, in place of what was there.
fn put_block(
    editor: &mut Editor,
    native: &mut Native,
    block: &Block,
    title: ((usize, usize), usize),
) {
    // The rows in view wrap within a budget of their own (ADR 0103).
    editor.refill_wraps();
    put_title(editor, native, block, title);
    let body = block.body();
    put_tail(editor, native, Part::Body, body.text.clone(), runs(body));
}

impl App {
    /// Session `key`'s call, just found, shows: its block and its line.
    pub(super) fn show_request(&mut self, key: SessionKey) {
        // Where point is now was not chosen while it waited; what was, of another call, is noted.
        self.note_point();
        let place = (1, self.hosting.natives.permissions.asks.count(key));
        let NativeSessions {
            map, permissions, ..
        } = &mut self.hosting.natives;
        let shown = permissions.asks.shown(key).and_then(|ask| ask.request());
        let (Some(native), Some(request)) = (map.get_mut(&key), shown) else {
            return;
        };
        let title = (place, native.rows.width());
        put_block(&mut self.editor, native, &request.block, title);
        let question = (permissions.asks.shown(key)).is_some_and(|ask| ask.asking().is_some());
        permissions.requests.drawn.retain(|drawn| drawn.key != key);
        // Point goes to a question by `C-c C-j`, `C-x o` or a click alone, until R2c.
        let goes = match question {
            true => point::Goes::never(),
            false => point::Goes::default(),
        };
        (permissions.requests.drawn).push(Drawn {
            key,
            title,
            line: None,
            stale: false,
            goes,
            heads: head::Heads::default(),
            came: Instant::now(),
            chosen: answer::Chosen::default(),
            walk: None,
            typed: None,
            draft: None,
        });
        self.draw_line(key);
        let line = self.line_buffer(key);
        if let (Some(line), Some(native)) = (line, self.hosting.natives.map.get(&key)) {
            (self.editor).set_dock(native.buffer, DockSlot::Card, Some(line));
        }
        // Its width is known once it is docked.
        self.draw_line(key);
        if !question {
            self.line_focus_at_once(key);
        }
        self.show_heads(key);
        self.request_redraw();
    }

    /// Session `key`'s next question shows, as the one before it was answered: its block in that one's
    /// place, read anew, with a wait of its own, and its choices.
    pub(super) fn next_question(&mut self, key: SessionKey) {
        let place = (1, self.hosting.natives.permissions.asks.count(key));
        let NativeSessions {
            map, permissions, ..
        } = &mut self.hosting.natives;
        let shown = permissions.asks.shown(key).and_then(|ask| ask.request());
        let (Some(native), Some(request)) = (map.get_mut(&key), shown) else {
            return;
        };
        let title = (place, native.rows.width());
        put_block(&mut self.editor, native, &request.block, title);
        if let Some(drawn) = permissions.requests.drawn(key) {
            drawn.title = title;
            drawn.came = Instant::now();
            drawn.chosen = answer::Chosen::default();
            drawn.heads = head::Heads::default();
            drawn.stale = true;
        }
        self.wait_on_card_again(key);
        self.draw_line(key);
        self.show_heads(key);
        self.request_redraw();
    }

    /// Before the loop waits at `now`: what is in view of a call is read, if that is due, and each line
    /// is lit, if its wait is over.
    pub(in crate::app::sessions::hosting::native) fn requests_due(&mut self, now: Instant) {
        if self.request_read_deadline().is_some_and(|due| due <= now) {
            return self.sync_requests();
        }
        for at in 0..self.hosting.natives.permissions.requests.drawn.len() {
            let drawn = self.hosting.natives.permissions.requests.drawn.get(at);
            if let Some(key) = drawn.map(|drawn| drawn.key) {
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
        if requests.drawn.is_empty() {
            return;
        }
        self.note_point();
        self.point_back_if_japanese();
        self.note_current_card();
        for at in 0..self.hosting.natives.permissions.requests.drawn.len() {
            let Some(drawn) = self.hosting.natives.permissions.requests.drawn.get(at) else {
                break;
            };
            let (key, before) = (drawn.key, drawn.title);
            let place = (1, self.hosting.natives.permissions.asks.count(key));
            let NativeSessions {
                map, permissions, ..
            } = &mut self.hosting.natives;
            let shown = permissions.asks.shown(key).and_then(|ask| ask.request());
            if let (Some(native), Some(request)) = (map.get_mut(&key), shown) {
                let title = (place, native.rows.width());
                if title != before {
                    put_title(&mut self.editor, native, &request.block, title);
                    if let Some(drawn) = permissions.requests.drawn(key) {
                        drawn.title = title;
                    }
                    self.request_redraw();
                }
            }
            match self.hosting.natives.permissions.asks.shown(key) {
                Some(ask) if ask.asking().is_some() => {
                    self.line_goes_to_answer(key);
                    self.note_answer_typed(key);
                }
                _ => {
                    self.composer_back_with_text(key);
                    self.line_takes_place(key);
                }
            }
            self.show_heads(key);
            if !drawn_now {
                self.look_at_request(key, Instant::now());
            }
            self.draw_line(key);
        }
    }

    /// Writes session `key`'s line, if it says another thing than as drawn last.
    fn draw_line(&mut self, key: SessionKey) {
        let Some(buffer) = self.line_buffer(key) else {
            return;
        };
        // A question's choices stand in its line's place once point went to them.
        let asking = (self.hosting.natives.permissions.asks.shown(key))
            .is_some_and(|ask| ask.asking().is_some());
        if asking && self.answering(key) {
            return self.draw_choices(key, buffer);
        }
        let says = self.line_says(key, buffer);
        let width = self.line_width(key);
        let permissions = &mut self.hosting.natives.permissions;
        let Some(request) = permissions.asks.shown(key).and_then(|ask| ask.request()) else {
            return;
        };
        let Some(drawn) = permissions.requests.drawn(key) else {
            return;
        };
        let before = drawn.line.as_ref();
        // Out of sight it keeps the width it had.
        let width = width.or(before.map(|(_, width, _)| *width));
        let width = width.unwrap_or(super::card::UNSHOWN_WIDTH);
        if !drawn.stale && before.is_some_and(|before| (before.0, before.1) == (says, width)) {
            return;
        }
        let line = line(&request.block, &request.reading, says, width);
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

    /// Session `key`'s call was answered, or went: its block and its line go, unless the session's next
    /// call is to show in their place, with point where it was.
    pub(super) fn close_request(&mut self, key: SessionKey) {
        // What a question's answer input held is kept, and the draft comes back where it was.
        let answer = self
            .hosting
            .natives
            .map
            .get(&key)
            .and_then(|native| native.answer);
        let in_answer = answer.is_some_and(|answer| self.editor.tiled().0.buffer() == answer);
        if answer.is_some() {
            self.answer_input_done(key, true);
            self.answer_back(key);
        }
        self.forget_request(key);
        let next = (self.hosting.natives.permissions.asks.unshown())
            .find(|ask| ask.key == key)
            .is_some_and(|ask| ask.request().is_some());
        // Its block and its line take their place as it shows, which the caller does next.
        if next {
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
        self.editor.set_dock(transcript, DockSlot::Card, None);
        self.composer_back(key);
        if let Some(line) = line {
            self.editor.set_internal_text(line, "");
        }
        if was_in || in_answer {
            self.composer_go(key, true);
            self.point_moved_by_oso();
        }
        self.request_redraw();
    }

    /// Session `key`'s call of `tool` went otherwise than by an answer of the person's.
    pub(super) fn request_gone(&mut self, key: SessionKey, tool: &str) {
        let name = (self.hosting.table.get(key)).map_or_else(String::new, |s| s.name.clone());
        self.editor
            .message(format!("{tool} no longer waits for you in session {name}"));
        self.close_request(key);
    }

    /// Nothing of session `key`'s call is asked any more: its question, and what is written for it.
    fn forget_request(&mut self, key: SessionKey) {
        let permissions = &mut self.hosting.natives.permissions;
        permissions.requests.drawn.retain(|drawn| drawn.key != key);
        if (permissions.writing.as_ref()).is_some_and(|(writing, _)| writing.session() == key) {
            permissions.writing = None;
        }
        self.drop_unread_question(key);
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
