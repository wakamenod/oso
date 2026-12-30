//! The browser's updater (ADR 0206, step B7) on a thread of its own, `oso-browser-update`: about
//! once a day, and when `browser-update-check` asks, it runs `oso_browser::update::check` on
//! `browser/` under the state directory, then looks for new versions of the extensions
//! (`extensions`, B5), and, in a dist, for a newer dist (`app`, ADR 0212). It sends what all of
//! them found at once, at the end, to the UI thread, which says it in `*Messages*`, a dist's
//! answer last, as the echo area keeps the last line; how far it is with a build it fetches is sent
//! as it goes, which the header says (`shown`). `asks` holds what the person asked and is not answered yet.
//! A dist's check that failed is tried again by itself, quietly ([`DistRetry`]).
//! Never on the UI thread: a check waits for curl and tar for minutes. At its start, and after each
//! check, it also sends what `install` asks the person about.
//!
//! Must not depend on: other editor state than the command's ask, `[browser] update` and the
//! messages; the thread only checks and sends.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use oso_browser::update::{self, Progress, Report};

use super::browser::Told;
use super::{App, UserEvent, Waker};

mod app;
mod asks;
mod extensions;
mod install;
mod shown;
mod theme_font;

use app::{AppChecked, Failure};
use asks::Asks;
use extensions::ExtensionsChecked;
pub(super) use install::{BrowserInstall, Event as InstallEvent};
pub(super) use shown::Mark;
pub(super) use theme_font::{Event as FontEvent, ThemeFont};

/// How long after start the first look waits, to keep off the start's work.
const FIRST_WAIT: Duration = Duration::from_secs(5 * 60);
/// How often the thread wakes to see whether a check is due.
const WAKE: Duration = Duration::from_secs(3600);
/// How long after a check that read the list the next one is due.
const DAILY: Duration = Duration::from_secs(24 * 3600);
/// How long after a check that failed the next one is due.
const RETRY: Duration = Duration::from_secs(3 * 3600);
/// How many times a dist is downloaded, some hundreds of megabytes, from one look to the next: one
/// that is refused would be refused again.
const MOST_DOWNLOADS: u32 = 2;
/// After how many days a build left behind is said louder (ADR 0206).
const LOUDER_AFTER_DAYS: u64 = 7;
/// The file whose time says when a check last read the list, in `browser/`.
const STAMP: &str = "last-check";

/// What a check for a CEF build found.
#[derive(Debug)]
struct Checked {
    /// Whether `browser-update-check` asked for it.
    asked: bool,
    result: Result<Report, String>,
}

/// What one look found, all of it, sent to the UI thread once it ended.
#[derive(Debug)]
pub struct Looked {
    /// `None` when only the dist's check was tried again.
    cef: Option<Checked>,
    /// `None` then, too, and without a state directory.
    extensions: Option<ExtensionsChecked>,
    /// `None` when this oso is not a dist.
    app: Option<AppChecked>,
}

/// How the UI says a line of what a look found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Say {
    /// In `*Messages*` only.
    Note,
    /// In the echo area too.
    Message,
    /// There too, as an error (ADR 0301).
    Error,
}

impl Say {
    /// Something found, `aloud` or in `*Messages*` only.
    fn found(aloud: bool) -> Self {
        if aloud { Self::Message } else { Self::Note }
    }

    /// Something that failed or was refused, `aloud` or in `*Messages*` only.
    fn failed(aloud: bool) -> Self {
        if aloud { Self::Error } else { Self::Note }
    }
}

/// What the UI thread asks of the updater's.
#[derive(Debug)]
enum Ask {
    /// `browser-update-check`, or `dist-update-check`.
    Check,
    /// Something for a theme's font (ADR 0377).
    Font(theme_font::Job),
}

/// The updater's thread, as the UI thread holds it.
pub(super) struct BrowserUpdates {
    asks: mpsc::Sender<Ask>,
    /// What was asked of it and is not answered yet.
    asked: Asks,
    /// Whether the daily look is on, as `[browser] update` says.
    daily: Arc<AtomicBool>,
    /// The extensions `[browser] extensions` names, for the next look (B5).
    extensions: Arc<Mutex<Vec<String>>>,
}

/// Starts the updater's thread, which ends once the event loop is gone. `None` if it could
/// not start, which the log says.
pub(super) fn start(waker: &Waker) -> Option<BrowserUpdates> {
    let (asks, asked) = mpsc::channel();
    let daily = Arc::new(AtomicBool::new(true));
    let extensions = Arc::new(Mutex::new(Vec::new()));
    let (waker, on, names) = (waker.clone(), Arc::clone(&daily), Arc::clone(&extensions));
    let started = std::thread::Builder::new()
        .name("oso-browser-update".into())
        .spawn(move || {
            until_ended(
                asked,
                |asked| run(asked, &on, &names, &waker),
                || {
                    waker.send(UserEvent::Browser(Told::UpdaterEnded));
                },
            );
        });
    match started {
        Ok(_) => Some(BrowserUpdates {
            asks,
            asked: Asks::default(),
            daily,
            extensions,
        }),
        Err(e) => {
            log::warn!("the browser's updater did not start: {e}");
            None
        }
    }
}

/// Calls what it holds when it is dropped, also by a panic.
struct AtEnd<F: FnMut()>(F);

impl<F: FnMut()> Drop for AtEnd<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// Runs `run` on `asks`, then calls `ended`, also when `run` panics. `asks` goes first, so that an
/// ask made once `ended` was heard fails to send, rather than waiting for no one.
fn until_ended(
    asks: mpsc::Receiver<Ask>,
    run: impl FnOnce(&mpsc::Receiver<Ask>),
    ended: impl FnMut(),
) {
    let _at_end = AtEnd(ended);
    // A local made after `_at_end` is dropped before it; a parameter would be after.
    let asks = asks;
    run(&asks);
}

/// The thread: waits for an ask or a wake, and checks when asked or due: CEF, then the
/// extensions `names` names.
fn run(asks: &mpsc::Receiver<Ask>, daily: &AtomicBool, names: &Mutex<Vec<String>>, waker: &Waker) {
    let browser = oso_platform::privacy::state_dir().map(|dir| dir.join("browser"));
    // Before anything can swap another executable to the path this process came from.
    let own = update::own_identity();
    let mut failed_at = None;
    let mut dist = DistRetry::default();
    let mut wait = FIRST_WAIT;
    // At start: a build that never started is rolled back, and one waiting is asked about.
    if let Some(browser) = &browser
        && !waker.send(UserEvent::Browser(Told::Install(install::found(
            browser,
            Some(own),
        ))))
    {
        return;
    }
    // What came for a font during a look, in order.
    let mut fonts = VecDeque::new();
    loop {
        let ask = fonts
            .pop_front()
            .map_or_else(|| asks.recv_timeout(wait), Ok);
        let asked = match ask {
            Ok(Ask::Check) => true,
            Ok(Ask::Font(job)) => {
                let send = |told| waker.send(UserEvent::Browser(told));
                if !theme_font::work(job, browser.as_deref(), &send) {
                    return;
                }
                continue;
            }
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        wait = WAKE;
        let now = SystemTime::now();
        let checked_at = browser.as_deref().and_then(stamp);
        let daily = daily.load(Ordering::Relaxed);
        let whole = asked || (daily && due(checked_at, failed_at, now));
        if !(whole || (daily && dist.due(now))) {
            continue;
        }
        // Heard once the event loop is gone too, when no one is left to tell.
        let tell = |progress| {
            waker.send(UserEvent::Browser(Told::Progress(progress)));
        };
        let mut looked = Looked {
            cef: whole.then(|| Checked {
                asked,
                result: check(browser.as_deref(), now, asked, &|p| tell(Some(p))),
            }),
            extensions: None,
            app: None,
        };
        if let Some(browser) = &browser {
            if whole {
                // CEF's is over, whatever came of it.
                tell(None);
                let names = names.lock().unwrap_or_else(PoisonError::into_inner).clone();
                looked.extensions = Some(extensions::check(browser, &names, asked, now));
            }
            looked.app = app::check(browser, asked, now, &|p| tell(Some(p)));
        }
        let failure = looked.app.as_ref().and_then(AppChecked::failure);
        dist.looked(whole, failure, now);
        let mut fetched = false;
        if let Some(cef) = &looked.cef {
            failed_at = cef.result.is_err().then_some(now);
            fetched = cef.result.as_ref().is_ok_and(|r| r.fetched.is_some());
        }
        fonts.extend(looked.answer(asks));
        if !waker.send(UserEvent::Browser(Told::Update(Box::new(looked)))) {
            return;
        }
        if fetched
            && let Some(browser) = &browser
            && !waker.send(UserEvent::Browser(Told::Install(install::found(
                browser, None,
            ))))
        {
            return;
        }
    }
}

impl Looked {
    /// Makes a daily look in a dist the answer to an ask that came during it: there it looks as
    /// an asked one does. Elsewhere the ask stays in `asks` and gets a look of its own, as the
    /// daily one may not read the token (ADR 0271, decision 7), and a dist's check tried again
    /// looked for no CEF build. Gives what else was asked meanwhile, for a font.
    fn answer(&mut self, asks: &mpsc::Receiver<Ask>) -> Vec<Ask> {
        let Some(cef) = &mut self.cef else {
            return Vec::new();
        };
        if cef.asked || self.app.is_none() {
            return Vec::new();
        }
        let (checks, fonts): (Vec<_>, Vec<_>) =
            asks.try_iter().partition(|ask| matches!(ask, Ask::Check));
        if checks.is_empty() {
            return fonts;
        }
        cef.asked = true;
        if let Some(extensions) = &mut self.extensions {
            extensions.asked = true;
        }
        if let Some(app) = &mut self.app {
            app.asked = true;
        }
        fonts
    }

    /// Whether it answers an ask.
    fn answers(&self) -> bool {
        self.cef.as_ref().is_some_and(|cef| cef.asked)
    }

    /// What the UI says of it: each line, and how. A dist's answer comes last, as the echo area keeps the last: before CEF's,
    /// it would be covered by "CEF … is the newest", which reads as the answer.
    fn said(&self) -> Vec<(Say, String)> {
        let Some(cef) = &self.cef else {
            return self.app.iter().flat_map(app::said_again).collect();
        };
        let mut lines = said(cef);
        lines.extend(self.extensions.iter().flat_map(extensions::said));
        lines.extend(self.app.iter().flat_map(app::said));
        lines
    }
}

/// Runs a check in `browser`, `asked` for by the person or not, which tells `tell` how far it is
/// with a build it fetches, and marks the time once it read
/// the list.
fn check(
    browser: Option<&Path>,
    now: SystemTime,
    asked: bool,
    tell: &dyn Fn(Progress),
) -> Result<Report, String> {
    let browser = browser.ok_or("oso has no state directory")?;
    let report = update::check(browser, now, asked, tell).map_err(|e| e.to_string())?;
    if let Err(e) = fs::write(browser.join(STAMP), "") {
        log::warn!("the browser's updater could not mark its check: {e}");
    }
    Ok(report)
}

/// When a check last read the list, by its stamp's time.
fn stamp(browser: &Path) -> Option<SystemTime> {
    let path: PathBuf = browser.join(STAMP);
    fs::symlink_metadata(path).ok()?.modified().ok()
}

/// Whether a check is due at `now`: a day after the last that read the list, but not within
/// [`RETRY`] of one that failed. A time ahead of `now`, as after the clock went back, makes
/// one due.
fn due(checked_at: Option<SystemTime>, failed_at: Option<SystemTime>, now: SystemTime) -> bool {
    let retry_waits = failed_at.is_some_and(|at| since(at, now) < RETRY);
    let daily_due = checked_at.is_none_or(|at| since(at, now) >= DAILY);
    !retry_waits && daily_due
}

/// How long ago `at` was at `now`: [`DAILY`] for a time ahead of it.
fn since(at: SystemTime, now: SystemTime) -> Duration {
    now.duration_since(at).unwrap_or(DAILY)
}

/// When a dist's check that failed is tried again, without CEF's and the extensions': [`RETRY`]
/// after it, as long as this process runs. One that downloaded a dist and failed is tried again
/// only until [`MOST_DOWNLOADS`], then the next whole look tries it.
#[derive(Debug, Default)]
struct DistRetry {
    failed_at: Option<SystemTime>,
    /// How many downloads failed since the last whole look began.
    downloads: u32,
}

impl DistRetry {
    /// A look at `now`, a `whole` one or the dist's check alone, ended with `failure`, if any.
    fn looked(&mut self, whole: bool, failure: Option<Failure>, now: SystemTime) {
        if whole {
            self.downloads = 0;
        }
        self.downloads += u32::from(failure == Some(Failure::Download));
        let again = failure.is_some() && self.downloads < MOST_DOWNLOADS;
        self.failed_at = again.then_some(now);
    }

    fn due(&self, now: SystemTime) -> bool {
        self.failed_at.is_some_and(|at| since(at, now) >= RETRY)
    }
}

/// What the UI says of the self-built build a dev install did not fetch, of the expired line of
/// the one it holds, and of the token's last days (ADR 0271), from `report` of a check the
/// person `asked` for or not.
fn said_of_self(asked: bool, report: &Report) -> Vec<(Say, String)> {
    let mut said = Vec::new();
    if let Some(why) = &report.self_not_fetched {
        said.push((Say::failed(asked), format!("Browser: {why}")));
    }
    if let Some((version, days)) = &report.self_expired {
        said.push((
            Say::found(*days >= LOUDER_AFTER_DAYS),
            format!(
                "Browser: the line for this oso's CEF {version}, built by oso's maintainers, expired {days} days ago; it is kept, and a rebuild of oso from main brings its renewal"
            ),
        ));
    }
    if let Some(days) = report.token_days {
        said.push((
            Say::Note,
            if days <= 0 {
                "Browser: the token for the private repository of dists has expired; make a new one (docs/user/daily-use.md)".to_owned()
            } else {
                format!(
                    "Browser: the token for the private repository of dists expires in {days} days; make a new one (docs/user/daily-use.md)"
                )
            },
        ));
    }
    said
}

/// What the UI says of `checked`: each line, and how.
fn said(checked: &Checked) -> Vec<(Say, String)> {
    let report = match &checked.result {
        Ok(report) => report,
        Err(why) => {
            return vec![(
                Say::failed(checked.asked),
                format!("Browser: looking for a CEF update failed: {why}"),
            )];
        }
    };
    let mut said = Vec::new();
    if report.broken_lines > 0 {
        said.push((
            Say::Note,
            format!(
                "Browser: {} lines of the CEF builds list were not understood and were skipped",
                report.broken_lines
            ),
        ));
    }
    if let Some(why) = &report.failed {
        said.push((Say::Error, format!("Browser: a CEF update failed: {why}")));
    }
    if let Some(version) = &report.fetched {
        said.push((
            Say::Message,
            format!("Browser: CEF {version} was downloaded and verified; it waits to be installed"),
        ));
    }
    if let (Some(kept), Some((newest, days))) = (&report.kept, &report.behind) {
        let louder = *days >= LOUDER_AFTER_DAYS;
        said.push((
            Say::found(louder),
            if report.whole_app && louder {
                format!(
                    "Browser: this oso's CEF {kept} has been behind for {days} days, and gets no more of Chromium's fixes; a newer oso build brings CEF {newest}"
                )
            } else if report.whole_app {
                format!("Browser: CEF {newest} is newer than this oso's {kept}; a newer oso build brings it")
            } else if louder {
                format!(
                    "Browser: CEF {kept} has been behind for {days} days, and gets no more of Chromium's fixes; CEF {newest} has them"
                )
            } else {
                format!("Browser: CEF {newest} is newer than {kept}")
            },
        ));
    }
    said.extend(said_of_self(checked.asked, report));
    if let Some(version) = &report.beyond {
        said.push((
            Say::Note,
            format!(
                "Browser: the newest CEF, {version}, no longer serves the API version this oso was built for ({}); update oso to keep getting CEF's fixes",
                oso_browser::API_VERSION
            ),
        ));
    }
    if checked.asked && said.is_empty() {
        said.push((
            Say::Message,
            match &report.kept {
                Some(kept) => format!("Browser: CEF {kept} is the newest build for this oso"),
                None => "Browser: no CEF build serves this oso yet".to_owned(),
            },
        ));
    }
    if let (true, Some(sha)) = (checked.asked, &report.self_built) {
        said.push((
            Say::Note,
            format!(
                "Browser: this oso's CEF was built by oso's maintainers, not taken from Spotify's CDN (ADR 0266); its tarball's SHA-256 is {sha}"
            ),
        ));
    }
    said
}

impl App {
    /// After each event: asks the updater for a check if a command `asked`, unless one it asked
    /// for still runs, saying so, and tells it whether `[browser] update` keeps the daily look on.
    pub(super) fn sync_browser_update(&mut self, asked: bool) {
        let Some(updates) = &mut self.browser.updates else {
            if asked {
                self.editor
                    .message("Browser: the updater is not running; the log says why");
            }
            return;
        };
        let daily = self.configuration.browser_daily_check();
        updates.daily.store(daily, Ordering::Relaxed);
        let names = self.configuration.browser_extensions();
        let mut kept = (updates.extensions.lock()).unwrap_or_else(PoisonError::into_inner);
        if kept.as_slice() != names {
            *kept = names.to_vec();
        }
        drop(kept);
        if !asked {
            return;
        }
        let (said, send) = updates.asked.ask(self.browser.install.in_dist());
        if send && updates.asks.send(Ask::Check).is_err() {
            updates.asked.stopped();
            self.editor.message("Browser: the updater has stopped");
        } else {
            self.editor.message(said);
        }
    }

    /// The updater's thread is as far with a build as `progress` says, or fetches none now.
    pub(super) fn browser_update_progressed(&mut self, progress: Option<Progress>) {
        let Some(updates) = &mut self.browser.updates else {
            return;
        };
        if let Some(said) = updates.asked.progressed(progress) {
            self.editor.message(said);
        }
        self.request_redraw();
    }

    /// The updater's thread ended while oso runs, as by a panic.
    pub(super) fn browser_updater_ended(&mut self) {
        // What the header said of it goes.
        self.request_redraw();
        self.theme_font_updater_ended();
        if let Some(updates) = &mut self.browser.updates
            && updates.asked.stopped()
        {
            self.editor
                .error("Browser: the updater stopped before its check ended; the log says why");
        }
    }

    /// The updater's thread ended a look.
    pub(super) fn browser_update_checked(&mut self, looked: &Looked) {
        if let Some(updates) = &mut self.browser.updates {
            updates.asked.ended(looked.answers());
        }
        if let Some(build) = looked.app.as_ref().and_then(AppChecked::waiting) {
            self.browser.install.offer_app(build.clone());
        }
        for (say, text) in looked.said() {
            match say {
                Say::Note => self.editor.note(text),
                Say::Message => self.editor.message(text),
                Say::Error => self.editor.error(text),
            }
        }
        // What the header said of it goes, also when nothing is said.
        self.request_redraw();
    }
}

#[cfg(test)]
#[path = "browser_update_tests.rs"]
mod tests;
