//! oso's answers to what a page asked (ADR 0206, "Browsing", B4e): a JavaScript dialog, an
//! HTTP authentication and a file chooser, each by the id `Event::Dialog`, `Event::Auth` or
//! `Event::FileChooser` gave, through the callback CEF kept waiting. An answer to a question
//! that no longer waits, as its page closed, does nothing.
//!
//! Must not depend on: `crate`, the root, which only wires.

use std::path::PathBuf;

use super::Cef;
use crate::handlers::dialogs::{Callback, Held};
use crate::handlers::give_back;
use crate::strings::CefText;

impl Cef {
    /// Answers the dialog `id`: `ok` for its OK, with `text` for a `prompt`'s answer.
    pub fn answer_dialog(&self, id: u32, ok: bool, text: Option<&str>) {
        let Some(Callback::Dialog(callback)) = self.take_question(id) else {
            return;
        };
        let callback = callback.as_ptr();
        let text = text.map(CefText::new);
        let text = text.as_ref().map(CefText::as_cef);
        // SAFETY: a callback CEF gave with a reference oso holds, on the main thread.
        if let Some(cont) = unsafe { callback.as_ref() }.and_then(|callback| callback.cont) {
            let text = text.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
            // SAFETY: as above; CEF copies the text, which lives over the call.
            unsafe { cont(callback, i32::from(ok), text) };
        }
        // SAFETY: the callback's reference, used no more.
        unsafe { give_back(callback) };
    }

    /// Answers the authentication `id` with a user name and a password, or cancels it with
    /// `None`.
    pub fn answer_auth(&self, id: u32, credentials: Option<(&str, &str)>) {
        let Some(Callback::Auth(callback)) = self.take_question(id) else {
            return;
        };
        let callback = callback.as_ptr();
        // SAFETY: a callback CEF gave with a reference oso holds, on the main thread.
        let methods = unsafe { callback.as_ref() };
        match (credentials, methods) {
            (Some((user, password)), Some(methods)) => {
                let (user, password) = (CefText::new(user), CefText::new(password));
                if let Some(cont) = methods.cont {
                    // SAFETY: as above; CEF copies both, which live over the call.
                    unsafe { cont(callback, &user.as_cef(), &password.as_cef()) };
                }
            }
            (None, Some(methods)) => {
                if let Some(cancel) = methods.cancel {
                    // SAFETY: as above.
                    unsafe { cancel(callback) };
                }
            }
            _ => {}
        }
        // SAFETY: the callback's reference, used no more.
        unsafe { give_back(callback) };
    }

    /// Answers the file chooser `id` with `paths`, or cancels it if there are none.
    pub fn choose_files(&self, id: u32, paths: &[PathBuf]) {
        let Some(Callback::Files(callback)) = self.take_question(id) else {
            return;
        };
        let callback = callback.as_ptr();
        let texts: Vec<CefText> = paths
            .iter()
            .filter_map(|path| CefText::of_path(path))
            .collect();
        // SAFETY: a callback CEF gave with a reference oso holds, on the main thread.
        let methods = unsafe { callback.as_ref() };
        if texts.is_empty() {
            if let Some(cancel) = methods.and_then(|methods| methods.cancel) {
                // SAFETY: as above.
                unsafe { cancel(callback) };
            }
        } else if let Some(cont) = methods.and_then(|methods| methods.cont) {
            let table = &self.hooks.table;
            // SAFETY: CEF has started; the list is freed below.
            let list = unsafe { (table.string_list_alloc)() };
            for text in &texts {
                // SAFETY: a list CEF made, which copies the text.
                unsafe { (table.string_list_append)(list, &text.as_cef()) };
            }
            // SAFETY: as above; CEF copies the list, which lives over the call.
            unsafe { cont(callback, list) };
            // SAFETY: the list made above, used no more.
            unsafe { (table.string_list_free)(list) };
        }
        // SAFETY: the callback's reference, used no more.
        unsafe { give_back(callback) };
    }

    /// The held question `id`'s callback, no longer held.
    fn take_question(&self, id: u32) -> Option<Callback> {
        // CEF gets the answer next, its work.
        self.gave_work();
        let mut pages = self.hooks.pages();
        let at = pages.questions.iter().position(|held| held.id == id)?;
        let Held { callback, .. } = pages.questions.remove(at);
        Some(callback)
    }
}
