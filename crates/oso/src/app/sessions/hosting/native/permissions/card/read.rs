//! What of a plan is left to read before an approval on its card takes it (ADR 0182, "Reading"): what is
//! left is shown, as on a call's line, and `C-u y` asks first.
//!
//! Must not depend on: key presses or how a frame is drawn; what was read is the reading's own to say,
//! and the gate was passed.

use oso_core::editor::Approval;

use crate::app::App;
use crate::app::sessions::hosting::native::permissions::request::gate::Pressed;
use crate::app::sessions::hosting::native::permissions::request::keys::NOT_YET;
use crate::sessions::native::card::Question;
use crate::sessions::native::request::reading::Left;
use crate::sessions::worker::SessionKey;

/// What of a plan an approval would take unread: how many of its lines, of how many, and whether it is
/// longer than oso keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Unread {
    pub(super) lines: usize,
    pub(super) of: usize,
    pub(super) cut: bool,
}

/// What of `question`'s plan was not read, if anything.
fn unread(question: &Question) -> Option<Unread> {
    let (read, of) = question.reading.lines();
    let cut = question.cut();
    (cut || !question.reading.all_read()).then_some(Unread {
        lines: of - read,
        of,
        cut,
    })
}

/// What the echo area says of what is `left`, the card having `turned` to it or not, `by` being what
/// approves it unread; nothing where a message would lie over it.
fn said(left: Left, turned: bool, by: &str) -> Option<String> {
    Some(match left {
        Left::Message => return None,
        Left::Moment => NOT_YET.to_owned(),
        Left::Unread(_) if turned => format!("Not approved: here is what was not read. {by}"),
        Left::End => "Not approved: here is its end. The same key approves it now".to_owned(),
        Left::Unread(_) | Left::Hidden => format!("Not all of it is shown: {by}"),
    })
}

impl App {
    /// Whether all of session `key`'s plan was read, its last row in view, as an approval is `pressed`;
    /// else its card shows what was not, and the echo area says so.
    pub(super) fn plan_was_read(&mut self, key: SessionKey, pressed: Pressed) -> bool {
        self.look_at_request(key, pressed.at);
        let by = match self.point_in_composer(key) {
            true => "C-c C-j, then C-u y, approves it unread",
            false => "C-u y approves it unread",
        };
        let asks = &mut self.hosting.natives.permissions.asks;
        let Some(question) = asks.shown_mut(key).and_then(|ask| ask.question_mut()) else {
            return false;
        };
        let Some(left) = question.left() else {
            return true;
        };
        let turned = match left {
            Left::Unread(at) => question.go(at),
            Left::End => question.go_to_end(),
            Left::Message | Left::Moment | Left::Hidden => false,
        };
        if turned {
            self.draw_card(key);
        }
        if let Some(said) = said(left, turned, by) {
            self.editor.message(said);
        }
        self.request_redraw();
        false
    }

    /// `C-u y` on session `key`'s card: it asks about what was not read, once some of it was in view for
    /// long enough; a plan all read is approved as `y` approves it.
    pub(super) fn approve_unread_plan(&mut self, key: SessionKey, pressed: Pressed) {
        self.look_at_request(key, pressed.at);
        let shown = self.hosting.natives.permissions.asks.shown(key);
        let Some(question) = shown.and_then(|ask| ask.question()) else {
            return;
        };
        let seen = question.reading.may_ask();
        if self.plan_unread(key).is_none() || self.plan_edited(key) {
            return self.approve_plan_card(key, Approval::Manual, pressed);
        }
        if !seen {
            return self
                .editor
                .message("Wait until some of it was in view for a moment");
        }
        self.ask_approval(key, Approval::Manual, None);
    }

    /// How many of the lines of the plan that waits were read, and how many it has, if the selected window
    /// is of a session with one. For end-to-end flows.
    #[cfg(feature = "dev")]
    pub(in crate::app) fn card_lines_read(&self) -> Option<(usize, usize)> {
        let from = self.editor.window().buffer();
        let key = self
            .card_session(from)
            .or_else(|| self.composer_session(from))?;
        let shown = self.hosting.natives.permissions.asks.shown(key)?;
        Some(shown.question()?.reading.lines())
    }

    /// What of the plan session `key`'s card asks about was not read on it, if anything.
    pub(super) fn plan_unread(&self, key: SessionKey) -> Option<Unread> {
        let shown = self.hosting.natives.permissions.asks.shown(key);
        shown.and_then(|ask| ask.question()).and_then(unread)
    }
}

#[cfg(test)]
mod tests {
    use super::{Unread, said, unread};
    use crate::sessions::native::card::{Card, Question};
    use crate::sessions::native::request::reading::Left;

    #[test]
    fn a_plan_never_shown_is_unread_and_one_cut_always() {
        let plan = |cut| {
            let plan = "a\nb\nc".to_owned();
            unread(&Question::new(Card::Plan { plan, cut }))
        };
        for cut in [false, true] {
            let (lines, of) = (3, 3);
            assert_eq!(plan(cut), Some(Unread { lines, of, cut }));
        }
    }

    #[test]
    fn what_is_left_is_said_and_never_over_what_a_message_lay_on() {
        let says = |left, turned| said(left, turned, "C-u y approves it unread");
        assert_eq!(says(Left::Message, false), None);
        for (left, turned, what) in [
            (Left::Moment, false, "wait a moment"),
            (Left::Unread(7), true, "here is what was not read. C-u y"),
            (Left::Unread(7), false, "Not all of it is shown: C-u y"),
            (Left::End, true, "here is its end"),
            (Left::Hidden, false, "Not all of it is shown: C-u y"),
        ] {
            let said = says(left, turned).unwrap();
            assert!(said.contains(what), "{left:?}: {said}");
        }
    }
}
