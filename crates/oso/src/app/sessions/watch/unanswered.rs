//! What waits for the person and is out of their sight, told in the echo area and by the system's own
//! sign (ADR 0121, "A wait is told until it is answered, as amended"): a session that needs input, and
//! an agent's question put off or not gone to. `sessions::unanswered` says when.
//!
//! Must not depend on: how a frame is drawn, or key presses.
//!
//! - A native session's conversation is in sight in any window, a terminal in the selected one alone,
//!   also while a prompt is open over it: opening one is no leaving.
//! - The line names a session, and never what it asks (ADR 0121).

use std::time::Instant;

use oso_platform::notify::Kind;

use super::waiting::To;
use crate::app::App;
use crate::sessions::attention::Notice;
use crate::sessions::state::State;
use crate::sessions::unanswered::{Sight, Wait};
use crate::sessions::worker::SessionKey;

/// The key that goes to what waits, as the line says it.
const KEY: &str = "C-c C-j";

/// The line for what waits: of one, its name and what it does; of more, how many.
fn line(told: &[(String, &'static str)]) -> String {
    match told {
        [(name, does)] => format!("{name} {does} · {KEY}"),
        _ => format!("{} wait for you · {KEY}", told.len()),
    }
}

impl App {
    /// Before the event loop waits: what waits is looked at, and what is due of it is told.
    pub(super) fn tell_unanswered(&mut self, now: Instant) {
        let waits = self.unanswered_now();
        if waits.is_empty() && self.watch.unanswered.is_empty() {
            return;
        }
        self.watch.unanswered.note(&waits, now);
        let told = self.watch.unanswered.tick(now);
        if told.is_empty() {
            return;
        }
        let away = !self.at_oso();
        let named: Vec<_> = told.iter().map(|&wait| self.says_of(wait)).collect();
        self.watch.attention.hold(now);
        let (kind, text) = (Kind::NeedsInput, line(&named));
        self.tell_notice(Notice { kind, text }, away);
        self.request_redraw();
    }

    /// Whether oso's window is in front of the person, and in sight.
    pub(super) fn at_oso(&self) -> bool {
        self.window_seen_since().is_some()
    }

    /// What waits and is told in words: nothing with `needs_input` turned off.
    fn unanswered_now(&self) -> Vec<Wait<To>> {
        match self.watch.attention.tells_waits() {
            true => self.all_waits(),
            false => Vec::new(),
        }
    }

    /// All that waits, and whether the person can see it.
    pub(super) fn all_waits(&self) -> Vec<Wait<To>> {
        let at_oso = self.at_oso();
        let sight = |seen| match (at_oso, seen) {
            (false, _) => Sight::Away,
            (true, true) => Sight::Seen,
            (true, false) => Sight::Elsewhere,
        };
        let table = self.hosting.table();
        let sessions = (self.watch.known.iter())
            .filter(|(_, known)| matches!(known.state, State::NeedsInput(_)))
            .filter(|(key, _)| table.get(**key).is_some_and(|session| !session.archived))
            .map(|(&key, _)| Wait {
                key: To::Session(key),
                sight: sight(self.session_in_sight(key)),
                said: false,
            });
        // One that is open is before the person, whatever they do of it.
        let open = (self.editor.prompts().iter()).filter(|prompt| prompt.from_agent());
        let asks = (self
            .editor
            .waiting_prompts()
            .iter()
            .map(|prompt| (prompt, false)))
        .chain(open.map(|prompt| (prompt, true)))
        .map(|(prompt, seen)| Wait {
            key: To::Ask(prompt.id()),
            sight: sight(seen),
            said: true,
        });
        sessions.chain(asks).collect()
    }

    /// Whether session `key` is in view of a person at oso.
    fn session_in_sight(&self, key: SessionKey) -> bool {
        let selected = self.editor.tiled().0.buffer();
        let terminal = self.hosting.table().by_buffer(selected);
        terminal.is_some_and(|session| session.key == key) || self.native_in_view(key)
    }

    /// Who waits, and what the line says they do.
    fn says_of(&self, wait: To) -> (String, &'static str) {
        match wait {
            To::Session(key) => {
                let session = self.hosting.table().get(key);
                let name = session.map_or_else(String::new, |session| session.name.clone());
                (name, "needs input")
            }
            To::Ask(id) => {
                let asker = self.editor.prompt_source(id).unwrap_or("Agent");
                (asker.to_owned(), "asks you")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::line;

    #[test]
    fn the_line_names_one_and_counts_more_with_the_key() {
        let one = || ("fix-login".to_owned(), "needs input");
        let ask = || ("weather".to_owned(), "asks you");
        assert_eq!(line(&[one()]), "fix-login needs input · C-c C-j");
        assert_eq!(line(&[ask()]), "weather asks you · C-c C-j");
        assert_eq!(line(&[one(), ask(), one()]), "3 wait for you · C-c C-j");
    }
}
