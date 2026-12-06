//! image-mode's own key bindings (ADR 0231, steps 4b and 4c), in a keymap above the global one in an
//! image-mode buffer: Emacs's `image-mode-map` as `emacs -Q` has it, the motion and scrolling
//! keys among them, as its remaps of the global commands give them. `S-SPC` is not here: oso
//! reads a shifted space as a space (ADR 0033), so `DEL` scrolls back. A picture's file shown as
//! text has `C-c C-c` alone, as Emacs's `image-minor-mode-map` without its hex view.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run, in an image-mode buffer only.
pub const IMAGE: &[(&str, &str)] = &[
    ("i +", "image-increase-size"),
    ("i -", "image-decrease-size"),
    ("s w", "image-transform-fit-to-window"),
    ("s h", "image-transform-fit-to-height"),
    ("s i", "image-transform-fit-to-width"),
    ("s b", "image-transform-fit-both"),
    ("s o", "image-transform-reset-to-original"),
    ("s 0", "image-transform-reset-to-initial"),
    ("s s", "image-transform-set-scale"),
    ("s p", "image-transform-set-percent"),
    ("i r", "image-rotate"),
    ("s r", "image-transform-set-rotation"),
    ("i h", "image-flip-horizontally"),
    ("i v", "image-flip-vertically"),
    ("SPC", "image-scroll-up"),
    ("DEL", "image-scroll-down"),
    ("C-v", "image-scroll-up"),
    ("<next>", "image-scroll-up"),
    ("M-v", "image-scroll-down"),
    ("<prior>", "image-scroll-down"),
    ("C-n", "image-next-line"),
    ("<down>", "image-next-line"),
    ("C-p", "image-previous-line"),
    ("<up>", "image-previous-line"),
    ("C-f", "image-forward-hscroll"),
    ("<right>", "image-forward-hscroll"),
    ("C-b", "image-backward-hscroll"),
    ("<left>", "image-backward-hscroll"),
    ("C-a", "image-bol"),
    ("<home>", "image-bol"),
    ("C-e", "image-eol"),
    ("<end>", "image-eol"),
    ("M-<", "image-bob"),
    ("<", "image-bob"),
    ("M->", "image-eob"),
    (">", "image-eob"),
    ("w", "image-mode-copy-file-name-as-kill"),
    ("n", "image-next-file"),
    ("p", "image-previous-file"),
    ("C-c C-c", "image-toggle-display"),
    ("RET", "image-toggle-animation"),
    ("F", "image-goto-frame"),
    ("f", "image-next-frame"),
    ("b", "image-previous-frame"),
    ("a +", "image-increase-speed"),
    ("a -", "image-decrease-speed"),
    ("a 0", "image-reset-speed"),
    ("a r", "image-reverse-speed"),
    ("g", "revert-buffer"),
    ("q", "quit-window"),
];

/// The key of a picture's file shown as text by `C-c C-c`, above the global ones and its mode's.
pub const AS_TEXT: &[(&str, &str)] = &[("C-c C-c", "image-toggle-display")];
