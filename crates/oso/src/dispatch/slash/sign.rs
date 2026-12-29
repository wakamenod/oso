//! The `!` that a person types first in a native session's composer (ADR 0374): marked as typed, so
//! that one press runs the command it begins.
//!
//! Must not depend on: `app` or winit. What runs a command asks for the mark, never for the text.
//!
//! - Only the person's own key marks it: not an agent's text, a paste, what the host puts in, nor a
//!   keyboard macro, whose keys nobody presses as it plays.
//! - The mark goes with the character: a text put in the draft's place, an undo and a restart leave
//!   none ([`Editor::mark_chosen`]).

use oso_core::buffer::Mode;
use oso_core::command::CommandId;
use oso_core::editor::Editor;

use crate::dispatch::Dispatcher;
use crate::sessions::send::shell::SIGN;

/// How the keys come.
#[derive(Debug, Default)]
pub(in crate::dispatch) struct Presses {
    /// The key being handled is the repeat of one held down.
    pub(in crate::dispatch) repeats: bool,
    /// The last command ran by such a key or by a macro's play.
    none: bool,
}

impl Dispatcher {
    /// Whether the person pressed the key of the command that ran last: a held key's repeat and a
    /// macro's play are no press, so neither is the second one that runs a command (ADR 0374).
    pub(crate) fn pressed(&self) -> bool {
        !self.presses.none
    }

    /// After command `id` ran: notes whether it was pressed, and marks the `!` that the person typed
    /// just now as the composer's first character.
    pub(super) fn note_sign(&mut self, editor: &mut Editor, id: CommandId) {
        self.presses.none = self.presses.repeats || editor.macro_replaying();
        if !self.persons_typing(editor, id) || editor.macro_replaying() || editor.prompt().is_some()
        {
            return;
        }
        let (window, buffer) = editor.current();
        // Point right after it: typed now, and not one that was there before.
        let typed = window.selections.len() == 1
            && window.selections.primary().cursor == SIGN.end
            && buffer.mode() == Mode::Composer
            && buffer
                .text()
                .chunks()
                .next()
                .is_some_and(|text| text.starts_with('!'));
        if typed {
            let id = window.buffer();
            editor.mark_chosen(id, SIGN);
        }
    }
}

#[cfg(test)]
mod tests;
