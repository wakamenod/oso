//! How a save was asked for, and the save that makes no file that is gone again (ADR 0368).
//!
//! Must not depend on: `command` or `keymap`, or the file system: only the host can tell whether a
//! file is there.

use super::SaveRefused;
use crate::buffer::BufferId;
use crate::editor::Editor;

/// How a save was asked for.
#[derive(Clone, Copy, Default)]
pub(super) struct Asked {
    /// Over a file changed on disk.
    pub(super) over: bool,
    /// By the person, in the selected window.
    pub(super) asking: bool,
    /// With the lines `[save] indent` names reindented first (ADR 0216).
    pub(super) reindent: bool,
    /// A file that is gone is not made again (ADR 0368).
    pub(super) only_if_there: bool,
}

/// What a save does about a file that is gone.
#[derive(Clone, Copy)]
pub(super) struct Gone {
    /// Writes only then, as the buffer is unmodified.
    pub(super) only: bool,
    /// Writes nothing then.
    pub(super) never: bool,
}

impl Editor {
    /// Starts saving `id` as [`Editor::start_save_of`] does, but a file that is gone is not made
    /// again: for a change of a line in many files, none of which the person looks at (ADR 0368).
    ///
    /// # Errors
    ///
    /// As [`Editor::start_save_of`].
    pub fn start_save_if_there(&mut self, id: BufferId) -> Result<bool, SaveRefused> {
        self.queue_save_of(
            id,
            Asked {
                only_if_there: true,
                ..Asked::default()
            },
        )
    }
}
