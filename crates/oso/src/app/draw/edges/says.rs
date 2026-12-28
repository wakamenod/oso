//! The keys each float names on its edges (ADR 0315), and those a query-replace names beside its
//! line (ADR 0113): which, in which order, and what each does in words.
//!
//! Must not depend on: the editor, the keymaps or how an edge is drawn. It holds words only;
//! [`super::EdgeKeys`] looks up what each command's key is now.

use super::{BOOKMARKS, DOWNLOADS, PAGES};

/// A key the edge names: its default binding, the command it runs, and what it does, in words.
pub(super) type Says = (&'static str, &'static str, &'static str);

/// A prompt that reads an answer.
pub(super) const ANSWER: &[Says] = &[
    ("RET", "exit-minibuffer", "answer"),
    ("C-g", "keyboard-quit", "leave"),
];
/// A prompt that completes (ADR 0076).
pub(super) const LIST: &[Says] = &[
    ("RET", "exit-minibuffer", "choose"),
    ("TAB", "insert-completion", "insert"),
    ("C-g", "keyboard-quit", "leave"),
];
/// The float `claude` opens over the sessions where it starts (ADR 0333).
pub(super) const PICK: &[Says] = &[
    ("RET", "exit-minibuffer", "show"),
    ("TAB", "session-pick-mark", "mark"),
    ("C-k", "session-pick-archive", "archive"),
    ("C-g", "keyboard-quit", "leave"),
];
/// A date prompt (ADR 0193).
pub(super) const DATE: &[Says] = &[
    ("RET", "exit-minibuffer", "choose"),
    ("C-g", "keyboard-quit", "leave"),
];
/// A review comment's draft (ADR 0122).
pub(super) const DRAFT: &[Says] = &[
    ("C-c C-c", "review-keep-draft", "keep"),
    ("C-g", "keyboard-quit", "leave"),
];
/// A question, whose answers are chips in its own row (ADR 0075).
pub(super) const QUESTION: &[Says] = &[("C-g", "keyboard-quit", "leave")];
/// A question the agent channel caused, which `?` explains and `C-g` puts off: it waits on, and
/// `n` refuses (ADR 0121, ADR 0315).
pub(super) const AGENT_QUESTION: &[Says] = &[
    ("?", "agent-question-details", "details"),
    ("C-g", "keyboard-quit", "leave"),
];
/// A page's find, which steps with its own keys (ADR 0206, "Find in a page").
pub(super) const FIND: &[Says] = &[
    ("C-s", "browser-find-next", "next"),
    ("RET", "exit-minibuffer", "stop"),
    ("C-g", "keyboard-quit", "leave"),
];
/// The prompt that narrows the list of web pages (ADR 0253, as amended on 2026-12-28).
pub(super) const NARROW: &[Says] = &[
    ("RET", "browser-pages-go", "go"),
    ("C-n", "browser-pages-next", "next"),
    ("C-k", "browser-pages-close", "close"),
    ("C-g", "keyboard-quit", "all pages"),
];
/// A space's pull requests (ADR 0243): the keys that act on one first, those on the list after
/// them, and the one that closes it, which a narrow edge keeps.
pub(super) const PULLS: &[Says] = &[
    ("RET", "space-pull-open", "open"),
    ("v", "space-pull-view", "view"),
    ("w", "space-pull-copy-link", "copy"),
    ("D", "space-pull-remove", "forget"),
    ("+", "space-pull-add", "add"),
    ("g", "space-pulls-refresh", "read"),
    ("a", "space-pulls-all", "all spaces"),
    ("q", "buffer-float-close", "close"),
];
/// What its keys that need a chosen pull request do.
pub(super) const ON_ONE: [&str; 4] = ["open", "view", "copy", "forget"];
/// A float that shows a buffer (ADR 0193).
pub(super) const VIEW: &[Says] = &[("q", "buffer-float-close", "close")];
/// `*usage*` (ADR 0208): a narrow edge keeps the key that closes it.
pub(super) const USAGE: &[Says] = &[
    ("g", "usage-refresh", "ask again"),
    ("b", "usage-toggle-breakdown", "breakdown"),
    ("q", "buffer-float-close", "close"),
];
/// The lists of web pages, of this run's downloads and of the bookmarks, which share a mode and
/// its commands (ADR 0206, ADR 0253, ADR 0313), by their buffers' names.
pub(super) const LISTS: [(&str, &[Says]); 3] = [
    (
        PAGES,
        &[
            ("RET", "browser-pages-go", "go"),
            ("/", "browser-pages-narrow", "narrow"),
            ("k", "browser-pages-close", "close"),
            ("q", "buffer-float-close", "quit"),
        ],
    ),
    (
        DOWNLOADS,
        &[
            ("RET", "browser-pages-go", "show in Dired"),
            ("k", "browser-pages-close", "cancel"),
            ("q", "buffer-float-close", "quit"),
        ],
    ),
    (
        BOOKMARKS,
        &[
            ("RET", "browser-pages-go", "open"),
            ("k", "browser-pages-close", "delete"),
            ("q", "buffer-float-close", "quit"),
        ],
    ),
];
/// The picture viewer (ADR 0325).
pub(super) const PICTURE: &[Says] = &[
    ("n", "image-next-file", "next"),
    ("p", "image-previous-file", "previous"),
    ("RET", "image-open-in-window", "open in a window"),
    ("q", "buffer-float-close", "close"),
];
/// A call's questions' float (ADR 0310).
pub(super) const QUESTIONS: &[Says] = &[
    ("RET", "native-request-take", "take"),
    ("C-c C-c", "native-request-answer", "send"),
    ("q", "native-request-leave", "hide"),
];
/// The same of an agent whose turn a decline ends (ADR 0341): it says so, and so early that a narrow float
/// has it too.
pub(super) const QUESTIONS_END: &[Says] = &[
    ("C-c C-c", "native-request-answer", "send"),
    ("C-c C-k", "native-request-decline", "decline, end the turn"),
    ("RET", "native-request-take", "take"),
    ("q", "native-request-leave", "hide"),
];
/// The floating terminal (ADR 0202).
pub(super) const TERMINAL: &[Says] = &[
    ("C-`", "terminal-float-toggle", "hide"),
    ("C-M-p", "terminal-float-cycle-position", "move"),
];

/// A query-replace, beside its line (ADR 0113): `?`, which the line names, shows the rest.
pub(super) const REPLACE: &[Says] = &[
    ("y", "replace-this", "replace"),
    ("n", "replace-skip", "skip"),
    ("!", "replace-all", "all the rest"),
    ("q", "replace-end", "stop"),
];
