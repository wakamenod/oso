//! Brave and the site rule (ADR 0206, "Browsing", B4f): every site opens in oso but those
//! `[browser] brave_sites` lists, which open in Brave, the person's own browser, as does the
//! page shown with `&` (`browser-open-in-brave`).
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.
//!
//! - An address typed, or a link oso opens in a new page, at a listed site opens in Brave at
//!   once, and no page buffer is made.
//! - A page's main frame or new window going to one is stopped by CEF; it opens in Brave if the
//!   person's click or key started it in the page the selected window shows, at most once in
//!   [`BRAVE_GAP`] from pages, and is refused otherwise, the echo area saying so. So a page in
//!   no window, or one loading again after a restart, never starts Brave; nor does a page lent
//!   to an agent just after the agent's act on it (B6c).
//! - Only an `http:` or `https:` address opens in Brave, through `oso-platform`'s opener,
//!   which `open_in_brave` here alone calls; the opener is waited for on a thread of its own.
//!   The spawn log leaves the address out.

use std::thread;
use std::time::{Duration, Instant};

use oso_browser::PageId;
use oso_core::buffer::BufferId;

use super::super::{App, UserEvent};
use super::names::host_of;
use super::sites::Label;
use super::{Echo, Told};

/// The shortest time between two pages' sites opened in Brave: a page whose click went to one
/// cannot open more with the same click.
const BRAVE_GAP: Duration = Duration::from_secs(1);

impl App {
    /// After each event: gives CEF `[browser] brave_sites` while it runs, when they changed.
    pub(super) fn sync_brave_sites(&mut self) {
        let sites = self.configuration.brave_sites();
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        let Some(cef) = &engine.cef else {
            return;
        };
        if engine.brave_sites.as_deref() != Some(sites) {
            cef.set_brave_sites(sites);
            engine.brave_sites = Some(sites.to_vec());
        }
    }

    /// Opens `address` in Brave if its site is listed: true if so, when the caller opens
    /// nothing in oso.
    pub(super) fn sent_to_brave(&mut self, address: &str) -> bool {
        self.sent_to_brave_saying(address, Echo::Shown)
    }

    /// As [`App::sent_to_brave`], the echo area saying it as `echo` says.
    pub(super) fn sent_to_brave_saying(&mut self, address: &str, echo: Echo) -> bool {
        let listed = oso_browser::brave_site(address, self.configuration.brave_sites()).is_some();
        if listed {
            self.start_brave(address, echo);
        }
        listed
    }

    /// A page would have gone to `address`, a listed site, and was stopped: it opens in Brave
    /// after the person's click or key in the page the selected window shows, unless a page's
    /// went less than [`BRAVE_GAP`] ago.
    pub(super) fn page_brave_site(&mut self, page: PageId, address: &str, gesture: bool) {
        log::debug!(
            "the browser's page {page:?} was stopped going to a site for Brave, gesture: {gesture}"
        );
        let now = Instant::now();
        let recent = (self.browser.brave_sent).is_some_and(|sent| now - sent < BRAVE_GAP);
        // A page lent to an agent goes to Brave on no act of the agent's (B6c).
        let guarded = self.page_guarded(page);
        if guarded {
            self.lent_refused(page, "a site for Brave");
        }
        let echo = if self.page_withheld(page) {
            Echo::Withheld
        } else {
            Echo::Shown
        };
        if gesture && !recent && !guarded && self.page_selected(page) {
            self.browser.brave_sent = Some(now);
            self.start_brave(address, echo);
        } else {
            let said = Label::default().site(&shown_host(address));
            let said = said.say(" goes to Brave: refused here");
            self.echo_as(echo, self.noticed(&said));
        }
    }

    /// Whether `page` is the one the selected window shows.
    fn page_selected(&self, page: PageId) -> bool {
        let selected = self.editor.window().buffer();
        let engine = self.browser.engine.borrow();
        (engine.pages.iter()).any(|shown| shown.id == Some(page) && shown.buffer == selected)
    }

    /// `browser-open-in-brave`: opens the address `buffer`'s page shows in Brave.
    pub(super) fn page_in_brave(&mut self, buffer: BufferId) {
        match self.page_address_of(buffer) {
            Some(address) if address.starts_with("http://") || address.starts_with("https://") => {
                self.start_brave(&address, Echo::Shown);
            }
            _ => self.editor.echo("This page cannot open in Brave"),
        }
    }

    /// Opens `address` in Brave on a thread of its own, which says how it went as `echo` says.
    fn start_brave(&mut self, address: &str, echo: Echo) {
        // Its site whole, or none, after the longest of what is said before it.
        let shown = (Label::default()
            .say("Cannot open ")
            .site(&shown_host(address)))
        .say(" in Brave");
        let shown = self.noticed(&shown)["Cannot open ".len()..].to_owned();
        let (url, said, waker) = (address.to_owned(), shown.clone(), self.waker.clone());
        let spawned = thread::Builder::new()
            .name("oso-brave".into())
            .spawn(move || {
                let child = oso_platform::process::open_in_brave(&url);
                let said = crate::app::opener::opened(child, &said);
                waker.send(UserEvent::Browser(Told::Brave { said, echo }));
            });
        let said = match spawned {
            Ok(_) => format!("Opening {shown}"),
            Err(e) => format!("Cannot open {shown}: {e}"),
        };
        self.echo_as(echo, said);
        self.request_redraw();
    }
}

/// The host the echo area names for `address`: its plain one, else "the site".
fn shown_host(address: &str) -> String {
    host_of(address).unwrap_or_else(|| "the site".into())
}
