//! Since when a request's line, its
//! session's composer or its plan's edit is where an answer may come from (ADR
//! 0165, step 2e-2 and part 3d; ADR 0182, ADR 0308): since it came in front, and since the person could
//! see oso's window, as the loop says.
//!
//! Must not depend on: key presses or how a frame is drawn; the loop says when an event ended
//! and what is due.
//!
//! - Point goes to a line only as the person goes there, by `C-c C-j`, `C-x o` or a click, never by
//!   itself as it appears (ADR 0315). A line, a plan's edit or a questions' float they went to takes
//!   their next key, once a frame showed it to them ("A going takes no wait").
//! - It waits [`QUIET`] where it came by itself, in the place of a request answered or from under a
//!   prompt that closed, and once what they had seen there changes: another request, a plan drawn
//!   anew or for another width, a window that comes to show all of it, or oso's window in front
//!   again. Going there, with `C-c C-j` too where point is there already, ends that wait.
//! - A line cut by its window takes no answer.
//! - The composer, where the person writes, waits from point coming there too, as it did.

use std::time::{Duration, Instant};

use oso_core::buffer::{BufferId, Mode};

use super::Current;
use crate::app::App;
use crate::app::agent::QUIET;
use crate::sessions::worker::SessionKey;

/// How much longer a request waits once a prompt an agent opened closed.
const AFTER_AGENT: Duration = Duration::from_millis(1500);

/// When what came in front of the person at `now` waits from, a prompt an agent opened having
/// closed at `closed`, if one has.
fn waits_from(now: Instant, closed: Option<Instant>) -> Instant {
    closed.map_or(now, |closed| now.max(closed + AFTER_AGENT))
}

/// Why a place takes no answer from a key yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in super::super) enum Early {
    /// What it shows changed, or came by itself, in the quiet moment before.
    Wait,
    /// No frame showed it to the person before the key.
    NotDrawn,
}

impl Current {
    /// Point came to `place`, of session `key`'s request, at `now`; `gone_to` by the person, or by itself.
    pub(in super::super) fn new(
        (key, place): (SessionKey, BufferId),
        whole: bool,
        gone_to: bool,
        now: Instant,
    ) -> Self {
        Self {
            key,
            place,
            since: now,
            waits: (!gone_to).then_some(now),
            seen: None,
            drawn: None,
            whole,
        }
    }

    /// The person went to it, though point may have been there: their next key is meant for it, once a
    /// frame showed it to them as it is now.
    fn went(&mut self) {
        (self.waits, self.seen, self.drawn) = (None, None, None);
    }

    /// What it shows changed at `now`: a wait, if the person had seen it as it was.
    fn changed(&mut self, now: Instant) {
        self.since = self.since.max(now);
        if self.seen.is_some() {
            self.waits = self.waits.max(Some(now));
        }
    }

    /// A frame showed it to the person at `now`, `whole` or not.
    pub(in super::super) fn shown(&mut self, whole: bool, now: Instant) {
        self.seen.get_or_insert(now);
        if whole {
            self.drawn = Some(now);
        }
    }

    /// Since when it waits, if it does: what it shows having come or been drawn anew at `came`, and longer
    /// after a prompt an agent opened `closed`.
    pub(in super::super) fn waits(
        &self,
        came: Option<Instant>,
        closed: Option<Instant>,
    ) -> Option<Instant> {
        (self.changed_at(came)).map(|since| waits_from(since, closed))
    }

    /// When what it shows changed last, the person having seen it before, or it came by itself.
    fn changed_at(&self, came: Option<Instant>) -> Option<Instant> {
        let came = came.filter(|&came| self.seen.is_some_and(|seen| came > seen));
        self.waits.max(came)
    }

    /// Why it takes no answer from a key pressed `at`, if it takes none, as [`Self::waits`] says it.
    pub(in super::super) fn early(
        &self,
        (came, closed): (Option<Instant>, Option<Instant>),
        at: Instant,
    ) -> Option<Early> {
        if (self.waits(came, closed)).is_some_and(|since| at < since + QUIET) {
            return Some(Early::Wait);
        }
        let changed = self.changed_at(came);
        let shown = self.seen.is_some_and(|seen| seen <= at)
            && (self.drawn).is_some_and(|drawn| changed.is_none_or(|changed| changed <= drawn));
        (!shown).then_some(Early::NotDrawn)
    }
}

impl App {
    /// After each event: where an answer to a request may come from now, if anywhere, and since
    /// when: the place coming to be one, a prompt over it closing, its line's window coming to
    /// show all of it, or an agent's prompt closing, longer.
    pub(in crate::app::sessions::hosting::native) fn note_current_request(&mut self) {
        self.note_agents_prompt();
        // Point went there with the person's key or press, and not from under what closed over it.
        let now = Instant::now();
        let selected = self.editor.tiled().0.buffer();
        let typed = self.agent_person_typed();
        let permissions = &mut self.hosting.natives.permissions;
        let (before, noted) = permissions.selected.replace((selected, now)).unzip();
        let gone_to = before.is_some_and(|before| before != selected)
            && typed.is_some_and(|typed| noted.is_none_or(|noted| typed >= noted));
        let place = (self.answering_place()).filter(|_| self.editor.prompt().is_none());
        let Some((key, place)) = place else {
            self.hosting.natives.permissions.current = None;
            return;
        };
        let whole = self.place_shows_all(key);
        let permissions = &mut self.hosting.natives.permissions;
        match &mut permissions.current {
            Some(current) if current.key == key && current.place == place => {
                if whole && !current.whole {
                    current.changed(now);
                }
                current.whole = whole;
            }
            current => *current = Some(Current::new((key, place), whole, gone_to, now)),
        }
    }

    /// The person went to a request, by a key that goes there alone: what is in front takes their next
    /// key, whatever it waited for (ADR 0315, "A going takes no wait").
    pub(in super::super) fn went_to_request(&mut self) {
        self.note_current_request();
        if let Some(current) = &mut self.hosting.natives.permissions.current {
            current.went();
        }
        self.request_redraw();
    }

    /// Point came to a request by itself, or stayed as another took its place: it waits.
    pub(in super::super) fn came_to_request(&mut self) {
        self.note_current_request();
        if let Some(current) = &mut self.hosting.natives.permissions.current {
            current.waits = Some(Instant::now());
        }
    }

    /// A frame was presented: the place an answer may come from was shown to the person by it.
    pub(in super::super) fn place_was_drawn(&mut self) {
        let place = (self.answering_place()).filter(|_| self.editor.prompt().is_none());
        let Some((key, place)) = place else {
            return;
        };
        // A plan's edit is a text of its own, and is shown in part.
        let edit = self.plan_session(place).is_some();
        let whole = edit || self.place_shows_all(key);
        let current = &mut self.hosting.natives.permissions.current;
        if let Some(current) = current
            .as_mut()
            .filter(|at| (at.key, at.place) == (key, place))
        {
            current.shown(whole, Instant::now());
        }
    }

    /// What the wait of `current` turns on: when its block came or was drawn anew, which a plan's edit
    /// hides, and when a prompt an agent opened last closed.
    pub(in super::super) fn wait_turns_on(
        &self,
        current: Current,
    ) -> (Option<Instant>, Option<Instant>) {
        let permissions = &self.hosting.natives.permissions;
        let edit = self.plan_session(current.place).is_some();
        let came = permissions.requests.came(current.key).filter(|_| !edit);
        (came, permissions.agents_prompt_closed)
    }

    /// After each event, with a request or with none: when a prompt an agent opened last closed. A key
    /// the person meant for it may come just after, so a request waits longer then.
    pub(in crate::app::sessions::hosting::native) fn note_agents_prompt(&mut self) {
        let open = (self.editor.prompts().iter()).any(|prompt| prompt.from_agent());
        let permissions = &mut self.hosting.natives.permissions;
        if permissions.agents_prompt && !open {
            permissions.agents_prompt_closed = Some(Instant::now());
        }
        permissions.agents_prompt = open;
    }

    /// What session `key`'s request shows is new to the person: if it is the one in front, and they had
    /// seen what was there, it waits.
    pub(in super::super) fn wait_on_request_again(&mut self, key: SessionKey) {
        if let Some(current) = &mut self.hosting.natives.permissions.current
            && current.key == key
        {
            current.changed(Instant::now());
        }
    }

    /// When what came in front of the person `at` waits from, longer after a prompt an agent opened
    /// closed.
    pub(in crate::app::sessions::hosting::native) fn waits_after_agents(
        &self,
        at: Instant,
    ) -> Instant {
        waits_from(at, self.hosting.natives.permissions.agents_prompt_closed)
    }

    /// oso's window came in front, or left it.
    pub(in crate::app) fn note_window_in_front(&mut self, front: bool) {
        let sight = &mut self.hosting.natives.permissions.sight;
        sight.front(front, Instant::now());
        match front {
            true => self.request_seen_again(),
            false => self.out_of_sight(),
        }
    }

    /// oso's window was hidden, or is in sight again.
    pub(in crate::app) fn note_window_hidden(&mut self, hidden: bool) {
        let sight = &mut self.hosting.natives.permissions.sight;
        sight.hidden(hidden, Instant::now());
        match hidden {
            true => self.out_of_sight(),
            false => self.request_seen_again(),
        }
    }

    /// The person no longer sees oso's window: nothing of it is read, and a question before an answer
    /// closes.
    fn out_of_sight(&mut self) {
        self.close_unread_question();
        self.close_remote_question();
        self.sync_requests();
    }

    /// Since when the person sees oso's window, if they do.
    pub(in crate::app) fn window_seen_since(&self) -> Option<Instant> {
        self.hosting.natives.permissions.sight.since()
    }

    /// oso's window came in front, or in sight, again: the request in front, or a question before an
    /// answer, waits again, as the person may see it only now.
    fn request_seen_again(&mut self) {
        self.unread_question_waits_again();
        self.remote_question_waits_again();
        let plans = &mut self.hosting.natives.permissions.plans;
        plans.wait_again(Instant::now());
        if let Some(current) = &mut self.hosting.natives.permissions.current {
            let now = Instant::now();
            current.changed(now);
            // Whether or not a frame showed it before.
            current.waits = Some(now);
        }
        // What is in view is read by a frame drawn from now on.
        self.request_redraw();
    }

    /// Whether what session `key`'s request is answered from, its line or its questions' float, shows all
    /// of it.
    pub(super) fn place_shows_all(&self, key: SessionKey) -> bool {
        match self.asks_question(key) {
            true => self.questions_shown(key),
            false => self.line_shows_all(key),
        }
    }

    /// The selected tiled buffer, or the one beneath the prompts, if a request may be answered from
    /// it, and its session: a call's or a plan's line, the composer of its session, whatever is written
    /// there, or the edit of a plan that waits; or a call's questions' float, while it shows.
    fn answering_place(&self) -> Option<(SessionKey, BufferId)> {
        let float = self
            .editor
            .buffer_float()
            .filter(|_| self.editor.buffer_float_layout().is_some());
        if let Some(float) = float.filter(|&id| self.editor.window().buffer() == id) {
            let key = self.questions_session(float)?;
            return self.questions_shown(key).then_some((key, float));
        }
        let (window, buffer) = self.editor.tiled();
        let selected = window.buffer();
        match buffer.mode() {
            Mode::Request if window.docked().is_some() => {
                Some((self.line_session(selected)?, selected))
            }
            Mode::Plan => Some((self.waiting_edit(selected)?, selected)),
            Mode::Composer => {
                let key = self.composer_session(selected)?;
                let shown = self.hosting.natives.permissions.asks.shown(key)?;
                let answers = shown.asking().is_none() && !self.composing();
                answers.then_some((key, selected))
            }
            _ => None,
        }
    }

    /// Whether the person is in the middle of what a move of point would break: the next key,
    /// or the button's release, is meant for where point is.
    pub(in crate::app::sessions::hosting::native) fn person_in_the_middle(&self) -> bool {
        let editor = &self.editor;
        editor.prompt().is_some()
            || self.dispatcher.reads_keys()
            || self.dispatcher.keys_in_progress()
            || self.composing()
            || self.terminals.button_held()
            || editor.isearch().is_some()
            || editor.jump().is_some()
            || editor.replace().is_some()
            || editor.macro_recording()
            || editor.macro_replaying()
            || self.dispatcher.waits_for_clipboard()
            || self.dispatcher.holds_paste()
            || crate::dispatch::holds_input(editor)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use oso_core::buffer::Buffer;
    use oso_core::editor::Editor;

    use super::{AFTER_AGENT, Current, Early, waits_from};

    const NONE: (Option<Instant>, Option<Instant>) = (None, None);

    /// A place of a request at `at(0)`, `gone_to` by the person or not.
    fn came(gone_to: bool) -> (Current, impl Fn(u64) -> Instant) {
        let line = Editor::default().add_buffer(Buffer::from_text("*request: s*", ""));
        let start = Instant::now();
        let at = move |ms: u64| start + Duration::from_millis(ms);
        (Current::new((7, line), true, gone_to, start), at)
    }

    /// The person went to it: their next key answers, however soon after the one that went there, once a
    /// frame showed it whole; before that it says so.
    #[test]
    fn a_going_takes_no_wait_but_for_the_frame_that_shows_it() {
        let (mut line, at) = came(true);
        assert_eq!(line.early(NONE, at(1)), Some(Early::NotDrawn));
        assert_eq!(line.early(NONE, at(5000)), Some(Early::NotDrawn));
        line.shown(true, at(8));
        assert_eq!(line.early(NONE, at(7)), Some(Early::NotDrawn));
        assert_eq!(line.early(NONE, at(8)), None);
        // An agent's question that closed before the going, taken back or answered, is no matter.
        assert_eq!(line.early((None, Some(at(0))), at(8)), None);
        // Cut by its window, it was not shown.
        let (mut cut, at) = came(true);
        cut.shown(false, at(8));
        assert_eq!(cut.early(NONE, at(9)), Some(Early::NotDrawn));
    }

    /// What takes the place of a request the person answered came by itself: the second press of a `y`
    /// answers nothing, also under a prompt that closed; a going to it ends the wait.
    #[test]
    fn what_came_by_itself_waits_until_the_person_goes_to_it() {
        let (mut line, at) = came(false);
        line.shown(true, at(8));
        assert_eq!(line.early(NONE, at(120)), Some(Early::Wait));
        assert_eq!(line.early(NONE, at(499)), Some(Early::Wait));
        assert_eq!(line.early(NONE, at(500)), None);
        // From under an agent's question that closed, longer.
        let closed = (None, Some(at(0)));
        assert_eq!(line.early(closed, at(1999)), Some(Early::Wait));
        assert_eq!(line.early(closed, at(2000)), None);
        line.went();
        assert_eq!(line.early(closed, at(130)), Some(Early::NotDrawn));
        line.shown(true, at(140));
        assert_eq!(line.early(closed, at(141)), None);
    }

    /// Another request, a plan drawn anew, or a line that comes to show whole, under the person's hands: it
    /// waits, and for a frame of it as it is now. Before they saw anything there, it is no change.
    #[test]
    fn what_changed_under_the_hands_waits() {
        let (mut line, at) = came(true);
        line.changed(at(4));
        assert_eq!(line.waits(Some(at(5)), None), None, "nothing seen yet");
        line.shown(true, at(8));
        assert_eq!(line.early((Some(at(5)), None), at(9)), None);
        // Its block drawn anew.
        let anew = (Some(at(1000)), None);
        assert_eq!(line.early(anew, at(1001)), Some(Early::Wait));
        assert_eq!(line.early(anew, at(1500)), Some(Early::NotDrawn));
        line.shown(true, at(1016));
        assert_eq!(line.early(anew, at(1499)), Some(Early::Wait));
        assert_eq!(line.early(anew, at(1500)), None);
        // Another request in its place.
        line.changed(at(3000));
        line.shown(true, at(3010));
        assert_eq!(line.early(anew, at(3499)), Some(Early::Wait));
        assert_eq!(line.early(anew, at(3500)), None);
        // A going ends that too.
        line.changed(at(4000));
        line.went();
        line.shown(true, at(4010));
        assert_eq!(line.early(anew, at(4011)), None);
    }

    #[test]
    fn a_place_waits_longer_after_a_prompt_an_agent_opened_closed() {
        let now = Instant::now();
        assert_eq!(waits_from(now, None), now);
        assert_eq!(waits_from(now, Some(now)), now + AFTER_AGENT);
        // A request that comes a little later waits for what is left of it.
        let later = now + Duration::from_secs(1);
        assert_eq!(waits_from(later, Some(now)), now + AFTER_AGENT);
        let long = now + 2 * AFTER_AGENT;
        assert_eq!(waits_from(long, Some(now)), long);
    }
}
