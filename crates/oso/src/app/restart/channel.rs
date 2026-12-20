//! The agent channel over a restart that stops short: how it was on when the restart began,
//! for the person or only for hosted sessions' oso tools, and coming back so, not as the
//! person's own when only a session's start had turned it on.
//!
//! Must not depend on: the channel's sockets or threads; it only reads and asks the app.

use super::super::App;
use super::Wanted;

impl App {
    /// How the agent channel is on now, if it is.
    pub(super) fn channel_mode_now(&self) -> Option<Wanted> {
        channel_mode(self.agent_channel_on(), self.agent_channel_for_sessions())
    }

    /// Turns the agent channel on again as it was when the restart began, if it was on.
    pub(super) fn restore_the_channel(&mut self) {
        match self.restart.channel_was.take() {
            Some(Wanted::Person) => self.start_agent_channel(),
            Some(Wanted::Session) => self.turn_agent_channel_on_for_a_session(),
            None => {}
        }
    }

    /// Says `said` of a restart that is over, and once more when the agent channel has started,
    /// if it starts now or once the restart lets it: its coming on takes the echo area.
    pub(in crate::app) fn say_of_the_restart(&mut self, said: String) {
        let starts = self.agent_channel_starting() || self.restart.channel_wanted.is_some();
        self.restart.stayed = starts.then(|| said.clone());
        self.editor.message(said);
    }

    /// What a restart that is over said, once: the channel it turned on has started, or could
    /// not.
    pub(in crate::app) fn take_restart_stayed(&mut self) -> Option<String> {
        self.restart.stayed.take()
    }
}

/// How a channel that is `on`, and on only `for_sessions` if so, is on: as the person's, as
/// hosted sessions', or not at all.
fn channel_mode(on: bool, for_sessions: bool) -> Option<Wanted> {
    match (on, for_sessions) {
        (false, _) => None,
        (true, true) => Some(Wanted::Session),
        (true, false) => Some(Wanted::Person),
    }
}

#[cfg(test)]
mod tests {
    use super::super::Wanted;
    use super::channel_mode;

    #[test]
    fn a_channel_on_only_for_sessions_comes_back_so_and_the_persons_as_theirs() {
        assert!(channel_mode(false, false).is_none(), "off");
        assert!(
            channel_mode(false, true).is_none(),
            "off, whatever turned it on"
        );
        assert!(
            channel_mode(true, true) == Some(Wanted::Session),
            "sessions'"
        );
        assert!(
            channel_mode(true, false) == Some(Wanted::Person),
            "the person's"
        );
    }
}
