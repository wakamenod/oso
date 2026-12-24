//! The keys of a request's line carried out (ADR 0182, "The line"): `y` allows the call once all of
//! it was read, `n` and `N` deny it, `C-u y` asks about what was not read, and the others show more of
//! it or leave it. `C-c y`, `C-c d` and `C-c D` in the session's composer answer as `y`, `n` and `N`
//! do (ADR 0308). And `C-c C-j`, which goes to it, or opens a call's questions' float (ADR 0310).
//!
//! Must not depend on: key presses or how a frame is drawn; the commands ask, and this carries out.
//!
//! - Every answer passes `gate`, and is of the call that is shown then: what point is on is not
//!   looked at.
//! - The transcript scrolls in the window that carries the line, and point stays on the line.

use oso_core::buffer::BufferId;
use oso_core::editor::NativeAction;
use oso_core::window::{DockSlot, WindowId, screen_lines};

use super::gate::Pressed;
use super::refused::TOO_SOON;
use crate::app::App;
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::app::sessions::hosting::native::permissions::DENIED;
use crate::app::sessions::hosting::native::permissions::card::{
    Answer, BY_THE_PERSON, By, Writing,
};
use crate::sessions::native::asks::Ask;
use crate::sessions::native::request::input::input;
use crate::sessions::native::request::reading::Left;
use crate::sessions::native::tail::Part;
use crate::sessions::worker::SessionKey;

/// What `C-c C-j` says where the request does not show.
const HIDDEN: &str = "The request is hidden: the window is too short for it";

/// What a chord of the composer's, or an answer's command run by name there, says where it answers
/// nothing: of a call or a plan, only where `unread`, an argument, asks to allow it unread, which a
/// call's line and a plan's card alone do.
fn elsewhere(shown: Option<&Ask>, unread: bool) -> Option<&'static str> {
    let Some(ask) = shown else {
        return Some("Nothing waits for an answer");
    };
    if ask.asking().is_some() {
        return Some(IN_FLOAT);
    }
    match ask.request() {
        _ if !unread => None,
        Some(_) => Some("Not from here: C-c C-j goes to the request, where C-u y allows it unread"),
        None => Some("Not from here: C-c C-j goes to the plan, where C-u y approves it unread"),
    }
}

/// What `y` says while what was not read is in view.
pub(in crate::app::sessions::hosting::native::permissions) const NOT_YET: &str =
    "Not read yet: wait a moment, then answer";

/// What an answer says of questions, pressed outside their float.
const IN_FLOAT: &str = "Questions are answered in their float: C-c C-j opens it";

/// Which place of a block is shown.
#[derive(Clone, Copy)]
pub(super) enum At {
    /// Its title.
    Title,
    /// A byte of its body.
    Body(usize),
}

impl App {
    /// A key of session `key`'s line, pressed in it, `line`: `action`. Whether it was one of the
    /// line's.
    pub(in crate::app::sessions::hosting::native) fn request_key(
        &mut self,
        key: SessionKey,
        line: BufferId,
        action: NativeAction,
    ) -> bool {
        let answers = matches!(
            action,
            NativeAction::Allow | NativeAction::Unread | NativeAction::Deny | NativeAction::Note
        );
        if !answers && !matches!(action, NativeAction::ReadOn(_) | NativeAction::Open) {
            return false;
        }
        let shown = self.hosting.natives.permissions.asks.shown(key);
        if shown.is_none_or(|ask| ask.request().is_none()) {
            self.editor.message("No call waits for you here");
            return true;
        }
        // Questions are answered in their float, which only `C-c C-j` opens.
        if answers && self.asks_question(key) {
            self.editor.message(IN_FLOAT);
            return true;
        }
        match action {
            NativeAction::ReadOn(pages) => self.read_on(key, pages),
            NativeAction::Open => self.show_input(key),
            _ => {
                if let Some(pressed) = self.request_admits(key, line) {
                    self.answer_request(key, action, pressed);
                }
            }
        }
        self.request_redraw();
        true
    }

    /// An answer, `action`, asked in session `key`'s composer, `composer`, by one of its chords or by a
    /// command's name: a call that waits is answered as its line's keys answer it, and a plan as its
    /// card's, each through the same gate; questions are answered in their float, which the echo area
    /// says.
    pub(in crate::app::sessions::hosting::native) fn composer_answers(
        &mut self,
        key: SessionKey,
        composer: BufferId,
        action: NativeAction,
    ) {
        if !matches!(
            action,
            NativeAction::Allow | NativeAction::Unread | NativeAction::Deny | NativeAction::Note
        ) {
            return;
        }
        self.held_key.chord_done();
        let shown = self.hosting.natives.permissions.asks.shown(key);
        if let Some(said) = elsewhere(shown, action == NativeAction::Unread) {
            self.editor.message(said);
        } else if shown.is_some_and(|ask| ask.request().is_none()) {
            self.card_key(key, composer, action);
        } else if let Some(pressed) = self.request_admits(key, composer) {
            self.answer_request(key, action, pressed);
        }
        self.request_redraw();
    }

    /// Session `key`'s call takes an answer of the key `pressed`, `action`.
    fn answer_request(&mut self, key: SessionKey, action: NativeAction, pressed: Pressed) {
        match action {
            NativeAction::Allow => self.allow_request(key, pressed),
            NativeAction::Unread => self.allow_unread(key, pressed),
            NativeAction::Note => self.write_for_card(Writing::Note(key)),
            _ => {
                let denied = Answer::Deny(DENIED.to_owned(), BY_THE_PERSON.to_owned(), By::Person);
                self.answer_card(key, denied);
            }
        }
    }

    /// `y` on session `key`'s line, which takes an answer: the call is allowed if all of it was
    /// read, its last row in view; else what is left to read is shown, and nothing is answered.
    fn allow_request(&mut self, key: SessionKey, pressed: Pressed) {
        self.look_at_request(key, pressed.at);
        let shown = self.hosting.natives.permissions.asks.shown(key);
        // A questions' block is no call's: their float alone answers them.
        let Some(request) = shown
            .and_then(|ask| ask.request())
            .filter(|r| r.block.questions_asked().is_none())
        else {
            return;
        };
        if request.allows_call() {
            return self.answer_card(key, Answer::Allow(By::Person));
        }
        let selected = self.editor.tiled().0.buffer();
        let (by, unread_by) = match self.composer_session(selected) {
            Some(_) => ("C-c y", "C-c C-j, then C-u y, allows it unread"),
            None => ("y", "C-u y allows it unread"),
        };
        match request.reading.left() {
            // The message that lay over it went with this key, and no other takes its place: what
            // it lay over is read next.
            None | Some(Left::Message) => {}
            Some(Left::Moment) => self.refuse(key, "Not read yet: press it again", NOT_YET),
            Some(Left::Unread(at)) => {
                self.show_in_block(key, At::Body(at));
                let why = format!("Not allowed: here is what was not read. {unread_by}");
                self.refuse(key, "Here is what was not read", why);
            }
            Some(Left::End) => {
                self.read_on(key, isize::MAX);
                let why = format!("Not allowed: here is its end. {by} allows it now");
                self.refuse(key, "Here is its end: press it again", why);
            }
            Some(Left::Hidden) => {
                let why = format!("Not all of it is shown: {unread_by}");
                self.refuse(key, "Not all of it is shown", why);
            }
        }
    }

    /// `C-u y` on session `key`'s line, which takes an answer: it asks about what was not read, once
    /// some of the block was in view for long enough; a call all read is allowed as `y` allows it.
    fn allow_unread(&mut self, key: SessionKey, pressed: Pressed) {
        self.look_at_request(key, pressed.at);
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let Some(request) = shown
            .and_then(|ask| ask.request())
            .filter(|r| r.block.questions_asked().is_none())
        else {
            return;
        };
        if request.reading.all_read() {
            return self.allow_request(key, pressed);
        }
        if !request.may_ask_unread() {
            let why = "Wait until some of it was in view for a moment";
            return self.refuse(key, TOO_SOON, why);
        }
        self.ask_unread(key);
    }

    /// `SPC`, `DEL` and the block's ends: the window that carries session `key`'s line shows the
    /// transcript `pages` pages on. With nothing more below, what is left to read above.
    pub(super) fn read_on(&mut self, key: SessionKey, pages: isize) {
        match pages {
            isize::MIN => return self.show_in_block(key, At::Title),
            isize::MAX => return self.show_end(key),
            _ => {}
        }
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        let Some((id, _)) = carrier(&self.editor, native.buffer, DockSlot::Card) else {
            return;
        };
        let Some(page) = self.editor.window_by_id(id).map(|w| screen_lines(w.size())) else {
            return;
        };
        let rows = isize::try_from(page)
            .unwrap_or(isize::MAX)
            .saturating_mul(pages);
        if self.editor.scroll_view(id, rows) {
            return;
        }
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let reading = shown.and_then(|ask| ask.request()).map(|r| &r.reading);
        let above = reading.filter(|reading| pages > 0 && !reading.unread_in_view());
        match above.and_then(|reading| reading.unread()) {
            Some(at) => self.show_in_block(key, At::Body(at)),
            None => self.editor.message("No more rows that way"),
        }
    }

    /// The window that carries session `key`'s line shows `at` of its block at its top, or its
    /// block's end at its bottom if less than a window is below.
    pub(super) fn show_in_block(&mut self, key: SessionKey, at: At) {
        let Some((id, offset)) = self.place_in_block(key, at) else {
            return;
        };
        self.editor.refill_wraps();
        super::head::show_at(&mut self.editor, id, offset);
    }

    /// The window that carries session `key`'s line, and the byte of its transcript at `at` of its
    /// block.
    fn place_in_block(&self, key: SessionKey, at: At) -> Option<(WindowId, usize)> {
        let native = self.hosting.natives.map.get(&key)?;
        let (id, _) = carrier(&self.editor, native.buffer, DockSlot::Card)?;
        let offset = match at {
            // Past the row between it and what is above.
            At::Title | At::Body(0) => super::head::first(native),
            At::Body(at) => native.part_place(Part::Body).start + at,
        };
        Some((id, offset))
    }

    /// The window that carries session `key`'s line shows its block's end, and follows it.
    fn show_end(&mut self, key: SessionKey) {
        let Some((id, _)) = self.place_in_block(key, At::Title) else {
            return;
        };
        if let Some(native) = self.hosting.natives.map.get(&key) {
            self.editor.refill_wraps();
            super::head::end(&mut self.editor, native, id);
        }
    }

    /// `RET` on session `key`'s line: its call's input as JSON in `*result: NAME*`, as a result is.
    fn show_input(&mut self, key: SessionKey) {
        let name = (self.hosting.table.get(key)).map_or_else(String::new, |s| s.name.clone());
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let Some((ask, request)) = shown.and_then(|ask| Some((ask, ask.request()?))) else {
            return;
        };
        let text = input(&name, request.block.tool(), ask.call.input.as_ref());
        self.show_request_input(key, &name, &text);
    }

    /// `C-c C-j`: point goes to session `key`'s request, its line, a call's questions' float, which
    /// opens, or its card; with none, to an agent's question that waits (ADR 0315).
    pub(in crate::app::sessions::hosting::native) fn go_to_request(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        if self.hosting.natives.permissions.asks.shown(key).is_none() {
            // An agent's question that waits comes next (ADR 0315).
            if self.editor.open_waiting_prompt().is_ok() {
                return self.request_redraw();
            }
            return self.editor.message("Nothing waits for you here");
        }
        let shown = self.hosting.natives.permissions.asks.shown(key);
        if self.asks_question(key) {
            self.open_questions(key);
            return;
        }
        if shown.is_some_and(|ask| ask.request().is_some()) {
            match self.select_line(key) {
                true => self.note_current_card(),
                false => self.editor.message(HIDDEN),
            }
            return;
        }
        let dock = carrier(&self.editor, native.buffer, DockSlot::Card)
            .and(self.editor.dock_window(native.buffer, DockSlot::Card));
        match dock {
            Some(window) => {
                self.editor.select_window(window);
                self.note_current_card();
            }
            None => self.editor.message(HIDDEN),
        }
    }

    /// The window the wheel scrolls over window `id`: the one that carries it, if it is a request's
    /// line.
    pub(in crate::app) fn wheel_over_request(&self, id: WindowId) -> WindowId {
        let line = (self.editor.window_by_id(id))
            .and_then(|window| Some((window.docked()?, self.line_session(window.buffer())?)));
        let Some(((host, slot), _)) = line else {
            return id;
        };
        carrier(&self.editor, host, slot).map_or(id, |(carrier, _)| carrier)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{Ask, IN_FLOAT, elsewhere};
    use crate::sessions::native::asks::Form;
    use crate::sessions::native::asks::tests::ask;
    use crate::sessions::native::card::{Card, Question};
    use crate::sessions::native::request::picks::Picks;
    use crate::sessions::native::request::questions::{Asking, tests::asked};
    use crate::sessions::native::request::{Block, Request};

    fn shows(what: Form) -> Ask {
        let mut ask = ask(1, 7, "t1", Instant::now());
        ask.asked = Some(what);
        ask.shown = Some(Instant::now());
        ask
    }

    /// From the composer a call and a plan are answered, neither with an argument; of questions, and of
    /// nothing, the echo area says so.
    #[test]
    fn the_composer_answers_a_call_and_a_plan() {
        let call = shows(Form::Request(Box::new(Request::new(Block::call(
            "Bash",
            None,
            Instant::now(),
        )))));
        assert_eq!(elsewhere(Some(&call), false), None);
        // Unread, its line alone asks.
        assert!(elsewhere(Some(&call), true).is_some_and(|said| said.contains("C-c C-j")));
        let plan = shows(Form::Card(Question::new(Card::Plan {
            plan: String::new(),
            cut: false,
        })));
        let which = vec![asked("Which?", &["a"], false)];
        let questions = shows(Form::Questions(Box::new(Asking::new(
            Picks::new(which.clone()),
            Block::questions(&which).unwrap(),
        ))));
        assert_eq!(elsewhere(Some(&plan), false), None);
        assert!(elsewhere(Some(&plan), true).is_some_and(|said| said.contains("C-c C-j")));
        for unread in [false, true] {
            assert_eq!(elsewhere(Some(&questions), unread), Some(IN_FLOAT));
            assert_eq!(elsewhere(None, unread), Some("Nothing waits for an answer"));
        }
    }
}
