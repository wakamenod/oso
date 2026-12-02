//! Keys and the keyboard over a page (ADR 0206, B3a): which page has the keyboard, which keys
//! oso takes from it, and what a page's own commands ask of it.
//!
//! Must not depend on: how a frame is drawn; CEF's own types.
//!
//! - **The keyboard:** after each event, a page has it only when its buffer shows in the
//!   selected window, whose text its view covers, and nothing of oso's that reads keys is open
//!   (a prompt, a search, a menu); otherwise oso's view has it, whoever had it: a page's view
//!   that had it and was hidden, as when its window was deleted, leaves it to the window
//!   itself, which takes no key. CEF is told the same, so that a page's own wish to take it,
//!   from a script or a load, is refused.
//! - **A click** in a page reaches oso first, as a click in oso's view would (the window layer),
//!   and selects the page's window unless oso holds input; the keyboard follows after the event,
//!   before the page sees the click (B3b).
//! - **Keys:** while a view inside a page has the keyboard, the window layer asks before the
//!   page sees a key. A view oso did not give the keyboard to gets none: oso takes every key.
//!   A composition in the page takes every key, and so does the page after `C-q`; otherwise
//!   the dispatcher decides (`dispatch::page`).
//! - **The Edit menu's items** (`M-c`, `C-w`, `M-v`, `M-a`, `M-z`, `M-Z`) are CEF's, done in the
//!   frame with the page's focus: oso has no Edit menu, which Chromium on macOS runs them
//!   through. Not on an agent's page, nor copy, cut or paste on a lent page under its guard.

use oso_browser::{Edit, PageId};
use oso_core::buffer::BufferId;
use oso_core::editor::{BrowserRequest, PageEdit};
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
        let page_view = wanted.and_then(|id| {
            (engine.pages.iter())
                .find(|page| page.id == Some(id))
                .and_then(|page| page.view.as_ref())
        });
        let moves = keyboard_moves(
            engine.focus,
            wanted,
            page_view.map(oso_platform::window::ChildView::has_focus),
        );
        if changed {
            engine.focus = wanted;
            self.browser.quoted = false;
        }
        if moves.tell_cef
            && let Some(cef) = &engine.cef
        {
            cef.allow_focus(wanted);
        }
        if moves.oso_takes {
            view.window.focus_oso();
        }
        if changed {
            let has = page_view.is_some_and(oso_platform::window::ChildView::has_focus);
            log::debug!("the keyboard's page: {wanted:?}, its view has it: {has}");
        }
    }

    /// The page that should have the keyboard now, if any.
    pub(super) fn page_wanting_keys(&self) -> Option<PageId> {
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
            BrowserRequest::Stop(buffer) => self.with_page_id(buffer, |cef, id| cef.stop(id)),
            BrowserRequest::CopyAddress(buffer) => self.copy_page_address(buffer),
            BrowserRequest::Edit { page, edit } => self.page_edit(page, edit),
            BrowserRequest::QuoteNext => self.browser.quoted = true,
            _ => {}
        }
    }

    /// Does `edit` in `buffer`'s page, as a browser's Edit menu would, unless
    /// [`edit_refused`] says why not.
    fn page_edit(&mut self, buffer: BufferId, edit: PageEdit) {
        let found = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|page| page.buffer == buffer && !page.gone && !page.closing)
                .and_then(|page| Some((page.id?, page.agent.is_some())))
        };
        let Some((id, agent)) = found else {
            self.editor.echo("The page is not open");
            return;
        };
        if let Some(why) = edit_refused(agent, self.page_guarded(id), edit) {
            self.editor.echo(why);
            return;
        }
        let edit = match edit {
            PageEdit::Copy => Edit::Copy,
            PageEdit::Cut => Edit::Cut,
            PageEdit::Paste => Edit::Paste,
            PageEdit::SelectAll => Edit::SelectAll,
            PageEdit::Undo => Edit::Undo,
            PageEdit::Redo => Edit::Redo,
        };
        match &self.browser.engine.borrow().cef {
            Some(cef) => cef.edit(id, edit),
            None => self.editor.echo("The page is not open"),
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
        let address = self.page_address_of(buffer);
        match address {
            Some(address) => {
                self.editor.kill_new(&address, false);
                self.write_clipboard();
                // Not quoted: it is a site's text, which the echo area would show as it is.
                self.editor.echo("Copied the page's address");
            }
            _ => self.editor.echo("The page has no address"),
        }
    }
}

/// What becomes of the keyboard after an event, as [`keyboard_moves`] says.
#[derive(Debug, PartialEq, Eq)]
struct KeyboardMoves {
    /// CEF is told which page has it, if any.
    tell_cef: bool,
    /// oso's view takes it, unless it has it already.
    oso_takes: bool,
}

/// What becomes of the keyboard when `wanted` should have it, `before` had it, and the view of
/// `wanted`'s page has it (`Some(true)`), has not (`Some(false)`), or there is none. CEF is told
/// when the page changes, and again while the page's view lacks the keyboard, as CEF puts it in
/// the view inside the page that takes keys. oso's view takes it whenever no page should have
/// it, whoever has it: a page's view, or the window itself, which takes no key and beeps, as a
/// view that had it and was hidden leaves it there.
fn keyboard_moves<P: PartialEq>(
    before: Option<P>,
    wanted: Option<P>,
    view_has_it: Option<bool>,
) -> KeyboardMoves {
    KeyboardMoves {
        tell_cef: before != wanted || view_has_it == Some(false),
        oso_takes: wanted.is_none(),
    }
}

/// Why the person's `edit` is not done in a page, if it is not: an agent's page takes none, so
/// that the person's clipboard goes to no agent; and while a lent page is guarded after its
/// agent's act (B6c), it takes no copy, cut or paste, as the agent may have moved its focus to
/// another field just before.
fn edit_refused(agent: bool, guarded: bool, edit: PageEdit) -> Option<&'static str> {
    if agent {
        return Some("Copy and paste work only on your own pages, not on an agent's");
    }
    let clipboard = matches!(edit, PageEdit::Copy | PageEdit::Cut | PageEdit::Paste);
    (guarded && clipboard).then_some("Not just after the agent's act: try again in a moment")
}

#[cfg(test)]
mod tests {
    use oso_core::editor::PageEdit;

    use super::{KeyboardMoves, edit_refused, keyboard_moves};

    #[test]
    fn an_agent_s_page_takes_no_edit_and_a_guarded_one_no_clipboard_edit() {
        let all = [
            PageEdit::Copy,
            PageEdit::Cut,
            PageEdit::Paste,
            PageEdit::SelectAll,
            PageEdit::Undo,
            PageEdit::Redo,
        ];
        for edit in all {
            assert!(edit_refused(true, false, edit).is_some(), "{edit:?}");
            assert!(edit_refused(true, true, edit).is_some(), "{edit:?}");
            assert_eq!(edit_refused(false, false, edit), None, "{edit:?}");
        }
        for edit in [PageEdit::Copy, PageEdit::Cut, PageEdit::Paste] {
            assert!(edit_refused(false, true, edit).is_some(), "{edit:?}");
        }
        for edit in [PageEdit::SelectAll, PageEdit::Undo, PageEdit::Redo] {
            assert_eq!(edit_refused(false, true, edit), None, "{edit:?}");
        }
    }

    #[test]
    fn oso_takes_the_keyboard_whenever_no_page_should_have_it() {
        // The page's window was deleted while its page had the keyboard: its view was hidden,
        // which left the keyboard to the window itself, and no view inside a page has it.
        assert_eq!(
            keyboard_moves(Some(1), None, None),
            KeyboardMoves {
                tell_cef: true,
                oso_takes: true,
            }
        );
        // Still none on the next event, wherever the keyboard went meanwhile.
        assert_eq!(
            keyboard_moves(None::<u32>, None, None),
            KeyboardMoves {
                tell_cef: false,
                oso_takes: true,
            }
        );
    }

    #[test]
    fn a_page_that_should_have_the_keyboard_is_given_it_until_its_view_has_it() {
        let given = KeyboardMoves {
            tell_cef: true,
            oso_takes: false,
        };
        assert_eq!(keyboard_moves(None, Some(1), Some(false)), given);
        assert_eq!(keyboard_moves(Some(2), Some(1), Some(true)), given);
        assert_eq!(keyboard_moves(Some(1), Some(1), Some(false)), given);
        assert_eq!(
            keyboard_moves(Some(1), Some(1), Some(true)),
            KeyboardMoves {
                tell_cef: false,
                oso_takes: false,
            }
        );
    }
}
