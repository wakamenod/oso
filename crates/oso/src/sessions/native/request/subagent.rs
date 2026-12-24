//! What a request's block says of the subagent whose call it is (ADR 0353): that there is one, in its
//! title, and the task it was given, in the first row of its body.
//!
//! Must not depend on: the app or the UI; plain functions over what the call's messages said.
//!
//! - The task is Claude's text, so it is after oso's own words, on one line whatever it holds, and is
//!   read before `y` as every row of a block is.

/// The subagent that made a call, as far as its session's rows say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Subagent {
    /// The task in a few words, as the call that started it has them.
    pub task: Option<String>,
}

/// What stands before the task.
pub(super) const TASK: &str = "for the task: ";
/// The most cells of the task.
pub(super) const MAX_TASK: usize = 200;

#[cfg(test)]
mod tests;
