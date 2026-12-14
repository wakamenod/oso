//! oso's answer to a page's download (ADR 0206, "Browsing", B4d): where it goes, or that it is
//! refused, given to the callback CEF kept waiting; and a running one cancelled, through the
//! callback its last update gave (ADR 0313, section 11).
//!
//! Must not depend on: `crate`, the root, which only wires.

use std::path::Path;

use super::Cef;
use crate::handlers::give_back;
use crate::strings::CefText;

impl Cef {
    /// The download `id` goes to `path`, with no dialog. Nothing happens for a download that
    /// does not wait, or a path CEF cannot be given.
    pub fn download_to(&self, id: u32, path: &Path) {
        let Some(callback) = self.take_waiting(id) else {
            return;
        };
        if let Some(path) = CefText::of_path(path) {
            // SAFETY: a callback CEF gave with a reference oso holds, on the main thread.
            if let Some(cont) = unsafe { callback.as_ref() }.and_then(|callback| callback.cont) {
                // SAFETY: as above; CEF copies the path, which lives over the call.
                unsafe { cont(callback, &path.as_cef(), 0) };
            }
        } else {
            self.hooks.pages().refused_downloads.push(id);
        }
        // SAFETY: the callback's reference, used no more.
        unsafe { give_back(callback) };
    }

    /// The download `id` is refused: it goes nowhere, and is cancelled if CEF goes on with it.
    pub fn refuse_download(&self, id: u32) {
        let callback = self.take_waiting(id);
        {
            let mut pages = self.hooks.pages();
            pages.refused_downloads.push(id);
            // Bounded: CEF's ids grow, and only the newest are still on their way.
            let len = pages.refused_downloads.len();
            pages.refused_downloads.drain(..len.saturating_sub(64));
        }
        if let Some(callback) = callback {
            // SAFETY: the callback's reference, used no more; CEF cancels a download whose
            // callback goes unanswered.
            unsafe { give_back(callback) };
        }
    }

    /// Cancels the download `id`: one that runs, through the callback CEF gave with its last
    /// update, after which CEF says it was cancelled and deletes its partial file; one that waits
    /// for its place, by refusing it. `false` if it is neither, as when it has ended.
    pub fn cancel_download(&self, id: u32) -> bool {
        let waiting = (self.hooks.pages().downloads.iter()).any(|waiting| waiting.id == id);
        if waiting {
            self.refuse_download(id);
            return true;
        }
        // CEF gets the cancel next, its work.
        self.gave_work();
        let callback = {
            let mut pages = self.hooks.pages();
            let at = (pages.running_downloads.iter()).position(|running| running.id == id);
            at.map(|at| pages.running_downloads.remove(at).callback.as_ptr())
        };
        let Some(callback) = callback else {
            return false;
        };
        // SAFETY: a callback CEF gave with a reference oso kept, on the main thread.
        if let Some(cancel) = unsafe { callback.as_ref() }.and_then(|callback| callback.cancel) {
            // SAFETY: as above.
            unsafe { cancel(callback) };
        }
        // SAFETY: the kept reference, used no more.
        unsafe { give_back(callback) };
        true
    }

    /// Gives back the running downloads' kept callbacks, while CEF still runs, before it ends.
    pub(super) fn release_downloads(&self) {
        let kept: Vec<_> = self.hooks.pages().running_downloads.drain(..).collect();
        for running in kept {
            // SAFETY: a kept reference, used no more.
            unsafe { give_back(running.callback.as_ptr()) };
        }
    }

    /// The waiting download `id`'s callback, no longer waiting.
    fn take_waiting(&self, id: u32) -> Option<*mut crate::capi::cef_before_download_callback_t> {
        // CEF gets the answer next, its work.
        self.gave_work();
        let mut pages = self.hooks.pages();
        let at = pages
            .downloads
            .iter()
            .position(|waiting| waiting.id == id)?;
        Some(pages.downloads.remove(at).callback.as_ptr())
    }
}
