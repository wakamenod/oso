//! Default key bindings of point by number and the goal column, and the aliases Emacs gives
//! the motions by word and to the buffer's ends (ADR 0033, ADR 0190).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, Emacs's own. macOS may keep the `C-` arrows for
/// Mission Control and Spaces.
pub const BINDINGS: &[(&str, &str)] = &[
    ("M-g c", "goto-char"),
    ("M-g TAB", "move-to-column"),
    ("C-x C-n", "set-goal-column"),
    ("C-<right>", "forward-word"),
    ("M-<right>", "forward-word"),
    ("C-<left>", "backward-word"),
    ("M-<left>", "backward-word"),
    ("C-<home>", "beginning-of-buffer"),
    ("C-<end>", "end-of-buffer"),
];

#[cfg(test)]
mod tests {
    use oso_core::key::KeySequence;
    use oso_core::keymap::Binding;

    use crate::bindings::global_keymap;
    use crate::commands;

    #[test]
    fn the_numbers_and_the_aliases_run_emacs_s_commands() {
        let registry = commands::registry();
        let keymap = global_keymap(&registry);
        for (keys, name) in [
            ("M-g c", "goto-char"),
            ("M-g TAB", "move-to-column"),
            ("C-x C-n", "set-goal-column"),
            ("C-<right>", "forward-word"),
            ("M-<right>", "forward-word"),
            ("C-<left>", "backward-word"),
            ("M-<left>", "backward-word"),
            ("C-<home>", "beginning-of-buffer"),
            ("C-<end>", "end-of-buffer"),
        ] {
            let keys: KeySequence = keys.parse().unwrap();
            let Some(Binding::Command(id)) = keymap.lookup(&keys.0) else {
                panic!("{keys} is not bound to a command");
            };
            assert_eq!(registry.get(id).unwrap().name, name, "{keys}");
        }
    }
}
