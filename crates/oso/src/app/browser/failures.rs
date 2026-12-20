//! A page that cannot show (ADR 0313, "Failures and the crash"): its renderer ended, or its
//! main frame's load failed. Its view is hidden, so that the buffer's text shows in its place
//! and says what happened and that `r` tries again; its modeline says `ended` or `failed`. It
//! shows again once a later load commits, so that Chromium's own error page never shows.
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.
//!
//! - The echo area names the host of a failed load only, and none for a page withheld from
//!   agents (ADR 0198), as the agent channel reads it; an agent's own page says nothing there.

use oso_browser::PageId;
use oso_core::buffer::PageSecurity;

use super::super::App;
use super::names::{shown_text, without_userinfo};
use super::pages::Page;
use super::sites::Label;

/// What keeps a page from showing, and how far the loads after it have got.
pub(super) struct Failure {
    what: Failed,
    /// The failed load has ended, as its error page's does; a renderer's end is at once.
    settled: bool,
    /// A load started after it settled: that load's commit, or its end, ends the failure.
    again: bool,
}

/// What happened.
enum Failed {
    /// The main frame could not load `address`: why, in words, and Chromium's name of it.
    Load {
        address: String,
        why: &'static str,
        name: &'static str,
    },
    /// The renderer ended.
    Renderer,
}

impl Failure {
    /// What the modeline says in place of the page's security.
    pub(super) fn word(&self) -> PageSecurity {
        match self.what {
            Failed::Load { .. } => PageSecurity::Failed,
            Failed::Renderer => PageSecurity::Ended,
        }
    }

    /// What the page's buffer says, in place of the view.
    pub(super) fn text(&self) -> String {
        match &self.what {
            Failed::Load { address, why, name } => {
                let address = shown_text(&without_userinfo(address));
                format!(
                    "Could not open {address}: {}. r tries again.",
                    said(why, name)
                )
            }
            Failed::Renderer => "The page's renderer ended. r opens it again.".into(),
        }
    }
}

impl Page {
    /// A load of the page started, if `loading`, or ended: a failure that settled ends with
    /// the end of the next load, and the view shows again.
    pub(super) fn failure_loading(&mut self, loading: bool) {
        let ends = match &mut self.failure {
            Some(failure) if !loading && failure.again => true,
            Some(failure) if !loading => {
                failure.settled = true;
                false
            }
            Some(failure) => {
                failure.again |= failure.settled;
                false
            }
            None => false,
        };
        if ends {
            self.failure_ends();
        }
    }

    /// The main frame committed an address: a failure ends if a load started after it settled.
    pub(super) fn failure_committed(&mut self) {
        if self.failure.as_ref().is_some_and(|failure| failure.again) {
            self.failure_ends();
        }
    }

    /// The page shows again where it is placed, unless a float's snapshot stands for it.
    fn failure_ends(&mut self) {
        self.failure = None;
        if let Some(view) = &self.view
            && self.window().is_some()
            && !self.shot.hides()
        {
            view.set_hidden(false);
            log::debug!("the browser's page {:?} shows again", self.id);
        }
    }

    /// The page failed `what`: its view hides.
    fn failed(&mut self, what: Failed, settled: bool) {
        self.failure = Some(Failure {
            what,
            settled,
            again: false,
        });
        if let Some(view) = &self.view {
            view.set_hidden(true);
            log::debug!("the browser's page {:?} cannot show: hidden", self.id);
        }
    }
}

impl App {
    /// A page's main frame could not load an address, as CEF told (`Event::LoadFailed`).
    pub(super) fn page_load_failed(&mut self, event: oso_browser::Event) {
        let oso_browser::Event::LoadFailed {
            page: id,
            address,
            why,
            name,
            code,
        } = event
        else {
            return;
        };
        log::info!("the browser's page {id:?} could not load: {why} ({code})");
        let said = {
            let mut engine = self.browser.engine.borrow_mut();
            let Some(page) = engine.pages.iter_mut().find(|page| page.id == Some(id)) else {
                return;
            };
            let host = (!page.withheld)
                .then(|| super::refusals::refused_host(&address))
                .flatten();
            let echoes = page.agent.is_none();
            page.failed(Failed::Load { address, why, name }, false);
            echoes.then(|| match host {
                Some(host) => (Label::default().say("Could not open ").site(&host))
                    .say(&format!(": {}", said(why, name))),
                None => {
                    Label::default().say(&format!("The page could not open: {}", said(why, name)))
                }
            })
        };
        if let Some(said) = said {
            self.editor.echo(self.noticed(&said));
        }
        self.write_page_placeholders();
        self.request_redraw();
    }

    /// `id`'s renderer ended, for `why`: its view hides until `r` loads it again.
    pub(super) fn page_renderer_gone(&mut self, id: PageId, why: &str) {
        {
            let mut engine = self.browser.engine.borrow_mut();
            if let Some(page) = engine.pages.iter_mut().find(|page| page.id == Some(id)) {
                page.failed(Failed::Renderer, true);
            }
        }
        self.editor.error(format!("A page's renderer ended: {why}"));
        self.write_page_placeholders();
        self.request_redraw();
    }
}

/// Why a load failed, and Chromium's name of it if it has one: `connection refused
/// (ERR_CONNECTION_REFUSED)`.
fn said(why: &str, name: &str) -> String {
    if name.is_empty() {
        why.to_owned()
    } else {
        format!("{why} ({name})")
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::PageSecurity;
    use oso_core::editor::Editor;

    use super::super::pages::Page;
    use super::{Failed, Failure, said};

    fn load(address: &str) -> Failure {
        Failure {
            what: Failed::Load {
                address: address.into(),
                why: "connection refused",
                name: "ERR_CONNECTION_REFUSED",
            },
            settled: false,
            again: false,
        }
    }

    #[test]
    fn a_failure_says_what_happened_and_that_r_tries_again() {
        let failed = load("http://user:secret@127.0.0.1:9/x");
        assert_eq!(failed.word(), PageSecurity::Failed);
        assert_eq!(
            failed.text(),
            "Could not open http://127.0.0.1:9/x: connection refused (ERR_CONNECTION_REFUSED). \
             r tries again."
        );
        let ended = Failure {
            what: Failed::Renderer,
            settled: true,
            again: false,
        };
        assert_eq!(ended.word(), PageSecurity::Ended);
        assert_eq!(ended.text(), "The page's renderer ended. r opens it again.");
        assert_eq!(
            said("an error CEF did not name", ""),
            "an error CEF did not name"
        );
    }

    #[test]
    fn a_failure_stands_through_its_error_page_and_ends_with_the_next_load_s_commit() {
        let buffer = Editor::default().window().buffer();
        let mut page = Page::new(buffer, "http://127.0.0.1:9/".into(), String::new());
        // The failed load's error page commits and ends: the failure stands.
        page.failed(Failed::Renderer, false);
        page.failure_committed();
        page.failure_loading(false);
        assert!(page.failure.is_some());
        // `r`: the next load starts, and its commit ends the failure.
        page.failure_loading(true);
        assert!(page.failure.is_some());
        page.failure_committed();
        assert!(page.failure.is_none());
        // A renderer's end settles at once; a load that commits nothing ends it as it ends.
        page.failed(Failed::Renderer, true);
        page.failure_loading(true);
        page.failure_loading(false);
        assert!(page.failure.is_none());
    }
}
