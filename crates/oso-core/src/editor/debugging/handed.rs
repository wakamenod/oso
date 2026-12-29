//! What the person may hand of a program that stands under the debugger to a session (ADR 0371, ADR 0373):
//! its calls and its variables, as the host last put them together from what `*debug: NAME*` shows.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes.
//!
//! - It is kept in memory alone, and goes nowhere by itself: only a name that the person wrote sends it.
//! - Each change gives it another number, so that a send knows whether what it was told of still stands.

use std::path::{Path, PathBuf};

use super::super::runs::in_root;
use super::super::{Editor, SendExcerpt};
use crate::buffer::Buffer;

/// Calls or variables, as text for a session.
#[derive(Clone, PartialEq, Eq)]
pub struct Handed {
    /// How many, and the outer variables' names: what the person is told before it goes. No value.
    pub said: String,
    /// All that goes, a row each.
    pub text: String,
}

/// Where a program stands, and what may go of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandedStop {
    /// The line of the call looked at, without its text, if the debugger names its file.
    pub place: Option<SendExcerpt>,
    /// The calls, or why none can go.
    pub stack: Result<Handed, &'static str>,
    /// The variables that show, or why none can go.
    pub variables: Result<Handed, &'static str>,
}

impl std::fmt::Debug for Handed {
    /// Without what it says, which belongs in no log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Handed").finish_non_exhaustive()
    }
}

/// What a debugger told of where a program stands, as a send gives it.
#[derive(Clone, PartialEq, Eq)]
pub struct SendStopped {
    /// What it is, in a word: `stack` or `variables`.
    pub what: &'static str,
    /// The line of the call looked at, without its text, if its file is known.
    pub place: Option<SendExcerpt>,
    /// A row each; `None` sends the place only.
    pub text: Option<String>,
}

impl std::fmt::Debug for SendStopped {
    /// Without the text, which belongs in no log.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SendStopped")
            .field("what", &self.what)
            .field("place", &self.place)
            .finish_non_exhaustive()
    }
}

/// What may go of the program of each root, or why nothing, with the number of its last change.
#[derive(Debug, Default)]
pub(super) struct Hands {
    changes: u64,
    of: Vec<(PathBuf, u64, Result<HandedStop, &'static str>)>,
}

impl Editor {
    /// Says what may go of the program debugged in `root`, or why nothing; `None` once none is debugged.
    pub fn hand_debugged(&mut self, root: &Path, stop: Option<Result<HandedStop, &'static str>>) {
        let hands = &mut self.tools.debugging.hands;
        let at = hands.of.iter().position(|(of, ..)| of == root);
        if let (Some(at), Some(stop)) = (at, &stop)
            && hands.of[at].2 == *stop
        {
            return;
        }
        if let Some(at) = at {
            drop(hands.of.swap_remove(at));
        }
        if let Some(stop) = stop {
            hands.changes += 1;
            hands.of.push((root.to_owned(), hands.changes, stop));
        }
    }

    /// What may go of the program debugged in the project of `buffer`, with the number of its last change.
    pub(in crate::editor) fn debugged_beside(
        &self,
        buffer: &Buffer,
    ) -> Option<(u64, &Result<HandedStop, &'static str>)> {
        (self.tools.debugging.hands.of.iter())
            .filter(|(root, ..)| in_root(buffer, root))
            .max_by_key(|(root, ..)| root.as_os_str().len())
            .map(|(_, change, stop)| (*change, stop))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_has_another_number_and_only_the_file_s_project_is_meant() {
        let mut editor = Editor::default();
        let (root, other) = (Path::new("/work/shop"), Path::new("/work/shopping"));
        let file = Buffer::visiting("/work/shop/a.c".into());
        assert!(editor.debugged_beside(&file).is_none());
        editor.hand_debugged(other, Some(Err("runs")));
        assert!(editor.debugged_beside(&file).is_none());

        editor.hand_debugged(root, Some(Err("runs")));
        let (first, _) = editor.debugged_beside(&file).unwrap();
        editor.hand_debugged(root, Some(Err("runs")));
        assert_eq!(editor.debugged_beside(&file).unwrap().0, first);
        editor.hand_debugged(root, Some(Err("starts")));
        let (second, stop) = editor.debugged_beside(&file).unwrap();
        assert!(second != first && *stop == Err("starts"));
        editor.hand_debugged(root, None);
        assert!(editor.debugged_beside(&file).is_none());
    }

    #[test]
    fn no_value_is_in_what_a_log_could_print() {
        let handed = Handed {
            said: "1 value (token)".into(),
            text: "token = \"seen\"".into(),
        };
        let shown = format!("{handed:?}");
        assert!(
            !shown.contains("seen") && !shown.contains("token"),
            "{shown}"
        );
    }
}
