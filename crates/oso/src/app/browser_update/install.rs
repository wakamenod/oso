//! Installing a verified CEF build and rolling one back (ADR 0206, step B7b), on the UI
//! thread: asking the person, as "Updates and signing" says (the one question that opens from a
//! background result, amending ADR 0072), only once oso's window has the keyboard and nothing
//! was typed for [`IDLE`], with keys in its first [`DEAF`] and key repeats dropped; then the
//! staging thread, `oso-browser-install`, and the restart that swaps the staged copy in. What
//! the updater's thread found at start (a rollback, a build waiting) comes here too.
//!
//! Must not depend on: files or processes; the threads and oso-browser's updater touch them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_browser::update::{self, Identity, Step, Waiting};
use oso_core::editor::BrowserRequest;
use oso_core::minibuffer::{Kind, PromptId};

use crate::app::browser::Told;
use crate::app::{App, UserEvent};
use crate::carry::going::{Before, Undo};
use crate::commands::browser::INSTALL_ANSWER;

/// How long the person must have typed nothing before the question opens on its own.
const IDLE: Duration = Duration::from_secs(3);
/// How long after the question opens keys are dropped, so that typing under way answers
/// nothing.
const DEAF: Duration = Duration::from_millis(500);
/// How long what the list said for the question stands before it is fetched again.
const FRESH: Duration = Duration::from_secs(600);

/// What the install's threads send the UI thread.
#[derive(Debug)]
pub enum Event {
    /// What the updater found at start or after a check: lines to say, and the version waiting.
    Found {
        said: Vec<String>,
        waiting: Option<String>,
        /// Whether this oso is a distribution, updated as a whole app (ADR 0205), when looked
        /// at.
        whole_app: Option<bool>,
        /// At start: this process's executable, read before any swap.
        own: Option<Option<Identity>>,
    },
    /// The list fetched for the question gave the build waiting, or why not.
    Confirmed(Result<Waiting, String>),
    /// Staging reached `Step`.
    Step(Step),
    /// Staging ended: the version staged, or why not.
    Staged(Result<String, String>),
    /// The person's rollback was prepared: the version rolled back from, or why not.
    RolledBack(Result<String, String>),
}

/// The install, as the UI thread holds it.
#[derive(Default)]
pub(in crate::app) struct BrowserInstall {
    /// The version waiting, to ask about.
    offered: Option<String>,
    /// What the list fetched for the question gave it, and when.
    confirmed: Option<(Waiting, Instant)>,
    /// The list is being fetched for the question.
    confirming: bool,
    /// The list could not be fetched, or did not give the build: not asked on its own until
    /// the next check.
    unreachable: bool,
    /// The versions the person said `no` to in this instance: not asked on their own again.
    declined: Vec<String>,
    /// The question, while open.
    open: Option<Opened>,
    /// A command asked for the question: it opens at once.
    asked: bool,
    /// This oso is a distribution, updated as a whole app: no CEF build is installed by itself
    /// (ADR 0205).
    whole_app: bool,
    /// The version being staged, and the step it reached.
    staging: Option<(String, Option<Step>)>,
    /// This process's executable as read at start, before any swap, for the loader's
    /// [`update::startup`].
    own: Option<Identity>,
    /// How many keys and texts the dispatcher had received, and when that last changed.
    received: u64,
    typed_at: Option<Instant>,
}

/// The question, while open.
struct Opened {
    prompt: PromptId,
    at: Instant,
    waiting: Waiting,
}

/// `browser/` under the state directory.
fn browser_dir() -> Option<PathBuf> {
    oso_platform::privacy::state_dir().map(|dir| dir.join("browser"))
}

impl BrowserInstall {
    /// This process's executable as read at start, before any swap: what the browser's loader
    /// gives [`update::startup`] before it loads CEF.
    pub(in crate::app) fn own(&self) -> Option<Identity> {
        self.own
    }
}

impl App {
    /// A thread of the install sent `event`.
    pub(in crate::app) fn browser_install_event(&mut self, event: Event) {
        match event {
            Event::Found {
                said,
                waiting,
                whole_app,
                own,
            } => {
                if let Some(own) = own {
                    self.browser.install.own = own;
                }
                if let Some(whole_app) = whole_app {
                    self.browser.install.whole_app = whole_app;
                }
                for line in said {
                    self.editor.message(line);
                }
                if waiting.is_some() {
                    self.browser.install.offered = waiting;
                    self.browser.install.unreachable = false;
                }
            }
            Event::Confirmed(result) => self.install_confirmed(result),
            Event::Step(step) => {
                if let Some((version, at)) = &mut self.browser.install.staging {
                    *at = Some(step);
                    self.editor
                        .echo(format!("Browser: installing CEF {version}: {step}…"));
                }
            }
            Event::Staged(result) => {
                let step = self
                    .browser
                    .install
                    .staging
                    .take()
                    .and_then(|(_, step)| step);
                match result {
                    Ok(version) => {
                        self.browser.install.offered = None;
                        self.editor.message(format!(
                            "Browser: CEF {version} is signed and checked in oso.app.new; restarting to install it"
                        ));
                        self.begin_restart();
                    }
                    Err(why) => {
                        let at = step.map_or_else(String::new, |s| format!(" while {s}"));
                        self.editor.message(format!(
                            "Browser: installing CEF failed{at}: {why}; oso.app is unchanged"
                        ));
                    }
                }
            }
            Event::RolledBack(Ok(version)) => {
                self.editor.message(format!(
                    "Browser: CEF {version} will not be installed again; restarting to roll back from it"
                ));
                self.begin_restart();
            }
            Event::RolledBack(Err(why)) => {
                self.editor
                    .message(format!("Browser: nothing was rolled back: {why}"));
            }
        }
        self.request_redraw();
    }

    /// After each event: takes what commands asked of an install in `requests`, and notes a
    /// question closed with no answer, as by `C-g`.
    pub(in crate::app) fn sync_browser_install(&mut self, requests: &[BrowserRequest]) {
        // Other text than `yes` or `no` asks again: the question closed, but was not declined.
        let answered = requests.iter().any(|request| {
            matches!(
                request,
                BrowserRequest::InstallAnswer(_) | BrowserRequest::InstallQuestion
            )
        });
        for request in requests {
            match request {
                BrowserRequest::InstallQuestion => self.browser.install.asked = true,
                BrowserRequest::InstallAnswer(yes) => self.install_answered(*yes),
                BrowserRequest::RollBack => self.start_rollback(),
                BrowserRequest::AddressPrompt { .. }
                | BrowserRequest::Open(_)
                | BrowserRequest::Go { .. }
                | BrowserRequest::ExtensionPrompt
                | BrowserRequest::ExtensionPage(_)
                | BrowserRequest::Stop(_)
                | BrowserRequest::ClearHistory
                | BrowserRequest::Hints { .. }
                | BrowserRequest::HintKey(_)
                | BrowserRequest::HintBack
                | BrowserRequest::HintCancel
                | BrowserRequest::PageAnswer { .. }
                | BrowserRequest::PageText(_)
                | BrowserRequest::FollowPageLink { .. }
                | BrowserRequest::UpdateCheck
                | BrowserRequest::Reload(_)
                | BrowserRequest::Back(_)
                | BrowserRequest::Forward(_)
                | BrowserRequest::CopyAddress(_)
                | BrowserRequest::Edit { .. }
                | BrowserRequest::OpenInBrave(_)
                | BrowserRequest::Lend(_)
                | BrowserRequest::EndLoan(_)
                | BrowserRequest::LendTo(_)
                | BrowserRequest::LendConfirmed
                | BrowserRequest::AgentSitesPrompt
                | BrowserRequest::ForgetAgentSite(_)
                | BrowserRequest::QuoteNext => {}
            }
        }
        let closed = self
            .browser
            .install
            .open
            .as_ref()
            .is_some_and(|open| !self.editor.prompts().iter().any(|p| p.id() == open.prompt));
        // Taken also when it asks again, or the next event would take it for a decline.
        if closed
            && let Some(open) = self.browser.install.open.take()
            && !answered
        {
            self.declined(&open.waiting);
        }
    }

    /// The person answered the question.
    fn install_answered(&mut self, yes: bool) {
        let Some(open) = self.browser.install.open.take() else {
            self.editor
                .message("Nothing was asked: M-x browser-update-install asks");
            return;
        };
        if yes {
            self.start_staging(open.waiting);
        } else {
            self.declined(&open.waiting);
        }
    }

    fn declined(&mut self, waiting: &Waiting) {
        self.browser.install.declined.push(waiting.version.clone());
        self.editor.message(format!(
            "Browser: CEF {} stays waiting; M-x browser-update-install asks again",
            waiting.version
        ));
    }

    /// Before waiting: notes whether the person typed, and opens the question when it is due.
    pub(in crate::app) fn browser_install_due(&mut self) {
        let received = self.dispatcher.received();
        if received != self.browser.install.received || self.browser.install.typed_at.is_none() {
            self.browser.install.received = received;
            self.browser.install.typed_at = Some(Instant::now());
        }
        let install = &self.browser.install;
        if install.open.is_some() {
            return;
        }
        let asked = install.asked;
        if asked && install.staging.is_some() {
            self.browser.install.asked = false;
            self.editor
                .message("Browser: a CEF build is being installed");
            return;
        }
        if asked && install.whole_app {
            self.browser.install.asked = false;
            self.editor
                .message(format!("Browser: {}", update::DISTRIBUTION_SAYS));
            return;
        }
        if asked && install.offered.is_none() {
            self.browser.install.asked = false;
            self.editor.message(
                "Browser: no verified CEF build waits; browser-update-check looks for one",
            );
            return;
        }
        let Some(version) = install.offered.clone() else {
            return;
        };
        let busy = self.editor.prompt().is_some()
            || self.dispatcher.keys_in_progress()
            || self.editor.preedit().is_some()
            || self.restart_holds()
            || install.staging.is_some();
        let now = Instant::now();
        let on_its_own = Asking {
            declined: install.declined.contains(&version),
            typed_at: install.typed_at,
            focused: self.terminals.focused,
        };
        if !(asked || (!install.unreachable && on_its_own.due(now))) || busy {
            return;
        }
        let fresh = install
            .confirmed
            .as_ref()
            .filter(|(w, at)| w.version == version && at.elapsed() < FRESH)
            .map(|(w, _)| w.clone());
        match fresh {
            Some(waiting) => {
                self.browser.install.asked = false;
                self.open_install_question(waiting);
            }
            None if !install.confirming => self.start_confirming(version),
            None => {}
        }
    }

    /// The list fetched for the question gave `result`: the question opens at the next due
    /// moment, or, with no list, is not asked.
    fn install_confirmed(&mut self, result: Result<Waiting, String>) {
        let install = &mut self.browser.install;
        install.confirming = false;
        match result {
            Ok(waiting) => install.confirmed = Some((waiting, Instant::now())),
            Err(why) => {
                install.unreachable = true;
                install.confirmed = None;
                let version = install.offered.clone().unwrap_or_default();
                let said = format!(
                    "Browser: CEF {version} waits, but oso does not ask about it now: {why}"
                );
                if std::mem::take(&mut install.asked) {
                    self.editor.message(said);
                } else {
                    self.editor.note(said);
                }
            }
        }
    }

    /// Fetches the list for the question about `version`, on a thread of its own.
    fn start_confirming(&mut self, version: String) {
        let Some(browser) = browser_dir() else {
            return;
        };
        let waker = self.waker.clone();
        let started = std::thread::Builder::new()
            .name("oso-browser-confirm".into())
            .spawn(move || {
                let result = update::confirm(&browser, &version);
                waker.send(UserEvent::Browser(Told::Install(Event::Confirmed(result))));
            });
        match started {
            Ok(_) => self.browser.install.confirming = true,
            Err(e) => log::warn!("the browser's question could not fetch the list: {e}"),
        }
    }

    /// When the question would open on its own, if a build waits.
    pub(in crate::app) fn browser_install_deadline(&self) -> Option<Instant> {
        let install = &self.browser.install;
        let version = install.offered.as_ref()?;
        let open = install.open.is_none()
            && install.staging.is_none()
            && !install.unreachable
            && !install.declined.contains(version);
        open.then(|| install.typed_at.map(|at| at + IDLE)).flatten()
    }

    fn open_install_question(&mut self, waiting: Waiting) {
        let label = format!(
            "Install CEF {} (SHA-256 {}) and restart? (yes or no) ",
            waiting.version, waiting.sha256
        );
        self.editor.note(format!(
            "Browser: asked whether to install CEF {} (SHA-256 {})",
            waiting.version, waiting.sha256
        ));
        let opened = self
            .dispatcher
            .read_for_host(&mut self.editor, INSTALL_ANSWER, |editor| {
                editor.open_prompt(label, Kind::Text { history: None })
            });
        if let Some(prompt) = opened {
            self.browser.install.open = Some(Opened {
                prompt,
                at: Instant::now(),
                waiting,
            });
            self.request_redraw();
        }
    }

    /// Whether a key, or text, is dropped as the question just opened, or as a held key's
    /// repeat while it is open.
    pub(in crate::app) fn browser_answer_dropped(&self, repeat: bool) -> bool {
        // A page's question, opened on its own as this one is (B4e), and the question whether
        // to lend a page to an agent (B6c).
        if self.page_question_drops(repeat) || self.lend_question_drops(repeat) {
            return true;
        }
        let Some(open) = &self.browser.install.open else {
            return false;
        };
        let shown = self.editor.prompt().is_some_and(|p| p.id() == open.prompt);
        shown && drops(open.at, Instant::now(), repeat)
    }

    /// Starts staging `waiting` on a thread of its own.
    fn start_staging(&mut self, waiting: Waiting) {
        let (Some(browser), Some(app)) = (browser_dir(), update::own_bundle()) else {
            self.editor
                .message("Browser: this oso is not an installed oso.app; nothing is installed");
            return;
        };
        let version = waiting.version.clone();
        let waker = self.waker.clone();
        let staged = version.clone();
        let started = std::thread::Builder::new()
            .name("oso-browser-install".into())
            .spawn(move || {
                let sender = waker.clone();
                let mut progress = |step| {
                    sender.send(UserEvent::Browser(Told::Install(Event::Step(step))));
                };
                let result = update::stage(&browser, &app, &waiting, &mut progress);
                waker.send(UserEvent::Browser(Told::Install(Event::Staged(
                    result.map(|()| staged),
                ))));
            });
        match started {
            Ok(_) => {
                self.browser.install.staging = Some((version.clone(), None));
                self.editor
                    .message(format!("Browser: installing CEF {version}…"));
            }
            Err(e) => self
                .editor
                .message(format!("Browser: the install did not start: {e}")),
        }
    }

    /// Prepares the person's rollback on a thread of its own.
    fn start_rollback(&mut self) {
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
                .message(format!("Browser: the rollback did not start: {e}"));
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

/// How long the restart's thread waits for the UI thread to end CEF before a swap: the pages'
/// [`CLOSE_LIMIT`](crate::app::browser::CLOSE_LIMIT), `CefShutdown`, and room for the UI thread
/// to come round.
const END_FOR_SWAP: Duration = Duration::from_secs(10);

/// What decides whether the question opens on its own.
struct Asking {
    /// The person said `no` to this build in this instance.
    declined: bool,
    /// When the person last typed, if known.
    typed_at: Option<Instant>,
    /// oso's window has the keyboard.
    focused: bool,
}

impl Asking {
    /// Whether the question opens on its own at `now`, when nothing else is under way.
    fn due(&self, now: Instant) -> bool {
        let quiet = self
            .typed_at
            .is_some_and(|at| now.saturating_duration_since(at) >= IDLE);
        !self.declined && quiet && self.focused
    }
}

/// Whether a key at `now` is dropped by the question opened at `opened`: in its first [`DEAF`],
/// or a held key's repeat.
pub(in crate::app) fn drops(opened: Instant, now: Instant, repeat: bool) -> bool {
    repeat || now.saturating_duration_since(opened) < DEAF
}

/// What the updater's thread found in `browser` for this oso's bundle: at start, with `own`
/// as [`update::own_identity`] read it then, the rollback of a build that never started and
/// what waits; after a check, with `None`, the build that waits.
pub(super) fn found(browser: &std::path::Path, own: Option<Option<Identity>>) -> Event {
    let Some(app) = update::own_bundle() else {
        return Event::Found {
            said: Vec::new(),
            waiting: None,
            whole_app: Some(false),
            own,
        };
    };
    let said = own.map_or_else(Vec::new, |own| update::startup(browser, &app, own).said);
    Event::Found {
        said,
        waiting: update::waiting(browser, &app),
        whole_app: Some(update::is_distribution(&app)),
        own,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Asking, DEAF, IDLE, drops};

    #[test]
    fn the_question_opens_on_its_own_only_when_quiet_focused_and_not_declined() {
        let start = Instant::now();
        let asking = |declined, focused| Asking {
            declined,
            typed_at: Some(start),
            focused,
        };
        assert_eq!(IDLE, Duration::from_secs(3));
        assert!(!asking(false, true).due(start + Duration::from_secs(2)));
        assert!(asking(false, true).due(start + IDLE));
        assert!(
            !asking(false, false).due(start + IDLE),
            "not while elsewhere"
        );
        assert!(!asking(true, true).due(start + IDLE), "not once declined");
        let unknown = Asking {
            declined: false,
            typed_at: None,
            focused: true,
        };
        assert!(!unknown.due(start + IDLE));
    }

    #[test]
    fn keys_as_it_opens_and_repeats_are_dropped() {
        let opened = Instant::now();
        assert_eq!(DEAF, Duration::from_millis(500));
        assert!(drops(opened, opened + Duration::from_millis(499), false));
        assert!(!drops(opened, opened + DEAF, false));
        assert!(drops(opened, opened + Duration::from_secs(9), true));
    }
}
