//! What is done with a space's pull request (ADR 0243), which its commands ask of the host.
//!
//! Must not depend on: the host's spaces; the host finds which pull request a row stands for.

/// What is done with the pull request at point in `*pulls: SPACE*`, or with the one a row of
/// `*Spaces*` stands for (ADR 0243).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullAct {
    /// Open its address in the browser area, else with the system's opener
    /// (`space-pull-open`).
    Open,
    /// Copy its address (`space-pull-copy-link`).
    CopyLink,
    /// Show it in `*pr: #N*` in its repository's project (`space-pull-view`).
    View,
    /// Forget it, in the space's record (`space-pull-remove`, ADR 0275).
    Forget,
}
