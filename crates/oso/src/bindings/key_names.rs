//! What the key list says of commands, prefixes and menus, in plain words (ADR 0117): a
//! command's short name and the group it is listed in, and a prefix's title, its name in the
//! list of a shorter prefix, and its group. A command is in its group whatever key runs it, so
//! a key the person binds is listed with its kind; a command with no name here shows as it is
//! called, as only a key the person binds should.
//!
//! Must not depend on: `dispatch`, `app` or winit; these are data.

/// The group of what has none of its own, the last one listed.
pub const OTHER: &str = "Other";

/// A group and its commands, each with its short name, as they are listed: the groups in this
/// order, and the commands in their group's.
type Group = (&'static str, &'static [(&'static str, &'static str)]);

const COMMANDS: &[Group] = &[
    (
        "Session",
        &[
            ("session-next-waiting", "next waiting"),
            ("session-next-done", "next done"),
            ("session-switch", "go to session…"),
            ("space-session-switch", "session in space…"),
            ("sessions", "show/hide sessions pane"),
            ("sessions-select", "select sessions pane"),
            ("session-resume", "resume session…"),
            ("session-adopt", "adopt session…"),
            ("session-worktree", "start in a worktree…"),
            ("session-explain", "explain"),
            ("session-follow-message", "message's sender"),
            ("session-mention", "mention…"),
            ("session-yank-image", "paste image"),
            ("session-search-scope", "search scope"),
            ("space-zoom", "zoom space"),
            ("review-layout", "review layout"),
            ("native-session-interrupt", "interrupt"),
            ("native-session-queue", "queued messages"),
            ("native-session-take-suggestion", "take suggestion"),
            ("native-session-todo", "to-do list"),
            ("session-help", "all session keys"),
        ],
    ),
    (
        "Request",
        &[
            ("native-session-request", "go to request"),
            ("native-request-answer", "send answers"),
            ("native-request-decline", "decline"),
            ("native-request-allow", "allow"),
            ("native-request-deny", "deny"),
            ("native-request-note", "deny with a note…"),
            ("native-request-leave", "leave waiting"),
            ("native-plan-approve", "approve plan"),
            ("native-plan-cancel", "cancel plan"),
            ("native-plan-approve-accept-edits", "approve, accept edits"),
            ("native-plan-approve-auto", "approve, auto mode"),
        ],
    ),
    (
        "Composer",
        &[
            ("native-composer-send", "send"),
            ("native-composer-cancel", "clear"),
            ("native-composer-past-prompt", "past prompt…"),
            ("native-composer-command", "slash command…"),
            ("native-composer-reference", "reference…"),
            ("native-composer-transcript", "go to conversation"),
        ],
    ),
    (
        "Terminal",
        &[
            ("terminal-send-interrupt", "interrupt program"),
            ("terminal-copy-mode", "copy mode"),
            ("terminal-copy-mode-exit", "leave copy mode"),
            ("terminal-semi-char-mode", "oso takes keys"),
            ("terminal-char-mode", "program takes keys"),
            ("terminal-previous-prompt", "previous prompt"),
            ("terminal-next-prompt", "next prompt"),
            ("terminal-open-link", "open link"),
            ("terminal-float-next", "next terminal"),
            ("terminal-float-previous", "previous terminal"),
            ("terminal-allow-agent-read", "let agents read"),
            ("terminal-deny-agent-read", "stop agents reading"),
            ("shell-command-interrupt", "interrupt command"),
        ],
    ),
    (
        "Headings",
        &[
            ("markdown-outline-next", "next heading"),
            ("markdown-outline-previous", "previous heading"),
            ("markdown-outline-next-same-level", "next, same level"),
            (
                "markdown-outline-previous-same-level",
                "previous, same level",
            ),
            ("markdown-outline-up", "up a level"),
            ("org-next-visible-heading", "next heading"),
            ("org-previous-visible-heading", "previous heading"),
            ("org-forward-heading-same-level", "next, same level"),
            ("org-backward-heading-same-level", "previous, same level"),
            ("org-up-heading", "up a level"),
            ("org-cycle-force-archived", "open archived"),
        ],
    ),
    (
        "This text",
        &[
            ("markdown-edit-code-block", "edit code block"),
            ("markdown-table-align", "align table"),
            ("diff-goto-source", "go to source"),
            ("ocaml-find-alternate-file", "interface or code"),
            ("csv-copy-column", "copy column"),
            ("csv-edit-field", "edit value"),
            ("csv-sort", "sort rows"),
            ("csv-filter", "rows with…"),
            ("csv-toggle-table", "table or text"),
            ("markdown-code-block-exit", "done editing"),
            ("csv-field-exit", "done editing"),
            ("markdown-code-block-abort", "drop edits"),
            ("csv-field-abort", "drop edits"),
            ("waited-file-done", "done"),
            ("waited-file-give-up", "give up"),
            ("markdown-toggle-inline-images", "pictures on/off"),
            ("org-toggle-inline-images", "pictures on/off"),
            ("native-session-toggle-images", "pictures on/off"),
            ("image-toggle-display", "picture or text"),
            ("org-babel-tangle", "tangle"),
            ("lsp-describe-at-point", "describe"),
            ("lsp-code-actions", "code actions…"),
            ("brief-send", "send brief"),
            ("brief-cancel", "cancel brief"),
            ("review-keep-draft", "keep comment"),
            ("wdired-finish-edit", "rename files"),
            ("wdired-abort-changes", "drop edits"),
            ("wdired-exit", "stop editing names"),
            ("search-results-edit", "edit lines"),
            ("search-results-apply", "apply edits"),
            ("search-results-abort", "drop edits"),
            ("search-results-take-back", "take back the last apply"),
            ("search-results-exit", "stop editing"),
            ("search-results-give-back-all", "give back all lines"),
            ("search-results-give-back", "give back these lines"),
            ("git-commit-finish", "commit"),
            ("git-commit-cancel", "cancel commit"),
            ("git-draft-commit-message", "ask agent for a draft"),
            ("git-fix-with-agent", "ask agent to fix failure"),
            ("git-pr-create-finish", "create pull request"),
            ("git-pr-create-cancel", "drop message"),
            ("review-send", "gather comments to send"),
            ("review-message-send", "paste into session"),
            ("review-message-drop", "drop message"),
            ("review-message-take", "add what was left out"),
            ("pdf-view-open-externally", "open in another app"),
            ("pdf-outline-quit-and-kill", "close outline"),
            ("pdf-view-midnight-minor-mode", "dark pages"),
            ("pdf-view-themed-minor-mode", "theme's colours"),
            ("toggle-truncate-lines", "long lines: wrap or cut"),
        ],
    ),
    (
        "Marks",
        &[
            ("dired-mark", "mark"),
            ("dired-unmark", "unmark"),
            ("dired-unmark-backward", "unmark the one above"),
            ("dired-unmark-all-marks", "unmark all"),
            ("dired-unmark-all-files", "remove one kind of mark…"),
            ("dired-toggle-marks", "invert marks"),
            ("dired-mark-directories", "mark directories"),
            ("dired-mark-symlinks", "mark links"),
            ("dired-mark-files-regexp", "mark by pattern…"),
            ("dired-next-marked-file", "next marked"),
            ("dired-prev-marked-file", "previous marked"),
        ],
    ),
    (
        "Picture",
        &[
            ("image-increase-size", "larger"),
            ("image-decrease-size", "smaller"),
            ("image-rotate", "turn right"),
            ("image-flip-horizontally", "flip left to right"),
            ("image-flip-vertically", "flip top to bottom"),
            ("image-transform-fit-to-window", "fill window"),
            ("image-transform-fit-both", "shrink to fit"),
            ("image-transform-fit-to-width", "fit width"),
            ("image-transform-fit-to-height", "fit height"),
            ("image-transform-reset-to-original", "actual size"),
            ("image-transform-reset-to-initial", "as first shown"),
            ("image-transform-set-scale", "set scale…"),
            ("image-transform-set-percent", "set percent…"),
            ("image-transform-set-rotation", "set angle…"),
            ("image-increase-speed", "faster"),
            ("image-decrease-speed", "slower"),
            ("image-reset-speed", "normal speed"),
            ("image-reverse-speed", "play the other way"),
        ],
    ),
    (
        "Files",
        &[
            ("find-file", "open file…"),
            ("recentf-open", "recent file…"),
            ("save-buffer", "save"),
            ("save-some-buffers", "save files…"),
            ("write-file", "save as…"),
            ("dired", "directory…"),
            ("dired-jump", "this directory"),
            ("dired-toggle-read-only", "edit file names"),
            ("diff-toggle-read-only", "edit the diff"),
            ("markdown-code-block-save", "save"),
            ("csv-field-save", "save"),
            ("project-find-file", "file in project…"),
            ("project-search", "search project…"),
            ("search-list-results", "list results"),
            ("project-switch-project", "switch project…"),
            ("compile", "run a command…"),
            ("next-error", "next error"),
            ("kill-compilation", "stop the run"),
        ],
    ),
    (
        "Buffers",
        &[
            ("switch-to-buffer", "switch buffer…"),
            ("kill-buffer", "close buffer…"),
            ("revert-buffer", "reload from disk"),
            ("revert-buffer-with-coding-system", "encoding…"),
            ("browser-list-pages", "list web pages"),
        ],
    ),
    (
        "Windows",
        &[
            ("other-window", "next window"),
            ("split-window-right", "split right"),
            ("split-window-below", "split below"),
            ("delete-window", "close window"),
            ("delete-other-windows", "close other windows"),
            ("balance-windows", "even sizes"),
            ("enlarge-window", "taller window"),
            ("enlarge-window-horizontally", "wider window"),
            ("shrink-window-horizontally", "narrower window"),
            ("scroll-left", "scroll left"),
            ("scroll-right", "scroll right"),
            ("winner-undo", "undo layout"),
            ("winner-redo", "redo layout"),
            ("text-scale-increase", "larger text"),
            ("text-scale-decrease", "smaller text"),
            ("text-scale-reset", "usual text size"),
        ],
    ),
    (
        "Edit",
        &[
            ("comment-line", "comment line"),
            ("indent-rigidly", "indent lines"),
            ("transpose-lines", "swap lines"),
            ("delete-blank-lines", "squeeze blank lines"),
            ("upcase-region", "upper case"),
            ("downcase-region", "lower case"),
            ("backward-kill-sentence", "cut to sentence start"),
            ("edit-lines", "cursor on each line"),
            ("mark-all-like-this", "cursor on each match"),
            ("isearch-mark-all", "cursor on each match"),
        ],
    ),
    (
        "Select and move",
        &[
            ("mark-whole-buffer", "select all"),
            ("mark-page", "select page"),
            ("exchange-point-and-mark", "swap cursor and mark"),
            ("pop-global-mark", "back to last mark"),
            ("forward-page", "next page"),
            ("backward-page", "previous page"),
            ("pdf-view-next-page-command", "next page"),
            ("pdf-view-previous-page-command", "previous page"),
            ("browser-scroll-top", "top of page"),
            ("set-goal-column", "set goal column"),
        ],
    ),
    (
        "Macros",
        &[
            ("kmacro-start-macro", "record macro"),
            ("kmacro-end-macro", "stop recording"),
            ("kmacro-end-and-call-macro", "run last macro"),
        ],
    ),
    (
        "Git",
        &[
            ("git-status", "git status"),
            ("git-graph", "git graph"),
            ("git-annotate", "who wrote each line"),
            ("git-continue", "continue"),
            ("git-skip", "skip this commit…"),
            ("git-abort", "abort…"),
            ("github-issues", "GitHub issues"),
            // smerge-mode's, under `C-c ^` (ADR 0335).
            ("smerge-next", "next conflict"),
            ("smerge-prev", "previous conflict"),
            ("smerge-keep-upper", "keep upper"),
            ("smerge-keep-lower", "keep lower"),
            ("smerge-keep-base", "keep base"),
            ("smerge-keep-all", "keep all"),
            ("smerge-keep-current", "keep this side"),
            ("smerge-combine-with-next", "combine with next"),
        ],
    ),
    ("Agents", &[("request-go", "go to request")]),
    (
        "Registers",
        &[
            ("copy-to-register", "save text"),
            ("point-to-register", "save place"),
            ("window-configuration-to-register", "save window layout"),
            ("frameset-to-register", "save whole frame"),
            ("insert-register", "insert text"),
            ("jump-to-register", "jump to place"),
        ],
    ),
    (
        "Go to",
        &[
            ("goto-line", "go to line…"),
            ("consult-goto-line", "line, with preview…"),
            ("goto-char", "go to character…"),
            ("move-to-column", "go to column…"),
            ("avy-goto-line", "line in view"),
            ("imenu", "definition…"),
            ("consult-line", "find line…"),
            ("pdf-view-goto-page", "go to page…"),
            ("pdf-view-goto-label", "go to page label…"),
            ("pdf-occur", "list matches…"),
            ("pdf-isearch-occur", "list matches"),
        ],
    ),
    (
        "Errors",
        &[
            ("lsp-diagnostics", "list errors…"),
            ("next-error-or-diagnostic", "next error"),
            ("previous-error-or-diagnostic", "previous error"),
        ],
    ),
    (
        "Help",
        &[
            ("describe-key", "what a key does…"),
            ("describe-function", "what a command does…"),
            ("where-is", "a command's keys…"),
            ("apropos-command", "find commands…"),
            ("describe-bindings", "all keys here"),
            ("describe-mode", "this mode"),
            ("view-lossage", "keys just typed"),
            ("view-echo-area-messages", "past messages"),
            ("recover-session", "recover lost text…"),
        ],
    ),
    (
        "Other",
        &[
            ("enghi-capture", "new note…"),
            ("enghi-task-list", "tasks…"),
            ("universal-argument", "give a number"),
            ("save-buffers-kill-terminal", "quit oso"),
        ],
    ),
];

/// What the list says of a command, a prefix or a menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Named {
    /// Its name in the list: a command's, or what a longer prefix or a menu holds.
    pub name: &'static str,
    /// Its place in the list: its group's, then its own there. A prefix or a menu goes after
    /// its group's commands.
    pub place: (usize, usize),
}

/// The place of what has no group: last in [`OTHER`].
pub const UNNAMED: (usize, usize) = (COMMANDS.len() - 1, usize::MAX);

/// `command`'s short name and its place, if it has them here.
pub fn command(command: &str) -> Option<Named> {
    (COMMANDS.iter().enumerate()).find_map(|(group, (_, names))| {
        let at = names.iter().position(|(name, _)| *name == command)?;
        Some(Named {
            name: names[at].1,
            place: (group, at),
        })
    })
}

/// The title of the group at `group`.
pub fn group(group: usize) -> &'static str {
    COMMANDS.get(group).map_or(OTHER, |(title, _)| title)
}

/// The prefixes the default keys have: the keys, the title of their list, their name in a
/// shorter prefix's list, and their group there.
const PREFIXES: &[(&str, &str, &str, &str)] = &[
    (
        "C-x",
        "Files, buffers, windows",
        "files, buffers, windows",
        OTHER,
    ),
    ("C-c", "Mode, agents, tools", "mode, agents, tools", OTHER),
    ("C-h", "Help", "help", "Help"),
    ("M-g", "Go to", "go to", "Go to"),
    ("M-s", "Search", "search", "Files"),
    ("C-x p", "Project", "project", "Files"),
    ("C-c p", "Project", "project", "Files"),
    ("C-x x", "This buffer", "this buffer", "Buffers"),
    ("C-x RET", "Encoding", "encoding", "Files"),
    ("C-x v", "Git", "more git", "Git"),
    ("C-x r", "Registers", "registers", OTHER),
    ("C-c n", "Notes and tasks", "notes and tasks", OTHER),
    ("C-c ^", "Conflicts", "conflicts", "Git"),
    ("C-c C-x", "Pictures", "pictures", "This text"),
    ("C-c C-v", "Code blocks", "code blocks", "This text"),
    ("C-c C-r", "Page colours", "page colours", "This text"),
    ("*", "Marks", "marks", "Marks"),
    ("%", "Marks by pattern", "marks by pattern", "Marks"),
    ("i", "Size, turn and flip", "size, turn and flip", "Picture"),
    ("s", "Size and angle", "size and angle", "Picture"),
    ("a", "Animation", "animation", "Picture"),
    ("g", "Page", "page", "Select and move"),
];

/// The built-in menus a key after a prefix opens: the menu's name, what the list says of it,
/// and its group.
const MENUS: &[(&str, &str, &str)] = &[
    ("agents", "agents", "Agents"),
    ("toggles", "toggles", OTHER),
    ("web", "web", OTHER),
    ("jejeje", "jejeje", OTHER),
    ("flutter", "flutter", OTHER),
    ("run", "run and errors", "Files"),
    ("debug", "debug", OTHER),
];

/// The title of the list of the prefix on `keys`, in Emacs notation.
pub fn prefix_title(keys: &str) -> Option<&'static str> {
    (PREFIXES.iter())
        .find(|(of, ..)| *of == keys)
        .map(|(_, title, ..)| *title)
}

/// What a shorter prefix's list says of the prefix on `keys`.
pub fn prefix(keys: &str) -> Option<Named> {
    (PREFIXES.iter())
        .find(|(of, ..)| *of == keys)
        .map(|&(_, _, name, group)| after_commands(name, group))
}

/// What a prefix's list says of the menu called `menu`.
pub fn menu(menu: &str) -> Option<Named> {
    (MENUS.iter())
        .find(|(of, ..)| *of == menu)
        .map(|&(_, name, group)| after_commands(name, group))
}

/// `name`, after the commands of the group titled `group`.
fn after_commands(name: &'static str, group: &str) -> Named {
    let group = (COMMANDS.iter().position(|(title, _)| *title == group)).unwrap_or(UNNAMED.0);
    Named {
        name,
        place: (group, usize::MAX - 1),
    }
}

/// Every command named here: its group, the command and its short name. For the tests that each
/// is one oso has, as the prefixes and the menus below are.
#[cfg(test)]
pub(crate) fn commands() -> impl Iterator<Item = [&'static str; 3]> {
    (COMMANDS.iter())
        .flat_map(|(group, names)| names.iter().map(move |&(of, name)| [*group, of, name]))
}

/// Every prefix named here, and its group.
#[cfg(test)]
pub(crate) fn prefixes() -> impl Iterator<Item = [&'static str; 2]> {
    PREFIXES.iter().map(|&(keys, _, _, group)| [keys, group])
}

/// Every menu named here, and its group.
#[cfg(test)]
pub(crate) fn menus() -> impl Iterator<Item = [&'static str; 2]> {
    MENUS.iter().map(|&(menu, _, group)| [menu, group])
}
