//! Starting CEF ahead of the first page (ADR 0206, "Starting ahead"): for a person who uses the
//! browser, CEF loads and starts once oso has had no input for [`QUIET`], so that their first
//! page does not wait for it, nor a key for its `CefInitialize`.
//!
//! Must not depend on: CEF itself or the pages' views; this only says when CEF starts.
//!
//! - The person uses the browser if `[browser] start` is `"ahead"`, or, unless it says
//!   `"first-page"`, their pages showed an address within [`USED_WITHIN`] (the history). Pages
//!   carried over a restart load CEF as before, and it starts as here while none is shown.
//! - Never while a restart holds the browser, nor while oso leaves.
//! - A start ahead says nothing: no echo, and what fails is logged only. A page that asks for
//!   the browser later says how it goes, as its buffer does.
//! - Once loaded, CEF starts after [`QUIET`] with no input, however long that takes, unless a
//!   page wants it now, shown in a window or an agent's: then as B5c says.

use std::time::{Duration, Instant};

use super::super::App;
use super::{Phase, start};
use crate::config::BrowserStart;

/// How long oso must have had no input before CEF loads or starts ahead (the author's choice).
pub(super) const QUIET: Duration = Duration::from_secs(5);
/// How lately the person's pages must have shown an address for CEF to start ahead.
pub(super) const USED_WITHIN: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// Starting ahead, as the app holds it.
pub(super) struct Ahead {
    /// When this instance began: input counts from here.
    from: Instant,
    /// The history said the browser was not used lately: CEF waits for a page.
    declined: bool,
    /// CEF was loaded with no page wanting it: what fails is logged only, while none does.
    pub(super) silent: bool,
}

impl Ahead {
    pub(super) fn new() -> Self {
        Self {
            from: Instant::now(),
            declined: false,
            silent: false,
        }
    }
}

impl App {
    /// Whether a page wants CEF now: one shown in a window, or an agent's.
    pub(super) fn browser_wanted_now(&self) -> bool {
        let shows = |buffer| {
            (std::iter::once(self.editor.window()).chain(self.editor.windows()))
                .any(|window| window.buffer() == buffer)
        };
        let engine = self.browser.engine.borrow();
        (engine.pages.iter()).any(|page| !page.gone && (page.agent.is_some() || shows(page.buffer)))
    }

    /// When oso will have had no input for [`QUIET`].
    pub(super) fn browser_quiet_at(&self) -> Instant {
        self.browser.input_at.unwrap_or(self.browser.ahead.from) + QUIET
    }

    /// Whether CEF may load ahead now, as far as `[browser] start` and the history tell:
    /// `None` while the history is still being read.
    fn browser_used(&mut self) -> Option<bool> {
        match self.configuration.browser_start() {
            Some(BrowserStart::Ahead) => Some(true),
            Some(BrowserStart::FirstPage) => Some(false),
            None if self.browser.ahead.declined => Some(false),
            None => {
                let used = self.browser.history.visited_within(USED_WITHIN)?;
                if !used {
                    log::info!("the browser was not used lately: it starts with the first page");
                    self.browser.ahead.declined = true;
                }
                Some(used)
            }
        }
    }

    /// When the loop must wake to load CEF ahead: once input has paused, while CEF is off and
    /// may start ahead; none after.
    pub(super) fn browser_ahead_deadline(&self) -> Option<Instant> {
        let may = match self.configuration.browser_start() {
            Some(BrowserStart::Ahead) => true,
            Some(BrowserStart::FirstPage) => false,
            None => !self.browser.ahead.declined,
        };
        if !may || !matches!(self.browser.engine.borrow().phase, Phase::Off) {
            return None;
        }
        let at = self.browser_quiet_at();
        (at > Instant::now()).then_some(at)
    }

    /// Before the loop waits, with no restart holding the browser: loads CEF ahead if the
    /// person uses it and input has paused, saying nothing.
    pub(super) fn start_browser_ahead(&mut self) {
        let off = matches!(self.browser.engine.borrow().phase, Phase::Off);
        if !off || Instant::now() < self.browser_quiet_at() || self.browser_used() != Some(true) {
            return;
        }
        // Nor before the person said whether their own extensions may load (ADR 0311).
        let Some(own) = self.own_extensions_ready(false) else {
            return;
        };
        log::info!("the browser starts ahead of its first page");
        self.browser.ahead.silent = true;
        self.browser.engine.borrow_mut().phase = Phase::Loading;
        start::load(
            &self.waker,
            Instant::now(),
            self.browser.install.own(),
            self.instance_before(),
            super::start::Extensions {
                names: self.configuration.browser_extensions().to_vec(),
                own,
            },
        );
    }

    /// Whether what CEF's start says is to be kept from the person: it started ahead, and no
    /// page wants it yet.
    pub(super) fn browser_start_silent(&self) -> bool {
        self.browser.ahead.silent && !self.browser_wanted_now()
    }
}
