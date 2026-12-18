//! pdf-view-mode's `C-c C-o` (ADR 0249): the PDF's file opened in the system's viewer, where oso
//! does not show PDFs, on Linux and Windows. On macOS, where oso shows them, it opens nothing
//! and says so.
//!
//! Must not depend on: anything that blocks the UI thread. The path is made canonical and
//! checked, and the opener started and waited for, on a thread of its own, oso-pdf-viewer,
//! which hands back what the echo area says.
//!
//! - What the echo area says names the file, not its directory, and stays out of the log, as
//!   the opener's spawn line does.
//! - `xdg-open` is found on a `PATH` without the PDF's project root (ADR 0319, Q8).
//! - This is the one caller of `open_file_in_viewer`, which the openers guard checks.

use oso_core::buffer::BufferId;

use super::super::App;
#[cfg(not(target_os = "macos"))]
use super::super::UserEvent;

/// What `C-c C-o` says on macOS, where the PDF shows in oso.
#[cfg(target_os = "macos")]
const SHOWN_HERE: &str = "The PDF is shown here; C-c C-o opens it elsewhere only off macOS";

impl App {
    /// Opens the file of `buffer`, a PDF, in the system's viewer, on a thread of its own.
    #[cfg(not(target_os = "macos"))]
    pub(super) fn open_pdf_externally(&mut self, buffer: BufferId) {
        let Some(path) = self.editor.buffer(buffer).and_then(|buffer| buffer.path()) else {
            self.editor.message("The PDF is not associated with a file");
            return;
        };
        let path = path.to_path_buf();
        let project = super::super::opener::project_root(&self.editor, buffer);
        let name = path.file_name().map_or_else(
            || "the PDF".into(),
            |name| name.to_string_lossy().into_owned(),
        );
        let waker = self.waker.clone();
        let shown = name.clone();
        let spawned = std::thread::Builder::new()
            .name("oso-pdf-viewer".into())
            .spawn(move || {
                let child = oso_platform::process::open_file_in_viewer(&path, project.as_deref());
                let said = super::super::opener::opened(child, &shown);
                let _ = waker.send(UserEvent::PdfOpened(said));
            });
        if spawned.is_err() {
            self.editor
                .message_unlogged(format!("Cannot open {name} now"));
        }
    }

    /// Opens nothing: oso shows the PDF here.
    #[cfg(target_os = "macos")]
    pub(super) fn open_pdf_externally(&mut self, _buffer: BufferId) {
        self.editor.message(SHOWN_HERE);
    }

    /// Says what opening a PDF in the system's viewer came to.
    pub(in crate::app) fn pdf_opened(&mut self, said: String) {
        self.editor.message_unlogged(said);
    }
}
