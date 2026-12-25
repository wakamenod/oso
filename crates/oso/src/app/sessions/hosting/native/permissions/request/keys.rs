//! The keys of a request's line carried out (ADR 0182, "The line"): `y` allows the call once all of
//! it was read, `n` and `N` deny it, `C-u y` asks about what was not read, and the others show more of
//! it or leave it. `C-c y`, `C-c d` and `C-c D` in the session's composer answer as `y`, `n` and `N`
//! do (ADR 0308). A plan's are `y`, `a` and `A`, which approve it, with the mode after it, `e`, which edits
//! it, and `RET`, which shows it as written (ADR 0353). And `C-c C-j`, which goes to it, or opens a call's questions' float (ADR 0310).
//!
//! Must not depend on: key presses or how a frame is drawn; the commands ask, and this carries out.
//!
//! - Every answer passes `gate`, and is of the call that is shown then: what point is on is not
//!   looked at.
//! - The transcript scrolls in the window that carries the line, and point stays on the line.

use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::editor::{Approval, Editor, NativeAction};
use oso_core::window::{DockSlot, ViewSize, WindowId, screen_lines};

use super::read::uncovered;
use super::refused::{NOT_DRAWN, TOO_SOON};
use crate::app::App;
use crate::app::sessions::hosting::native::carrier::carrier;
use crate::app::sessions::hosting::native::permissions::DENIED;
use crate::app::sessions::hosting::native::permissions::answer::{
    Answer, BY_THE_PERSON, By, Early, Writing,
};
use crate::sessions::native::asks::{Ask, Form};
use crate::sessions::native::request::body::Hidden;
use crate::sessions::native::request::input::input;
use crate::sessions::native::request::reading::Left;
use crate::sessions::native::tail::Part;
use crate::sessions::worker::SessionKey;

/// What `C-c C-j` says where the request does not show.
const HIDDEN: &str = "The request is hidden: the window is too short for it";

/// What an allow says of a request that does not say wholly what would run.
const ONLY_DENIED: &str =
    "Not allowed: the request does not say what would run, so it can only be denied";

/// What an answer's key does of the request that shows, by its form alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Does {
    /// Allows a call, once all of it was read.
    Allow,
    /// Asks to allow a call unread.
    AllowUnread,
    /// Approves a plan, once all of it was read, with this mode after it.
    Approve(Approval),
    /// Asks to approve a plan unread.
    ApproveUnread,
    EditPlan,
    Deny,
    /// Declines a plan: Claude keeps planning.
    KeepPlanning,
    /// Declines with a note.
    Note,
    /// Nothing, and this is said.
    Nothing(&'static str),
}

/// What the key of `action` on a request's line does of `form`, what shows; `None` if it is no answer's.
/// Each form is named, so that none is ever answered as another.
fn does(form: Option<&Form>, action: NativeAction) -> Option<Does> {
    use NativeAction::{Allow, Approve, Deny, EditPlan, Note, Unread};
    if !matches!(action, Allow | Unread | Deny | Note | Approve(_) | EditPlan) {
        return None;
    }
    let Some(form) = form else {
        return Some(Does::Nothing("Nothing waits for an answer"));
    };
    Some(match (form, action) {
        (Form::Questions(_), _) => Does::Nothing(IN_FLOAT),
        (Form::Request(_), Allow) => Does::Allow,
        (Form::Request(_), Unread) => Does::AllowUnread,
        (Form::Request(_), Deny) => Does::Deny,
        (Form::Request(_) | Form::Plan(_), Note) => Does::Note,
        (Form::Request(_), _) => Does::Nothing(PLANS_ALONE),
        (Form::Plan(_), Allow) => Does::Approve(Approval::Manual),
        (Form::Plan(_), Unread) => Does::ApproveUnread,
        (Form::Plan(_), Approve(after)) => Does::Approve(after),
        (Form::Plan(_), EditPlan) => Does::EditPlan,
        (Form::Plan(_), _) => Does::KeepPlanning,
    })
}

/// As [`does`], of a chord of the composer's, or an answer's command run by name there: `y`'s, `n`'s and
/// `N`'s alone (ADR 0308). `C-u y`, a plan's edit and the approvals with a mode are the line's.
fn does_from_composer(form: Option<&Form>, action: NativeAction) -> Option<Does> {
    let does = does(form, action)?;
    Some(match does {
        Does::AllowUnread => Does::Nothing(
            "Not from here: C-c C-j goes to the request, where C-u y allows it unread",
        ),
        Does::ApproveUnread => {
            Does::Nothing("Not from here: C-c C-j goes to the plan, where C-u y approves it unread")
        }
        Does::EditPlan | Does::Approve(Approval::AcceptEdits | Approval::Auto) => {
            Does::Nothing("Not from here: C-c C-j goes to the plan, whose keys do that")
        }
        Does::Allow
        | Does::Approve(Approval::Manual)
        | Does::Deny
        | Does::KeepPlanning
        | Does::Note
        | Does::Nothing(_) => does,
    })
}

/// What a plan's keys say of anything else.
const PLANS_ALONE: &str = "Only a plan is approved with a mode, or edited";

/// What the CLI is told as the person declines a plan.
const KEEP_PLANNING: &str = "The person wants you to keep planning, in oso.";

/// What is said of a request that a key did not answer, as not all of it was read.
#[derive(Clone, Copy)]
pub(in crate::app::sessions::hosting::native::permissions) struct Words {
    /// That it was not answered.
    not: &'static str,
    /// What `y` does to it.
    does: &'static str,
}

impl Words {
    const CALL: Self = Self {
        not: "Not allowed",
        does: "allows",
    };
    pub(in crate::app::sessions::hosting::native::permissions) const PLAN: Self = Self {
        not: "Not approved",
        does: "approves",
    };
}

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

/// The window that carries the line of `transcript`'s request, and the rows a page of it is: those the
/// line and the composer's float leave in view, less the two that `C-v` keeps, so that no row is passed
/// over and the one under the mark of the rows below shows again.
pub(super) fn page_of(editor: &Editor, transcript: BufferId) -> Option<(WindowId, usize)> {
    let (id, regions) = carrier(editor, transcript, DockSlot::Request)?;
    let rows = uncovered(editor, transcript, regions);
    let size = editor.window_by_id(id)?.size();
    Some((id, screen_lines(ViewSize { rows, ..size })))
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
        let form = self.form(key);
        let answer = does(form, action);
        if answer.is_none() && !matches!(action, NativeAction::ReadOn(_) | NativeAction::Open) {
            return false;
        }
        if form.is_none() {
            self.editor.message("Nothing waits for you here");
            return true;
        }
        match (answer, action) {
            (Some(answer), _) => self.answer_from(key, line, answer),
            (None, NativeAction::ReadOn(pages)) => self.read_on(key, pages),
            // `RET`.
            (None, _) => match form {
                Some(Form::Plan(_)) => self.turn_plan(key),
                Some(Form::Request(_) | Form::Questions(_)) | None => self.show_input(key),
            },
        }
        self.request_redraw();
        true
    }

    /// What session `key` asks the person, if it shows a request.
    fn form(&self, key: SessionKey) -> Option<&Form> {
        let shown = self.hosting.natives.permissions.asks.shown(key)?;
        shown.asked.as_ref()
    }

    /// An answer, `action`, asked in session `key`'s composer, `composer`, by one of its chords or by a
    /// command's name: a call or a plan that waits is answered as its line's keys answer it, through the
    /// same gate; questions are answered in their float, which the echo area says.
    pub(in crate::app::sessions::hosting::native) fn composer_answers(
        &mut self,
        key: SessionKey,
        composer: BufferId,
        action: NativeAction,
    ) {
        let Some(answer) = does_from_composer(self.form(key), action) else {
            return;
        };
        self.held_key.chord_done();
        self.answer_from(key, composer, answer);
        self.request_redraw();
    }

    /// Session `key`'s request is answered as `answer` says, asked in `place`, its line or the session's
    /// composer, if the gate lets it.
    fn answer_from(&mut self, key: SessionKey, place: BufferId, answer: Does) {
        if let Does::Nothing(said) = answer {
            return self.editor.message(said);
        }
        if self.request_admits(key, place).is_none() {
            return;
        }
        let deny = |said: &str| Answer::Deny(said.to_owned(), BY_THE_PERSON.to_owned(), By::Person);
        match answer {
            Does::Allow => self.allow_request(key),
            Does::AllowUnread => self.allow_unread(key),
            Does::Approve(after) => self.approve_plan(key, after),
            Does::ApproveUnread => self.approve_unread_plan(key),
            Does::EditPlan => self.edit_plan(key),
            Does::Deny => self.answer_request(key, deny(DENIED)),
            Does::KeepPlanning => self.answer_request(key, deny(KEEP_PLANNING)),
            Does::Note => self.write_for_request(Writing::Note(key)),
            Does::Nothing(_) => {}
        }
    }

    /// `y` on session `key`'s line, which takes an answer: the call is allowed if all of it was
    /// read, its last row in view; else what is left to read is shown, and nothing is answered.
    fn allow_request(&mut self, key: SessionKey) {
        self.look_at_request(key);
        let shown = self.hosting.natives.permissions.asks.shown(key);
        // Questions are no call, and nor is a plan.
        let Some(request) = shown.and_then(|ask| ask.to_allow()) else {
            return;
        };
        if request.reading.hidden() == Hidden::Ungiven {
            return self.refuse(key, "It can only be denied", ONLY_DENIED);
        }
        if request.allows_call() {
            return self.answer_request(key, Answer::Allow(By::Person));
        }
        let left = request.reading.left();
        self.show_left(key, left, Words::CALL);
    }

    /// Session `key`'s request took no answer, as not all of it was read: what is `left` is shown, and
    /// its line says so, in `words`.
    pub(in crate::app::sessions::hosting::native::permissions) fn show_left(
        &mut self,
        key: SessionKey,
        left: Option<Left>,
        Words { not, does }: Words,
    ) {
        let selected = self.editor.tiled().0.buffer();
        let (by, unread_by) = match self.composer_session(selected) {
            Some(_) => ("C-c y", format!("C-c C-j, then C-u y, {does} it unread")),
            None => ("y", format!("C-u y {does} it unread")),
        };
        match left {
            // The message that lay over it went with this key, and no other takes its place: what
            // it lay over is read next.
            None | Some(Left::Message) => {}
            Some(Left::Moment) => self.refuse(key, NOT_DRAWN, NOT_DRAWN),
            Some(Left::Unread(at)) => {
                self.show_in_block(key, At::Body(at));
                let why = format!("{not}: here is what was not read. {unread_by}");
                self.refuse(key, "Here is what was not read", why);
            }
            Some(Left::End) => {
                self.read_on(key, isize::MAX);
                let why = format!("{not}: here is its end. {by} {does} it now");
                self.refuse(key, "Here is its end: press it again", why);
            }
            Some(Left::Hidden) => {
                let why = format!("Not all of it is shown: {unread_by}");
                self.refuse(key, "Not all of it is shown", why);
            }
        }
    }

    /// `C-u y` on session `key`'s line, which takes an answer: it asks about what was not read, once
    /// some of the block was in view; a call all read is allowed as `y` allows it.
    fn allow_unread(&mut self, key: SessionKey) {
        self.look_at_request(key);
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let Some(request) = shown.and_then(|ask| ask.to_allow()) else {
            return;
        };
        if request.reading.hidden() == Hidden::Ungiven {
            return self.refuse(key, "It can only be denied", ONLY_DENIED);
        }
        if request.reading.all_read() {
            return self.allow_request(key);
        }
        if !request.may_ask_unread() {
            return self.not_seen(key);
        }
        self.ask_unread(key);
    }

    /// Session `key`'s request is not asked about unread, as none of it was in view.
    pub(in crate::app::sessions::hosting::native::permissions) fn not_seen(
        &mut self,
        key: SessionKey,
    ) {
        let why = "Not asked: none of it was in view yet";
        self.refuse(key, TOO_SOON, why);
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
        let Some((id, page)) = page_of(&self.editor, native.buffer) else {
            return;
        };
        let rows = isize::try_from(page)
            .unwrap_or(isize::MAX)
            .saturating_mul(pages);
        if self.editor.scroll_view(id, rows) {
            return;
        }
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let reading = shown.and_then(Ask::in_block).map(|shown| shown.reading);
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
        let (id, _) = carrier(&self.editor, native.buffer, DockSlot::Request)?;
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
        let Some((ask, its)) = shown.and_then(|ask| Some((ask, ask.in_block()?))) else {
            return;
        };
        let text = input(&name, its.block.tool(), ask.call.input.as_ref());
        self.show_request_input(key, &name, &text);
    }

    /// `C-c C-j`: point goes to session `key`'s request, its line or a call's questions' float, which
    /// opens; with none, to an agent's question that waits (ADR 0315).
    pub(in crate::app::sessions::hosting::native) fn go_to_request(&mut self, key: SessionKey) {
        if self.request_waits_off_point(key) || self.request_at_point_holds(key) {
            self.go_to_own_request(key);
        } else {
            // What else waits comes next (ADR 0315).
            self.go_to_waiting(false, false);
        }
    }

    /// Whether session `key` shows a request.
    pub(in crate::app::sessions) fn own_request_shows(&self, key: SessionKey) -> bool {
        self.hosting.natives.permissions.asks.shown(key).is_some()
    }

    /// Whether session `key`'s request, which point is at, takes no answer for a moment, as it came
    /// there by itself or changed: going to it ends that (ADR 0315, "A going takes no wait").
    pub(in crate::app::sessions) fn request_at_point_holds(&self, key: SessionKey) -> bool {
        let current = self.hosting.natives.permissions.current;
        current
            .filter(|at| at.key == key)
            .is_some_and(|at| at.early(self.wait_turns_on(at), Instant::now()) == Some(Early::Wait))
    }

    /// Whether session `key` shows a request that point is not at: not on its line, nor in its
    /// questions' float.
    pub(in crate::app::sessions) fn request_waits_off_point(&self, key: SessionKey) -> bool {
        let line = self.hosting.natives.map.get(&key).and_then(|n| n.line);
        self.own_request_shows(key)
            && !self.questions_shown(key)
            && line != Some(self.editor.tiled().0.buffer())
    }

    /// Point leaves session `key` for another: its questions' float hides, the picks kept.
    pub(in crate::app::sessions) fn leave_questions(&mut self, key: SessionKey) {
        if self.questions_shown(key) {
            self.hide_questions(key);
        }
    }

    /// Point goes to session `key`'s request, which shows.
    pub(in crate::app::sessions) fn go_to_own_request(&mut self, key: SessionKey) {
        if self.asks_question(key) {
            self.open_questions(key);
            return;
        }
        match self.select_line(key) {
            true => self.went_to_request(),
            false => self.editor.message(HIDDEN),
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
#[path = "keys_tests.rs"]
mod tests;
