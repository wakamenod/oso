//! What is done in the float `claude` opens over the sessions of where it starts (ADR 0333),
//! which its commands ask of the host.
//!
//! Must not depend on: the host's sessions; the host finds which session a row stands for.

/// What is done in the float `claude` opens (ADR 0333).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickAct {
    /// Offer the sessions where `claude` starts one, else start it (no prefix argument).
    Offer,
    /// The row whose text this is was picked with `RET` (`session-pick`).
    Take(String),
    /// Mark or unmark the selected row's session (`session-pick-mark`).
    Mark,
    /// Archive the marked sessions, else the selected row's (`session-pick-archive`).
    Archive,
}
