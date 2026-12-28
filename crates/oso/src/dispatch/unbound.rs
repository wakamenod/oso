//! What the dispatcher does with keys that what took the keys does not bind: isearch and
//! query-replace end, and a buffer float closes (ADR 0082, ADR 0113, ADR 0193), and the keys then
//! do what they would have with none of them open. A call's questions' float stays, and the echo
//! area says how it hides (ADR 0310, ADR 0315). With none of them open, it says that they are
//! undefined.
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.

use oso_core::command::Effects;
use oso_core::editor::Editor;
use oso_core::key::KeyPress;

use super::Dispatcher;
use super::device::over_a_device;
use super::keymaps::float_keeps_unbound;
use super::shown::{masked, reads_passphrase};

/// What the echo area says of what a call's questions' float does not take.
pub(super) fn questions_hint(what: &str) -> String {
    format!("{what} is not the questions': q hides them, C-c C-c sends")
}

impl Dispatcher {
    /// Keys a buffer float's keymaps do not bind: it closes, and they go to the window beneath.
    /// A call's questions' float stays, and the echo area says so.
    pub(super) fn float_unbound(&mut self, editor: &mut Editor, keys: Vec<KeyPress>) -> Effects {
        if float_keeps_unbound(editor) {
            editor.echo(questions_hint(&masked(&keys, false)));
            return Effects {
                redraw: true,
                ..Effects::default()
            };
        }
        editor.close_buffer_float();
        self.resolve_again(editor, keys)
    }

    /// Keys that nothing binds: the echo area says so, or a question what answers it.
    pub(super) fn undefined(&mut self, editor: &mut Editor, keys: &[KeyPress]) -> Effects {
        // A key that types a character may be text meant for the buffer,
        // which stays out of the log (ADR 0028).
        log::debug!("{} is undefined", masked(keys, true));
        if editor
            .prompt()
            .is_some_and(|prompt| prompt.kind().is_question())
        {
            editor.prompt_says(crate::commands::answer_hint(editor));
        } else {
            // Over a device it may be a password's, typed before the device had the keys.
            let hide = reads_passphrase(editor) || over_a_device(editor);
            editor.echo(format!("{} is undefined", masked(keys, hide)));
        }
        self.note_undefined_and_forget(editor);
        Effects::default()
    }

    /// Resolves `keys` again, once what took them has ended, as they would have been with it
    /// never open, and draws.
    pub(super) fn resolve_again(&mut self, editor: &mut Editor, keys: Vec<KeyPress>) -> Effects {
        let mut ran = Effects {
            redraw: true,
            ..Effects::default()
        };
        for key in keys {
            ran = ran.union(self.resolve_key(editor, key));
        }
        ran
    }
}
