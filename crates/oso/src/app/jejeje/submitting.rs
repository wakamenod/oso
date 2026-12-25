//! `jejeje-submit` on the UI thread (ADR 0227): the buffer's text taken when the command runs,
//! the task's page read on the thread, and both handed to the browser, which fills the page's
//! form (`browser::submit`). A build with no browser says it cannot.
//!
//! Must not depend on: processes or the file system; the thread reads `.je-meta.json`.
//!
//! - Not a buffer that may hold secrets (ADR 0044), nor a terminal's, nor one with no file,
//!   whose language nothing suggests; and not more than [`MAX_CODE`] bytes, AtCoder's bound.
//! - The text is the buffer's when the command ran, saved or not, as jejeje.el takes it.

use oso_core::buffer::BufferId;

use super::super::App;
use super::Submitting;
use super::submit::MAX_CODE;

impl App {
    /// Takes `buffer`'s text for a submit, if it may go to a page, and gives the submit's
    /// number; else the echo area says why not.
    pub(super) fn take_for_submit(&mut self, buffer: BufferId) -> Option<u64> {
        if !cfg!(all(
            feature = "browser",
            target_os = "macos",
            target_arch = "aarch64"
        )) {
            self.editor
                .message("Submitting needs oso's browser, which this build does not have");
            return None;
        }
        let shown = self.editor.buffer(buffer)?;
        if let Some(why) = shown.why_withheld() {
            self.editor
                .message(why.says("A buffer that may hold secrets is not put in a page"));
            return None;
        }
        if shown.is_terminal() {
            self.editor.message("Not submitted from a terminal");
            return None;
        }
        let Some(path) = shown.path() else {
            self.editor
                .message("Submit from a buffer visiting the solution's file");
            return None;
        };
        let extension =
            (path.extension()).map(|extension| extension.to_string_lossy().into_owned());
        let bytes = shown.text().len();
        if bytes > MAX_CODE {
            self.editor.message(format!(
                "The code is {} KiB; AtCoder takes at most {} KiB",
                bytes.div_ceil(1024),
                MAX_CODE / 1024
            ));
            return None;
        }
        if bytes == 0 {
            self.editor
                .message("The buffer is empty: nothing to submit");
            return None;
        }
        let code = shown.text().to_string();
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.end_submission_for_another();
        self.jejeje.submits += 1;
        let number = self.jejeje.submits;
        self.jejeje.submitting = Some(Submitting {
            number,
            code,
            extension,
        });
        Some(number)
    }

    /// The thread found the task's submit page: the browser opens it and fills it.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn submit_to(&mut self, wanted: Submitting, page: super::submit::SubmitPage) {
        self.start_submission(wanted, page);
    }

    /// A build with no browser never asks the thread for a page.
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
    pub(super) fn submit_to(&mut self, _: Submitting, _: super::submit::SubmitPage) {}

    /// The language prompt's answer, for the submit page under way.
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn submit_language_picked(&mut self, language: &str) {
        self.fill_with_language(language);
    }

    /// A build with no browser opens no language prompt.
    #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
    pub(super) fn submit_language_picked(&mut self, _: &str) {
        self.editor.message("No submit page waits for a language");
    }
}
