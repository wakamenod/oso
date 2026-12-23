//! A native session's side questions in the app (ADR 0239): `/btw` taken from the composer,
//! `side-question`, the running session it reads from another buffer, the question read in the
//! minibuffer, `*btw: NAME*` in the centred buffer
//! float as `*usage*`'s, its keys, the echo line when an answer comes while it is closed, and
//! the time-out of the question in flight, written to its CLI as a cancel. Answers and progress
//! come through the control layer (`control`), and a process's end through `end`; each only
//! notes the change in the rules (`sessions::native::side`), which this draws when it is due.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - A float that shows a session's side questions is drawn again when they change, and each
//!   second while one waits, so that its wait counts; its cursor stays where it was, and one at
//!   the end follows what comes. Past [`MAX_TICKED`] bytes, the wait is counted only when
//!   something else changes.
//! - A cancel that cannot be written is dropped: the question is noted as timed out either way,
//!   and its id is forgotten, so a late answer is none.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::complete::Candidate;
use oso_core::editor::NativeAction;
use oso_core::syntax::Highlights;

use super::NativeSessions;
use super::usage_view::PLACE;
use crate::app::App;
use crate::commands::side_question::{
    SIDE_QUESTION_SESSION, SIDE_QUESTION_TEXT, SIDE_SESSIONS_LIST,
};
use crate::sessions::driver::features::Feature;
use crate::sessions::native::side::drawn::{Drawn, draw};
use crate::sessions::native::side::{Changed, Refusal, Typed, typed};
use crate::sessions::worker::SessionKey;

/// The most bytes of a float drawn again each second only to count a wait.
const MAX_TICKED: usize = 1 << 20;
/// The widest a reply is drawn in the float: its most columns, as `PLACE` has them.
const WIDTH: usize = 96;
/// What asking says to a session with a control layer its CLI did not answer.
const NO_CONTROL: &str =
    "Side questions need the CLI's control protocol, which this session's CLI did not answer";

/// Each native session's `*btw: NAME*`, and the session whose question the minibuffer reads.
#[derive(Debug, Default)]
pub(super) struct Floats {
    buffers: HashMap<SessionKey, BufferId>,
    asking: Option<SessionKey>,
    /// The sessions the picker listed, by the text each reads as.
    picks: HashMap<String, SessionKey>,
}

impl App {
    /// `side-question` with no question: opens the selected native session's side questions,
    /// or with none, reads one; with `question`, the one the minibuffer read.
    pub(in crate::app) fn side_question(&mut self, question: Option<String>) {
        if let Some(question) = question {
            return match self.hosting.natives.side.asking.take() {
                Some(key) => {
                    self.side_ask(key, &question);
                }
                None => self.editor.message("No session asked for a side question"),
            };
        }
        let buffer = self.editor.window().buffer();
        let key = (self.side_session_of(buffer))
            .or_else(|| self.composer_session(buffer))
            .or_else(|| self.hosting.table().by_buffer(buffer).map(|s| s.key));
        match key {
            Some(key) if self.hosting.natives.has(key) => self.side_open(key),
            Some(_) => self
                .editor
                .message("In a terminal session, /btw is typed in its terminal"),
            None => self.side_pick(),
        }
    }

    /// Reads which running native session `side-question` is for, the one shown last first.
    fn side_pick(&mut self) {
        let rank: HashMap<BufferId, usize> = (self.editor.buffers_by_recency().into_iter())
            .enumerate()
            .map(|(rank, buffer)| (buffer, rank))
            .collect();
        let mut running: Vec<(usize, SessionKey, String)> = (self.hosting.natives.map.iter())
            .filter(|(_, native)| native.stream.is_some() && native.has(Feature::SideQuestions))
            .filter_map(|(key, native)| {
                let name = self.hosting.table.get(*key)?.name.clone();
                let rank = rank.get(&native.buffer).copied().unwrap_or(usize::MAX);
                Some((rank, *key, name))
            })
            .collect();
        if running.is_empty() {
            return self.editor.message("No native session runs to ask");
        }
        running.sort_unstable_by_key(|(rank, key, _)| (*rank, *key));
        let mut picks = HashMap::with_capacity(running.len());
        let mut rows = Vec::with_capacity(running.len());
        for (_, key, name) in running {
            let native = &self.hosting.natives.map[&key];
            // A name two sessions share reads with its transcript's buffer's name.
            let text = match picks.contains_key(&name) {
                false => name,
                true => (self.editor.buffer(native.buffer))
                    .map_or_else(|| format!("{name} ({key})"), |b| b.name().to_owned()),
            };
            let said = match (native.side.waiting(), native.side.exchanges().len()) {
                (Some(_), _) => "a side question is being answered".to_owned(),
                (None, 0) => String::new(),
                (None, 1) => "1 side question".to_owned(),
                (None, count) => format!("{count} side questions"),
            };
            rows.push(Candidate::new(text.as_str(), "", said));
            picks.insert(text, key);
        }
        self.hosting.natives.side.picks = picks;
        self.editor.set_listed(SIDE_SESSIONS_LIST, rows.into());
        self.open_host_prompt(SIDE_QUESTION_SESSION);
    }

    /// The session the picker's answer `name` stands for, if it still runs: its side questions.
    pub(in crate::app) fn side_picked(&mut self, name: &str) {
        let picks = std::mem::take(&mut self.hosting.natives.side.picks);
        match picks.get(name) {
            Some(key) if self.hosting.natives.has(*key) => self.side_open(*key),
            _ => self.editor.message(format!("No native session {name}")),
        }
    }

    /// The session whose side questions `buffer` shows, if it is a `*btw: NAME*`.
    pub(super) fn side_session_of(&self, buffer: BufferId) -> Option<SessionKey> {
        let buffers = &self.hosting.natives.side.buffers;
        (buffers.iter()).find_map(|(key, id)| (*id == buffer).then_some(*key))
    }

    /// Opens session `key`'s side questions, or with none, reads one.
    fn side_open(&mut self, key: SessionKey) {
        if self.lacks(key, Feature::SideQuestions) {
            return;
        }
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        if native.side.exchanges().len() == 0 && native.side.waiting().is_none() {
            return self.side_read(key);
        }
        self.side_show(key);
    }

    /// Reads a side question for session `key` in the minibuffer.
    fn side_read(&mut self, key: SessionKey) {
        if self.open_host_prompt(SIDE_QUESTION_TEXT).is_some() {
            self.hosting.natives.side.asking = Some(key);
        }
    }

    /// `/btw` in session `key`'s composer, sent: whether it was one, taken here, so that it is
    /// neither sent nor queued. The composer keeps its text unless a question was asked.
    pub(super) fn side_from_composer(&mut self, key: SessionKey, text: &str) -> bool {
        match typed(text) {
            None => return false,
            Some(_) if self.lacks(key, Feature::SideQuestions) => {}
            Some(Typed::Bare) => match self.hosting.natives.map.get(&key) {
                Some(native) if native.side.exchanges().len() > 0 => self.side_show(key),
                Some(native) if native.side.waiting().is_some() => self.side_show(key),
                _ => self.editor.message("/btw takes a question"),
            },
            Some(Typed::Question(question)) => {
                if self.side_ask(key, question) {
                    self.sent_from_composer(key, text);
                }
            }
        }
        true
    }

    /// Asks session `key` `question`, and shows its side questions: whether it was asked.
    fn side_ask(&mut self, key: SessionKey, question: &str) -> bool {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return false;
        };
        let Some(stream) = native.stream.as_ref() else {
            self.editor
                .message("The session is not running: resume it to ask a side question");
            return false;
        };
        let line = match native
            .side
            .ask(native.control.as_mut(), question, Instant::now())
        {
            Ok(line) => line,
            Err(refusal) => {
                self.editor.message(match refusal {
                    Refusal::Empty => "/btw takes a question",
                    Refusal::Busy => "A side question is being answered: k in its float cancels it",
                    Refusal::Starting => {
                        "Not asked: the session is starting. Ask again in a moment"
                    }
                    Refusal::NoControl => NO_CONTROL,
                });
                return false;
            }
        };
        if stream.side(line).is_err() {
            native.side.not_written(native.control.as_mut());
            self.editor
                .message("The side question was not written: the session ended");
        }
        self.side_show(key);
        true
    }

    /// Shows session `key`'s side questions in the float, drawn now, and marks them seen.
    fn side_show(&mut self, key: SessionKey) {
        let Some(id) = self.side_float_buffer(key) else {
            return;
        };
        self.side_write(key, id, Instant::now());
        if let Err(why) = self.editor.open_buffer_float(id, PLACE) {
            return self
                .editor
                .error(format!("Cannot show the side questions: {why}"));
        }
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.side.seen();
        }
        self.request_redraw();
    }

    /// Session `key`'s `*btw: NAME*`, made if it is not there.
    fn side_float_buffer(&mut self, key: SessionKey) -> Option<BufferId> {
        let kept = self.hosting.natives.side.buffers.get(&key).copied();
        if let Some(id) = kept.filter(|id| self.editor.buffer(*id).is_some()) {
            return Some(id);
        }
        let name = self.hosting.table.get(key)?.name.clone();
        let id = (self.editor).add_internal_buffer(format!("*btw: {name}*"), Mode::SideQuestion);
        if let Some(buffer) = self.editor.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        // Its long lines wrap at the float's width, not past its edge (ADR 0193).
        self.editor.set_wraps(id, true);
        self.hosting.natives.side.buffers.insert(key, id);
        Some(id)
    }

    /// Draws session `key`'s side questions at `now` in its buffer `id`, its cursor kept where
    /// it was, or at the end if it was there.
    fn side_write(&mut self, key: SessionKey, id: BufferId, now: Instant) {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        let Drawn { text, looks } = draw(&native.side, now, WIDTH);
        let window = self.editor.window();
        let old = (self.editor.buffer(id)).map_or(0, |buffer| buffer.text().len());
        let at = match window.buffer() == id {
            true => window.selections.primary().cursor,
            false => old,
        };
        // Written in two parts after an empty text: the cursor ends where the first part does.
        let at = if at >= old {
            text.len()
        } else {
            floor(&text, at)
        };
        self.editor.set_internal_text(id, "");
        self.editor.append_internal_text(id, &text[..at], &[]);
        self.editor.append_internal_text(id, &text[at..], &[]);
        let mut highlights = Highlights::new(text.len());
        for (range, look) in looks {
            highlights.replace(range.clone(), [(range.len(), Some(look))]);
        }
        let _ = self.editor.set_internal_highlights(id, highlights);
    }

    /// `*btw: NAME*`'s keys, for session `key`.
    pub(super) fn side_key(&mut self, key: SessionKey, action: NativeAction) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        match action {
            NativeAction::SideQuestionAsk => self.side_read(key),
            NativeAction::SideQuestionCancel => match native.side.cancel(native.control.as_mut()) {
                Some(line) => {
                    if let Some(stream) = native.stream.as_ref()
                        && stream.side(line).is_err()
                    {
                        log::info!("native session: a side question's cancel was not written");
                    }
                    self.side_show(key);
                }
                None => self.editor.message("No side question is being answered"),
            },
            NativeAction::SideQuestionCopy => {
                let last =
                    (native.side.exchanges().rev()).find_map(|exchange| match &exchange.outcome {
                        crate::sessions::native::side::Outcome::Answered { text, .. } => {
                            Some(text.clone())
                        }
                        _ => None,
                    });
                let Some(text) = last else {
                    return self.editor.message("No answer to copy");
                };
                let secret = (self.editor.buffer(native.buffer)).is_some_and(Buffer::is_secret);
                self.editor.kill_new(&text, secret);
                self.editor.message("Copied the answer's Markdown");
            }
            NativeAction::SideQuestionClear => {
                native.side.clear();
                self.side_show(key);
                self.editor
                    .message("Side questions forgotten: the next starts afresh");
            }
            _ => {}
        }
    }

    /// When a side question is next due: its time-out, the next second of a wait the float
    /// counts, or now, for a change not drawn yet.
    pub(super) fn side_deadline(&self) -> Option<Instant> {
        let natives = &self.hosting.natives;
        let shown = self
            .editor
            .buffer_float()
            .and_then(|id| self.side_session_of(id));
        (natives.map.iter())
            .filter_map(|(key, native)| {
                if native.side.changed() {
                    return Some(Instant::now());
                }
                let tick = (Some(*key) == shown)
                    .then(|| native.side.waiting())
                    .flatten()
                    .filter(|_| self.side_ticks(*key))
                    .map(|waiting| next_second(waiting.since, Instant::now()));
                [native.side.deadline(), tick].into_iter().flatten().min()
            })
            .min()
    }

    /// Carries out what is due of each native session's side questions at `now`: the cancel of
    /// one not answered in time, what changed drawn, and the wait counted.
    pub(super) fn side_due(&mut self, now: Instant) {
        for native in self.hosting.natives.map.values_mut() {
            let Some(line) = native.side.due(native.control.as_mut(), now) else {
                continue;
            };
            if let Some(stream) = native.stream.as_ref()
                && stream.side(line).is_err()
            {
                log::info!("native session: a side question's cancel was not written");
            }
        }
        let shown = self
            .editor
            .buffer_float()
            .and_then(|id| self.side_session_of(id));
        let keys: Vec<SessionKey> = self.hosting.natives.map.keys().copied().collect();
        for key in keys {
            let Some(native) = self.hosting.natives.map.get_mut(&key) else {
                continue;
            };
            let changed = native.side.take_changed();
            let unread = native.side.unread();
            let ticks = Some(key) == shown && native.side.waiting().is_some();
            if changed.is_none() && !(ticks && self.side_ticks(key)) {
                continue;
            }
            if let Some(id) = self.hosting.natives.side.buffers.get(&key).copied() {
                self.side_write(key, id, now);
            }
            match (changed, Some(key) == shown) {
                (_, true) => {
                    if let Some(native) = self.hosting.natives.map.get_mut(&key) {
                        native.side.seen();
                    }
                }
                (Some(Changed::Ended), false) if unread => {
                    let name = (self.hosting.table.get(key)).map_or("", |s| s.name.as_str());
                    let said = format!("Side question answered in {name}: C-c a q");
                    self.editor.message(said);
                }
                _ => {}
            }
            self.request_redraw();
        }
    }

    /// Whether session `key`'s float is small enough to be drawn again only to count a wait.
    fn side_ticks(&self, key: SessionKey) -> bool {
        let id = self.hosting.natives.side.buffers.get(&key);
        let buffer = id.and_then(|id| self.editor.buffer(*id));
        buffer.is_some_and(|buffer| buffer.text().len() <= MAX_TICKED)
    }

    /// The `*btw: NAME*` of each session gone goes with it, and the question read for one.
    pub(super) fn side_sweep(&mut self) {
        let natives = &mut self.hosting.natives;
        let gone: Vec<SessionKey> = (natives.side.buffers.keys())
            .filter(|key| !natives.map.contains_key(key))
            .copied()
            .collect();
        if natives
            .side
            .asking
            .is_some_and(|key| !natives.map.contains_key(&key))
        {
            natives.side.asking = None;
        }
        for key in gone {
            let Some(id) = self.hosting.natives.side.buffers.remove(&key) else {
                continue;
            };
            if self.editor.buffer_float() == Some(id) {
                self.editor.close_buffer_float();
            }
            self.editor.remove_internal_buffer(id);
        }
    }
}

impl NativeSessions {
    /// Whether the session whose transcript `buffer` is has a side question's answer not seen,
    /// which its footer marks.
    pub(in crate::app) fn side_unread(&self, buffer: BufferId) -> bool {
        (self.map.values()).any(|native| native.buffer == buffer && native.side.unread())
    }
}

/// The next whole second after `since` past `now`.
fn next_second(since: Instant, now: Instant) -> Instant {
    let waited = now.saturating_duration_since(since).as_secs();
    since + Duration::from_secs(waited + 1)
}

/// The char boundary at or before `at` in `text`.
fn floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}
