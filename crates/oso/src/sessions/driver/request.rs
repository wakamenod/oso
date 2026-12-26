//! What oso asks of an agent beside the person's messages, whichever driver writes it (ADR 0341,
//! step 3).
//!
//! Must not depend on: a driver's own types, threads or the UI; plain data.

use crate::channel::protocol::mode::PermissionMode;

/// A request oso makes of an agent, which its driver writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Written first, as the process starts.
    Initialize,
    /// Ends the turn under way, keeping the process.
    Interrupt,
    /// As [`Request::Interrupt`], and drops the messages the agent holds unread (ADR 0303).
    InterruptAndDrop,
    /// Asks what the session cost and how much of the rate limits is used (part 3a).
    GetUsage,
    /// Asks the same for `*usage*` (ADR 0208), with the breakdown of what spends the limits
    /// when `breakdown`: working it out costs the CLI a read of a week's transcripts.
    UsageReport { breakdown: bool },
    /// Puts the session in this permission mode (part 3b).
    SetPermissionMode(PermissionMode),
    /// Remote Control (ADR 0181): [`Driver::request`](super::Driver::request) writes only that it
    /// is turned off, before its process is ended; [`Driver::enable`](super::Driver::enable) alone turns
    /// it on.
    RemoteControl,
    /// A question asked beside the conversation (ADR 0239): `sessions::native::side` makes its line, with
    /// its question and the exchanges before it; [`Driver::request`](super::Driver::request) writes one
    /// that asks nothing, which oso never sends.
    SideQuestion,
}
