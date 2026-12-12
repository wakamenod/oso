//! Default key bindings of the help commands (ADR 0033, ADR 0150, ADR 0284, ADR 0290), and the
//! keys of the help buffers (ADR 0247).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

/// Key sequences and the commands they run.
pub const BINDINGS: &[(&str, &str)] = &[
    ("C-h a", "apropos-command"),
    ("C-h b", "describe-bindings"),
    ("C-h f", "describe-function"),
    ("C-h k", "describe-key"),
    ("C-h l", "view-lossage"),
    ("C-h m", "describe-mode"),
    ("C-h w", "where-is"),
];

/// The keys of `*Help*` and `*Lossage*`, above the global ones there, as Emacs's help-mode has
/// them (ADR 0247): `q` quits the window, deleting it when the help split it off (ADR 0245).
/// oso's keys name no `S-SPC`, so only `DEL` scrolls back.
pub const HELP_MODE: &[(&str, &str)] = &[
    ("q", "quit-window"),
    ("SPC", "scroll-up-command"),
    ("DEL", "scroll-down-command"),
    ("<", "beginning-of-buffer"),
    (">", "end-of-buffer"),
];

/// The help buffers' own keymap, above the global one in them (ADR 0247). Empty for a registry
/// without its commands.
pub fn help_keymap(registry: &Registry) -> Keymap {
    Keymap::from_table(registry, HELP_MODE).unwrap_or_default()
}
