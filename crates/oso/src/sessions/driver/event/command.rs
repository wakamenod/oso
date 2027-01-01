//! The command a call runs and how it ended, for the record of a worker's commands (ADR 0352, section 4).
//!
//! Must not depend on: JSON, a backend's lines, threads or the UI; plain types and functions over a text.
//!
//! - The text is the call's own input, **never its title,** which is the agent's words.
//! - Whether it may hold a secret is judged on the whole text, before the cut.
//! - Nothing here is what a command printed.

mod secret;

pub use secret::{may_hold_secret, output_may_hold_secret, without_environments};

/// The most of a command's text kept, in bytes.
pub const MAX_KEPT: usize = 2048;

/// A command, as a call gives it to a shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// Its text, cut to [`MAX_KEPT`] at a character's end.
    pub text: String,
    /// How long it is, whole, in bytes.
    pub bytes: usize,
    pub may_hold_secret: bool,
    /// Where it runs, if the call says so.
    pub directory: Option<String>,
}

impl Command {
    /// The command `text`, whole, that runs in `directory`.
    pub fn new(text: &str, directory: Option<String>) -> Self {
        Self {
            text: text[..text.floor_char_boundary(MAX_KEPT)].to_owned(),
            bytes: text.len(),
            may_hold_secret: may_hold_secret(text),
            directory,
        }
    }
}

/// How a command ended, as far as oso saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// With no error, and no status is known.
    NoError,
    /// With this status; 0 is no error.
    Status(i64),
    /// By the signal of this name.
    Signal(String),
    /// With an error, and no status is known.
    Error,
    /// It was interrupted, runs in the background, or its end was not seen.
    NotKnown,
    /// A TUI worker's: it was refused or interrupted.
    BeganNotKnown,
    /// It was denied before it ran.
    Refused,
}
