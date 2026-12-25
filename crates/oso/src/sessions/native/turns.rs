//! What a line of a native session's stream says of its state (ADR 0165, "What oso reuses"):
//! the stream is the authority, so no screen is read.
//!
//! Must not depend on: threads or the clock; the caller gives each [`Target`] to the session's
//! tracker (`state`) with its own instant.
//!
//! - A turn starts when oso writes a message, which the caller knows; the CLI's replay of it
//!   says so again, and a request or a compaction says the CLI works. One the agent began itself
//!   says so where its driver hears of it.
//! - A turn ends with its `result`: one that says an error is a failed turn's (ADR 0165, "A failed
//!   turn, as amended"), but an interrupted one or a local command's, such as `/model`, is not. A
//!   session is `failed` only when its process ends as oso did not ask, which is the caller's to
//!   see, as for a terminal.
//! - The tracker as ADR 0121 has it holds back what a new session's screen says for a grace
//!   period and debounces idleness; a stream needs neither, which step 1b's entry for it says.

use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::turn::Status;
use crate::sessions::state::Target;

/// What `event` says of the session's state, if anything.
pub fn target(event: &Event) -> Option<Target> {
    match event {
        Event::User { message, .. }
            if message.taken && !message.synthetic && message.parent.is_none() =>
        {
            Some(Target::Working)
        }
        Event::TurnStarted
        | Event::Status {
            status: Status::Requesting | Status::Compacting,
            ..
        } => Some(Target::Working),
        Event::TurnEnded { turn, local: None } if turn.failed() => Some(Target::TurnFailed),
        Event::TurnEnded { .. } => Some(Target::Idle { visible: true }),
        _ => None,
    }
}
