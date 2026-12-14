//! What the dispatcher does with keys that what took the keys does not bind: isearch and
//! query-replace end, and a buffer float closes (ADR 0082, ADR 0113, ADR 0193), and the keys then
//! do what they would have with none of them open. A call's questions' float stays, and the echo
//! area says how it hides (ADR 0310, ADR 0315).
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.

use oso_core::command::Effects;
use oso_core::editor::Editor;
use oso_core::key::KeyPress;

use super::Dispatcher;
use super::keymaps::float_keeps_unbound;
use super::shown::masked;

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
