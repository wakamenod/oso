//! Rolling back and swapping (ADR 0206, B7b; ADR 0212, step 3), on the UI thread: asking
//! whether to roll back from what oso installed last, named as the install's note names it;
//! preparing the person's rollback on a thread of its own; and what the restart's thread runs
//! before the new instance starts, the swap.
//!
//! Must not depend on: files or processes; oso-browser's updater touches them.

use std::sync::Arc;
use std::time::Duration;

use oso_browser::update;

use super::offer::named_installed;
use super::{Event, browser_dir};
use crate::app::browser::{RESTART_CLOSE_LIMIT, Told};
use crate::app::{App, UserEvent};
use crate::carry::going::{Before, Undo};
use crate::commands::browser::ROLLBACK_CONFIRMED;

/// How long the restart's thread waits for the UI thread to end CEF before a swap: the pages'
/// [`RESTART_CLOSE_LIMIT`], `CefShutdown`, and room for the UI thread to come round.
const END_FOR_SWAP: Duration = Duration::from_secs(10);
const _: () = assert!(END_FOR_SWAP.as_secs() >= 2 * RESTART_CLOSE_LIMIT.as_secs());

impl App {
    /// `browser-rollback`: asks whether to roll back from what oso installed last, named.
    pub(super) fn ask_rollback(&mut self) {
        let named = self.browser.install.installed.as_deref().map_or_else(
            || "the build oso installed last".to_owned(),
            |version| named_installed(version).1,
        );
        let asked = self.editor.ask(
            format!("Roll back from {named}, never install it again, and restart?"),
            ROLLBACK_CONFIRMED,
        );
        if let Err(e) = asked {
            self.editor.error(format!("Nothing was rolled back: {e}"));
        }
    }

    /// Prepares the person's rollback on a thread of its own.
    pub(super) fn start_rollback(&mut self) {
        let (Some(browser), Some(app)) = (browser_dir(), update::own_bundle()) else {
            self.editor
                .message("Browser: this oso is not an installed oso.app; nothing is rolled back");
            return;
        };
        let waker = self.waker.clone();
        let started = std::thread::Builder::new()
            .name("oso-browser-rollback".into())
            .spawn(move || {
                let result = update::roll_back(&browser, &app);
                waker.send(UserEvent::Browser(Told::Install(Event::RolledBack(result))));
            });
        if let Err(e) = started {
            self.editor
                .error(format!("Browser: the rollback did not start: {e}"));
        }
    }

    /// What the restart's thread runs before the new instance starts: the swap of a staged
    /// build, or of the build before for a rollback, undone if this instance stays. Only for a
    /// swap that happens does it ask the UI thread to end CEF first, and wait for it: no helper
    /// of this instance may start from the swapped bundle (ADR 0206, B2).
    pub(in crate::app) fn browser_swap(&self) -> Option<Before> {
        let (browser, app) = (browser_dir()?, update::own_bundle()?);
        let waker = self.waker.clone();
        Some(Before(Arc::new(move || {
            let end_cef = || {
                let (reply, ended) = std::sync::mpsc::channel();
                waker.send(UserEvent::Browser(Told::EndForSwap(reply)));
                ended
                    .recv_timeout(END_FOR_SWAP)
                    .map_err(|_| "the browser did not end".to_owned())?
            };
            Ok(update::swap_in(&browser, &app, end_cef)?
                .map(|swapped| Box::new(move || swapped.undo()) as Undo))
        })))
    }
}
