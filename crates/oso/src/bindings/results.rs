//! Default key bindings of a list of search results (ADR 0368): the key that makes one of a
//! project's search, in its prompt, and the list's own.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

use super::{complete, minibuffer};

/// Key sequences and the commands they run in the prompt of a project's search, over
/// completion's.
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
    ("q", "quit-window"),
];

/// The keymaps of a list of search results (ADR 0368): the project's search's prompt's, over
/// completion's, and the list's own. Empty for a registry without its commands.
pub fn results_keymaps(registry: &Registry) -> [Keymap; 2] {
    let keymap = |table: &[(&str, &str)]| Keymap::from_table(registry, table).unwrap_or_default();
    let prompt = [minibuffer::MINIBUFFER, complete::COMPLETION, IN_PROMPT];
    [keymap(&prompt.concat()), keymap(LIST)]
}
