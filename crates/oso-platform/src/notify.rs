//! What an agent session that asks for the person's attention became (ADR 0121).
//!
//! Must not depend on: `clipboard`, `control`, `process`, `text` or `window`. The window
//! layer asks for attention in its own way when a window does (ADR 0070); this is for oso as a
//! whole.
//!
//! On Linux and Windows the tip crate sets the window's urgency by it, through its window layer.
//! On macOS nothing outside oso says it: the Dock's bounce, the same for every state, is gone
//! (ADR 0121, "No bounce, and words apart from the system's sign, as amended").

/// What a session that asks for attention became.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// It waits on a dialog only the person can answer.
    NeedsInput,
    /// Its process ended with an error.
    Failed,
    /// Its turn ended, and the person has not seen it since.
    Done,
    /// Its turn ended with changes no review has shown.
    ReadyForReview,
}
