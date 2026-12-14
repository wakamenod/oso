//! A page buffer's modeline (ADR 0206, B2c, "A page's address in its modeline"): its line made
//! again from its page only when what it is made of changed, so that an event costs a page that
//! stayed the same a comparison of a few numbers. The selected window's page says where the
//! keys go too (ADR 0313), looked at after each event, CEF's own among them: a field a page's
//! script focuses on a timer shows at the next one.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.

use oso_core::buffer::{BufferId, PageDownloads, PageKeys, PageLine, PageMark, PageSecurity};

use super::super::super::App;
use super::super::downloads::badge;
use super::super::names::{ShownPage, page_line};

impl App {
    /// Tells each page buffer's modeline whose it is, whether its address is secure, its site
    /// and path, its title, how far it has loaded and, for the selected window's, where the keys
    /// go and the frame's downloads under way, where that changed (B2c, ADR 0313).
    pub(super) fn write_page_notes(&mut self) {
        let (selected, keys) = self.selected_page_keys();
        let going = badge(&self.browser.downloads);
        let lines: Vec<(BufferId, PageLine)> = {
            let mut engine = self.browser.engine.borrow_mut();
            (engine.pages.iter_mut())
                .filter(|page| !page.gone)
                .filter_map(|page| {
                    let mark = match (&page.agent, &page.loan) {
                        (Some(_), _) => PageMark::Agent,
                        (None, Some(_)) => PageMark::Lent,
                        // Every agent may read it unlent (ADR 0293).
                        (None, None) if self.read_unlent(page) => PageMark::Read,
                        (None, None) => PageMark::Own,
                    };
                    let (keys, downloads) = if Some(page.buffer) == selected {
                        (keys, going)
                    } else {
                        (PageKeys::Unsaid, None)
                    };
                    let noted = Noted {
                        changes: page.changes,
                        keys,
                        downloads,
                        mark,
                        loading: page.loading,
                        refused: page.certificate_refused.is_some(),
                        failed: page
                            .failure
                            .as_ref()
                            .map(super::super::failures::Failure::word),
                        withheld: page.withheld,
                        zoom: page.zoom.shown(),
                    };
                    if page.noted == Some(noted) {
                        return None;
                    }
                    page.noted = Some(noted);
                    let mut line = page_line(&ShownPage {
                        title: &page.title,
                        address: &page.address,
                        shown: page.origin.as_deref(),
                        loading: page.loading,
                        mark,
                        refused: noted.refused,
                        failed: noted.failed,
                        withheld: page.withheld,
                    });
                    line.keys = keys;
                    line.zoom = noted.zoom;
                    line.downloads = downloads;
                    Some((page.buffer, line))
                })
                .collect()
        };
        let changed = !lines.is_empty();
        for (buffer, line) in lines {
            self.editor.set_page_line(buffer, line);
        }
        if changed {
            self.request_redraw();
        }
    }

    /// The page buffer the selected window shows, if it does, and where the keys typed over it
    /// go now (ADR 0313).
    fn selected_page_keys(&self) -> (Option<BufferId>, PageKeys) {
        let (window, buffer) = self.editor.current();
        if !buffer.is_page() {
            return (None, PageKeys::Unsaid);
        }
        let buffer = window.buffer();
        let has_keyboard = self.page_has_keyboard();
        let text_field = (self.view.as_ref())
            .and_then(|view| view.window.child_input())
            .is_some_and(|input| input.text_field);
        let keys =
            self.dispatcher
                .page_keys(&self.editor, has_keyboard, self.browser.quoted, text_field);
        (Some(buffer), keys)
    }
}

/// What a page's modeline's line is made of, but its address and title, which `changes` counts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Noted {
    changes: u64,
    keys: PageKeys,
    downloads: Option<PageDownloads>,
    mark: PageMark,
    loading: Option<u8>,
    refused: bool,
    failed: Option<PageSecurity>,
    withheld: bool,
    /// Its zoom in percent, while it is not 100 (ADR 0313).
    zoom: Option<u16>,
}
