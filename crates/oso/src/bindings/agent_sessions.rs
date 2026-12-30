//! Default key bindings of the agent session commands (ADR 0143): the Agents menu on `C-c a`
//! everywhere, which `bindings/menus.rs` defines, the keys of `*Spaces*`, and session mode's
//! `C-c C-<letter>` in a session's terminal (ADR 0132, ADR 0143), which a native session's
//! buffer has too, with its own (ADR 0165).
//!
//! Must not depend on: `dispatch`, `app` or winit; bindings are data.

use oso_core::command::Registry;
use oso_core::keymap::Keymap;

/// Session mode's keys, in a terminal's buffer that hosts a session, with the terminal's own
/// (ADR 0143): `C-c C-<letter>` runs the Agents menu's head of that letter, where the terminal and
/// Emacs leave `C-<letter>` free, and signs keep their `C-c` keys. The menu's other heads are
/// `C-c a` and the letter, as anywhere. `C-c C-c`, `C-c C-k`, `C-c C-j`, `C-c RET`, `C-c C-s`
/// and `C-c C-t`, copy mode's, stay the terminal's: `session-switch-mode` is `C-c a t` alone
/// (the author's choice, ADR 0203). `C-c C-u` and `C-c C-y`, which yanks the clipboard's image into the
/// session as `C-y` yanks text (ADR 0142), are session mode's own, with no head.
pub const SESSION: &[(&str, &str)] = &[
    ("C-c C-n", "session-next-waiting"),
    ("C-c C-d", "session-next-done"),
    ("C-c C-b", "session-switch"),
    ("C-c C-l", "space-session-switch"),
    ("C-c C-p", "sessions"),
    ("C-c C-r", "session-resume"),
    ("C-c C-a", "session-adopt"),
    ("C-c C-w", "session-worktree"),
    ("C-c C-e", "session-explain"),
    ("C-c C-f", "session-follow-message"),
    ("C-c C-z", "space-zoom"),
    ("C-c C-v", "review-layout"),
    ("C-c @", "session-mention"),
    ("C-c +", "terminal-allow-agent-read"),
    ("C-c -", "terminal-deny-agent-read"),
    ("C-c ?", "session-help"),
    ("C-c C-u", "universal-argument"),
    ("C-c C-y", "session-yank-image"),
];

/// A native session's buffer's own keys (ADR 0165, ADR 0130's design), with session mode's
/// [`SESSION`] keys beside them but [`NOT_NATIVE`]'s: its rows are read, not typed into.
pub const NATIVE: &[(&str, &str)] = &[
    ("TAB", "native-session-toggle"),
    // An address or a file written in a reply, else the call's whole result (ADR 0198).
    ("RET", "native-session-visit"),
    // The messages before the first one shown, where they could not be read (ADR 0341, step 7.4).
    ("g", "native-session-read-earlier"),
    ("w", "native-session-copy-markdown"),
    ("n", "native-session-next-prompt"),
    ("p", "native-session-previous-prompt"),
    ("]", "native-session-next-tool"),
    ("[", "native-session-previous-tool"),
    // The composer and the queue (ADR 0165, step 2): `RET` on a queued row takes it back.
    ("a", "native-session-compose"),
    ("i", "native-session-compose"),
    ("C-c C-q", "native-session-queue"),
    // Interrupts the turn under way (step 2c): session mode leaves `C-c C-k` to a terminal,
    // which a native session has none of.
    ("C-c C-k", "native-session-interrupt"),
    ("e", "native-queued-edit"),
    ("d", "native-queued-drop"),
    // A shell command's output with the next message, which `d` takes out (ADR 0374): no letter, so
    // that nobody who means to write sends a held one.
    ("+", "native-command-output"),
    ("M-<up>", "native-queued-up"),
    ("M-<down>", "native-queued-down"),
    // The prompt suggestion into the composer (part 3f): session mode leaves `C-c C-s` to a
    // terminal.
    ("C-c C-s", "native-session-take-suggestion"),
    // The permission mode's next (part 3b), as Claude Code's terminal has it.
    ("S-TAB", "native-session-cycle-mode"),
    // The to-do strip, opened or folded (step 3, part 3e).
    ("C-c C-t", "native-session-todo"),
    // The thumbnails of its pictures, off and on, as Org's inline images (ADR 0231, step 8).
    ("C-c C-x C-v", "native-session-toggle-images"),
    // To what waits for the person (ADR 0182).
    ("C-c C-j", "native-session-request"),
];

/// The keys of a native session's composer (ADR 0165, step 2), above the global ones in it.
pub const COMPOSER: &[(&str, &str)] = &[
    ("C-c C-c", "native-composer-send"),
    ("C-c C-k", "native-composer-cancel"),
    ("M-p", "native-composer-previous"),
    ("M-n", "native-composer-next"),
    // What the person sent any native session, by completion; the transcript's is
    // `session-resume`.
    ("C-c C-r", "native-composer-past-prompt"),
    ("C-c C-o", "native-composer-transcript"),
    ("C-c C-q", "native-session-queue"),
    ("C-c C-s", "native-session-take-suggestion"),
    // The session's slash commands (step 2d); `/` as an empty composer's first character asks
    // too, from the dispatcher.
    ("C-c /", "native-composer-command"),
    // `@cursor` and the like (ADR 0373); an `@` typed where a name may start asks too, from the
    // dispatcher.
    ("C-c .", "native-composer-reference"),
    // The clipboard's image, as session mode's `C-c C-y` (ADR 0142): its `@PATH` at point.
    ("C-c C-y", "session-yank-image"),
    // The permission mode's next (part 3b), as in the transcript.
    ("S-TAB", "native-session-cycle-mode"),
    ("C-c C-t", "native-session-todo"),
    // The thumbnails of its pictures, off and on, as Org's inline images (ADR 0231, step 8).
    ("C-c C-x C-v", "native-session-toggle-images"),
    ("C-c C-j", "native-session-request"),
    // The answers to a call that waits, always bound, so that none means another thing as a call comes
    // (ADR 0308). `C-c n` begins the notes' keys.
    ("C-c y", "native-request-allow"),
    ("C-c d", "native-request-deny"),
    ("C-c D", "native-request-note"),
];

/// The composer's keys over [`COMPOSER`] with `[sessions] ret_sends` (ADR 0340): `S-RET` is bound,
/// as it would otherwise be read without Shift. `C-j` and `C-o` break a line too, from the global
/// keymap.
pub const COMPOSER_RET_SENDS: &[(&str, &str)] =
    &[("RET", "native-composer-send"), ("S-RET", "newline")];

/// The keys of a native session's request's line (ADR 0182), above the global ones in it.
pub const REQUEST: &[(&str, &str)] = &[
    ("y", "native-request-allow"),
    ("n", "native-request-deny"),
    ("C-c C-k", "native-request-deny"),
    ("N", "native-request-note"),
    ("RET", "native-request-input"),
    ("SPC", "native-request-read-on"),
    ("C-v", "native-request-read-on"),
    ("DEL", "native-request-read-back"),
    ("M-v", "native-request-read-back"),
    ("M-<", "native-request-first"),
    ("M->", "native-request-last"),
    // A plan's alone (ADR 0353): approved with the mode after it, as the TUI offers, or edited.
    // Capitals: `a` and `i` write, here as in the conversation.
    ("Y", "native-plan-approve-accept-edits"),
    ("A", "native-plan-approve-auto"),
    ("e", "native-plan-edit"),
    ("a", "native-session-compose"),
    ("i", "native-session-compose"),
    ("C-c C-o", "native-request-leave"),
    ("C-g", "native-request-leave"),
    // A call's questions open in their float from their line too, as it says (ADR 0310, ADR 0315).
    ("C-c C-j", "native-session-request"),
];

/// The keys of a call's questions' float (ADR 0310), above the global ones in it: `C-n` and `C-p`
/// move the mark, `M-n` and `M-p` jump between questions, `RET` and `SPC` take, a digit picks the
/// option it numbers, `C-c C-c` sends, `C-c C-k` declines, and `q` and `C-g` hide it.
pub const QUESTIONS: &[(&str, &str)] = &[
    ("C-n", "native-request-next-choice"),
    ("<down>", "native-request-next-choice"),
    ("C-p", "native-request-previous-choice"),
    ("<up>", "native-request-previous-choice"),
    ("M-n", "native-request-next-question"),
    ("M-p", "native-request-previous-question"),
    ("RET", "native-request-take"),
    ("SPC", "native-request-take"),
    ("1", "native-request-pick"),
    ("2", "native-request-pick"),
    ("3", "native-request-pick"),
    ("4", "native-request-pick"),
    ("5", "native-request-pick"),
    ("6", "native-request-pick"),
    ("7", "native-request-pick"),
    ("8", "native-request-pick"),
    ("9", "native-request-pick"),
    ("C-c C-c", "native-request-answer"),
    ("C-c C-k", "native-request-decline"),
    ("C-v", "native-request-read-on"),
    ("M-v", "native-request-read-back"),
    ("q", "native-request-leave"),
    ("C-g", "native-request-leave"),
    ("C-c C-o", "native-request-leave"),
];

/// The keys of `*plan: NAME*`, a plan's edit (ADR 0165, part 3d), above the global ones in it:
/// as a draft's, `C-c C-c` approves it and `C-c C-k` gives it up.
pub const PLAN: &[(&str, &str)] = &[
    ("C-c C-c", "native-plan-approve"),
    ("C-c C-a", "native-plan-approve-accept-edits"),
    ("C-c C-A", "native-plan-approve-auto"),
    ("C-c C-k", "native-plan-cancel"),
];

/// Session mode's commands a native session's buffer does not bind: an agent's reads of a
/// terminal are let in and taken back on its screen, which a native session has none of. A
/// native session switches with `C-c a t`, as a session's terminal does (ADR 0203), and its
/// `C-c C-t` is the to-do strip's (part 3e).
pub const NOT_NATIVE: [&str; 2] = ["terminal-allow-agent-read", "terminal-deny-agent-read"];

/// The keys of `*Spaces*`, above the global ones in it.
pub const LIST: &[(&str, &str)] = &[
    ("RET", "sessions-show"),
    ("n", "sessions-next"),
    ("p", "sessions-previous"),
    ("TAB", "sessions-toggle-fold"),
    ("S-TAB", "sessions-cycle-folds"),
    ("<right>", "sessions-open"),
    ("<left>", "sessions-close"),
    ("q", "sessions-select"),
    ("g", "sessions-refresh"),
    ("s", "sessions-regroup"),
    ("P", "sessions-pin"),
    ("A", "sessions-archive"),
    ("F", "sessions-finish"),
    ("D", "sessions-delete"),
    ("M", "sessions-move"),
    ("r", "sessions-resume"),
    ("k", "session-stop"),
    ("R", "session-rename"),
    ("e", "sessions-explain"),
    ("v", "session-report-show"),
    ("o", "sessions-pull-open"),
    ("y", "sessions-pull-copy-link"),
    ("?", "sessions-help"),
    ("c", "claude"),
    ("w", "session-worktree"),
    ("a", "space-add-repo"),
    ("M-n", "sessions-next-heading"),
    ("M-p", "sessions-previous-heading"),
    ("/", "session-switch"),
    ("<", "sessions-narrower"),
    (">", "sessions-wider"),
];

/// The keys of `session-search`'s prompt (ADR 0145), over completion's: `C-c C-s` searches the
/// next scope, `C-RET` reads the selected row's conversation and `M-RET` forks it, in place of
/// completion's `M-RET`, as a search's input is no answer.
pub const CONVERSATION_SEARCH: &[(&str, &str)] = &[
    ("C-c C-s", "session-search-scope"),
    ("C-RET", "session-search-read"),
    ("M-RET", "session-search-fork"),
];

/// The keys of `*conversation: NAME*` (ADR 0145, step 2), a read-only buffer, so letters run
/// commands: the next and previous message, go to its session, fork it, read it again, quit.
pub const CONVERSATION: &[(&str, &str)] = &[
    ("n", "conversation-next-message"),
    ("p", "conversation-previous-message"),
    ("r", "conversation-go"),
    ("f", "conversation-fork"),
    ("g", "conversation-revert"),
    ("q", "quit-window"),
];

/// Session mode's keys alone, for a session's terminal's copy (ADR 0268, step 2), whose
/// commands act on its terminal's session. Empty for a registry without their commands.
pub fn copy_session_keymap(registry: &Registry) -> Keymap {
    Keymap::from_table(registry, SESSION).unwrap_or_default()
}

/// The keymap of the float `claude` opens over the sessions where it starts (ADR 0333): every
/// completing prompt's keys, with `TAB` marking and `C-k` archiving. Empty for a registry
/// without their commands.
pub fn session_pick_keymap(registry: &Registry) -> Keymap {
    let own = crate::commands::agent_sessions::PICK_KEYS;
    let mut table: Vec<(&str, &str)> = [super::minibuffer::MINIBUFFER, super::complete::COMPLETION]
        .concat()
        .into_iter()
        .filter(|(key, _)| !own.iter().any(|(ours, _)| ours == key))
        .collect();
    table.extend_from_slice(own);
    super::one_line_keymap(registry, &table)
}

#[cfg(test)]
mod tests {
    use super::{LIST, NATIVE, REQUEST};
    use crate::commands::agent_sessions::LEGEND;

    /// The keys `?` in `*Spaces*` names, as [`LIST`] spells them: `n/p` is `n` and `p`, `←`
    /// is `<left>`.
    fn legend_keys() -> Vec<String> {
        let (_, keys) = LEGEND.split_once(" · ").expect("the marks, then the keys");
        let mut named = Vec::new();
        for item in keys.split("  ") {
            let key = item.split(' ').next().unwrap_or_default();
            let parts = if key == "/" {
                vec![key]
            } else {
                key.split('/').collect()
            };
            named.extend(parts.into_iter().map(|part| match part {
                "←" => "<left>".to_owned(),
                "→" => "<right>".to_owned(),
                other => other.to_owned(),
            }));
        }
        named
    }

    /// `a` and `i` write on a request's line as in the conversation, and never approve; what approves a
    /// plan with a mode after it is a capital (ADR 0353, "What approves a plan, as amended").
    #[test]
    fn a_requests_line_writes_with_a_and_approves_a_plan_with_capitals() {
        let bound = |table: &[(&str, &'static str)], key: &str| {
            let mut commands = table.iter().filter(|(keys, _)| *keys == key);
            let command = commands.next().map(|(_, command)| *command);
            assert!(commands.next().is_none(), "{key} is bound twice");
            command
        };
        for key in ["a", "i"] {
            assert_eq!(bound(REQUEST, key), Some("native-session-compose"), "{key}");
            assert_eq!(bound(REQUEST, key), bound(NATIVE, key), "{key}");
        }
        for (key, command) in [
            ("y", "native-request-allow"),
            ("Y", "native-plan-approve-accept-edits"),
            ("A", "native-plan-approve-auto"),
        ] {
            assert_eq!(bound(REQUEST, key), Some(command), "{key}");
        }
    }

    #[test]
    fn the_spaces_legend_names_every_key_of_the_pane_and_no_other() {
        let bound: Vec<&str> = LIST.iter().map(|(keys, _)| *keys).collect();
        let named = legend_keys();
        for key in &named {
            assert!(
                bound.contains(&key.as_str()),
                "`?` names {key}, which *Spaces* does not bind"
            );
        }
        for key in bound.iter().filter(|key| **key != "?") {
            assert!(named.iter().any(|n| n == key), "`?` leaves out {key}");
        }
    }
}
