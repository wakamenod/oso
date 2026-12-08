//! The calendar (ADR 0253): `C-c w c` (`browser-calendar`) shows one page, at
//! `[browser] calendar`'s address, in the buffer float at the floating terminal's size, centred
//! (ADR 0202), and hides it again.
//!
//! Must not depend on: how a frame is drawn, beyond the pixels of the float's text; CEF's own
//! types, which oso's browser crate keeps.
//!
//! - **One page,** owned by no side, so in no list of pages and never saved to `browser/pages`,
//!   and never discarded while hidden, so that it shows at once. `C-x b` reaches its buffer.
//! - **Its view** covers the float's text while the float shows, even while a tiled window
//!   shows it too: a prompt or a menu over it hides the view, as they hide the float. The pages beneath show their snapshots, as under
//!   any float; the float's own page is never one, as it is in no tiled window.
//! - **Its keys** are a page's; the float's own are `C-g` and the web menu, and any other of
//!   oso's keys hides it and acts beneath (`page_float_keymap`).
//! - **Agents** never reach it: it is withheld, as every person's page is, `browser_show` opens
//!   pages of its own, and lending it is refused.

use oso_core::buffer::BufferId;
use oso_core::frame::CellRect;
use oso_core::window::{Window, WindowId};

use super::pages::Page;
use crate::app::App;
use crate::app::terminals::float::FloatAt;

impl App {
    /// `browser-calendar`: shows the calendar's page in the buffer float, selected, made first
    /// from `[browser] calendar` if there is none, or hides it while the float shows it.
    pub(super) fn toggle_calendar(&mut self) {
        let page = self.calendar_page();
        if page.is_some()
            && self.editor.buffer_float() == page
            && self.editor.buffer_float_layout().is_some()
        {
            self.editor.close_buffer_float();
            return;
        }
        let Some(buffer) = page.or_else(|| self.new_calendar_page()) else {
            return;
        };
        if let Err(refused) = self.editor.open_page_float(buffer, FloatAt::Centre.place()) {
            self.editor.echo(refused.to_string());
        }
    }

    /// The calendar's page buffer, while it is open.
    fn calendar_page(&self) -> Option<BufferId> {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .find(|page| page.calendar && !page.gone)
            .map(|page| page.buffer)
            .filter(|&buffer| self.editor.buffer(buffer).is_some())
    }

    /// A new page buffer for the calendar, owned by no side, unless `[browser] calendar` is not
    /// an address a page opens or its host is for Brave, which the echo area says.
    fn new_calendar_page(&mut self) -> Option<BufferId> {
        let address = self.configuration.browser_calendar().to_owned();
        if let Err(why) = calendar_refused(&address, self.configuration.brave_sites()) {
            self.editor.echo(why);
            return None;
        }
        let name = super::names::page_name(&address, false, None);
        let buffer = self.editor.add_page_buffer(&name);
        let mut page = Page::new(buffer, address, String::new());
        page.calendar = true;
        self.browser.engine.borrow_mut().pages.push(page);
        Some(buffer)
    }

    /// The buffer float's window while it shows `buffer`: a page's view goes there before a
    /// tiled window that shows it too, as the float is in front (ADR 0253).
    pub(super) fn page_float_window(&self, buffer: BufferId) -> Option<&Window> {
        self.editor.buffer_float_layout()?;
        Some(self.editor.window()).filter(|window| {
            window.buffer() == buffer && self.editor.buffer_float() == Some(buffer)
        })
    }

    /// The text of `window` when it is the buffer float's and the float shows, with no menu
    /// over it: where a page's view goes over the float (ADR 0253). The float is the selected
    /// window while it shows.
    pub(super) fn page_float_text(&self, window: WindowId) -> Option<CellRect> {
        let shows = self.editor.window().id() == window
            && self.editor.buffer_float() == Some(self.editor.window().buffer())
            && !self.dispatcher.menu_open();
        shows.then(|| {
            self.editor
                .buffer_float_layout()
                .map(|regions| regions.inner)
        })?
    }
}

/// Why the calendar's page does not open at `address`: not an `https://` address with a host
/// that a page opens, or its host is one of `brave_sites`.
fn calendar_refused(address: &str, brave_sites: &[String]) -> Result<(), String> {
    let web = address.starts_with("https://") && super::names::host_of(address).is_some();
    if !web || address.len() > super::history::MAX_ADDRESS || !super::address::page_address(address)
    {
        return Err("[browser] calendar is not an address a page opens".into());
    }
    if oso_browser::brave_site(address, brave_sites).is_some() {
        return Err(
            "The calendar's host is in [browser] brave_sites, so it opens in no page".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "calendar_tests.rs"]
mod tests;
