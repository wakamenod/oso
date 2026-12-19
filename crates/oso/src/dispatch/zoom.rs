//! The keys that zoom the frame's text, which run whatever is open (ADR 0324): the size is how
//! well the person reads what is in front of them, so it changes with a prompt, a question, a
//! search, a menu or a float there, and closes none of them.
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.

use oso_core::command::{Args, Effects, Invocation};
use oso_core::editor::Editor;
use oso_core::key::KeyPress;

use super::Dispatcher;

impl Dispatcher {
    /// Runs the zoom `key` alone is bound to, before a menu, a search or a question sees it.
    /// `None` for any other key, after a prefix key, and after a prefix argument, which `M--`
    /// and `M-0` go on.
    pub(super) fn zoom_takes(&mut self, editor: &mut Editor, key: KeyPress) -> Option<Effects> {
        if self.prefix.is_some() || !self.resolver.pending().is_empty() || self.menu_binds(key) {
            return None;
        }
        let id = self.keymaps.zoom(editor, key)?;
        let (effects, _) = self.run_or_read(editor, id, Args::NONE, Invocation::default());
        Some(effects)
    }
}
