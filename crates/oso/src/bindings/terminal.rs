//! A terminal's own key bindings (ADR 0120, ADR 0203), in a keymap above the global one in a
//! terminal's buffer, and its copy's, in copy mode's buffer. A terminal's are oso's keys there;
//! `terminal::route` sends every other key to the program before a keymap is looked at.
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// Key sequences and the commands they run everywhere: `` C-` `` shows and hides the floating
/// terminal (ADR 0202), `C-~` with a `cd`, ``C-M-` `` in a window below the frame, and
/// `terminal::route` keeps them from a terminal's program.
pub const BINDINGS: &[(&str, &str)] = &[
    ("C-`", "terminal-float-toggle"),
    ("C-~", "terminal-float-toggle-cd"),
    ("C-M-`", "terminal-float-window-toggle"),
];

/// The floating terminal's keys while it shows (ADR 0202), below its terminal's, in place of
/// the global keymap: any other key of oso's hides it and does what it does beneath, as in any
/// buffer float (ADR 0193). `C-M-p` reaches here only while it shows, and so do `C-c C-n` and
/// `C-c C-p`, which show the next and the previous one in its place (ADR 0297).
pub const FLOAT: &[(&str, &str)] = &[
    ("C-`", "terminal-float-toggle"),
    ("C-~", "terminal-float-toggle-cd"),
    ("C-M-`", "terminal-float-window-toggle"),
    ("C-M-p", "terminal-float-cycle-position"),
    ("C-c C-n", "terminal-float-next"),
    ("C-c C-p", "terminal-float-previous"),
];

/// Key sequences and the commands they run, in a terminal's buffer only: ghostel's
/// `C-c C-t` for copy mode, `C-c C-j` for semi-char mode, `C-c M-d` for char mode, `C-c M-p` for
/// the prompt before, `C-c RET`, copy mode at the newest OSC 8 link (ADR 0120, as amended), and
/// `C-SPC`, copy mode with the mark set (ADR 0203), in a session's terminal too. `C-c <left>` and `C-c <right>` are oso's layout undo and redo, as Emacs's
/// `winner-mode` keeps them over a terminal's `C-c` (ADR 0280); any other `C-c` key goes to the
/// program.
pub const TERMINAL: &[(&str, &str)] = &[
    ("C-c C-c", "terminal-send-interrupt"),
    ("C-c C-t", "terminal-copy-mode"),
    ("C-c C-j", "terminal-semi-char-mode"),
    ("C-c M-d", "terminal-char-mode"),
    ("C-c M-p", "terminal-previous-prompt"),
    ("C-c M-n", "terminal-next-prompt"),
    ("C-c RET", "terminal-open-link"),
    ("C-SPC", "terminal-copy-mode-set-mark"),
    ("C-s", "terminal-copy-mode-search"),
    ("C-q", "terminal-send-next-key"),
    ("C-y", "terminal-yank"),
    ("C-c <left>", "winner-undo"),
    ("C-c <right>", "winner-redo"),
];

/// A terminal's copy's keys, above the global ones in it (ADR 0203), as ghostel's copy mode
/// with its fast exit: `q`, `C-g`, `C-c C-t` and `C-c C-j` go back to the terminal, `M-w` and
/// `C-w` copy the region and go back, and `RET` and every key that types a character go back
/// and send it to the program. `C-a` goes to a prompt's input, and `C-c M-p` and `C-c M-n`
/// between prompts. `C-c RET` opens the link at point. Every other key moves, searches and marks as in any buffer.
pub const COPY: &[(&str, &str)] = &[
    ("q", "terminal-copy-mode-exit"),
    ("C-g", "terminal-copy-mode-exit"),
    ("C-c C-t", "terminal-copy-mode-exit"),
    ("C-c C-j", "terminal-copy-mode-exit"),
    ("M-w", "terminal-copy-mode-copy"),
    ("C-w", "terminal-copy-mode-copy"),
    ("RET", "terminal-copy-mode-exit-and-send"),
    ("C-a", "terminal-copy-beginning-of-input-or-line"),
    ("C-c M-p", "terminal-previous-prompt"),
    ("C-c M-n", "terminal-next-prompt"),
    ("C-c RET", "terminal-open-link"),
];

/// The command every key that types a character runs in a terminal's copy.
pub const COPY_TYPING: &str = "terminal-copy-mode-exit-and-send";

/// Key sequences and the built-in menus they open, in a terminal's buffer only: the Agents
/// menu, as `C-c a` opens it elsewhere, since the global `C-c` keys do not apply after `C-c` in a
/// terminal (ADR 0143).
pub const TERMINAL_MENUS: &[(&str, &str)] = &[("C-c a", "agents")];
