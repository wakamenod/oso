//! Default key bindings of prompts (ADR 0033, ADR 0072).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

/// The keys of a prompt that reads an answer, above the global keymap, so editing keys
/// work in it unchanged.
pub const MINIBUFFER: &[(&str, &str)] = &[
    ("RET", "exit-minibuffer"),
    // As in Emacs, not the global key's line break.
    ("C-j", "exit-minibuffer"),
    ("C-g", "keyboard-quit"),
    ("M-p", "previous-history-element"),
    ("M-n", "next-history-element"),
    // Right after a yank, the next older kill: no list opens over a prompt (ADR 0091).
    ("M-y", "yank-pop"),
];

/// The global keys a prompt of one line leaves undefined, so that they say so there: `C-o`
/// would break its line.
pub const UNDEFINED: &[&str] = &["C-o"];

/// The keys of a review comment's draft, above the global keymap (ADR 0122): `RET` breaks a
/// line, as a draft holds several, and `C-c C-c` keeps it. It has no history, so no `M-p` or
/// `M-n`.
pub const DRAFT: &[(&str, &str)] = &[
    ("RET", "newline"),
    ("C-c C-c", "review-keep-draft"),
    ("C-g", "keyboard-quit"),
    ("M-y", "yank-pop"),
];

/// The keys of a question, in place of the global keymap: no other key reaches a command.
/// `SPC`, `DEL` and `RET` do not answer, unlike in Emacs, as prose types them most.
pub const QUESTION: &[(&str, &str)] = &[
    ("y", "answer-yes"),
    ("n", "answer-no"),
    // The third answer some questions have, as an exit's wait (ADR 0133).
    ("w", "answer-third"),
    ("C-g", "keyboard-quit"),
    // What a question the agent caused would run (ADR 0121, step 6).
    ("?", "agent-question-details"),
];

/// The keys of a question that has keys of its own, in place of the global keymap: every key
/// one of them has, as `C-x s`'s. A key the open question does not have says which it has.
pub const KEYED: &[(&str, &str)] = &[
    ("y", "answer-key"),
    ("n", "answer-key"),
    ("A", "answer-key"),
    // Another device, in an agent's question for one (ADR 0382).
    ("d", "answer-key"),
    ("!", "answer-key"),
    (".", "answer-key"),
    ("q", "answer-key"),
    ("C-g", "keyboard-quit"),
];

/// Keys only a dev build has, for the end-to-end flows.
#[cfg(feature = "dev")]
pub const DEV: &[(&str, &str)] = &[
    ("<f34>", "dev-read-passphrase"),
    // The date prompt, as enghi's `s` will open it (ADR 0193).
    ("<f33>", "dev-read-date"),
];
