//! `oso-restart` waits for the native sessions (ADR 0165, part 4b): while one has a turn under
//! way, asks the person, is starting or is being interrupted, or while git or a file operation
//! runs, the restart
//! waits, with no question, and the echo area names them and says that `C-g` cancels. Once
//! nothing has held it for the hold (`IdleClock`), with no prompt open, the restart begins as
//! it would have. Terminals do not hold it, as they are carried. Meanwhile a session's queue
//! goes as at any time, as a queued message would refuse the restart once it began, and each
//! message sent, the queue's or the person's, starts the hold again (amended 2026-11-29). The
//! editor holds the wait (`Editor::restart_when_idle`), so that `C-g` and `C-x C-c`
//! cancel it as they cancel an exit's. Once it begins, the restart ends the native sessions
//! first (part 4c): the bound of that is looked at here too, before the loop waits, and its
//! deadline is the loop's.
//!
//! Must not depend on: the renderer or the window. [`due_now`] is told the time, so it is
//! tested with no clock.

use std::time::Instant;

use oso_core::buffer::BufferId;

use super::super::App;
use super::super::idle_quit::IdleClock;
use super::super::shell::Loop;
use super::Ends;
use crate::sessions::hosted::Run;

impl App {
    /// Whether the restart waits now, saying for what if it does: the native sessions in a
    /// turn, asking, starting or interrupted, git's runs, and any other session starting.
    pub(super) fn wait_to_restart(&mut self) -> bool {
        if !self.restart_held() {
            return false;
        }
        self.editor.set_restart_when_idle(true);
        let mut holding = self.natives_holding_restart();
        holding.extend(self.editor.git_runs());
        holding.extend(self.file_operation_running());
        let named = crate::commands::session::names(&self.editor, &holding);
        let waits = waiting_for(&named, self.others_starting());
        let said = match self.unattachable_wait(&holding, &waits) {
            Some(said) => said,
            None if self.restart_skewed() => {
                format!("the new oso cannot take a running session over: {waits}")
            }
            None => waits,
        };
        self.editor.message(said);
        true
    }

    /// Says again what a restart that waits waits for, after something else took the echo area,
    /// such as the agent channel's coming back on: nothing if none waits. One that nothing
    /// holds ends the sessions the new oso cannot attach next. `stayed` is what one that stopped
    /// short said, if the channel came back on for it.
    pub(in crate::app) fn say_restart_again(&mut self, stayed: Option<String>) {
        if let Some(said) = stayed {
            self.editor.message(said);
        }
        self.say_restart_waits();
    }

    /// As [`Self::say_restart_again`], for a restart that waits alone.
    pub(super) fn say_restart_waits(&mut self) {
        if self.editor.restart_when_idle()
            && !self.wait_to_restart()
            && self.restart.hosts.started_again()
        {
            let said = self.unattachable_end();
            self.editor.message(said);
        }
    }

    /// Whether the next restart carries the native sessions running, so that neither a turn nor
    /// a card holds it (ADR 0281, section 3): if this build takes them over, and the new oso
    /// did not refuse them.
    pub(in crate::app) fn restart_carries_next(&self) -> bool {
        crate::carry::native_carried::native_pipes().is_some() && !self.restart.skewed
    }

    /// Whether the restart waits because the new oso could not take the sessions over.
    pub(in crate::app) fn restart_skewed(&self) -> bool {
        self.restart.skewed
    }

    /// The person or an agent asks for a restart: the new oso is asked afresh whether it takes
    /// the sessions over, and which of their hosts it can attach.
    pub(in crate::app) fn restart_asked_afresh(&mut self) {
        self.restart.skewed = false;
        self.restart.hosts = super::hosts::HostLooks::default();
        self.restart.ends = Ends::default();
    }

    /// `oso-restart` ran, its question answered: the background work it would end now is what
    /// the person agreed to end (part 4b, amended 2026-11-29).
    pub(in crate::app) fn restart_asked_for(&mut self) {
        self.restart_asked_afresh();
        self.restart.ends = std::mem::take(&mut self.restart.named);
        self.restart.agreed = crate::commands::restart::background_ended(&self.editor);
        // The person's own restart replaces an agent's that waits (ADR 0230).
        self.agent_restart_dropped();
        self.begin_restart();
    }

    /// A browser update's restart, or its rollback's: no question named what it would end, so
    /// any shell command or Flutter app refuses it. One under way goes on as it was agreed to.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(in crate::app) fn begin_restart_unasked(&mut self) {
        if !self.restart_going() {
            self.restart.ends = Ends::default();
        }
        self.begin_restart();
    }

    /// Whether background work started, while the restart waited, in a native session the
    /// person was not asked about: if it did, the restart stops and the echo area names them.
    pub(super) fn background_since_asked(&mut self) -> bool {
        let new = unagreed(&self.restart.agreed, self.editor.background_sessions());
        if new.is_empty() {
            return false;
        }
        let named = crate::commands::session::names(&self.editor, &new);
        self.editor.set_restart_when_idle(false);
        self.restart.agreed.clear();
        self.editor.message(match self.restart_skewed() {
            true => unasked_after_skew(&named),
            false => started_while_waiting(&named),
        });
        true
    }

    /// Before the loop waits: begins the restart that waits once nothing has held it for the
    /// hold.
    pub(in crate::app) fn restart_if_idle(&mut self, event_loop: &Loop<'_>) {
        // A restart that ends its native sessions first is no longer waiting, and stays here
        // if they do not end (part 4c).
        self.restart_ending_due();
        let waits = self.editor.restart_when_idle();
        if !waits || self.is_leaving(event_loop) || self.restart_holds() {
            self.restart.wait.stop();
            // `C-g` or an exit cancelled an agent's that waited, or it was refused (ADR 0230).
            if !waits && !self.restart_holds() {
                self.agent_restart_dropped();
                self.restart.hosts = super::hosts::HostLooks::default();
                self.restart.ends = Ends::default();
                self.resume_ended_of_no_restart();
            }
            return;
        }
        // A prompt open, text being composed, or a search, undo, jump or macro under way would
        // refuse the restart, and ends by itself: it waits for them, as an exit that waits
        // does for a prompt. Anything else refuses it once it begins, saying why.
        // An agent's waits for the person too, as a change an agent makes does (ADR 0230).
        let deferred = self.editor.prompt().is_some()
            || self.editor.preedit().is_some()
            || crate::carry::under_way(&self.editor).is_some()
            || self.agent_restart_deferred();
        let held = self.restart_held();
        if !due_now(&mut self.restart.wait, held, deferred, Instant::now()) {
            return;
        }
        self.editor.set_restart_when_idle(false);
        self.begin_restart();
    }

    /// When the loop wakes for the restart that waits, if one does, or for one whose native
    /// sessions are ending.
    pub(in crate::app) fn restart_wait_deadline(&self) -> Option<Instant> {
        match (
            self.restart.wait.next_wake(),
            self.restart_ending_deadline(),
        ) {
            (Some(wait), Some(ending)) => Some(wait.min(ending)),
            (wait, ending) => wait.or(ending),
        }
    }

    /// Whether anything holds a restart back, with nothing allocated: a native session, a
    /// session starting, or git running or a file operation (ADR 0127, Q7; ADR 0134), which a
    /// restart would end part way.
    fn restart_held(&self) -> bool {
        self.sessions_starting()
            || self.natives_hold_restart()
            || self.editor.git_runs().next().is_some()
            || self.file_operation_running().is_some()
    }

    /// Whether a session other than a native one, which is named, is being started or waits
    /// for the configuration's first look (ADR 0173).
    pub(super) fn others_starting(&self) -> bool {
        self.starts_held()
            || (self.hosting.table().iter()).any(|session| {
                session.run == Run::Starting && !self.hosting.natives.has(session.key)
            })
    }
}

/// The native sessions with background work `now` that had none when `oso-restart` ran, as
/// `agreed` lists those, whose work its question named (ADR 0165, part 4b, amended
/// 2026-11-29). O(agreed × now), both a handful.
pub(super) fn unagreed(
    agreed: &[BufferId],
    now: impl IntoIterator<Item = BufferId>,
) -> Vec<BufferId> {
    (now.into_iter())
        .filter(|id| !agreed.contains(id))
        .collect()
}

/// What the echo area says when background work started, in the buffers `named`, while the
/// restart waited: no question opens from a background event (ADR 0072).
fn started_while_waiting(named: &str) -> String {
    format!(
        "oso-restart: background work started in {named} while it waited; everything stays here"
    )
}

/// What the echo area says when the new oso could not take the native sessions over, and
/// ending them would end background work in the buffers `named`, which no question named: a
/// restart that carries them asks nothing of it (ADR 0281, section 3).
fn unasked_after_skew(named: &str) -> String {
    format!(
        "oso-restart: the new oso cannot take a running session over, and ending it would end \
         background work in {named}; everything stays here"
    )
}

/// Whether the restart that waits is due at `now`, as `clock` has it, with something `held`
/// or not. Due while it is `deferred`, the clock starts again: it is tried once more after a
/// whole hold.
fn due_now(clock: &mut IdleClock, held: bool, deferred: bool, now: Instant) -> bool {
    if !clock.due(!held, now) {
        return false;
    }
    clock.stop();
    !deferred
}

/// What the echo area says while the restart waits for the buffers `named`, and for another
/// session that is `starting`.
fn waiting_for(named: &str, starting: bool) -> String {
    let what = match (named.is_empty(), starting) {
        (false, false) => named.to_owned(),
        (false, true) => format!("{named} and a session starting"),
        (true, true) => "a session starting".to_owned(),
        (true, false) => "the sessions".to_owned(),
    };
    format!("oso-restart waits for {what} to be idle; C-g cancels")
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use oso_core::buffer::BufferId;
    use oso_core::editor::Editor;

    use super::{IdleClock, due_now, started_while_waiting, unagreed, waiting_for};
    use crate::commands::session::names;

    fn sessions(count: usize) -> (Editor, Vec<BufferId>) {
        let mut editor = Editor::default();
        let ids = (0..count)
            .map(|n| editor.add_native_session_buffer(format!("*claude: s{n}*")))
            .collect();
        (editor, ids)
    }

    #[test]
    fn the_echo_names_three_sessions_and_counts_the_rest() {
        let (editor, ids) = sessions(5);
        assert_eq!(
            waiting_for(&names(&editor, &ids[..1]), false),
            "oso-restart waits for *claude: s0* to be idle; C-g cancels"
        );
        assert_eq!(
            waiting_for(&names(&editor, &ids), false),
            "oso-restart waits for *claude: s0*, *claude: s1*, *claude: s2* and 2 more to be \
             idle; C-g cancels"
        );
        assert_eq!(
            waiting_for(&names(&editor, &ids[..2]), true),
            "oso-restart waits for *claude: s0*, *claude: s1* and a session starting to be \
             idle; C-g cancels"
        );
        assert_eq!(
            waiting_for("", true),
            "oso-restart waits for a session starting to be idle; C-g cancels"
        );
    }

    #[test]
    fn the_restart_is_due_after_a_whole_hold_with_nothing_held_or_deferred() {
        let hold = Duration::from_secs(2);
        let start = Instant::now();
        let mut clock = IdleClock::default();
        // Held: never due, and the loop is not woken for it.
        assert!(!due_now(&mut clock, true, false, start));
        assert_eq!(clock.next_wake(), None);
        // Idle: due after the hold.
        assert!(!due_now(&mut clock, false, false, start));
        assert_eq!(clock.next_wake(), Some(start + hold));
        // A prompt open when it is due: not yet, and the clock stops until the next look.
        assert!(!due_now(&mut clock, false, true, start + hold));
        assert_eq!(clock.next_wake(), None);
        let later = start + hold + Duration::from_secs(1);
        assert!(!due_now(&mut clock, false, false, later));
        assert!(
            !due_now(&mut clock, true, false, later + hold),
            "held again"
        );
        assert!(!due_now(&mut clock, false, false, later + hold));
        assert!(due_now(&mut clock, false, false, later + hold + hold));
        assert_eq!(clock.next_wake(), None, "tried once");
    }

    #[test]
    fn background_work_the_person_was_not_asked_about_refuses_the_restart() {
        let (editor, ids) = sessions(3);
        // As asked: nothing new.
        assert!(unagreed(&ids[..2], ids[..2].iter().copied()).is_empty());
        // One ended meanwhile: nothing new either.
        assert!(unagreed(&ids[..2], ids[..1].iter().copied()).is_empty());
        // Work started in a session that had none when `oso-restart` ran.
        let new = unagreed(&ids[..1], ids.iter().copied());
        assert_eq!(new, ids[1..]);
        assert_eq!(
            started_while_waiting(&names(&editor, &new)),
            "oso-restart: background work started in *claude: s1*, *claude: s2* while it \
             waited; everything stays here"
        );
    }
}
