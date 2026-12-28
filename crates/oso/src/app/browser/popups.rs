//! A page's new windows (ADR 0206, "Browsing", B4e-2): CEF makes each in a hidden spare view
//! oso set aside, and oso keeps it as a page buffer of its own, `*web: HOST*`, shown in the
//! other window, which is selected unless the page asked for it behind. The echo area says
//! "Opened a window from HOST", the new window's host, or its opener's for one not on the web,
//! as a blank one. A new window that closes itself, by `window.close()`, kills its
//! buffer; the window that showed it stays.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.
//!
//! - One spare view waits while CEF runs and is ready, the size of the selected window's text;
//!   once a new window takes it, another is set aside. Without one, a new window is refused.
//!   None is set aside once every page was asked to close, for an exit or a restart, and a new
//!   window that comes then is closed, not shown (`ending`).
//! - The new page is a page like any other: its address is a site's text, and its buffer's
//!   name takes only its host in ASCII.

use oso_browser::PageId;
use oso_core::buffer::BufferId;

use super::super::App;
use super::names::host_of;
use super::sites::Label;
use super::{Echo, points};

impl App {
    /// After each event: sets a spare view aside for a page's next new window, if CEF runs and
    /// none waits.
    pub(super) fn keep_popup_spare(&mut self) {
        let frame = self.page_frame(self.editor.window().id());
        let Some(view) = &self.view else {
            return;
        };
        let scale = view.window.scale_factor();
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        let (Some(cef), true, true, None) = (
            &engine.cef,
            engine.ready,
            engine.makes_pages(),
            &engine.popup_spare,
        ) else {
            return;
        };
        let [x, y, width, height] = frame.unwrap_or([0, 0, 800, 600]);
        let spare = view.window.add_child_view();
        spare.set_frame(x, y, width.max(1), height.max(1));
        spare.set_hidden(true);
        let size = (points(width.max(1), scale), points(height.max(1), scale));
        cef.set_popup_parent(Some((spare.view_ptr(), size.0, size.1)));
        engine.popup_spare = Some(spare);
    }

    /// `opener` opened a new window, which CEF made as `id` in the spare view: it becomes a
    /// page buffer, shown in the other window.
    pub(super) fn page_popup(
        &mut self,
        opener: PageId,
        id: PageId,
        address: String,
        foreground: bool,
    ) {
        {
            let engine = self.browser.engine.borrow();
            if engine.pages_stopped
                && let Some(cef) = &engine.cef
            {
                // Every page closes: this one too, in the spare view, which is taken out once
                // CEF says it closes.
                log::debug!("the browser's page {opener:?} opened {id:?} as pages close: closed");
                cef.close(id);
                return;
            }
        }
        let spare = self.browser.engine.borrow_mut().popup_spare.take();
        let Some(spare) = spare else {
            // No view of oso's holds it: CEF made it where oso cannot show it.
            log::warn!("the browser's page {opener:?} opened {id:?} with no spare view: closed");
            if let Some(cef) = &self.browser.engine.borrow().cef {
                cef.close(id);
            }
            return;
        };
        log::debug!("the browser's page {opener:?} opened {id:?}");
        let host = opened_from(&address, self.host_of_page(opener));
        // A new window of a page opened from withheld text is withheld too (ADR 0198).
        let withheld = self.page_withheld(opener);
        let owners = self.popup_owners(opener);
        let buffer = self.adopt_page_buffer(address, (id, spare), withheld, owners);
        let mut echo = if withheld {
            Echo::Withheld
        } else {
            Echo::Shown
        };
        // In the browser area, and selected, as such a window is often a sign-in (ADR 0234).
        let placed = self.place_in_area(buffer, &mut echo);
        let note = (placed.as_ref()).map_or_else(Label::default, |(_, note)| note.clone());
        // Not from under what is typed on a device (ADR 0357, step 4).
        let foreground = foreground && self.editor.device_with_keys().is_none();
        if foreground && let Some((window, _)) = placed {
            self.editor.select_window(window);
        }
        let said = Label::default().say("Opened a window from ").site(&host);
        self.echo_as(echo, self.noticed(&said.then(&note)));
        self.keep_popup_spare();
        self.sync_pages();
        self.request_redraw();
    }

    /// Whether `page` was opened from text withheld from agents, or by a page that was.
    pub(super) fn page_withheld(&self, page: PageId) -> bool {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter()).any(|shown| shown.id == Some(page) && shown.withheld)
    }

    /// The host of the address `page` shows, in ASCII.
    fn host_of_page(&self, page: PageId) -> Option<String> {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .find(|shown| shown.id == Some(page))
            .and_then(|shown| host_of(shown.address()))
    }

    /// A page that closed by itself, as a new window does with `window.close()`: its buffer is
    /// killed, and the windows that showed it show another.
    pub(super) fn page_closed_itself(&mut self, buffer: BufferId) {
        log::debug!("a page closed itself: its buffer {buffer:?} is killed");
        self.editor.kill_buffer(buffer);
        self.request_redraw();
    }
}

/// The host "Opened a window from HOST" names: the new window's, in ASCII, if its address is
/// `http:` or `https:`; else its opener's, `opener`, as for a blank one or a `data:` one; else
/// "a page".
fn opened_from(address: &str, opener: Option<String>) -> String {
    let web = address.starts_with("http://") || address.starts_with("https://");
    (web.then(|| host_of(address)).flatten())
        .or(opener)
        .unwrap_or_else(|| "a page".into())
}

#[cfg(test)]
mod tests {
    use super::opened_from;

    #[test]
    fn a_new_window_is_said_to_come_from_its_host_or_its_opener_s() {
        let opener = || Some("bank.example".to_owned());
        assert_eq!(
            opened_from("https://shop.example/x", opener()),
            "shop.example"
        );
        assert_eq!(opened_from("about:blank", opener()), "bank.example");
        assert_eq!(opened_from("data:text/html,hi", opener()), "bank.example");
        assert_eq!(opened_from("", None), "a page");
    }
}
