//! What the person's pages tell the history (ADR 0206, "Browsing", B4a): the address a page
//! shows once its load has ended, and its title when that comes later. An agent's page, and one
//! opened from text withheld from agents (ADR 0198), tell it nothing.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.

use oso_browser::PageId;

use super::super::App;

impl App {
    /// Puts the address `id` shows in the history, with its title, once a load has ended: a
    /// page that only changes its address or its title, with no load, moves nothing (B4a).
    pub(super) fn remember_visit(&mut self, id: PageId) {
        self.browser.history.take_read();
        let engine = self.browser.engine.borrow();
        let Some(page) = (engine.pages.iter()).find(|page| page.id == Some(id)) else {
            return;
        };
        // An agent's page is never in the history (B6a), nor one opened from text withheld
        // from agents (ADR 0198).
        if page.loading.is_none() && page.agent.is_none() && !page.withheld {
            let (address, title) = page.carried();
            self.browser.history.visit(address, title);
        }
    }

    /// Gives the history's entry for the address `id` shows the page's new title, which often
    /// comes after its load ended; the entry stays where it is.
    pub(super) fn retitle_visit(&mut self, id: PageId) {
        let engine = self.browser.engine.borrow();
        if let Some(page) = (engine.pages.iter()).find(|page| page.id == Some(id))
            && page.agent.is_none()
            && !page.withheld
        {
            let (address, title) = page.carried();
            self.browser.history.retitle(address, title);
        }
    }

    /// Asks the history's thread to write it now, before oso goes or restarts: the answer comes
    /// once it has.
    pub(in crate::app) fn browser_history_flush(
        &mut self,
    ) -> Option<std::sync::mpsc::Receiver<()>> {
        self.browser.history.flush()
    }
}
