//! The pages of a plan's card (ADR 0180): turned with `SPC` and `DEL`.
//!
//! Must not depend on: key presses or how a frame is drawn; the card's keys ask, and this carries
//! out.

use crate::app::App;
use crate::sessions::worker::SessionKey;

impl App {
    /// Turns session `key`'s card `pages` pages on, back if negative.
    pub(super) fn turn_card(&mut self, key: SessionKey, pages: isize) {
        let asks = &mut self.hosting.natives.permissions.asks;
        let Some(question) = asks.shown_mut(key).and_then(|ask| ask.question_mut()) else {
            return;
        };
        let grows = question.grows();
        if question.turn(pages) {
            self.draw_card(key);
            self.request_redraw();
        } else if grows {
            self.editor.message("No more rows that way");
        } else {
            self.editor
                .message("RET shows all of it or goes back; C-v and M-v scroll it");
        }
    }
}
