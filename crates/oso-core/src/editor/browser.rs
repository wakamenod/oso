//! What commands ask of the host for the browser (ADR 0206): its updater to look for a new
//! CEF build now, rather than at its next daily check, and, in a dev build, a page to open or
//! close.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host fetches and verifies off the UI thread.

use super::Editor;

/// What a browser command asks of the host, which has CEF.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserRequest {
    /// Open the address in a page over the selected window, closing the one before
    /// (`browser-dev-open`, ADR 0206, B1d). The command checked its scheme.
    DevOpen(String),
    /// Close that page (`browser-dev-close`).
    DevClose,
}

impl Editor {
    /// Asks the host to look for a new CEF build now.
    pub fn request_browser_update_check(&mut self) {
        self.browser_update_check = true;
    }

    /// Whether a command asked to look for a new CEF build since the host last looked.
    pub fn take_browser_update_check(&mut self) -> bool {
        std::mem::take(&mut self.browser_update_check)
    }

    /// Asks the host for `request`.
    pub fn request_browser(&mut self, request: BrowserRequest) {
        self.browser_requests.push(request);
    }

    /// What browser commands asked since the host last looked, in order.
    pub fn take_browser_requests(&mut self) -> Vec<BrowserRequest> {
        std::mem::take(&mut self.browser_requests)
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::{BrowserRequest, Editor};

    #[test]
    fn a_check_asked_for_is_taken_once() {
        let mut editor = Editor::default();
        assert!(!editor.take_browser_update_check());
        editor.request_browser_update_check();
        editor.request_browser_update_check();
        assert!(editor.take_browser_update_check());
        assert!(!editor.take_browser_update_check());
    }

    #[test]
    fn requests_are_taken_once_in_order() {
        let mut editor = Editor::default();
        editor.request_browser(BrowserRequest::DevOpen("about:blank".into()));
        editor.request_browser(BrowserRequest::DevClose);
        assert_eq!(
            editor.take_browser_requests(),
            [
                BrowserRequest::DevOpen("about:blank".into()),
                BrowserRequest::DevClose
            ]
        );
        assert!(editor.take_browser_requests().is_empty());
    }
}
