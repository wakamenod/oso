//! The keys of a float that shows a buffer, below its buffer's mode keys (ADR 0193): `q` and
//! `C-g` close it, `C-v`, `SPC`, `M-v` and `DEL` scroll it, and `M-w` copies the region a drag
//! selected in it (ADR 0269). Any other key closes it and does what it does in the window
//! beneath. In a float of text to read, `C-g` hides a region first, and the user's and the global
//! keys that move and read act in it (`commands::buffer_float`'s `READS`). The picture viewer's
//! float has keys of its own above its image-mode's (ADR 0325).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

/// Key sequences and the commands they run, while a buffer float shows.
pub const BUFFER_FLOAT: &[(&str, &str)] = &[
    ("q", "buffer-float-close"),
    ("C-g", "buffer-float-close"),
    ("C-v", "scroll-up-command"),
    ("SPC", "scroll-up-command"),
    ("M-v", "scroll-down-command"),
    ("DEL", "scroll-down-command"),
    ("M-w", "kill-ring-save"),
];

/// In a float of text to read, over [`BUFFER_FLOAT`]'s.
pub const READING: &[(&str, &str)] = &[("C-g", "buffer-float-quit")];

/// The keys of a float of text to read, above its mode's (ADR 0193); empty as
/// [`super::buffer_float_keymap`]'s.
pub fn reading_float_keymap(registry: &Registry) -> Keymap {
    let mut keymap = Keymap::from_table(registry, READING).unwrap_or_default();
    // A key bound above keeps its command: `bind` refuses it.
    super::buffer_float_keymap(registry).bindings(|keys, id| {
        let _ = keymap.bind(keys, id);
    });
    keymap
}

/// Key sequences and the commands they run while the picture viewer's float shows, above
/// image-mode's, whose `n` and `p` turn it (ADR 0325).
pub const PICTURE: &[(&str, &str)] = &[
    ("q", "buffer-float-close"),
    ("RET", "image-open-in-window"),
    ("<right>", "image-next-file"),
    ("<left>", "image-previous-file"),
];
