//! What a buffer knows of the agent channel (ADR 0085): whether the channel opened it, so
//! that the channel saves it only once the person agrees, and whether a path's name says
//! the file may hold secrets, which the channel refuses to open, a review judges the names its
//! files go by with, and a review's side is opened for highlighting under (ADR 0122); and
//! whether the channel may read its text at all, which a terminal's copy has from its terminal
//! (ADR 0203); and whether the channel, or something outside oso, changed its text since the
//! person last vouched for it, so that an Org file asks before it tangles again (ADR 0228).
//!
//! Must not depend on: the editor or the host's channel.

use std::path::Path;

use super::{Buffer, Verdict};

/// Who changed a buffer's text, other than the person at its keys, since the host last cleared
/// the mark (ADR 0228, Q11): an Org file so changed asks again before it tangles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangedBy {
    /// A command the agent channel ran, or the one the person's `y` to its question ran.
    Agent,
    /// Something outside oso changed the file, and the buffer read it.
    Outside,
}

impl Buffer {
    /// Whether `path`, as it is spelled, names a file that may hold secrets, by the patterns
    /// every buffer is judged by (ADR 0044). Only a name: where a link leads is the loader's
    /// to find.
    pub fn name_may_hold_secrets(path: &Path) -> bool {
        Self::judge_name(path) == Verdict::SecretName
    }

    /// The verdict on `path` by its name alone, as it is spelled, by the patterns every buffer
    /// is judged by (ADR 0044): [`Verdict::SecretName`] or [`Verdict::Ordinary`]. Only a name:
    /// where a link leads is the loader's to find. A text read from such a path, as a review's
    /// side (ADR 0122), is opened for highlighting with this verdict.
    pub fn judge_name(path: &Path) -> Verdict {
        crate::secret::judge_name(path)
    }

    /// Keeps the text from the agent channel from now on: for a buffer that shows what only the
    /// person may read, such as a hosted session's screen in `*Session explain*` (ADR 0121).
    /// Unlike a secret, it changes nothing else: the channel still acts while it is shown, and
    /// the person's kills, emergency copies, secure input and the modeline are as they were.
    pub fn withhold_from_agents(&mut self) {
        self.withheld_from_agents = true;
    }

    /// Keeps the text from the agent channel, or lets it read it again: for a buffer whose
    /// readability follows another's, as a terminal's copy follows its terminal's (ADR 0203).
    /// [`Self::withhold_from_agents`] is for a buffer that is the person's for good.
    pub fn set_withheld_from_agents(&mut self, withheld: bool) {
        self.withheld_from_agents = withheld;
    }

    /// Whether the agent channel may not read the text, though it may hold no secret: see
    /// [`Self::withhold_from_agents`]. The channel checks [`Self::is_secret`] as well.
    pub fn withheld_from_agents(&self) -> bool {
        self.withheld_from_agents
    }

    /// Keeps the agent channel from changing the text from now on, even while it is shown: for
    /// a buffer of a file that is the person's to change, such as the hosts they let agents open
    /// or show them (ADR 0206). The person's own changes and saves are as they were.
    pub fn keep_from_agent_changes(&mut self) {
        self.kept_from_agent_changes = true;
    }

    /// Whether the agent channel may not change the text: see
    /// [`Self::keep_from_agent_changes`].
    pub fn kept_from_agent_changes(&self) -> bool {
        self.kept_from_agent_changes
    }

    /// Who other than the person changed the text since [`Self::forget_changed_by`]: the agent
    /// channel if it did, whatever else did too.
    pub fn changed_by(&self) -> Option<ChangedBy> {
        self.changed_by
    }

    /// Notes that `by` changed the text. The agent's mark is kept over the outside's.
    pub fn note_changed_by(&mut self, by: ChangedBy) {
        if self.changed_by != Some(ChangedBy::Agent) {
            self.changed_by = Some(by);
        }
    }

    /// Clears the mark: the person vouched for the text as it is now.
    pub fn forget_changed_by(&mut self) {
        self.changed_by = None;
    }

    /// Notes that the agent channel opened it.
    pub fn mark_opened_by_agent(&mut self) {
        self.opened_by_agent = true;
    }

    /// Whether the agent channel opened it, so that the channel saves it only once the
    /// person agrees.
    pub fn opened_by_agent(&self) -> bool {
        self.opened_by_agent
    }

    /// Notes whether the agent channel is still opening it: loading it, or not yet past the
    /// channel's checks of what it may show.
    pub fn set_agent_pending(&mut self, pending: bool) {
        self.agent_pending = pending;
    }

    /// Whether the agent channel is still opening it, so that nothing shows it or takes it for
    /// the buffer of its file before the channel's checks (ADR 0087).
    pub fn agent_pending(&self) -> bool {
        self.agent_pending
    }
}

#[cfg(test)]
mod tests {
    use super::Buffer;
    use std::path::Path;

    #[test]
    fn a_name_alone_can_say_a_file_may_hold_secrets() {
        assert!(Buffer::name_may_hold_secrets(Path::new("/home/a/.env")));
        assert!(Buffer::name_may_hold_secrets(Path::new(
            "/home/a/.ssh/config"
        )));
        assert!(!Buffer::name_may_hold_secrets(Path::new(
            "/home/a/notes.md"
        )));
    }

    #[test]
    fn a_buffer_the_agent_opened_says_so() {
        let mut buffer = Buffer::from_text("notes.md", "");
        assert!(!buffer.opened_by_agent());
        buffer.mark_opened_by_agent();
        assert!(buffer.opened_by_agent());
    }
}
