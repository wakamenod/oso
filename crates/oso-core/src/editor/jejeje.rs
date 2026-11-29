//! What commands ask of the host for jejeje, the client of the competitive programming CLI `je`
//! (ADR 0191).
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host finds `je`, runs it and reads `.je-meta.json` off the UI thread.

use super::Editor;
use crate::buffer::BufferId;

/// What a command asks of the host for jejeje. Each names the buffer it ran in: the host reads
/// from it the directory to start from and the project to leave out of `PATH`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JejejeRequest {
    /// Open the problem's page that `.je-meta.json` names, from `buffer`'s directory up.
    BrowseProblem { buffer: BufferId },
    /// Open `je config template_dir`'s file of `buffer`'s file name, else its listing.
    Template { buffer: BufferId },
    /// Show `je -V`'s first line in the echo area.
    Version { buffer: BufferId },
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_jejeje(&mut self, request: JejejeRequest) {
        self.jejeje_requests.push(request);
    }

    /// What commands asked of the host for jejeje, oldest first.
    pub fn take_jejeje_requests(&mut self) -> Vec<JejejeRequest> {
        std::mem::take(&mut self.jejeje_requests)
    }
}

#[cfg(test)]
mod tests {
    use super::JejejeRequest;
    use crate::editor::Editor;

    #[test]
    fn requests_are_taken_oldest_first_once() {
        let mut editor = Editor::default();
        let buffer = editor.window().buffer();
        assert!(editor.take_jejeje_requests().is_empty());
        editor.request_jejeje(JejejeRequest::Version { buffer });
        editor.request_jejeje(JejejeRequest::BrowseProblem { buffer });
        assert_eq!(
            editor.take_jejeje_requests(),
            [
                JejejeRequest::Version { buffer },
                JejejeRequest::BrowseProblem { buffer }
            ]
        );
        assert!(editor.take_jejeje_requests().is_empty());
    }
}
