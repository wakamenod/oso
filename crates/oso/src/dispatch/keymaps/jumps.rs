//! The keys back and forward through the jumps that the selected window keeps, in any buffer (ADR 0088, ADR 0138).
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.
//!
//! - They are a table of their own, right over the global one and below the user's, and hold only the way that the window
//!   keeps a place in: with none, `M-,` is what the global table says.
//! - A terminal's program gets the keys that oso binds to nothing, so none of these is there.

use oso_core::command::Registry;
use oso_core::editor::Editor;
use oso_core::keymap::Keymap;

use crate::bindings;

/// The key back, the one forward, and both.
pub(super) struct JumpKeys([Keymap; 3]);

impl JumpKeys {
    pub(super) fn new(registry: &Registry) -> Self {
        Self(bindings::jump_history_keymaps(registry))
    }

    pub(super) fn all(&self) -> &[Keymap; 3] {
        &self.0
    }

    /// Those in force for the selected window of `editor`.
    pub(super) fn of(&self, editor: &Editor) -> Option<&Keymap> {
        if editor.current().1.is_terminal() || editor.prompt().is_some() {
            return None;
        }
        let [back, forward, both] = &self.0;
        match (editor.xref_keeps(false), editor.xref_keeps(true)) {
            (true, true) => Some(both),
            (true, false) => Some(back),
            (false, true) => Some(forward),
            (false, false) => None,
        }
    }
}
