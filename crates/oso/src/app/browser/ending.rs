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
//! - Before a swap, the pages close as the pump goes on, with no wait on the UI thread; pages
//!   that have not closed in 1 s keep the build from being swapped in: the restart stays, and
//!   the browser runs on. Once CEF has ended, no helper of this instance starts from the
//!   swapped bundle.
//! - `CefShutdown` itself is not bounded: a call on the main thread cannot be. Its time is
//!   logged before and after.

use std::time::{Duration, Instant};

use oso_browser::Cef;

use super::super::App;
use super::{Engine, Phase};

/// How long the pages may take to close (ADR 0206).
pub(in crate::app) const CLOSE_LIMIT: Duration = Duration::from_secs(1);

/// How long each wait between CEF's calls is while pages close.
const CLOSE_STEP: Duration = Duration::from_millis(2);

impl App {
    /// On exit: ends CEF if it runs, its pages closed first.
    pub(in crate::app) fn end_browser(&mut self) {
        let mut engine = self.browser.engine.borrow_mut();
        let Some(cef) = engine.cef.take() else {
            return;
        };
        match close_in_time(&mut engine, &cef) {
            Ok(()) => shut_down(&mut engine, cef),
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

    /// Whether every page has closed, so that CEF may end.
    pub(in crate::app) fn browser_pages_closed(&self) -> bool {
        let engine = self.browser.engine.borrow();
        engine.cef.as_ref().is_none_or(|cef| cef.open_pages() == 0)
    }
}

/// Ends CEF, its pages closed, with its time in the log.
fn shut_down(engine: &mut Engine, cef: Cef) {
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
        }
        Err(cef) => {
            log::warn!("CefShutdown was not called, as a page is still open");
            engine.cef = Some(cef);
        }
    }
}

/// Asks every page to close and lets CEF work until each has, at most [`CLOSE_LIMIT`].
fn close_in_time(engine: &mut Engine, cef: &Cef) -> Result<(), String> {
    cef.set_popup_parent(None);
    for page in &mut engine.pages {
        if let Some(id) = page.id {
            page.closing = true;
            cef.close(id);
        }
    }
    let started = Instant::now();
    loop {
        cef.do_work();
        let closing = cef.closing();
        if !closing.is_empty() {
            log::debug!("the browser's pages {closing:?} close: their views are taken out");
        }
        for page in &mut engine.pages {
            if page.id.is_some_and(|id| closing.contains(&id)) {
                page.view = None;
            }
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
