//! Keys and the keyboard over a page (ADR 0206, B3a): which page has the keyboard, which keys
//! oso takes from it, and what a page's own commands ask of it.
//!
//! Must not depend on: how a frame is drawn; CEF's own types.
//!
//! - **The keyboard:** after each event, a page has it only when its buffer shows in the
//!   selected window, whose text its view covers, and nothing of oso's that reads keys is open
//!   (a prompt, a search, a menu); otherwise oso's view has it. CEF is told the same, so that a
//!   page's own wish to take it, from a script or a load, is refused.
//! - **A click** in a page reaches oso first, as a click in oso's view would (the window layer),
//!   and selects the page's window unless oso holds input; the keyboard follows after the event,
//!   before the page sees the click (B3b).
//! - **Keys:** while a view inside a page has the keyboard, the window layer asks before the
//!   page sees a key. A view oso did not give the keyboard to gets none: oso takes every key.
//!   A composition in the page takes every key, and so does the page after `C-q`; otherwise
//!   the dispatcher decides (`dispatch::page`).

use oso_browser::PageId;
use oso_core::buffer::BufferId;
use oso_core::editor::BrowserRequest;
use oso_platform::window::{ChildInput, Held, KeyInput};

use super::super::App;
use crate::keys;

impl App {
    /// Whether oso takes a key pressed while a view inside a child view has the keyboard.
    pub(in crate::app) fn page_claims_key(
        &mut self,
        held: Held,
        input: &KeyInput<'_>,
        child: ChildInput,
    ) -> bool {
        if !self.page_has_keyboard() {
            return true;
        }
        if child.composing {
            return false;
        }
        if std::mem::take(&mut self.browser.quoted) {
            return false;
        }
        let Some(key) = keys::from_event(input, held) else {
            // A key with no name, as the input source's keys, is the page's.
            return false;
        };
        let takes = self
            .dispatcher
            .page_takes(&self.editor, key, child.text_field);
        // Which key it was is not logged (ADR 0028).
        log::trace!(
            "a key over a page: in a field {}, oso's {takes}",
            child.text_field
        );
        takes
    }

    /// Whether the page oso gave the keyboard has it now.
    fn page_has_keyboard(&self) -> bool {
        let engine = self.browser.engine.borrow();
        let Some(focus) = engine.focus else {
            return false;
        };
        (engine.pages.iter())
            .find(|page| page.id == Some(focus))
            .and_then(|page| page.view.as_ref())
            .is_some_and(oso_platform::window::ChildView::has_focus)
    }

    /// After each event: gives the keyboard to the page the selected window shows, or back to
    /// oso, as [the module](self) says.
    pub(in crate::app) fn sync_page_focus(&mut self) {
        let Some(view) = &self.view else {
            return;
        };
        let wanted = self.page_wanting_keys();
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        let changed = engine.focus != wanted;
        if changed {
            engine.focus = wanted;
            self.browser.quoted = false;
        }
        let page_view = wanted.and_then(|id| {
            (engine.pages.iter())
                .find(|page| page.id == Some(id))
                .and_then(|page| page.view.as_ref())
        });
        // CEF puts the keyboard in the view inside the page that takes keys.
        let gives = page_view.is_some_and(|page_view| !page_view.has_focus());
        if (changed || gives)
            && let Some(cef) = &engine.cef
        {
            cef.allow_focus(wanted);
        }
        if wanted.is_none() && view.window.child_has_focus() {
            view.window.focus_oso();
        }
        if changed {
            let has = page_view.is_some_and(oso_platform::window::ChildView::has_focus);
            log::debug!("the keyboard's page: {wanted:?}, its view has it: {has}");
        }
    }

    /// The page that should have the keyboard now, if any.
    fn page_wanting_keys(&self) -> Option<PageId> {
        let (window, buffer) = self.editor.current();
        if !buffer.is_page() || self.dispatcher.page_kept_from_keys(&self.editor) {
            return None;
        }
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .find(|page| page.buffer == window.buffer() && !page.gone && !page.closing)
            .filter(|page| page.view.is_some() && page.covers(window.id()))
            .and_then(|page| page.id)
    }

    /// What a page's own command asked (B3a).
    pub(in crate::app) fn page_request(&mut self, request: &BrowserRequest) {
        match *request {
            BrowserRequest::Reload(buffer) => self.with_page_id(buffer, |cef, id| cef.reload(id)),
            BrowserRequest::Back(buffer) => self.with_page_id(buffer, |cef, id| cef.go_back(id)),
            BrowserRequest::Forward(buffer) => {
                self.with_page_id(buffer, |cef, id| cef.go_forward(id));
            }
            BrowserRequest::CopyAddress(buffer) => self.copy_page_address(buffer),
            BrowserRequest::QuoteNext => self.browser.quoted = true,
            _ => {}
        }
    }

    /// Runs `act` on the page of `buffer`, if its browser is open; says so otherwise.
    fn with_page_id(&mut self, buffer: BufferId, act: impl FnOnce(&oso_browser::Cef, PageId)) {
        let done = {
            let engine = self.browser.engine.borrow();
            let id = (engine.pages.iter())
                .find(|page| page.buffer == buffer && !page.gone && !page.closing)
                .and_then(|page| page.id);
            match (&engine.cef, id) {
                (Some(cef), Some(id)) => {
                    act(cef, id);
                    true
                }
                _ => false,
            }
        };
        if !done {
            self.editor.echo("The page is not open");
        }
    }

    /// Puts the address `buffer`'s page shows in the kill ring and on the clipboard.
    fn copy_page_address(&mut self, buffer: BufferId) {
        let address = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|page| page.buffer == buffer && !page.gone)
                .map(|page| page.address().to_owned())
        };
        match address {
            Some(address) if !address.is_empty() => {
                self.editor.kill_new(&address, false);
                self.write_clipboard();
                // Not quoted: it is a site's text, which the echo area would show as it is.
                self.editor.echo("Copied the page's address");
            }
            _ => self.editor.echo("The page has no address"),
        }
    }
}
