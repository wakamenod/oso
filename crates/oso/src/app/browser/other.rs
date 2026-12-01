//! The other window, for what a page opens beside itself (ADR 0206, B4b, B4c): a link `F` or a
//! page's text follows, in a new page, and a page's text itself; and for a judge's page that
//! `jejeje-browse-problem` opens beside the solution (ADR 0191). A frame with one window gets
//! one below.
//!
//! Must not depend on: CEF or how a frame is drawn; this only picks windows and opens a page
//! buffer.

use oso_core::frame::Way;
use oso_core::window::WindowId;

use super::super::App;

impl App {
    /// The window after the selected one, or a new one below it when the frame has one; the
    /// selection stays.
    pub(super) fn other_window(&mut self) -> Option<WindowId> {
        if let Some(other) = self.editor.next_window() {
            return Some(other);
        }
        match self.editor.split_window(Way::Down, false) {
            Ok(other) => Some(other),
            Err(error) => {
                self.editor.message(error.to_string());
                None
            }
        }
    }

    /// Opens `address`, a link's, in a new page buffer shown in the other window, the selection
    /// staying, if it is an `http:` or `https:` address of at most 2 KiB that a page may open;
    /// the echo area names its host. A site for Brave opens there. Whether a page buffer opened.
    pub(in crate::app) fn open_page_in_other_window(&mut self, address: String) -> bool {
        let fits = address.len() <= super::history::MAX_ADDRESS;
        let web = address.starts_with("http://") || address.starts_with("https://");
        if !fits || !web || !super::address::page_address(&address) {
            self.editor.echo("The link is not one a page opens");
            return false;
        }
        if self.sent_to_brave(&address) {
            return false;
        }
        let Some(other) = self.other_window() else {
            return false;
        };
        let host = super::names::host_of(&address);
        let buffer = self.open_page_buffer(address);
        self.editor.show_in(other, buffer);
        if let Some(host) = host {
            self.editor.echo(format!("Opening {host}"));
        }
        self.request_redraw();
        true
    }
}
