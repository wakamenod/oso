//! What `Debug` prints of a prompt and of how it ended: never what was typed, which may be a
//! passphrase.
//!
//! Must not depend on: `editor`, `command` or `keymap`, or the host's window.

use std::fmt;

use super::{Outcome, Prompt};

impl fmt::Debug for Prompt {
    /// The kind and the buffer, and never the text, which may be a passphrase's.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Prompt")
            .field("kind", &self.kind)
            .field("buffer", &self.buffer)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Outcome {
    /// Never the text, which may be a passphrase.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Answered { prompt, .. } => write!(f, "Answered {{ prompt: {prompt:?}, .. }}"),
            Self::Run(command) => write!(f, "Run({command:?})"),
            Self::RunKey(command, key) => write!(f, "RunKey({command:?}, {key:?})"),
        }
    }
}
