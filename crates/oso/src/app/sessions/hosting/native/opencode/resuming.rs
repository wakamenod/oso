//! A stopped session on opencode that resumes (ADR 0341, step 7.1): what its start is given beside a new
//! one's, and what its row says of the turn its process left.
//!
//! Must not depend on: how a frame is drawn, or opencode's lines.
//!
//! - **oso writes it nothing.** opencode goes on with nothing by itself, as measured, so a turn that was cut
//!   off stays so until the person writes, and the row says it (the author, 2026-12-25).
//! - A subagent that was cut off is lost, and opencode does not tell the agent. oso says it to the person
//!   alone, where it saw one at work; it puts no words into their message.

use crate::app::App;
use crate::sessions::driver::Driver;
use crate::sessions::hosted::Hosted;
use crate::sessions::start::NativeOrder;
use crate::sessions::start::opencode::refused_on;
use crate::sessions::worker::SessionKey;

/// Over in a moment, unlike the rest.
const LOOKS: &str = "oso still looks for its host";

/// Of one whose conversation neither the record nor a host names.
pub(in crate::app::sessions::hosting::native) const UNKNOWN: &str = "oso does not know its conversation: opencode may not have opened it, or its host does not answer";

/// What the end of a process on opencode cut off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::app::sessions::hosting::native) struct Cut {
    /// A turn whose end nothing said.
    pub(super) turn: bool,
    /// Subagents at work, as the plugin said last.
    pub(super) subagents: bool,
}

impl Cut {
    /// What the row of the resume says after `row`, that it resumed.
    pub(in crate::app::sessions::hosting::native) fn resumed(self, row: &str) -> String {
        let mut said = row.to_owned();
        if self.turn {
            said += " The last turn was cut off: nothing goes on until you write.";
        }
        if self.subagents {
            said += " Subagents that were at work are gone, and the agent does not know it.";
        }
        said
    }
}

impl App {
    /// Whether opencode can go on with `session`, which does not run and has its buffer.
    ///
    /// # Errors
    ///
    /// Why not, for the person.
    pub(in crate::app::sessions::hosting) fn resumable_on_opencode(
        &self,
        session: &Hosted,
    ) -> Result<(), String> {
        match self.no_resume_on_opencode(session, false) {
            Some(why) => Err(format!("Session {} does not resume: {why}", session.name)),
            None => Ok(()),
        }
    }

    /// Whether an agent's `session_resume` can have opencode go on with `session`, which does not run: looked
    /// at before the person is asked. One archived without its buffer gets a new one first, so what only a
    /// buffer holds is looked at then.
    ///
    /// # Errors
    ///
    /// Why not, for the agent.
    pub(in crate::app::sessions) fn agent_resumable_on_opencode(
        &self,
        session: &Hosted,
    ) -> Result<(), String> {
        let open = (session.buffer).is_some_and(|buffer| self.editor.buffer(buffer).is_some());
        match self.no_resume_on_opencode(session, session.archived && !open) {
            Some(LOOKS) => Err(format!(
                "that session does not resume yet: {LOOKS}; try again in a moment"
            )),
            Some(why) => Err(format!("that session does not resume: {why}")),
            None => Ok(()),
        }
    }

    /// Why opencode cannot go on with `session`, `closed` when its buffer comes back first.
    fn no_resume_on_opencode(&self, session: &Hosted, closed: bool) -> Option<&'static str> {
        if let Some(why) = refused_on(std::env::consts::OS) {
            return Some(why);
        }
        // Its space's gate then judges it.
        if self.is_space_directory(&session.directory) && !self.orchestrates(&session.id) {
            return Some("on opencode, only a space's orchestrator runs in its directory");
        }
        // A terminal's resume is Claude Code's.
        if !closed && !self.hosting.natives.has(session.key) {
            return Some("oso has no transcript of it");
        }
        let resuming = &self.hosting.natives.resuming;
        if resuming.holds_back(session.key) {
            return Some(LOOKS);
        }
        if resuming.attaching.still_ends(session.key) {
            return Some("its opencode has not ended yet");
        }
        if self.conversation_unknown(session) {
            return Some(UNKNOWN);
        }
        if session.conversation.is_none() {
            return Some("opencode never opened it, so there is nothing to go on with");
        }
        None
    }

    /// Has `order`, of native session `key` that resumes, run on opencode where the session does: under
    /// the permissions in force now, and with opencode's own tools only if it had them, by who started it.
    pub(in crate::app::sessions::hosting) fn resumes_on_its_driver(
        &mut self,
        key: SessionKey,
        order: NativeOrder,
    ) -> NativeOrder {
        let session = self.hosting.table.get(key);
        let Some(session) = session.filter(|session| session.driver == Driver::Opencode) else {
            return order;
        };
        let orchestrates = self.orchestrates(&session.id);
        let started = (session.origin, session.parent.is_some(), orchestrates);
        let conversation = session.conversation.clone();
        // Its notes wait for its earlier turns only where its rows hold none of them.
        let earlier = (self.hosting.natives.map.get(&key))
            .is_some_and(|native| native.notes_after_past.is_some());
        let mut order = self.on_opencode(key, order, started, conversation);
        if let Some(opencode) = &mut order.opencode {
            opencode.earlier = earlier;
        }
        order
    }

    /// Native session `key`'s start on opencode is over, and it takes messages: a resume's row is said now, as
    /// one that failed before did not resume.
    pub(super) fn opencode_takes_messages(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let Some(watch) = &mut native.opencode else {
            return;
        };
        let steers = (native.stream.as_ref()).is_some_and(|stream| stream.steers());
        native.composing.steering.on_opencode(steers);
        watch.clock = None;
        // It is in the host's log now, which says so to the next oso whatever the blob says.
        let first = watch.first.take().is_some();
        let rows = [watch.resumed.take(), watch.untested.take()];
        for said in rows.iter().flatten() {
            self.native_note_row(key, said);
        }
        if first {
            self.keep_in_host(key);
        }
    }

    /// Notes what the end of native session `key`'s process on opencode cuts off, by the plugin's last word.
    /// One that never opened its session leaves what the process before it cut, and the notes that waited
    /// for its earlier turns are said now.
    pub(in crate::app::sessions::hosting::native) fn note_cut(&mut self, key: SessionKey) {
        let conversation =
            (self.hosting.table.get(key)).and_then(|session| session.conversation.as_deref());
        let subagents = conversation.is_some_and(|conversation| {
            let plugins = &self.hosting.natives.permissions.plugins;
            plugins.runs(key, conversation).1
        });
        if let Some(native) = self.hosting.natives.map.get_mut(&key)
            && (native.opencode.as_ref()).is_some_and(super::Watch::opened)
        {
            native.cut = Cut {
                turn: native.composing.busy,
                subagents,
            };
        }
        if (self.hosting.natives.map.get(&key)).is_some_and(|native| native.opencode.is_some()) {
            self.native_past_given_up(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Cut;

    /// Only what was cut off is said, and nothing is said to go on by itself.
    #[test]
    fn the_row_of_a_resume_says_what_was_cut_off() {
        let said = |turn, subagents| Cut { turn, subagents }.resumed("Resumed.");
        assert_eq!(said(false, false), "Resumed.");
        assert_eq!(
            said(true, false),
            "Resumed. The last turn was cut off: nothing goes on until you write."
        );
        assert_eq!(
            said(false, true),
            "Resumed. Subagents that were at work are gone, and the agent does not know it."
        );
        assert_eq!(
            said(true, true),
            "Resumed. The last turn was cut off: nothing goes on until you write. Subagents that were at \
             work are gone, and the agent does not know it."
        );
    }
}
