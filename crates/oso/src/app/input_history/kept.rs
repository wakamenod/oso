//! Which histories of prompts are kept over a quit, and which answers of them (ADR 0395): the
//! one place that says so. A history that is not in [`KEPT`] is in memory only, so a new one is
//! not kept until someone adds it here; the tests want each name in one of the two lists.
//!
//! Must not depend on: the disk or the UI; these are functions of an answer's text and name.
//!
//! - **Row:** only an answer that was a row of the prompt's list. What is typed past a list, as
//!   a new branch's name or an address, may be anything, and is recorded before its command
//!   has judged it.
//! - **Place:** the path of a file or a directory, typed or chosen, if no name on it may hold
//!   secrets and something is there.

use std::path::{Path, PathBuf};

use oso_core::buffer::Buffer;
use oso_core::minibuffer::MAX_ENTRY_BYTES;

/// What a kept history holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holds {
    /// Rows of its list.
    Row,
    /// Names of buffers, and recent files' paths, which `C-x b` lists after them.
    Buffer,
    /// Paths.
    Place,
    /// Words typed: only `apropos`'s, which the person chose to keep.
    Words,
}

/// What stands before a project's root in the name of its own history (ADR 0114).
const PROJECT_FILES: &str = "project-file:";

/// The histories that are kept.
const KEPT: &[(Holds, &[&str])] = &[
    // Commands and help.
    (
        Holds::Row,
        &[
            "command",
            "describe-function",
            "menu",
            "native-slash-command",
        ],
    ),
    (Holds::Words, &["apropos"]),
    // Looks and modes.
    (
        Holds::Row,
        &[
            "theme",
            "font",
            "coding-system",
            "sql-dialect",
            "csv-separator",
            "debug-stop-at",
        ],
    ),
    (Holds::Buffer, &["buffer"]),
    // Git's branches, tags and remotes, by name.
    (
        Holds::Row,
        &[
            "git-branch",
            "git-branch-start",
            "git-graph",
            "git-tag",
            "git-tag-remote",
            "git-remote",
            "git-push-target",
            "git-pull-source",
            "worktree-branch",
        ],
    ),
    // Sessions, spaces and floating terminals.
    (
        Holds::Row,
        &[
            "session",
            "side-question-session",
            "session-driver",
            "session-wake",
            "native-model",
            "native-effort",
            "space",
            "space-member",
            "float-terminal",
        ],
    ),
    // Devices, and what projects' tools list.
    (
        Holds::Row,
        &[
            "simulator",
            "flutter-device",
            "preview-model",
            "preview-scheme",
            "xcode-project",
            "xcode-scheme",
            "jejeje-judge",
            "jejeje-contest",
            "jejeje-language",
        ],
    ),
    // And `project-file:ROOT`, one for each project.
    (
        Holds::Place,
        &[
            "file",
            "recent-file",
            "project",
            "session-directory",
            "space-repository",
            "review-worktree",
        ],
    ),
];

/// The histories that are not kept, and why.
#[cfg(test)]
pub(super) const NOT_KEPT: &[(&str, &[&str])] = &[
    (
        "words searched for and replaced",
        &[
            "isearch",
            "isearch-regexp",
            "consult-line",
            "project-search",
            "session-search",
            "query-replace",
            "query-replace-regexp",
            "pdf-isearch",
            "pdf-occur",
            "browser-find",
            "dired-regexp",
            "csv-filter",
            "review-filter",
            "git-graph-filter-message",
            "git-graph-filter-author",
            "git-graph-filter-pickaxe",
            "git-graph-filter-diff",
            "git-graph-filter-since",
            "git-graph-filter-until",
        ],
    ),
    (
        "commands that run, and expressions",
        &[
            "shell-command",
            "compile",
            "jejeje-run",
            "dired-switches",
            "debug",
            "debug-work-out",
        ],
    ),
    (
        "text written on the spot",
        &[
            "session-note",
            "native-request-note",
            "native-question-answer",
            "side-question",
            "review-ask",
            "space-description",
            "space-name",
            "space-issue",
            "space-pull-add",
            "session-name",
            "float-terminal-name",
            "git-branch-name",
            "git-tag-name",
            "git-tag-message",
            "git-stash-message",
            "lsp-rename",
            "new-snippet",
            "insert",
            "enghi-capture",
            "enghi-list",
        ],
    ),
    (
        "typed names and numbers, with no list",
        &[
            "review-base",
            "review-revision",
            "review-pull-request",
            "git-pr-base",
            "jejeje-query",
            "goto-line",
            "consult-goto-line",
            "goto-char",
            "move-to-column",
            "pdf-page",
            "image-scale",
            "image-rotation",
            "image-frame",
            "indentation",
            "browser-install",
        ],
    ),
    (
        "rows that soon mean nothing",
        &[
            "git-stash",
            "pdf-label",
            "review-space-pull-request",
            "review-resume",
            "session-adopt",
        ],
    ),
    ("no history", &[""]),
];

/// What the history `name` holds, if it is kept.
pub(super) fn holds(name: &str) -> Option<Holds> {
    if name.starts_with(PROJECT_FILES) {
        return Some(Holds::Place);
    }
    (KEPT.iter())
        .find(|(_, names)| names.contains(&name))
        .map(|(holds, _)| *holds)
}

/// Whether `text` reads as a path, as a prompt gives it: from the root or the home directory.
pub(super) fn reads_as_path(text: &str) -> bool {
    text.starts_with("~/") || Path::new(text).is_absolute()
}

/// The path that `text` of the history `name` stands for, `~/` read as `home`: none if it is
/// not whole.
pub(super) fn place(name: &str, text: &str, home: Option<&Path>) -> Option<PathBuf> {
    let path = match (name.strip_prefix(PROJECT_FILES), text.strip_prefix("~/")) {
        (Some(root), _) => Path::new(root).join(text),
        (None, Some(rest)) => home?.join(rest),
        (None, None) => PathBuf::from(text),
    };
    path.is_absolute().then_some(path)
}

/// Whether the history `name` may have `text` in its file: what an answer is judged by as it is
/// taken, and a line of the file as it is read. That it was a row, and that something is at a
/// place, is asked of an answer only.
pub(super) fn may_be_kept(name: &str, text: &str) -> bool {
    let plain = |text: &str| {
        !text.is_empty() && text.len() <= MAX_ENTRY_BYTES && !text.chars().any(char::is_control)
    };
    let Some(holds) = holds(name) else {
        return false;
    };
    plain(name)
        && plain(text)
        && match holds {
            Holds::Row | Holds::Words => true,
            Holds::Buffer if !reads_as_path(text) => {
                // Two files of one name are `NAME<DIRECTORY>`.
                let base = text.split('<').next().unwrap_or(text);
                !Buffer::name_may_hold_secrets(Path::new(base))
            }
            Holds::Place | Holds::Buffer => {
                let (whole, path) = match name.strip_prefix(PROJECT_FILES) {
                    Some(root) => (Path::new(root).is_absolute(), Path::new(root).join(text)),
                    // Judged with its `~`, a name like another.
                    None => (reads_as_path(text), PathBuf::from(text)),
                };
                whole && !text.contains("://") && !Buffer::name_may_hold_secrets(&path)
            }
        }
}

#[cfg(test)]
mod tests;
