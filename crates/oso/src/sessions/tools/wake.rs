//! The rules of an agent's say over wakes (ADR 0302, step 3): who may set which session's wake
//! rule with `session_wake` or a start's `wake`, and what the reply notes.
//!
//! Must not depend on: the app or threads; the rules are plain data and functions.
//!
//! - Only a space's current orchestrator sets a rule, and only on a worker of its own space:
//!   so a rule shapes only the wakes that go to the caller, costing its turns, never reach.
//! - An agent never turns wakes on or off; the person does.

use super::Tool;
use oso_core::command::Reach;

/// `session_wake`'s rules: a change of oso's record only, with no question, counted toward the
/// rate as a call that changes (ADR 0178).
pub const TOOL: Tool = Tool {
    name: "session_wake",
    reach: Reach::Change,
    asks: super::Asks::No,
    destructive: false,
    outside: false,
    starts: false,
};

/// What a caller is told that is no space's current orchestrator.
pub const NOT_ORCHESTRATOR: &str = "session_wake is for a space's current orchestrator";

/// What a start that gives `wake` is told when its caller is no space's current orchestrator.
pub const START_NOT_ORCHESTRATOR: &str =
    "wake is for a space's orchestrator's workers: your session is not its space's orchestrator";

/// What a `session_wake` knows of the session it would set and of its caller.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wakeable {
    /// The caller is its space's current orchestrator.
    pub caller_orchestrates: bool,
    /// It is an orchestrator of a space, current or earlier, the caller among them.
    pub orchestrator: bool,
    /// It is a worker of the caller's space: its parent is that space's current or an earlier
    /// orchestrator.
    pub callers_worker: bool,
}

/// Whether a session's wake rule may be set by the caller, or why not.
///
/// # Errors
///
/// Why it is refused, for the agent.
pub fn wakeable(session: Wakeable) -> Result<(), &'static str> {
    if !session.caller_orchestrates {
        return Err(NOT_ORCHESTRATOR);
    }
    if session.orchestrator {
        return Err("an orchestrator has no wake rule: the person turns its wakes off");
    }
    if !session.callers_worker {
        return Err("that session is no worker of your space");
    }
    Ok(())
}

/// Why the wakes a rule shapes do not go now, for the reply's note: the person turned them
/// off, for every orchestrator or for the caller; or one of the two runs in a terminal.
pub fn wake_note(off: Option<Off>, both_native: bool) -> Option<&'static str> {
    match off {
        Some(Off::Configured) => Some(
            "the person turned wakes off in their configuration: no end is kept until they turn them back on",
        ),
        Some(Off::Yours) => {
            Some("the person turned your wakes off: no end is kept until they turn them back on")
        }
        None if !both_native => {
            Some("only a native worker's turn end wakes a native orchestrator for now")
        }
        None => None,
    }
}

/// Who turned wakes off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Off {
    /// `[sessions] wakes = false`.
    Configured,
    /// `session-wakes-toggle` on the caller.
    Yours,
}

#[cfg(test)]
mod tests {
    use super::{NOT_ORCHESTRATOR, Off, Wakeable, wake_note, wakeable};
    use crate::channel::protocol::sessions::WAKES;
    use crate::sessions::wake::Rule;

    #[test]
    fn only_a_current_orchestrator_sets_its_own_workers_rule() {
        let worker = Wakeable {
            caller_orchestrates: true,
            orchestrator: false,
            callers_worker: true,
        };
        assert_eq!(wakeable(worker), Ok(()));
        let not = Wakeable {
            caller_orchestrates: false,
            ..worker
        };
        assert_eq!(wakeable(not), Err(NOT_ORCHESTRATOR));
        let orchestrator = Wakeable {
            orchestrator: true,
            ..worker
        };
        assert!(wakeable(orchestrator).unwrap_err().contains("no wake rule"));
        let other = Wakeable {
            callers_worker: false,
            ..worker
        };
        assert_eq!(
            wakeable(other),
            Err("that session is no worker of your space")
        );
    }

    #[test]
    fn the_channel_takes_the_rules_names() {
        let every: Vec<&str> = Rule::EVERY.iter().map(|rule| rule.name()).collect();
        assert_eq!(WAKES.to_vec(), every);
    }

    #[test]
    fn the_note_says_why_no_wake_goes() {
        assert_eq!(wake_note(None, true), None);
        assert!(wake_note(None, false).unwrap().contains("native"));
        assert!(
            wake_note(Some(Off::Yours), true)
                .unwrap()
                .contains("your wakes off")
        );
        assert!(
            wake_note(Some(Off::Configured), false)
                .unwrap()
                .contains("configuration")
        );
    }
}
