//! Default key bindings of a list of search results (ADR 0368): the key that makes one of a
//! project's search or of a buffer's lines, in its prompt, and the list's own.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

use super::{complete, minibuffer};

/// Key sequences and the commands they run in the prompt of a project's search, of a buffer's
/// lines, of a language server's places, of the diagnostics or of a run's errors, over completion's.
pub const IN_PROMPT: &[(&str, &str)] = &[("M-s o", "search-list-results")];

/// Key sequences and the commands they run in a list of search results only.
pub const LIST: &[(&str, &str)] = &[
    ("n", "next-line"),
    ("p", "previous-line"),
    ("M-n", "search-results-next-file"),
    ("M-p", "search-results-previous-file"),
    ("RET", "search-results-visit"),
    ("C-o", "search-results-show"),
    ("g", "search-results-again"),
    ("d", "debug-delete-breakpoint"),
    ("q", "quit-window"),
    ("C-c C-p", "search-results-edit"),
    ("C-x C-q", "search-results-edit"),
    ("e", "search-results-edit"),
    ("C-c C-z", "search-results-take-back"),
];

/// A list's keys while its lines are edited: the rest are the global ones, so that letters type.
pub const EDITING: &[(&str, &str)] = &[
    ("C-c C-c", "search-results-apply"),
    ("C-x C-s", "search-results-apply"),
    ("C-c C-e", "search-results-apply"),
    ("C-c C-k", "search-results-abort"),
    ("C-x C-q", "search-results-exit"),
    ("C-c C-u", "search-results-give-back-all"),
    ("C-c C-r", "search-results-give-back"),
    ("C-c C-z", "search-results-take-back"),
    ("M-n", "search-results-next-file"),
    ("M-p", "search-results-previous-file"),
];

/// The keymaps of a list of search results (ADR 0368): the project's search's prompt's, over
/// completion's, the list's own, and its own while its lines are edited. Empty for a registry without its commands.
pub fn results_keymaps(registry: &Registry) -> [Keymap; 3] {
    let keymap = |table: &[(&str, &str)]| Keymap::from_table(registry, table).unwrap_or_default();
    let prompt = [minibuffer::MINIBUFFER, complete::COMPLETION, IN_PROMPT];
    [keymap(&prompt.concat()), keymap(LIST), keymap(EDITING)]
}
