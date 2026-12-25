//! The questions the agent channel caused, on the UI thread (ADR 0085): which connection each
//! is, and the questions the person's `y` to one of them opens; keys that must not answer one yet; and
//! closing those whose connection went.
//!
//! Must not depend on: sockets or threads, or winit; this only watches the prompts, frames and keys.
//!
//! - One the person went to takes their next key, once a frame showed it (ADR 0315, "A going takes no
//!   wait"). One that came in front by itself, as the person's `y` opens the next or as a prompt over
//!   it closes, takes none for [`QUIET`].

use std::time::{Duration, Instant};

use oso_core::key::KeyPress;
use oso_core::minibuffer::PromptId;

use super::super::App;
use super::QUIET;
use crate::channel::{Connection, Reply};

/// Why a question the agent caused takes no answer from a key yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// It came in front by itself less than [`QUIET`] ago.
    Wait,
    /// No frame showed it yet.
    NotDrawn,
}

impl Held {
    /// What the question says of it.
    fn message(self) -> &'static str {
        match self {
            Self::Wait => "Agent: wait a moment, then answer",
            Self::NotDrawn => "Not drawn yet: press it again",
        }
    }
}

/// Why `key` must not reach a question the agent caused, if it must not: one that came by itself
/// `since`, if it did, and that a frame showed, if `drawn`. `C-g` always goes through.
fn holds(since: Option<Duration>, drawn: bool, key: KeyPress) -> Option<Held> {
    if key == oso_core::keymap::CANCEL {
        return None;
    }
    if since.is_some_and(|since| since < QUIET) {
        return Some(Held::Wait);
    }
    (!drawn).then_some(Held::NotDrawn)
}

/// When the person typed in the window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::app) struct Typed {
    /// The last key or text, or a press of the mouse's button.
    pub(in crate::app) last: Option<Instant>,
    /// The one before the last key.
    pub(in crate::app) before: Option<Instant>,
    /// The first key of the last sequence of keys, as a chord's or one after an argument's, and the
    /// one before it: what an answer's wait is measured to (ADR 0182).
    pub(in crate::app) first: Option<Instant>,
    pub(in crate::app) before_first: Option<Instant>,
}

impl Typed {
    /// A key came at `now`: one that goes on with a sequence under way if `goes_on`.
    pub(in crate::app) fn key(&mut self, now: Instant, goes_on: bool) {
        self.before = self.last.replace(now);
        if !goes_on || self.first.is_none() {
            (self.first, self.before_first) = (Some(now), self.before);
        }
    }
}

impl App {
    /// Notes the prompts a channel command opened, those newer than `newest`, which are the
    /// agent's, and returns the innermost one's label if it opened any.
    pub(super) fn note_caused(
        &mut self,
        newest: Option<PromptId>,
        connection: Connection,
    ) -> Option<String> {
        // A question it asked waits for the person (ADR 0315); anything else opened.
        let asked = (self.editor.prompts().iter()).chain(self.editor.waiting_prompts());
        let mut opened: Vec<(PromptId, String)> = asked
            .filter(|prompt| prompt.from_agent() && newest.is_none_or(|n| prompt.id() > n))
            .map(|prompt| (prompt.id(), prompt.label().to_owned()))
            .collect();
        opened.sort_by_key(|(id, _)| *id);
        let name = (self.hosting.table().by_connection(connection)).map(|s| s.name.clone());
        for (id, _) in &opened {
            self.agent.caused.push((*id, connection));
            if let Some(name) = &name {
                self.editor.name_prompt_agent(*id, name);
            }
        }
        opened.pop().map(|(_, label)| label)
    }

    /// `cancel`: the question `connection` caused closes, open or waiting for the person (ADR
    /// 0315), unless another prompt is open over it.
    pub(super) fn cancel_agents_question(&mut self, connection: Connection) -> Reply {
        let own = (self.agent.caused.iter())
            .find(|&&(id, by)| by == connection && self.editor_asks(id))
            .map(|&(id, _)| id);
        match own.filter(|&id| self.editor.withdraw_agent_question(id)) {
            Some(_) => {
                self.request_redraw();
                self.agent_log("cancel: ok");
                Ok(serde_json::json!({ "cancelled": true }))
            }
            None => Err("no question this agent caused is open".into()),
        }
    }

    /// Whether prompt `id` is still asked: open, or one of the agent's questions that waits for
    /// the person (ADR 0315). One that is neither was answered, or closed with nothing run.
    pub(in crate::app) fn editor_asks(&self, id: PromptId) -> bool {
        (self.editor.prompts().iter())
            .chain(self.editor.waiting_prompts())
            .any(|prompt| prompt.id() == id)
    }

    /// The agent's question in front, if one is.
    fn agents_question(&self) -> Option<PromptId> {
        let prompt = self.editor.prompt()?;
        prompt.from_agent().then(|| prompt.id())
    }

    /// Notes which of the agent's questions is in front, and whether the person went to it: only they
    /// open one that waited. One that came by itself takes no answer until a quiet moment from now.
    fn note_agents_question(&mut self) {
        let innermost = self.agents_question();
        if innermost != self.agent.innermost {
            let gone_to = innermost.is_some_and(|id| self.agent.waited.contains(&id));
            self.agent.came_at = (!gone_to).then(Instant::now);
            self.agent.innermost = innermost;
        }
        self.agent.waited.clear();
        let waiting = self.editor.waiting_prompts().iter().map(|p| p.id());
        self.agent.waited.extend(waiting);
    }

    /// A frame was presented: it showed the agent's question in front, unless what the row says took
    /// its place, `hidden`.
    pub(in crate::app) fn agents_question_drawn(&mut self, hidden: bool) {
        self.agent.drawn = self.agents_question().filter(|_| !hidden);
    }

    /// After each event: which of the agent's questions is in front; and one that came to wait for the
    /// person is said once in the echo area, with the key that goes to it, never what it asks (ADR
    /// 0315).
    pub(in crate::app) fn note_agent_questions(&mut self) {
        self.note_asks();
        self.note_agents_question();
        let newest = self.editor.waiting_prompts().iter().map(|p| p.id()).max();
        if let Some(id) = newest
            && self.agent.told.is_none_or(|told| id > told)
        {
            self.agent.told = Some(id);
            let asker = self.editor.prompt_source(id).unwrap_or("Agent");
            let said = format!("⚠ {asker} asks you · C-c C-j answers it");
            self.editor.message(said);
            // The header says it with the echo area, not a turn of the loop later.
            self.show_waits(Instant::now());
            self.request_redraw();
        }
    }

    /// Why `key` must not answer the agent's question in front now, if it must not.
    fn agents_question_holds(&self, key: KeyPress) -> Option<Held> {
        let id = self.agents_question()?;
        let drawn = self.agent.drawn == Some(id);
        holds(self.agent.came_at.map(|at| at.elapsed()), drawn, key)
    }

    /// The person pressed `key`: why it must not reach the agent's question in front, if it must not,
    /// which the question says.
    fn key_held(&mut self, key: KeyPress) -> Option<Held> {
        // A native session's request is judged by when its key came (ADR 0165).
        let goes_on = self.dispatcher.keys_in_progress();
        self.agent.typed.key(Instant::now(), goes_on);
        // It may have come in front since the last event ended.
        self.note_agents_question();
        let held = self.agents_question_holds(key)?;
        log::debug!("agent question: a key was held: {held:?}");
        self.editor.prompt_says(held.message());
        self.request_redraw();
        Some(held)
    }

    /// Whether `key` from the window must not reach a question the channel caused yet: one that came
    /// by itself just now, or that no frame showed; it says so. `C-g` always goes through.
    pub(in crate::app) fn note_key_for_agent(&mut self, key: KeyPress) -> bool {
        self.key_held(key).is_some()
    }

    /// Whether the innermost question the agent caused, if one is open, takes a `y` now. For
    /// end-to-end flows, which wait for it before they answer.
    #[cfg(feature = "dev")]
    pub(in crate::app) fn agent_question_takes_answer(&self) -> Option<bool> {
        self.agents_question()?;
        let yes = KeyPress::plain(oso_core::key::Key::Char('y'));
        Some(self.agents_question_holds(yes).is_none())
    }

    /// Why keys from the dev socket, which stand in for the person's, must not reach a
    /// question the agent caused, if they must not: they come one at a time, and each one is held
    /// as a key from the window is. Each is the person's key for a native session's request too.
    #[cfg(feature = "dev")]
    pub(in crate::app) fn agent_holds_keys(&mut self, keys: &[KeyPress]) -> Option<&'static str> {
        let agents = self
            .editor
            .prompt()
            .is_some_and(|prompt| prompt.from_agent());
        if agents && keys.len() > 1 {
            return Some("send keys one at a time to a question the agent caused");
        }
        Some(match keys.first().and_then(|&key| self.key_held(key))? {
            Held::Wait => "a question the agent caused takes no answer yet: it came by itself",
            Held::NotDrawn => "a question the agent caused takes no answer yet: it was not drawn",
        })
    }

    /// When the person last typed in the window, if they did.
    pub(in crate::app) fn agent_person_typed(&self) -> Option<Instant> {
        self.agent.typed.last
    }

    /// When the person typed the key before the last one, if they did.
    pub(in crate::app) fn agent_key_before(&self) -> Option<Instant> {
        self.agent.typed.before
    }

    /// When the person typed in the window.
    pub(in crate::app) fn person_typed_at(&self) -> Typed {
        self.agent.typed
    }

    /// Text, a composition or a press of the mouse's button came from the window: the person is
    /// there.
    pub(in crate::app) fn person_typed(&mut self) {
        self.agent.typed.last = Some(Instant::now());
    }

    /// The question `id`, which `connection`'s request opened outside a command, as a browser's
    /// start (ADR 0206, B6a): that connection's, closed when it goes.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(in crate::app) fn note_agent_question(&mut self, id: PromptId, connection: Connection) {
        self.agent.caused.push((id, connection));
    }

    /// Forgets the questions the agent caused that have closed, and takes on those that the
    /// person's `y` to one of them opened: they are the same connection's, so that its
    /// `cancel` closes them and they close when it goes (ADR 0085).
    pub(super) fn track_follow_up_questions(&mut self) {
        let open: Vec<(PromptId, bool)> = (self.editor.prompts().iter())
            .chain(self.editor.waiting_prompts())
            .map(|prompt| (prompt.id(), prompt.from_agent()))
            .collect();
        let is_open = |id: PromptId| open.iter().any(|&(open, _)| open == id);
        // The connection whose question closed last is the one a follow-up comes from.
        if let Some(&(_, by)) = self
            .agent
            .caused
            .iter()
            .rev()
            .find(|&&(id, _)| !is_open(id))
        {
            self.agent.last_answered = Some(by);
        }
        self.agent.caused.retain(|&(id, _)| is_open(id));
        let asked = self
            .agent
            .asking
            .as_ref()
            .and_then(|asking| asking.question);
        // A session tool's question is its own: no connection's follow-up (ADR 0121, step 6).
        let tools = self.session_tool_question();
        for &(id, from_agent) in &open {
            let known = self.agent.caused.iter().any(|&(caused, _)| caused == id)
                || self.agent.orphaned.contains(&id)
                || asked == Some(id)
                || tools == Some(id);
            if !from_agent || known {
                continue;
            }
            match self
                .agent
                .last_answered
                .filter(|by| self.agent.connected.contains(by))
            {
                Some(by) => self.agent.caused.push((id, by)),
                None => self.agent.orphaned.push(id),
            }
        }
        self.close_orphaned_questions();
    }

    /// The questions `connection` caused, or every connection if `None`, take no answer any
    /// more: each closes once it is innermost, or at once if it waits for the person.
    pub(super) fn orphan_questions(&mut self, connection: Option<Connection>) {
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.agent.caused)
            .into_iter()
            .partition(|(_, by)| connection.is_none_or(|c| c == *by));
        self.agent.caused = kept;
        self.agent
            .orphaned
            .extend(gone.into_iter().map(|(id, _)| id));
        self.close_orphaned_questions();
    }

    /// The question `id` takes no answer any more: it closes once it is innermost, or at once if
    /// it waits for the person.
    pub(in crate::app) fn close_question(&mut self, id: PromptId) {
        self.agent.orphaned.push(id);
        self.close_orphaned_questions();
    }

    /// Closes the orphaned questions that wait for the person or are innermost, running nothing.
    pub(super) fn close_orphaned_questions(&mut self) {
        let waiting: Vec<PromptId> = (self.editor.waiting_prompts().iter())
            .map(|prompt| prompt.id())
            .filter(|id| self.agent.orphaned.contains(id))
            .collect();
        for id in waiting {
            self.editor.withdraw_agent_question(id);
            self.request_redraw();
        }
        while let Some(id) = self.editor.prompt().map(|prompt| prompt.id())
            && self.agent.orphaned.contains(&id)
        {
            // Not `C-g`, which puts the agent's question off (ADR 0315).
            if !self.editor.withdraw_agent_question(id) {
                self.editor.quit();
            }
            self.request_redraw();
        }
        let orphaned = std::mem::take(&mut self.agent.orphaned);
        self.agent.orphaned = orphaned
            .into_iter()
            .filter(|&id| self.editor_asks(id))
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::{Held, QUIET, Typed, holds};
    use oso_core::key::{Key, KeyPress};
    use oso_core::keymap::CANCEL;
    use std::time::{Duration, Instant};

    #[test]
    fn a_sequence_is_timed_by_its_first_key_and_the_one_before_it() {
        let start = Instant::now();
        let at = |ms| Some(start + Duration::from_millis(ms));
        let mut typed = Typed::default();
        typed.key(at(0).unwrap(), false);
        assert_eq!((typed.first, typed.before_first), (at(0), None));
        // Text typed, then a chord, an argument's key before it.
        typed.last = at(100);
        for (ms, goes_on) in [(200, false), (300, true), (900, true)] {
            typed.key(at(ms).unwrap(), goes_on);
            assert_eq!((typed.first, typed.before_first), (at(200), at(100)));
        }
        assert_eq!((typed.last, typed.before), (at(900), at(300)));
        typed.key(at(950).unwrap(), false);
        assert_eq!((typed.first, typed.before_first), (at(950), at(900)));
    }

    /// The person went to it: it takes their next key once a frame showed it. One that came by itself
    /// waits.
    #[test]
    fn a_question_takes_the_next_key_once_it_was_drawn() {
        let ms = |ms| Some(Duration::from_millis(ms));
        let quiet = u64::try_from(QUIET.as_millis()).unwrap();
        for key in ['y', 'w', 'n', '?'] {
            let key = KeyPress::plain(Key::Char(key));
            assert_eq!(holds(None, true, key), None);
            assert_eq!(holds(None, false, key), Some(Held::NotDrawn));
            assert_eq!(holds(ms(0), true, key), Some(Held::Wait));
            assert_eq!(holds(ms(quiet - 1), true, key), Some(Held::Wait));
            assert_eq!(holds(ms(quiet), true, key), None);
        }
        for drawn in [false, true] {
            assert_eq!(holds(ms(0), drawn, CANCEL), None);
        }
    }
}
