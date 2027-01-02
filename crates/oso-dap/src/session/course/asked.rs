//! What a session asked its adapter and waits for (ADR 0371).
//!
//! Must not depend on: threads, pipes or processes.

use std::time::Instant;

use super::conditions::Placing;
use crate::session::Order;

/// A request in flight, and until when it may be, if it has a limit.
pub(super) struct Waiting {
    pub(super) asked: Asked,
    pub(super) until: Option<Instant>,
}

/// What a request in flight was for.
pub(super) enum Asked {
    Initialize,
    Launch,
    ConfigurationDone,
    Breakpoints(Placing),
    /// The breakpoints for a panic, and the filters for exceptions.
    Panics,
    Throws,
    /// The person's, at the stop of this number.
    Order(u64, Order),
    /// The threads, right behind `configurationDone`. Nothing waits for the answer.
    FirstThreads,
    /// The threads, to pause the first of them.
    ToPause,
    Disconnect,
}
