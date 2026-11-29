//! What commands ask of the host for enghi, the client of the person's local wiki and GTD
//! server (ADR 0191).
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or processes; the host
//! calls enghi and opens its pages off the UI thread.

use super::Editor;

/// What a command asks of the host for enghi. None names a buffer: enghi reads nothing from
/// one.
#[derive(Clone, PartialEq, Eq)]
pub enum EnghiRequest {
    /// Say in the echo area whether enghi runs at `[enghi] url`, and its version.
    Status,
    /// Open enghi's GTD top in the browser.
    BrowseGtd,
    /// Capture `text`, a line the person typed, to the Inbox, then have `claude -p` tidy it
    /// if `tidy`: not when a buffer that may hold secrets was shown as it was typed (ADR 0191,
    /// step 4, E2).
    Capture { text: String, tidy: bool },
    /// Open the task list, or act in it with one of its keys.
    TaskList(TaskListAct),
    /// The answer, `text`, to the prompt the task list's action opened last (E4): a line the
    /// person typed or a candidate they chose.
    ListAnswer(String),
}

impl std::fmt::Debug for EnghiRequest {
    /// Never the captured text, which is the person's.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Status => f.write_str("Status"),
            Self::BrowseGtd => f.write_str("BrowseGtd"),
            Self::Capture { tidy, .. } => f
                .debug_struct("Capture")
                .field("tidy", tidy)
                .finish_non_exhaustive(),
            Self::TaskList(act) => f.debug_tuple("TaskList").field(act).finish(),
            Self::ListAnswer(_) => f.write_str("ListAnswer(..)"),
        }
    }
}

/// What a key of enghi's task list asks (ADR 0191, E3): the host keeps the lists and the row
/// each has chosen, so a key names only what it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskListAct {
    /// Ask enghi for the lists and show them in a float.
    Open,
    /// Choose the row below, or above.
    Down,
    Up,
    /// Show the next list, or the one before.
    NextList,
    PreviousList,
    /// Ask enghi for the lists again.
    Reload,
    /// Move the chosen task to Someday; the chosen project too, asking whether to set a
    /// review date, and the date (E5).
    Someday,
    /// Complete the chosen task, or the chosen project.
    Done,
    /// Skip this time of the chosen task, which repeats.
    Skip,
    /// Open the chosen task's or project's own address, if it is `https`.
    OpenUrl,
    /// Open the chosen task's or project's page of enghi's in the browser.
    OpenPage,
    /// Move the chosen task to Next, asking its project and, if contexts are on, its context.
    ToNext,
    /// Move the chosen task to Later, asking its project.
    Later,
    /// Move the chosen task to Waiting, asking whom it waits for.
    Waiting,
    /// Rename the chosen task or project, asking its title.
    Rename,
    /// Drop the chosen task or project, once the person says yes.
    Drop,
    /// File the chosen task as a wiki page, asking its title and tags, and open the page.
    File,
    /// Make the chosen task a project of its own, asking the project's title and outcome and
    /// the task's words as its first next action.
    ToProject,
    /// Start working on the chosen task, moving it to Next first if it is not a next action.
    Start,
    /// Add a next action to the chosen project, asking its words.
    AddNext,
    /// Schedule the chosen task, asking its day on a calendar and how it repeats (E5).
    Schedule,
    /// Go on with the action whose question the person said yes to.
    Confirmed,
    /// Go on with the action whose question the person said no to, where no is an answer:
    /// no end to a repeat, or no review date (E5).
    Declined,
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_enghi(&mut self, request: EnghiRequest) {
        self.enghi_requests.push(request);
    }

    /// What commands asked of the host for enghi, oldest first.
    pub fn take_enghi_requests(&mut self) -> Vec<EnghiRequest> {
        std::mem::take(&mut self.enghi_requests)
    }
}

#[cfg(test)]
mod tests {
    use super::{EnghiRequest, TaskListAct};
    use crate::editor::Editor;

    #[test]
    fn the_task_list_s_keys_are_asked_in_order() {
        let mut editor = Editor::default();
        for act in [TaskListAct::Open, TaskListAct::Down, TaskListAct::Done] {
            editor.request_enghi(EnghiRequest::TaskList(act));
        }
        assert_eq!(
            editor.take_enghi_requests(),
            [
                EnghiRequest::TaskList(TaskListAct::Open),
                EnghiRequest::TaskList(TaskListAct::Down),
                EnghiRequest::TaskList(TaskListAct::Done),
            ]
        );
    }

    #[test]
    fn requests_are_taken_oldest_first_once() {
        let mut editor = Editor::default();
        assert!(editor.take_enghi_requests().is_empty());
        editor.request_enghi(EnghiRequest::BrowseGtd);
        editor.request_enghi(EnghiRequest::Status);
        assert_eq!(
            editor.take_enghi_requests(),
            [EnghiRequest::BrowseGtd, EnghiRequest::Status]
        );
        assert!(editor.take_enghi_requests().is_empty());
    }

    #[test]
    fn an_answer_never_prints_its_text() {
        let answer = EnghiRequest::ListAnswer("call the bank".into());
        assert!(!format!("{answer:?}").contains("bank"));
    }

    #[test]
    fn a_capture_never_prints_its_text() {
        let capture = EnghiRequest::Capture {
            text: "call the bank".into(),
            tidy: true,
        };
        assert!(!format!("{capture:?}").contains("bank"));
    }
}
