//! Ending CEF (ADR 0206, "Ending"), on oso's exit and before an `oso-restart` swaps a CEF build
//! in: every page is asked to close, its view taken out once CEF says it closes, until every
//! `OnBeforeClose` has come, at most 1 s (E1); then `CefShutdown`, 35 to 90 ms (E9). On exit,
//! CEF is given time here, as the pump gives none then.
//!
//! Must not depend on: the pages' places or the dev commands; this only ends.
//!
//! - On exit, pages that have not closed by then are left: `CefShutdown` with a browser open
//!   would stop the process, so it is not called, and the process ends with CEF's helpers,
//!   which follow their parent. An `oso-restart` that swaps nothing ends CEF this way too,
//!   once this instance has agreed to exit (B2): until then its pages stay usable, and they
//!   go on if the restart stays.
//! - Before a swap, the pages close as the pump goes on, with no wait on the UI thread, so they
//!   may take longer, 5 s; pages that have not closed by then keep the build from being swapped
//!   in: the restart stays, and the browser runs on. No page gets a browser meanwhile: one made
//!   for a page that closed before the others was never asked to close, and held the restart.
//!   Once CEF has ended, no helper of this instance starts from the swapped bundle.
//! - A page's new window that comes as the pages close, made by CEF or not yet shown by oso,
//!   is closed within the same wait, never shown: its view is the spare one, taken out once
//!   CEF says it closes. CEF does not end while it makes one.
//! - `CefShutdown` itself is not bounded: a call on the main thread cannot be. Its time is
//!   logged before and after, and on a restart's exit written in its exit record as each step's
//!   is (ADR 0296).
//! - Once CEF has ended, Chromium's own records of the pages shown are deleted from its
//!   profile on a thread of their own (ADR 0206, "Chromium's own records"); an exit waits for
//!   that at most [`FORGET_WAIT`], and the next start deletes what is left.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use oso_browser::{Cef, PageId};

use crate::carry::exit_record::{Recorder, Step};

use super::super::App;
use super::{Engine, Phase};

/// How long the pages may take to close on oso's exit, which holds the UI thread (ADR 0206).
const CLOSE_LIMIT: Duration = Duration::from_secs(1);

/// How long the pages may take to close before a swap, while the UI thread goes on (ADR 0206).
pub(in crate::app) const RESTART_CLOSE_LIMIT: Duration = Duration::from_secs(5);

/// How long each wait between CEF's calls is while pages close.
const CLOSE_STEP: Duration = Duration::from_millis(2);

/// How long an exit waits for Chromium's records to go once CEF has ended.
const FORGET_WAIT: Duration = Duration::from_millis(250);

impl App {
    /// On exit: ends CEF if it runs, its pages closed first, each step timed by `exit`
    /// (ADR 0296).
    pub(in crate::app) fn end_browser(&mut self, exit: &mut Recorder) {
        let mut engine = self.browser.engine.borrow_mut();
        let Some(cef) = engine.cef.take() else {
            return;
        };
        match exit.step(Step::BrowserPages, || close_in_time(&mut engine, &cef)) {
            Ok(()) => {
                let forgotten = exit.step(Step::CefShutdown, || shut_down(&mut engine, cef));
                if let Some(forgotten) = forgotten {
                    exit.step(Step::BrowserRecords, || {
                        let _ = forgotten.recv_timeout(FORGET_WAIT);
                    });
                }
            }
            Err(why) => {
                engine.cef = Some(cef);
                log::warn!("the browser did not end: {why}; CefShutdown is not called");
            }
        }
    }

    /// Before an `oso-restart` swaps a CEF build in: asks every page to close, and ends CEF at
    /// once if none is open. False while pages close: the pump runs on, and the swap goes on
    /// once the last has closed ([`App::browser_closed_for_restart`]).
    pub(in crate::app) fn end_browser_for_restart(&mut self) -> bool {
        let mut engine = self.browser.engine.borrow_mut();
        let Some(cef) = &engine.cef else {
            return true;
        };
        if cef.open_pages() > 0 {
            engine.close_all();
            return false;
        }
        if let Some(cef) = engine.cef.take() {
            shut_down(&mut engine, cef);
        }
        if engine.cef.is_some() {
            return false;
        }
        engine.phase = Phase::Ended;
        log::info!("the browser ended for oso-restart");
        true
    }

    /// Whether the browser ended for a restart that has not gone: it starts again only in the
    /// next oso.
    pub(in crate::app) fn browser_ended_for_restart(&self) -> bool {
        matches!(self.browser.engine.borrow().phase, Phase::Ended)
    }

    /// How many pages have not closed yet: CEF may end once none is left.
    pub(in crate::app) fn browser_open_pages(&self) -> usize {
        let engine = self.browser.engine.borrow();
        engine.cef.as_ref().map_or(0, Cef::open_pages)
    }

    /// A restart stays: if it asked the pages to close, those shown open again, as may others.
    pub(in crate::app) fn browser_pages_go_on(&self) {
        self.browser.engine.borrow_mut().go_on();
    }
}

impl Engine {
    /// Whether a page may get a browser now: CEF runs, and the pages were not asked to close.
    pub(super) fn makes_pages(&self) -> bool {
        matches!(self.phase, Phase::Running) && !self.pages_stopped
    }

    /// Pages may get browsers again. The spare view goes, as CEF was told of none: a new one is
    /// set aside.
    fn go_on(&mut self) {
        if std::mem::take(&mut self.pages_stopped) {
            self.popup_spare = None;
        }
    }

    /// Takes out the view of `closing`, a page CEF closes: its page's, or, once new windows
    /// stopped, the spare view, which holds the one page that has none, a new window that came
    /// as the pages closed.
    pub(super) fn take_out(&mut self, closing: PageId) {
        if let Some(page) = self.pages.iter_mut().find(|page| page.id == Some(closing)) {
            page.view = None;
        } else if self.pages_stopped {
            self.popup_spare = None;
        }
    }

    /// Asks every open page to close, once; no page gets a browser after.
    fn close_all(&mut self) {
        self.pages_stopped = true;
        if let Some(cef) = &self.cef {
            cef.set_popup_parent(None);
            for page in self.pages.iter_mut().filter(|page| !page.closing) {
                if let Some(id) = page.id {
                    page.closing = true;
                    cef.close(id);
                }
            }
        }
    }
}

/// Ends CEF, its pages closed, with its time in the log, then starts deleting its records of the
/// pages shown: what it gives hears when they are gone.
fn shut_down(engine: &mut Engine, cef: Cef) -> Option<mpsc::Receiver<()>> {
    if let Some(summary) = engine.times.summary() {
        log::info!("{summary}");
    }
    log::info!("CefShutdown starts");
    let started = Instant::now();
    match cef.shutdown() {
        Ok(()) => {
            log::info!("CefShutdown took {:?}", started.elapsed());
            // No page can be made in it any more.
            engine.popup_spare = None;
            engine.profile.take().and_then(forget_records)
        }
        Err(cef) => {
            log::warn!("CefShutdown was not called, as a page is still open");
            engine.cef = Some(cef);
            None
        }
    }
}

/// Deletes Chromium's own records of the pages shown from `profile`, which CEF no longer runs
/// with, on a thread of its own; what is refused is logged. What it gives hears when it is done.
fn forget_records(profile: PathBuf) -> Option<mpsc::Receiver<()>> {
    let (done, forgotten) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("oso-browser-forget".into())
        .spawn(move || {
            if let Err(why) = super::profile::forget_records(&profile) {
                log::warn!("{why}");
            }
            let _ = done.send(());
        });
    match spawned {
        Ok(_) => Some(forgotten),
        Err(e) => {
            log::warn!("the browser's records are not deleted until its next start: {e}");
            None
        }
    }
}

/// Asks every page to close and lets CEF work until each has, at most [`CLOSE_LIMIT`]: also a
/// page oso was not told of, as a new window CEF made as they closed.
fn close_in_time(engine: &mut Engine, cef: &Cef) -> Result<(), String> {
    cef.set_popup_parent(None);
    engine.pages_stopped = true;
    let mut asked = Vec::new();
    for page in &mut engine.pages {
        if let Some(id) = page.id {
            page.closing = true;
            cef.close(id);
            asked.push(id);
        }
    }
    let started = Instant::now();
    loop {
        cef.do_work();
        for id in cef.open_page_ids() {
            if !asked.contains(&id) {
                log::debug!("the browser's page {id:?}, which oso did not show, is asked to close");
                cef.close(id);
                asked.push(id);
            }
        }
        let closing = cef.closing();
        if !closing.is_empty() {
            log::debug!("the browser's pages {closing:?} close: their views are taken out");
        }
        for id in closing {
            engine.take_out(id);
        }
        if cef.open_pages() == 0 {
            log::info!("the browser's pages closed in {:?}", started.elapsed());
            return Ok(());
        }
        if started.elapsed() >= CLOSE_LIMIT {
            return Err(format!(
                "{} of its pages did not close in {} s",
                cef.open_pages(),
                CLOSE_LIMIT.as_secs()
            ));
        }
        std::thread::sleep(CLOSE_STEP);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Engine, Phase};

    #[test]
    fn no_page_gets_a_browser_while_the_pages_close_for_a_restart() {
        let mut engine = Engine {
            phase: Phase::Running,
            ..Engine::default()
        };
        assert!(engine.makes_pages());
        engine.close_all();
        assert!(!engine.makes_pages(), "one that closed first opens again");
        // The restart stays: the pages go on.
        engine.go_on();
        assert!(engine.makes_pages());
        // CEF ended before the restart stayed: it starts no more in this process.
        engine.close_all();
        engine.phase = Phase::Ended;
        engine.go_on();
        assert!(!engine.makes_pages());
    }
}
