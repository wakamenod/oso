//! The names of the commands and menus the host hides until their feature is set up
//! (ADR 0191): `M-x`, `where-is`, `describe-key`, `open-menu` and the agent channel leave them
//! out, and their default keys are unbound. The host sets them from what it found; the editor
//! only keeps them.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher reads the names.

use std::sync::Arc;

use super::Editor;

impl Editor {
    /// Hides the commands and menus named in `names`, in place of those hidden before, until
    /// the host sets them again (ADR 0191). An empty list hides nothing.
    pub fn set_hidden_commands(&mut self, names: Arc<[&'static str]>) {
        self.hidden_commands = names;
    }

    /// The names of the commands and menus hidden now: none until the host sets some. The
    /// list a later [`Editor::set_hidden_commands`] gives is another `Arc`, so a reader that
    /// keeps one can tell with [`Arc::ptr_eq`] whether it changed.
    pub fn hidden_commands(&self) -> &Arc<[&'static str]> {
        &self.hidden_commands
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::editor::Editor;

    #[test]
    fn nothing_is_hidden_until_the_host_says() {
        let mut editor = Editor::default();
        assert!(editor.hidden_commands().is_empty());
        let names: Arc<[&'static str]> = Arc::from(["stand-in-capture", "stand-in-menu"]);
        editor.set_hidden_commands(Arc::clone(&names));
        assert!(Arc::ptr_eq(editor.hidden_commands(), &names));
        assert_eq!(
            editor.hidden_commands()[..],
            ["stand-in-capture", "stand-in-menu"]
        );
        editor.set_hidden_commands(Arc::from([]));
        assert!(editor.hidden_commands().is_empty());
    }
}
