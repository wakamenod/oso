//! What commands ask of the host for the browser (ADR 0206): its updater to look for a new
//! CEF build now, rather than at its next daily check; in a dev build, a page to open or close;
//! and, for installing a build (step B7b), the question, its answer, and a rollback.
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
    /// Look for a new CEF build now (`browser-update-check`, step B7).
    UpdateCheck,
    /// Ask the person now whether to install the build that waits (`browser-update-install`,
    /// step B7b), or ask again after an answer that was neither `yes` nor `no`.
    InstallQuestion,
    /// The person answered the host's question: `true` for `yes`.
    InstallAnswer(bool),
    /// The person agreed to roll back from the build oso installed last (`browser-rollback`).
    RollBack,
}

impl Editor {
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
    fn requests_are_taken_once_in_order() {
        let mut editor = Editor::default();
        editor.request_browser(BrowserRequest::DevOpen("about:blank".into()));
        editor.request_browser(BrowserRequest::DevClose);
        editor.request_browser(BrowserRequest::InstallAnswer(true));
        assert_eq!(
            editor.take_browser_requests(),
            [
                BrowserRequest::DevOpen("about:blank".into()),
                BrowserRequest::DevClose,
                BrowserRequest::InstallAnswer(true)
            ]
        );
        assert!(editor.take_browser_requests().is_empty());
    }
}
