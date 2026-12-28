//! What keys, text and `M-x` do in a float of text to read, as a test's results (ADR 0193, "A float
//! of text to read"): the commands that move in it and read it run there, a move to another window
//! closes it first, and anything else does nothing and the echo area says what closes it.
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.
//!
//! It goes by the command, not the key, so that a key of the user's does what its command does. A
//! command the host or the dev socket runs is no key of the person's, and runs as it does anywhere.

use oso_core::command::{CommandId, Effects};
use oso_core::editor::Editor;
use oso_core::key::KeyPress;

use super::Dispatcher;
use super::shown::{masked, reads_passphrase};
use crate::commands::buffer_float::{READS, WINDOW_MOVES};

impl Dispatcher {
    /// Whether command `id` runs from the float of text to read that shows: it reads or moves
    /// there, selects another window, or is one of its buffer's mode's own keys'.
    pub(super) fn runs_from_reading(&self, editor: &Editor, id: CommandId) -> bool {
        let Some(command) = self.registry.get(id) else {
            return false;
        };
        if READS.contains(&command.name) || WINDOW_MOVES.contains(&command.name) {
            return true;
        }
        let mut own = false;
        if let Some(keys) = self.keymaps.major(editor, editor.current().1) {
            keys.bindings(|_, bound| own |= bound == id);
        }
        own
    }

    /// Before command `id` runs for a key or for `M-x`, asked for as `what` says: `None` for it to
    /// go on, the float closed first for a move to another window; or what the host does for one
    /// that does nothing in the float.
    pub(super) fn reading_takes(
        &mut self,
        editor: &mut Editor,
        id: CommandId,
        what: &str,
    ) -> Option<Effects> {
        if !editor.buffer_float_reads() {
            return None;
        }
        if !self.runs_from_reading(editor, id) {
            return Some(self.reading_refuses(editor, what));
        }
        let name = self.registry.get(id).map(|command| command.name);
        if name.is_some_and(|name| WINDOW_MOVES.contains(&name)) {
            editor.close_buffer_float();
        }
        None
    }

    /// Says that `what`, keys or text or a command, does nothing in the float, and what closes it.
    pub(super) fn reading_refuses(&mut self, editor: &mut Editor, what: &str) -> Effects {
        self.note_undefined_and_forget(editor);
        // `q` is typed into a search under way, so its keys alone are said.
        let hint = match editor.isearch().is_some() || editor.jump().is_some() {
            true => format!("{what} does nothing in this float"),
            false => format!("{what} does nothing here: q closes the float"),
        };
        editor.echo(hint);
        Effects {
            redraw: true,
            ..Effects::default()
        }
    }

    /// The sequence that `key` goes on, as the echo area names it, while a float of text to read
    /// shows; else empty.
    pub(super) fn reading_keys(&self, editor: &Editor, key: KeyPress) -> String {
        if !editor.buffer_float_reads() {
            return String::new();
        }
        let keys = [self.resolver.pending(), &[key]].concat();
        masked(&keys, reads_passphrase(editor))
    }
}
