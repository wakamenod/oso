//! What commands ask of the host for the browser's updater (ADR 0206): to look for a new CEF
//! build now, rather than at its next daily check.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host fetches and verifies off the UI thread.

use super::Editor;

impl Editor {
    /// Asks the host to look for a new CEF build now.
    pub fn request_browser_update_check(&mut self) {
        self.browser_update_check = true;
    }

    /// Whether a command asked to look for a new CEF build since the host last looked.
    pub fn take_browser_update_check(&mut self) -> bool {
        std::mem::take(&mut self.browser_update_check)
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::Editor;

    #[test]
    fn a_check_asked_for_is_taken_once() {
        let mut editor = Editor::default();
        assert!(!editor.take_browser_update_check());
        editor.request_browser_update_check();
        editor.request_browser_update_check();
        assert!(editor.take_browser_update_check());
        assert!(!editor.take_browser_update_check());
    }
}
