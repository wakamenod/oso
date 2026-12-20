//! A native session's plan's card answered from the session's empty composer (ADR 0180): `y`, `n`
//! and `N`, typed there with nothing written, answer the card in place of going in. No letter
//! typed there answers a call or a question (ADR 0182).
//!
//! Must not depend on: how a key is dispatched, or how a frame is drawn; the app asks before it
//! hands a key to the dispatcher, which runs the card's command in place of typing.
//!
//! - Only where the card's own keys would answer now (`gate`): after the quiet moment since the
//!   card showed, since the composer was last empty and in front, and since the key before;
//!   never from a macro, nor of a card cut by its window. Where one would not, it is typed: it
//!   neither answers nor is lost.
//! - Never a plan's `a`, `A` and `e`, which grant a mode beyond the plan or open its edit and
//!   begin many a sentence, nor `RET`, the composer's line break: on the card only.
//! - Only the person's key: no text an input method commits, no repeat of a held key, and
//!   nothing replayed or held back for later.

use std::time::Instant;

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::NativeAction;
use oso_core::key::KeyPress;

use crate::app::App;
use crate::sessions::native::card::{Card, Question};

/// Whether `question`'s card takes the character `c` typed in its session's empty composer.
fn takes(question: &Question, c: char) -> bool {
    let Card::Plan { .. } = &question.card;
    matches!(c, 'y' | 'n' | 'N')
}

/// Whether `action` is one a card takes from its session's composer.
pub(super) fn takes_action(action: NativeAction) -> bool {
    matches!(
        action,
        NativeAction::Allow | NativeAction::Deny | NativeAction::Note
    )
}

impl App {
    /// After a key was handled: whether it answered a card in place of being typed, which is kept until
    /// what it asked is taken, once the event was handled.
    pub(in crate::app) fn note_card_letter(&mut self) -> bool {
        let answered = self.dispatcher.take_key_answered_card();
        if answered {
            self.hosting.natives.permissions.letter = Some(self.editor.window().buffer());
        }
        answered
    }

    /// Whether an answer asked in composer `buffer` came from a letter noted for its plan's card. It
    /// is for one answer alone.
    pub(in crate::app::sessions::hosting::native) fn take_card_letter(
        &mut self,
        buffer: BufferId,
    ) -> bool {
        self.hosting.natives.permissions.letter.take() == Some(buffer)
    }

    /// Once all that was asked of sessions was taken, no letter is kept for a later answer.
    pub(in crate::app) fn forget_card_letter(&mut self) {
        self.hosting.natives.permissions.letter = None;
    }

    /// Whether `key`, the person's next, answers the card of the session whose empty composer
    /// is selected, in place of being typed there.
    pub(in crate::app) fn composer_key_answers(&self, key: KeyPress) -> bool {
        let Some(c) = key.text() else {
            return false;
        };
        let selected = self.editor.window().buffer();
        let composer = (self.editor.buffer(selected)).is_some_and(|b| b.mode() == Mode::Composer);
        let Some(session) = composer.then(|| self.composer_session(selected)).flatten() else {
            return false;
        };
        (self.hosting.natives.permissions.asks.shown(session))
            .and_then(|ask| ask.question())
            .is_some_and(|question| takes(question, c))
            && self.composer_empty(session)
            && {
                let now = self.agent_person_typed().unwrap_or_else(Instant::now);
                (self.card_refusal(session, selected, self.agent_key_before(), now)).is_none()
            }
    }
}

#[cfg(test)]
mod tests {
    use super::takes;
    use crate::sessions::native::card::{Card, Question};

    #[test]
    fn only_the_keys_that_answer_a_plans_card_are_taken_from_the_composer() {
        // Never what grants a mode after a plan, or edits it, and no digit.
        let plan = Question::new(Card::Plan {
            plan: String::new(),
            cut: false,
        });
        let taken: String = "yYnNoOaAeE0123456789 \n"
            .chars()
            .filter(|&c| takes(&plan, c))
            .collect();
        assert_eq!(taken, "ynN");
    }
}
