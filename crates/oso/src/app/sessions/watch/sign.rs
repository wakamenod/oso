//! What the sign in the selected window's header says (ADR 0121, ADR 0315, as amended): the next that
//! waits for the person, the one `C-c C-j` goes to, and how many more do; and its blink.
//!
//! Must not depend on: how a frame is drawn, or key presses.
//!
//! - What the selected window's own conversation waits for is left out: its card says it.
//! - A session outside oso counts, and is named only where nothing waits that the key goes to.

use std::time::Instant;

use oso_core::editor::WaitSign;

use super::waiting::To;
use crate::app::App;
use crate::sessions::list::need;
use crate::sessions::state::State;
use crate::sessions::waits;
use crate::sessions::worker::SessionKey;

impl App {
    /// Before the event loop waits, and as an agent's question comes to wait: the sign says what waits now, and blinks as it is due to.
    pub(in crate::app) fn show_waits(&mut self, now: Instant) {
        let sign = self.wait_sign();
        let blink = &mut self.watch.sign_blink;
        blink.note(sign.count(), self.terminals.focused, now);
        blink.tick(now);
        let sign = sign.blinked(blink.dark(now));
        if *self.editor.wait_sign() != sign {
            self.editor.set_wait_sign(sign);
            self.request_redraw();
        }
    }

    fn wait_sign(&mut self) -> WaitSign {
        let here = self.session_here();
        let table = self.hosting.table();
        let hosted: Vec<(SessionKey, State)> = (self.watch.known.iter())
            .filter(|(key, known)| Some(**key) != here && known.state.needs_input())
            .filter(|(key, _)| table.get(**key).is_some_and(|session| !session.archived))
            .map(|(key, known)| (*key, known.state))
            .collect();
        let outside = (self.watch.externals.iter())
            .filter(|entry| !entry.archived && entry.state.needs_input());
        let outside: Vec<(String, State)> = (outside)
            .map(|entry| (entry.name.clone(), entry.state))
            .collect();
        let count = hosted.len() + outside.len() + self.editor.waiting_prompts().len();
        if count == 0 {
            return WaitSign::default();
        }
        let mut goes = self.waits_to_go_to(false);
        goes.retain(|wait| here.is_none_or(|here| wait.what != To::Session(here)));
        let session = |key| {
            let session = self.hosting.table().get(key);
            let state = hosted.iter().find(|(hosted, _)| *hosted == key);
            let name = session.map_or("", |session| &session.name);
            (name, state.map_or("", |(_, state)| word(*state)))
        };
        let (name, word) = match waits::next(goes) {
            Some(To::Ask(id)) => (self.editor.prompt_source(id).unwrap_or("Agent"), "asks"),
            Some(To::Session(key)) => session(key),
            // One with no conversation to show yet, or one outside oso.
            None => match (hosted.first(), outside.first()) {
                (Some((key, _)), _) => session(*key),
                (None, Some((name, state))) => (name.as_str(), word(*state)),
                (None, None) => ("Agent", "asks"),
            },
        };
        WaitSign::new(name, word, count)
    }
}

/// What a session in `state` waits for, as `*Spaces*` says it.
fn word(state: State) -> &'static str {
    match state {
        State::NeedsInput(reason) => need(reason),
        _ => "",
    }
}
