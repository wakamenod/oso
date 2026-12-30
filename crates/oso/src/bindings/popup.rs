//! The completion popup's keys (ADR 0138, Completion in the buffer, step 9), a layer above the
//! buffer's while it is open, as `corfu-map`: `C-n` and `C-p` and the arrows move, `TAB` and
//! `RET` insert the selected item, the first from the start, as `corfu-preselect` `valid`
//! (ADR 0236), and `C-g` closes. While a call is filled in, `TAB` on an item typed whole goes on
//! to the next argument, and `M-RET` puts in an item's name alone (ADR 0379).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::{CommandId, Registry};
use oso_core::keymap::Keymap;

/// The popup's keys.
const POPUP: &[(&str, &str)] = &[
    ("C-n", "completion-popup-next"),
    ("<down>", "completion-popup-next"),
    ("C-p", "completion-popup-previous"),
    ("<up>", "completion-popup-previous"),
    ("TAB", "completion-popup-insert-or-next"),
    ("RET", "completion-popup-insert"),
    ("M-RET", "completion-popup-insert-name"),
    ("C-g", "completion-popup-quit"),
];

/// The commands typed into the buffer that keep the popup open, as they edit the word it
/// narrows by.
const TYPING: &[&str] = &["self-insert-command", "delete-backward-char"];

/// The completion popup's keymap while it is open (ADR 0138, step 9; ADR 0236), the commands
/// that keep it open, its own and typing, and its own alone, which keep its preview
/// (ADR 0238). Empty for a registry without their commands, as in tests that bring their own.
pub fn popup_keymap(registry: &Registry) -> (Keymap, [Vec<CommandId>; 2]) {
    let keymap = Keymap::from_table(registry, POPUP).unwrap_or_default();
    let own: Vec<_> = (POPUP.iter())
        .filter_map(|&(_, name)| registry.lookup(name))
        .collect();
    let typing = TYPING.iter().filter_map(|name| registry.lookup(name));
    let commands = own.iter().copied().chain(typing).collect();
    (keymap, [commands, own])
}
