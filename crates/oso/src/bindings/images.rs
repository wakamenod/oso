//! image-mode's own key bindings (ADR 0231, steps 4b and 4c), in a keymap above the global one in an
//! image-mode buffer: Emacs's `image-mode-map` as `emacs -Q` has it, the motion and scrolling
//! keys among them, as its remaps of the global commands give them. `S-SPC` is not here: oso
//! reads a shifted space as a space (ADR 0033), so `DEL` scrolls back. A picture's file shown as
//! text has `C-c C-c` alone, as Emacs's `image-minor-mode-map` without its hex view. A PDF's
//! buffer has pdf-tools' `pdf-view-mode-map` for its pages, zoom and fits (step 5b-2), with
//! `C-x ]` and `C-x [` for its remaps of `forward-page` and `backward-page`; and for scrolling
//! on to the next or the previous page and turning (step 5c), with `C-v` and `M-v` for its remaps
//! of the scroll commands, `<` and `>` for those of `beginning-of-buffer` and `end-of-buffer`,
//! image-mode's keys that scroll across, and the author's `j` and `k`; and for the history of
//! pages, as `pdf-history-minor-mode`'s map, and registers (step 5c-2); and `o` for the
//! outline, `M-g l` for a page's label, and the outline buffer's own keys, as
//! `pdf-outline-buffer-mode-map` has them (step 5d-1), its folding among them (step 5d-2), but
//! its follow mode and mouse, which come with links; and `C-s` and `C-r` for its search, as
//! `pdf-isearch-minor-mode` binds them (step 6b), whose prompt's own keys are
//! [`crate::commands::PDF_SEARCH_KEYS`]; and `M-s o` for the occur list, and the list's own keys,
//! as `pdf-occur-buffer-mode-map` has them (step 6c), but its tablist's; and oso's own `C-c C-o`,
//! which opens the PDF in the system's viewer (ADR 0249); and `C-c C-r m` and `C-c C-r t` for
//! its midnight and themed modes (step 5e-2).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

/// The tables of an image-mode buffer, a picture's file shown as text, a PDF's buffer, a PDF's
/// outline and its occur list, in that order.
pub const TABLES: [&[(&str, &str)]; 5] = [IMAGE, AS_TEXT, PDF, PDF_OUTLINE, PDF_OCCUR];

/// image-mode's own keymap, above the global one in an image-mode buffer, a picture's file's
/// shown as text, pdf-view-mode's and a PDF outline's (ADR 0231); empty without their commands.
pub fn image_keymaps(registry: &Registry) -> [Keymap; 5] {
    TABLES.map(|table| Keymap::from_table(registry, table).unwrap_or_default())
}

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

/// Key sequences and the commands they run, in a pdf-view-mode buffer only.
pub const PDF: &[(&str, &str)] = &[
    ("n", "pdf-view-next-page-command"),
    ("p", "pdf-view-previous-page-command"),
    ("<next>", "pdf-view-next-page-command"),
    ("<prior>", "pdf-view-previous-page-command"),
    ("C-x ]", "pdf-view-next-page-command"),
    ("C-x [", "pdf-view-previous-page-command"),
    ("M-<", "pdf-view-first-page"),
    ("M->", "pdf-view-last-page"),
    ("M-g g", "pdf-view-goto-page"),
    ("M-g M-g", "pdf-view-goto-page"),
    ("M-g l", "pdf-view-goto-label"),
    ("o", "pdf-outline"),
    ("C-s", "pdf-isearch-forward"),
    ("C-r", "pdf-isearch-backward"),
    ("M-s o", "pdf-occur"),
    ("<", "pdf-view-first-page"),
    (">", "pdf-view-last-page"),
    ("SPC", "pdf-view-scroll-up-or-next-page"),
    ("C-v", "pdf-view-scroll-up-or-next-page"),
    ("DEL", "pdf-view-scroll-down-or-previous-page"),
    ("M-v", "pdf-view-scroll-down-or-previous-page"),
    ("C-n", "pdf-view-next-line-or-next-page"),
    ("<down>", "pdf-view-next-line-or-next-page"),
    ("j", "pdf-view-next-line-or-next-page"),
    ("C-p", "pdf-view-previous-line-or-previous-page"),
    ("<up>", "pdf-view-previous-line-or-previous-page"),
    ("k", "pdf-view-previous-line-or-previous-page"),
    ("RET", "image-next-line"),
    ("C-f", "image-forward-hscroll"),
    ("<right>", "image-forward-hscroll"),
    ("C-b", "image-backward-hscroll"),
    ("<left>", "image-backward-hscroll"),
    ("C-a", "image-bol"),
    ("<home>", "image-bol"),
    ("C-e", "image-eol"),
    ("<end>", "image-eol"),
    ("R", "pdf-view-rotate"),
    ("B", "pdf-history-backward"),
    ("l", "pdf-history-backward"),
    ("N", "pdf-history-forward"),
    ("r", "pdf-history-forward"),
    ("m", "pdf-view-position-to-register"),
    ("'", "pdf-view-jump-to-register"),
    ("+", "pdf-view-enlarge"),
    ("=", "pdf-view-enlarge"),
    ("-", "pdf-view-shrink"),
    ("0", "pdf-view-scale-reset"),
    ("W", "pdf-view-fit-width-to-window"),
    ("C-c C-o", "pdf-view-open-externally"),
    ("C-c C-r m", "pdf-view-midnight-minor-mode"),
    ("C-c C-r t", "pdf-view-themed-minor-mode"),
    ("H", "pdf-view-fit-height-to-window"),
    ("P", "pdf-view-fit-page-to-window"),
    ("g", "revert-buffer"),
    ("q", "quit-window"),
];

/// The keys of a PDF's search's prompt, with the minibuffer's, above the global ones (step 6b).
/// Empty for a registry without its commands.
pub(crate) fn pdf_search_keymap(registry: &Registry) -> Keymap {
    let table = [
        super::minibuffer::MINIBUFFER,
        crate::commands::PDF_SEARCH_KEYS,
    ]
    .concat();
    super::one_line_keymap(registry, &table)
}

/// Key sequences and the commands they run, in a PDF's outline buffer only.
pub const PDF_OUTLINE: &[(&str, &str)] = &[
    ("0", "digit-argument"),
    ("1", "digit-argument"),
    ("2", "digit-argument"),
    ("3", "digit-argument"),
    ("4", "digit-argument"),
    ("5", "digit-argument"),
    ("6", "digit-argument"),
    ("7", "digit-argument"),
    ("8", "digit-argument"),
    ("9", "digit-argument"),
    ("-", "negative-argument"),
    ("n", "next-line"),
    ("p", "previous-line"),
    ("<", "beginning-of-buffer"),
    (">", "pdf-outline-end-of-buffer"),
    ("TAB", "outline-toggle-children"),
    ("d", "outline-hide-subtree"),
    ("s", "outline-show-subtree"),
    ("a", "outline-show-all"),
    ("Q", "outline-hide-sublevels"),
    ("u", "pdf-outline-up-heading"),
    ("f", "outline-forward-same-level"),
    ("b", "outline-backward-same-level"),
    ("RET", "pdf-outline-follow-link"),
    ("M-RET", "pdf-outline-follow-link-and-quit"),
    ("SPC", "pdf-outline-display-link"),
    ("C-o", "pdf-outline-display-link"),
    ("o", "pdf-outline-select-pdf-window"),
    (".", "pdf-outline-move-to-current-page"),
    ("q", "quit-window"),
    ("C-c C-q", "pdf-outline-quit-and-kill"),
];

/// Key sequences and the commands they run, in a PDF's occur list only: `pdf-occur-buffer-mode`'s
/// own, but its tablist's sorting and marking.
pub const PDF_OCCUR: &[(&str, &str)] = &[
    ("n", "next-line"),
    ("p", "previous-line"),
    ("RET", "pdf-occur-goto-occurrence"),
    ("C-o", "pdf-occur-view-occurrence"),
    ("SPC", "pdf-occur-view-occurrence"),
    ("g", "pdf-occur-revert-buffer"),
    ("q", "quit-window"),
];
