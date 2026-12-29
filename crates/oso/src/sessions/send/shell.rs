//! A shell command written in a native session's composer (ADR 0374): whether a draft is one, and
//! what of it a person cannot see.
//!
//! Must not depend on: the app, the editor or I/O; pure functions over the text. Whether the `!`
//! was typed, and so may run at the first press, is the editor's mark to say, never the text's.

use std::ops::Range;

use oso_core::display_map::cell::is_invisible;

/// Where the `!` that makes a draft a command stands: its first character, and nowhere else.
pub const SIGN: Range<usize> = 0..1;

/// The command that `draft` is, without its `!` and the blanks around it: nothing after a space, as
/// that sends the `!` as text, nor for the full-width `！`.
pub fn command(draft: &str) -> Option<&str> {
    draft.strip_prefix('!').map(str::trim)
}

/// Whether `command` holds a character that a person cannot see, or that moves what is seen: a
/// control other than a line's end and a tab, or an invisible or bidirectional one.
pub fn hides(command: &str) -> bool {
    (command.chars()).any(|c| (c.is_control() && !matches!(c, '\n' | '\t')) || is_invisible(c))
}

/// `command` on one line, each character that a person could not see spelled out, for a press that
/// says what would run.
pub fn spelled(command: &str) -> String {
    let mut said = String::with_capacity(command.len());
    for c in command.chars() {
        match c {
            '\n' => said.push('↵'),
            '\t' => said.push(' '),
            c if c.is_control() || is_invisible(c) => said.extend(c.escape_unicode()),
            c => said.push(c),
        }
    }
    said
}

/// A press of the send key on a command, and what the person had seen of it.
#[derive(Clone, Copy, Debug)]
pub struct Press {
    /// The person's own key put the `!` there.
    pub typed: bool,
    /// The composer shows the whole command.
    pub whole: bool,
    /// It [`hides`] something.
    pub hides: bool,
    /// An earlier press said what would run, and the draft is as it was then.
    pub told: bool,
    /// The person pressed the key: no held key's repeat, nor a macro's.
    pub pressed: bool,
    /// The send waited for a dictation's fix, which changed what it was pressed on.
    pub waited: bool,
}

impl Press {
    /// Whether it runs the command. Else what would run is said, and a next press may.
    pub fn runs(self) -> bool {
        let seen = self.typed && self.whole && !self.hides;
        !self.waited && (seen || self.told && self.pressed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_press_runs_what_was_typed_and_is_seen_and_a_told_one_needs_a_press() {
        let typed = Press {
            typed: true,
            whole: true,
            hides: false,
            told: false,
            pressed: true,
            waited: false,
        };
        assert!(typed.runs());
        for told_first in [
            Press {
                typed: false,
                ..typed
            },
            Press {
                whole: false,
                ..typed
            },
            Press {
                hides: true,
                ..typed
            },
        ] {
            assert!(!told_first.runs(), "{told_first:?}");
            let again = Press {
                told: true,
                ..told_first
            };
            assert!(again.runs(), "{again:?}");
            // A held key and a macro give no second press.
            let held = Press {
                pressed: false,
                ..again
            };
            assert!(!held.runs(), "{held:?}");
        }
        assert!(
            !Press {
                waited: true,
                ..typed
            }
            .runs()
        );
        assert!(
            !Press {
                waited: true,
                told: true,
                ..typed
            }
            .runs()
        );
    }

    #[test]
    fn only_a_sign_that_is_the_first_character_makes_a_command() {
        assert_eq!(command("! cargo test"), Some("cargo test"));
        assert_eq!(command("!ls\n"), Some("ls"));
        assert_eq!(command("!"), Some(""));
        for text in [" ! ls", "\n!ls", "！ls", "why !ls", "", "\u{feff}!ls"] {
            assert_eq!(command(text), None, "{text:?}");
        }
        assert_eq!(&"! ls"[SIGN], "!");
    }

    #[test]
    fn what_would_run_is_said_whole_with_nothing_hidden() {
        assert_eq!(spelled("a\n\tb \u{202e}c\u{7}"), r"a↵ b \u{202e}c\u{7}");
        let long = "x".repeat(5000);
        assert_eq!(spelled(&long), long);
    }

    #[test]
    fn a_command_says_that_it_holds_what_is_not_seen() {
        for seen in [
            "ls -l\t| wc",
            "for f in *; do\n  echo $f\ndone",
            "echo 日本語",
        ] {
            assert!(!hides(seen), "{seen:?}");
        }
        for hidden in [
            "ls\r",
            "ls \u{1b}[2K",
            "ls\u{200b}",
            "ls \u{202e}x",
            "ls\u{7}",
        ] {
            assert!(hides(hidden), "{hidden:?}");
        }
    }
}
