//! What commands ask of the host for jejeje, the client of the competitive programming CLI `je`
//! (ADR 0191).
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host finds `je`, runs it and reads `.je-meta.json` off the UI thread.

use super::Editor;
use crate::buffer::BufferId;

/// What a command asks of the host for jejeje. Each names the buffer it ran in: the host reads
/// from it the directory to start from and the project to leave out of `PATH`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JejejeRequest {
    /// Open the problem's page that `.je-meta.json` names, from `buffer`'s directory up.
    BrowseProblem { buffer: BufferId },
    /// Open `je config template_dir`'s file of `buffer`'s file name, else its listing.
    Template { buffer: BufferId },
    /// Show `je -V`'s first line in the echo area.
    Version { buffer: BufferId },
    /// Build `buffer`'s file and run `je test` on it, its output in `*jejeje*`'s float: with
    /// `command`, the run command the person typed, in place of the one of the file's
    /// extension.
    Test {
        buffer: BufferId,
        command: Option<String>,
    },
    /// Run the last test again, else test the buffer of the window beneath the float.
    TestAgain,
    /// Show `je info`'s contest and tasks in `*jejeje*`'s float.
    Info { buffer: BufferId },
    /// List `judge`'s contests with `je contests`, for the prompt of the one to prepare in
    /// `buffer`'s directory.
    Contests { buffer: BufferId, judge: String },
    /// Run `je prepare` in `buffer`'s directory, on the contest `query` names, the one its
    /// prompt listed, else what the person typed.
    Prepare { buffer: BufferId, query: String },
    /// Fill the AtCoder task's submit page, which `.je-meta.json` names from `buffer`'s
    /// directory up, with `buffer`'s text, in oso's browser, and leave its submit button to the
    /// person (ADR 0227).
    Submit { buffer: BufferId },
    /// The language picked in the submit's prompt, among those the page offers, to fill the
    /// page with.
    SubmitLanguage { language: String },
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

    #[test]
    fn the_requests_carry_what_was_read() {
        let mut editor = Editor::default();
        let buffer = editor.window().buffer();
        let typed = Some("python3 {file}".to_owned());
        editor.request_jejeje(JejejeRequest::Test {
            buffer,
            command: typed.clone(),
        });
        editor.request_jejeje(JejejeRequest::TestAgain);
        editor.request_jejeje(JejejeRequest::Info { buffer });
        editor.request_jejeje(JejejeRequest::Contests {
            buffer,
            judge: "aoj".to_owned(),
        });
        editor.request_jejeje(JejejeRequest::Prepare {
            buffer,
            query: "abc300".to_owned(),
        });
        assert_eq!(
            editor.take_jejeje_requests(),
            [
                JejejeRequest::Test {
                    buffer,
                    command: typed
                },
                JejejeRequest::TestAgain,
                JejejeRequest::Info { buffer },
                JejejeRequest::Contests {
                    buffer,
                    judge: "aoj".to_owned()
                },
                JejejeRequest::Prepare {
                    buffer,
                    query: "abc300".to_owned()
                },
            ]
        );
    }
}
