//! Asking a terminal's thread which process group has the terminal's foreground **now** (ADR 0394):
//! the one that reads what the person types. A snapshot's `foreground_job` is from the thread's
//! last look, which is too old to say who may ask oso for something.
//!
//! Must not depend on: what the answer is for, or the UI thread.

use super::{Request, Terminal};

/// Takes the group, or `None` if the terminal has none or the system does not say.
pub(super) type Tell = Box<dyn FnOnce(Option<u32>) + Send>;

impl Terminal {
    /// Has `tell` called on the terminal's thread with the process group in the terminal's
    /// foreground, looked at just then. Returns at once. `tell` is dropped uncalled if the
    /// terminal has ended or went to another instance.
    pub fn ask_foreground(&self, tell: Box<dyn FnOnce(Option<u32>) + Send>) {
        self.request(Request::Foreground(tell));
    }
}
