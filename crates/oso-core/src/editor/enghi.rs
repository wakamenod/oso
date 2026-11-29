//! What commands ask of the host for enghi, the client of the person's local wiki and GTD
//! server (ADR 0191).
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or processes; the host
//! calls enghi and opens its pages off the UI thread.

use super::Editor;

/// What a command asks of the host for enghi. None names a buffer: enghi reads nothing from
/// one.
#[derive(Clone, PartialEq, Eq)]
pub enum EnghiRequest {
    /// Say in the echo area whether enghi runs at `[enghi] url`, and its version.
    Status,
    /// Open enghi's GTD top in the browser.
    BrowseGtd,
    /// Capture `text`, a line the person typed, to the Inbox, then have `claude -p` tidy it
    /// if `tidy`: not when a buffer that may hold secrets was shown as it was typed (ADR 0191,
    /// step 4, E2).
    Capture { text: String, tidy: bool },
}

impl std::fmt::Debug for EnghiRequest {
    /// Never the captured text, which is the person's.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Status => f.write_str("Status"),
            Self::BrowseGtd => f.write_str("BrowseGtd"),
            Self::Capture { tidy, .. } => f
                .debug_struct("Capture")
                .field("tidy", tidy)
                .finish_non_exhaustive(),
        }
    }
}

impl Editor {
    /// Asks the host for `request`.
    pub fn request_enghi(&mut self, request: EnghiRequest) {
        self.enghi_requests.push(request);
    }

    /// What commands asked of the host for enghi, oldest first.
    pub fn take_enghi_requests(&mut self) -> Vec<EnghiRequest> {
        std::mem::take(&mut self.enghi_requests)
    }
}

#[cfg(test)]
mod tests {
    use super::EnghiRequest;
    use crate::editor::Editor;

    #[test]
    fn requests_are_taken_oldest_first_once() {
        let mut editor = Editor::default();
        assert!(editor.take_enghi_requests().is_empty());
        editor.request_enghi(EnghiRequest::BrowseGtd);
        editor.request_enghi(EnghiRequest::Status);
        assert_eq!(
            editor.take_enghi_requests(),
            [EnghiRequest::BrowseGtd, EnghiRequest::Status]
        );
        assert!(editor.take_enghi_requests().is_empty());
    }

    #[test]
    fn a_capture_never_prints_its_text() {
        let capture = EnghiRequest::Capture {
            text: "call the bank".into(),
            tidy: true,
        };
        assert!(!format!("{capture:?}").contains("bank"));
    }
}
