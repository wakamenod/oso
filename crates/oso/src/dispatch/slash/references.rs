//! The names in a native session's composer as the person types (ADR 0373): an `@` typed where a
//! name may start opens the list of them, and typing on past a name, or to what no name matches,
//! closes it with all that was typed in the draft.
//!
//! Must not depend on: `app` or winit. `send::names` says where a name starts and ends.
//!
//! - It opens within the handling of the key, so that the next key always finds it: a macro's too,
//!   as a menu's do. Not for an agent's `@`, nor for a paste's, which is no typing.
//! - In the list a space parts two words to match, as in any that completes, while a row matches.

use oso_core::buffer::Mode;
use oso_core::command::{CommandId, Effects};
use oso_core::editor::Editor;
use oso_core::sum_tree::Bias;

use crate::commands::agent_sessions::open_list;
use crate::dispatch::Dispatcher;
use crate::sessions::send::{ended, may_start};
use crate::sessions::stream::MAX_MESSAGE;

/// What a list does once the person typed in it.
#[derive(Debug, PartialEq, Eq)]
enum Ends {
    /// The name is whole, and something ends it.
    Name(&'static str),
    /// No name matches, and what was typed last goes on no path.
    Left,
}

impl Dispatcher {
    /// After command `id` ran: opens the list, or closes it, as the module says. A redraw is asked
    /// where it did.
    pub(super) fn complete_reference(&mut self, editor: &mut Editor, id: CommandId) -> Effects {
        if !self.persons_typing(editor, id) {
            return Effects::default();
        }
        let done = match editor.typed_reference() {
            Some((typed, matches)) => match ends(&typed, matches) {
                Some(Ends::Name(name)) => {
                    editor.end_reference(name);
                    true
                }
                Some(Ends::Left) => {
                    editor.leave_references();
                    true
                }
                None => false,
            },
            // A list that does not open leaves the `@` typed, which is all that was asked.
            None => may_open(editor) && open_list(editor, true).is_ok(),
        };
        Effects {
            redraw: done,
            ..Effects::default()
        }
    }
}

/// Whether the character before point in the selected composer is an `@` that may start a name.
fn may_open(editor: &Editor) -> bool {
    let (window, buffer) = editor.current();
    let cursor = window.selections.primary().cursor;
    let composes = editor.prompt().is_none()
        && window.selections.len() == 1
        && buffer.mode() == Mode::Composer
        && !buffer.is_secret()
        && cursor <= MAX_MESSAGE;
    if !composes {
        return false;
    }
    let text = buffer.text();
    let start = text.clip_offset(cursor.saturating_sub(1), Bias::Left);
    ["@", "＠"].contains(&text.slice(start..cursor).to_string().as_str())
        && may_start(&text.slice(0..start).to_string())
}

/// What the list does now that `typed` is in it, which a row `matches`.
fn ends(typed: &str, matches: bool) -> Option<Ends> {
    if let Some(reference) = ended(typed) {
        return Some(Ends::Name(reference.name()));
    }
    let last = typed.chars().next_back()?;
    (!matches && !on_a_path(last)).then_some(Ends::Left)
}

/// Whether `c` may go on a path typed after an `@`.
fn on_a_path(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_-./\\:~+@#%=".contains(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_on_past_a_name_ends_it_and_a_word_no_name_matches_leaves_the_list() {
        for (typed, name) in [
            ("cursor ", "cursor"),
            ("regionを", "region"),
            ("cursor, ", "cursor"),
        ] {
            for matches in [true, false] {
                assert_eq!(ends(typed, matches), Some(Ends::Name(name)), "{typed}");
            }
        }
        for typed in ["", "cur", "cursor", "cursors", "src/a.rs", "region.r"] {
            assert_eq!(ends(typed, true), None, "{typed}");
            assert_eq!(ends(typed, false), None, "{typed}");
        }
        for typed in ["param ", "を", "a,", "src/a "] {
            assert_eq!(ends(typed, false), Some(Ends::Left), "{typed}");
            assert_eq!(ends(typed, true), None, "{typed}");
        }
    }
}
