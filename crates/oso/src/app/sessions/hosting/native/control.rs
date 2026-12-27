//! A native session's control layer in the app (ADR 0165, step 2c; parts 3a and 3b; ADR
//! 0181; ADR 0239's side questions): what its stream's answers and `system/init` say to the control layer, routed to the
//! request each answers, and what each request has due at the times they set. The rules are
//! `sessions::native::control`'s and each request's own module's; `interrupting`, `status` and
//! `mode` carry out what they come to, and this what Remote Control's comes to, whose rules are
//! `sessions::native::remote`'s.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - Only the first `initialize` answer is taken: its slash commands, models and mode.
//! - Each answer is noted in the stream's order; what it comes to, a step that needs more of
//!   the app than the session, is carried out after the batch's events were folded.

use std::time::Instant;

use super::{Native, mode, status, usage_view};
use crate::app::App;
use crate::sessions::driver::claude::wire::Own;
use crate::sessions::driver::claude::wire::control::Answer;
use crate::sessions::driver::event::{Event, Steer};
use crate::sessions::driver::request::Request;
use crate::sessions::native::control::Answered;
use crate::sessions::native::interrupt;
use crate::sessions::native::remote::CANARY;
use crate::sessions::worker::SessionKey;

/// What an event of the control layer's comes to, carried out after the batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Follow {
    /// The messages of these ids were dropped unread by the interrupt (ADR 0303).
    Dropped(Box<[String]>),
    /// No turn took the message of this id; `true` if the oso before heard so.
    NotTaken(String, bool),
    /// The interrupt's next step, or a log line.
    Interrupt(interrupt::Then),
    /// What the answer to a `set_permission_mode` request comes to.
    Mode(crate::sessions::native::mode::Then),
    /// Remote Control's canary, said to the person (ADR 0181).
    Canary,
    /// Its request was answered: whether with another session than the one it comes back to.
    Remote(bool),
    /// `*usage*`'s request was answered, the answer kept in its status (ADR 0208).
    Usage,
}

/// Notes what `event` of a native session says to its control layer and the requests it
/// answers, in the stream's order, how a message came in the event itself, which the rows read
/// after (ADR 0181), and what that comes to in `follows`; `resumable` if no
/// resume of it is held now, for a mode's fallback. Returns whether the mode shown changed:
/// `initialize`'s answer says it.
pub(super) fn control_event(
    native: &mut Native,
    event: &mut Event,
    follows: &mut Vec<Follow>,
    resumable: bool,
) -> bool {
    // First, so that the rows find a message marked.
    if native.remote.event(event) {
        follows.push(Follow::Canary);
    }
    // Known by ids of oso's own, so also as a host says it again to an oso that did not ask.
    follows.extend(of_steers(native, event));
    // Where its process is now, as this event finds it, for a mode's fallback.
    let process = mode::process(native, resumable);
    let Some(control) = native.control.as_mut() else {
        return false;
    };
    let log = |why: String| Follow::Interrupt(interrupt::Then::Log(why));
    match event {
        Event::Ready { init, .. } => {
            follows.extend(control.system_init(&init.capabilities).map(log))
        }
        Event::Claude(Own::Answer(answer)) => match control.answered(answer) {
            Answered::Initialize(said) => {
                follows.extend(said.map(log));
                // The slash commands it lists, moved: no row needs them (step 2d).
                if let Some(commands) = answer.commands.take() {
                    native.commands.initialized(commands);
                }
                if answer.error.is_none() && native.remote.initialized(answer.remote_available) {
                    follows.push(Follow::Canary);
                }
                // The models it lists, for the status line (part 3a), and its mode (part 3b).
                status::initialize_answered(native, answer);
                return mode::initialize_answered(native, answer);
            }
            Answered::Request {
                request: Request::SetPermissionMode(_),
                id,
                error,
            } => {
                let then = (native.mode).answered(control, id, error.as_deref(), process);
                follows.extend(then.into_iter().map(Follow::Mode));
            }
            Answered::Request {
                request: Request::GetUsage,
                id,
                error,
            } => follows
                .extend(status::usage_answered(native, id, error.as_deref(), answer).map(log)),
            Answered::Request {
                request: Request::UsageReport { .. },
                id,
                error,
            } => {
                usage_view::report_answered(native, id, error, answer);
                follows.push(Follow::Usage);
            }
            Answered::Request {
                request: Request::Interrupt,
                id,
                error,
            } => follows.extend(
                (native.interrupt)
                    .answered(control, id, error.as_deref(), Instant::now())
                    .into_iter()
                    .map(Follow::Interrupt),
            ),
            Answered::Request {
                request: Request::SideQuestion,
                id,
                error,
            } => {
                let side = answer.side.as_deref();
                native.side.answered(id, error.as_deref(), side);
            }
            Answered::Request {
                request: Request::RemoteControl,
                id,
                error,
            } => follows.push(remote_answered(native, id, error.as_deref(), answer)),
            Answered::Request { .. } | Answered::Other => {}
        },
        Event::TurnEnded { .. } => native.interrupt.turn_ended(),
        Event::Claude(Own::Progress { id, progress }) => {
            native.side.progress(*id, *progress);
        }
        _ => {}
    }
    false
}

/// What `event` says of messages sent into a turn: whether Claude's process takes them, and those dropped or not
/// taken.
fn of_steers(native: &mut Native, event: &Event) -> Option<Follow> {
    match event {
        // opencode's handshake says it, before this.
        Event::Ready { ready, init } if native.opencode.is_none() => {
            (native.composing.steering).ready(ready, &init.capabilities);
            None
        }
        Event::Steer(Steer::NotTaken { id, again }) => Some(Follow::NotTaken(id.clone(), *again)),
        _ => (!event.dropped().is_empty()).then(|| Follow::Dropped(event.dropped().into())),
    }
}

/// The CLI answered request `id` of Remote Control's, refused with `error` if `Some`.
fn remote_answered(
    native: &mut Native,
    id: u64,
    error: Option<&str>,
    answer: &mut Answer,
) -> Follow {
    let enabled = answer.remote.take().map(|enabled| *enabled);
    Follow::Remote(native.remote.answered(id, error, enabled))
}

impl App {
    /// Carries out `follow` for native session `key`.
    pub(super) fn follow(&mut self, key: SessionKey, follow: Follow) {
        match follow {
            Follow::Dropped(ids) => self.steers_dropped(key, &ids),
            Follow::NotTaken(id, again) => self.steer_not_taken(key, &id, again),
            Follow::Interrupt(then) => self.interrupt_step(key, then),
            Follow::Mode(then) => self.mode_step(key, then),
            Follow::Canary => {
                log::warn!("native session {key:?}: {CANARY}");
                self.native_note_row(key, CANARY);
            }
            Follow::Usage => self.usage_answered(key),
            Follow::Remote(other) => {
                if other || self.remote_is_anothers(key) {
                    self.remote_elsewhere(key);
                }
            }
        }
    }

    /// When a native session's control layer, interrupt, mode switch, Remote Control request,
    /// a request's reading or line, `get_usage`, a compaction's line in sight or what a window says
    /// a session does is next due, if
    /// one is. A request that waits on a process that ended waits for nothing.
    pub(in crate::app) fn natives_deadline(&self) -> Option<Instant> {
        (self.hosting.natives.map.values())
            .filter(|native| native.control.is_some())
            .flat_map(|native| {
                let control = native.control.as_ref().and_then(|c| c.deadline());
                (control.into_iter())
                    .chain(native.interrupt.deadline())
                    .chain(native.mode.deadline())
                    .chain(native.remote.deadline())
                    .chain(native.remote_control.deadline(&native.remote))
            })
            .chain(self.line_lit_deadline())
            .chain(self.usage_deadline())
            .chain(self.usage_view_deadline())
            .chain(self.side_deadline())
            .chain(self.compacting_deadline())
            .chain(self.hosting.natives.doing_deadline())
            .chain(self.steering_deadline())
            .min()
    }

    /// Carries out what is due of each native session's control layer, interrupt, mode switch,
    /// Remote Control request, where an answer may come from, requests, `get_usage`,
    /// compaction's line and what a window says it does at `now`.
    pub(in crate::app) fn natives_due(&mut self, now: Instant) {
        // Where an answer may come from now: the person may have gone to a request's line, its composer
        // or a line by any key or click since the last event (ADR 0315).
        self.note_current_request();
        self.requests_due();
        self.usage_due(now);
        self.usage_view_due(now);
        self.side_due(now);
        self.compacting_due(now);
        self.doing_due(now);
        self.steering_due(now);
        let processes: Vec<_> = (self.hosting.natives.map.keys())
            .filter_map(|key| Some((*key, self.mode_process(*key)?)))
            .collect();
        let (mut due, mut changed) = (Vec::new(), Vec::new());
        for (key, process) in processes {
            let Some(native) = self.hosting.natives.map.get_mut(&key) else {
                continue;
            };
            let Some(control) = native.control.as_mut() else {
                continue;
            };
            let mut then: Vec<_> = control
                .due(now)
                .map(interrupt::Then::Log)
                .into_iter()
                .collect();
            then.extend(native.interrupt.due(control, now));
            let modes = native.mode.due(control, process, now);
            let was = native.remote.mark();
            native.remote.due(control, now);
            if was != native.remote.mark() {
                changed.push(key);
            }
            if !then.is_empty() || !modes.is_empty() {
                due.push((key, then, modes));
            }
        }
        for key in changed {
            self.remote_changed(key);
        }
        // One that `initialize` never answered is asked no more.
        let unasked: Vec<_> = (self.hosting.natives.map.iter())
            .filter(|(_, native)| native.remote.marked())
            .map(|(key, _)| *key)
            .collect();
        for key in unasked {
            self.remote_ready(key);
        }
        self.sweep_remote_off();
        for (key, then, modes) in due {
            for then in then {
                self.interrupt_step(key, then);
            }
            for then in modes {
                self.mode_step(key, then);
            }
        }
    }
}

#[cfg(test)]
mod tests;
