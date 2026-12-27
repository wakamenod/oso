//! What a session can be set to while it runs, and the slash commands its backend lists, where it says
//! them as opencode does (ADR 0341, steps 8.1 and 8.2). Claude Code gives neither: its models come with the
//! answer to `initialize`, and its commands with `Ready`.
//!
//! Must not depend on: JSON, a backend's lines, threads or the UI; plain types.
//!
//! - All text here is the backend's, its providers' and the project's, cut to a length but not escaped.

use std::sync::Arc;

/// All a session can be set to: one answer replaces it whole, as a change of one can change another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub model: Option<Setting>,
    /// None where the model has no levels.
    pub effort: Option<Setting>,
    /// Which of the backend's agents answers.
    pub agent: Option<Setting>,
}

impl Options {
    /// The setting `of`, if the session has it.
    pub fn of(&self, of: Of) -> Option<&Setting> {
        match of {
            Of::Model => self.model.as_ref(),
            Of::Effort => self.effort.as_ref(),
            Of::Agent => self.agent.as_ref(),
        }
    }
}

/// Which setting oso can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Model,
    Effort,
    Agent,
}

/// One setting: the value in force, and those it can have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    /// None where the backend names none that can be read.
    pub now: Option<String>,
    /// Shared, as a list of models may be long and stays the same as other settings change.
    pub choices: Arc<[Choice]>,
}

/// A value a setting can have, and what is shown of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub name: String,
    pub description: String,
}

/// A slash command the backend lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub name: String,
    pub description: String,
    /// What to type after it; empty where it does not say.
    pub hint: String,
}
