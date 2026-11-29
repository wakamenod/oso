//! What the dispatcher does with keys that what took the keys does not bind: isearch and
//! query-replace end, and a buffer float closes (ADR 0082, ADR 0113, ADR 0193), and the keys then
//! do what they would have with none of them open.
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.

use oso_core::command::Effects;
use oso_core::editor::Editor;
use oso_core::key::KeyPress;

use super::Dispatcher;

impl Dispatcher {
    /// Keys a buffer float's keymaps do not bind: it closes, and they go to the window beneath.
    pub(super) fn float_unbound(&mut self, editor: &mut Editor, keys: Vec<KeyPress>) -> Effects {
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
