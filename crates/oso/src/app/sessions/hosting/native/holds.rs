//! What holds an `oso-restart` back of the native sessions (ADR 0165, part 4b): a session
//! whose process is starting, that is being interrupted, that has a turn under way, or that
//! asks the person (a permission, question or plan card), or that oso is stopping, as the
//! person or an orchestrator's replacement asked (part 4c: so that the restart neither
//! resumes it nor starts its successor part way). The restart waits for them, as an
//! exit that waits does for a turn (ADR 0133, step 5), and ends their processes only once
//! they are idle. A stopped or failed session, with no process, holds nothing. So does one
//! whose process is being ended for a switch to the TUI (part 4d), until it ended and the
//! TUI's start, which holds it as any start does, began. A composer's send that waits for a
//! dictation's fix holds it too (ADR 0175, step 2).
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! A restart that carries the sessions running (ADR 0281, section 3) is held by neither a turn
//! nor a card: they go on in the new instance. It is held by what cannot be carried part way
//! and ends by itself in seconds: a start, an interrupt, a switch, a stop, a send that waits,
//! a side question (`/btw`) under way, and a control request oso sent that is not answered.
//! A message queued holds it too, as no restart carries a queue: it goes once the turn ends
//! (section 3, amended).

use std::collections::HashSet;

use oso_core::buffer::BufferId;

use super::Native;
use crate::app::App;
use crate::sessions::native::control::Control;

/// What a native session is doing, as far as a restart is concerned.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Doing {
    /// Its process runs, or is being started: an ended session's turn and state are what its
    /// stream said last.
    live: bool,
    /// Its process is being started.
    starting: bool,
    /// It is being interrupted (step 2c): its process may end and resume.
    interrupting: bool,
    /// A turn is under way, as its stream says.
    turn: bool,
    /// The sessions' worker found it working or asking the person (ADR 0133's busy).
    busy: bool,
    /// oso hung it up, and its end has not come yet (part 4c).
    stopping: bool,
    /// Its process is being ended for a switch to the TUI (part 4d), which starts once it
    /// ended: the restart carries the TUI, not a session caught half way.
    switching: bool,
    /// The person's send waits for a dictation's fix (ADR 0175, step 2).
    sending: bool,
    /// A control request of oso's waits for its answer: a mode, a model, `get_usage`.
    asking: bool,
    /// A side question (`/btw`) waits for its answer (ADR 0239).
    side: bool,
    /// Messages wait in its queue, which no restart carries.
    queued: bool,
}

impl Doing {
    fn of(native: &Native, busy: bool, stopping: bool, switching: bool) -> Self {
        let starting = native.starting();
        Self {
            live: native.stream.is_some() || starting,
            starting,
            interrupting: native.interrupt.interrupting(),
            turn: native.composing.busy,
            busy,
            stopping,
            // Or to be resumed with Remote Control turned on or off (ADR 0181).
            switching: switching || native.remote_control.respawns(),
            sending: native.composing.holds_a_send(),
            asking: native.control.as_ref().is_some_and(Control::waits),
            side: native.side.waiting().is_some(),
            queued: native.composing.queued() > 0,
        }
    }

    /// Whether it holds a restart back that `carries` it running, or that ends it first.
    fn holds(self, carries: bool) -> bool {
        let ends_part_way = if carries {
            self.asking || self.side || self.queued
        } else {
            self.turn || self.busy
        };
        self.live
            && (ends_part_way
                || self.starting
                || self.interrupting
                || self.stopping
                || self.switching
                || self.sending)
    }
}

impl App {
    /// Whether any native session holds an `oso-restart` back, with nothing allocated: for
    /// the look before each wait of the loop, while a restart waits. O(buffers + sessions).
    pub(in crate::app) fn natives_hold_restart(&self) -> bool {
        // A busy buffer runs (`Buffer::is_busy`), so it is a live session's.
        let switches = &self.hosting.natives.switches;
        let stopping = |key| self.watch.is_hung_up(key);
        let carries = self.restart_carries_next();
        // A TUI being taken back natively holds it too (part 4d-2).
        (self.hosting.natives.map.iter()).any(|(key, native)| {
            Doing::of(native, false, stopping(*key), switches.under_way(*key)).holds(carries)
        }) || switches.any()
            || (!carries && self.editor.busy_native_sessions().next().is_some())
    }

    /// The buffers of the native sessions an `oso-restart` waits for, in the order they were
    /// made, for the echo area. O(buffers + sessions).
    pub(in crate::app) fn natives_holding_restart(&self) -> Vec<BufferId> {
        if self.hosting.natives.map.is_empty() {
            return Vec::new();
        }
        let busy: HashSet<BufferId> = self.editor.busy_native_sessions().collect();
        let switches = &self.hosting.natives.switches;
        let carries = self.restart_carries_next();
        let mut holding: Vec<BufferId> = (self.hosting.natives.map.iter())
            .filter(|(key, native)| {
                let (stopping, switching) =
                    (self.watch.is_hung_up(**key), switches.under_way(**key));
                Doing::of(native, busy.contains(&native.buffer), stopping, switching).holds(carries)
            })
            .map(|(_, native)| native.buffer)
            .collect();
        // Ids are given in the order buffers are made.
        holding.sort_unstable();
        holding
    }
}

#[cfg(test)]
mod tests {
    use super::Doing;

    const LIVE: Doing = Doing {
        live: true,
        starting: false,
        interrupting: false,
        turn: false,
        busy: false,
        stopping: false,
        switching: false,
        sending: false,
        asking: false,
        side: false,
        queued: false,
    };

    /// What holds a restart either way: what cannot be carried part way, nor ended part way.
    const EITHER: [Doing; 5] = [
        Doing {
            starting: true,
            ..LIVE
        },
        Doing {
            interrupting: true,
            ..LIVE
        },
        // Hung up, until it has ended (part 4c).
        Doing {
            stopping: true,
            ..LIVE
        },
        // The person's send waits for a dictation's fix (ADR 0175).
        Doing {
            sending: true,
            ..LIVE
        },
        // Ended for a switch to the TUI, which is not started yet (part 4d).
        Doing {
            switching: true,
            ..LIVE
        },
    ];

    /// A turn, or a card that waits for the person (the worker finds it asking).
    const TURN: [Doing; 2] = [Doing { turn: true, ..LIVE }, Doing { busy: true, ..LIVE }];

    /// A control request or a side question that waits for its answer, or a message queued
    /// (ADR 0281, section 3).
    const ASKING: [Doing; 3] = [
        Doing {
            asking: true,
            ..LIVE
        },
        Doing { side: true, ..LIVE },
        Doing {
            queued: true,
            ..LIVE
        },
    ];

    #[test]
    fn a_restart_that_ends_sessions_waits_for_their_turns_and_cards() {
        assert!(!LIVE.holds(false), "an idle session holds nothing");
        for doing in EITHER.into_iter().chain(TURN) {
            assert!(doing.holds(false), "{doing:?}");
            // Ended, what its stream said last holds nothing.
            let ended = Doing {
                live: false,
                ..doing
            };
            assert!(!ended.holds(false), "{ended:?}");
        }
    }

    #[test]
    fn a_restart_that_carries_sessions_waits_for_no_turn_or_card() {
        assert!(!LIVE.holds(true), "an idle session holds nothing");
        for doing in EITHER.into_iter().chain(ASKING) {
            assert!(doing.holds(true), "{doing:?}");
            let ended = Doing {
                live: false,
                ..doing
            };
            assert!(!ended.holds(true), "{ended:?}");
        }
        for doing in TURN {
            assert!(!doing.holds(true), "carried as it is: {doing:?}");
        }
    }
}
