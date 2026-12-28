//! Installing a verified CEF build, or in a dist a verified newer dist (ADR 0212, step 3), and
//! rolling one back (ADR 0206, step B7b), on the UI thread: asking the person, as "Updates and signing" says (the one question that opens from a
//! background result, amending ADR 0072), only once oso's window has the keyboard and nothing
//! was typed for [`IDLE`], with keys in its first [`DEAF`] and key repeats dropped; then the
//! staging thread, `oso-browser-install`, and the restart that swaps the staged copy in. What
//! the updater's thread found at start (a rollback, a build waiting) comes here too.
//!
//! Must not depend on: files or processes; the threads and oso-browser's updater touch them.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use oso_browser::update::{self, AppBuild, Identity, Step, Waiting};
use oso_core::editor::BrowserRequest;
use oso_core::minibuffer::{Kind, PromptId};

use crate::app::browser::{Bundle, Told, read_bundle};
use crate::app::{App, UserEvent};
use crate::commands::browser::INSTALL_ANSWER;

mod offer;
mod swap;

use super::shown::Staging;
use offer::{Asked, Offer, named_installed};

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
        /// In a dist, the newer dist that waits (ADR 0212).
        app: Option<AppBuild>,
        /// What oso installed last and may roll back, as the note names it, when looked at.
        installed: Option<Option<String>>,
        /// Whether this oso is a distribution, updated as a whole app (ADR 0205), when looked
        /// at.
        whole_app: Option<bool>,
        /// At start: this process's executable, read before any swap.
        own: Option<Option<Identity>>,
        /// At start: what the bundle says of its versions, for `oso-version`.
        bundle: Option<Bundle>,
    },
    /// The list fetched for the question gave the build waiting, or why not.
    Confirmed(Result<Waiting, String>),
    /// Staging reached `Step`.
    Step(Step),
    /// Staging ended, or why not.
    Staged(Result<(), String>),
    /// The person's rollback was prepared: the version rolled back from, or why not.
    RolledBack(Result<String, String>),
}

/// The install, as the UI thread holds it.
#[derive(Default)]
pub(in crate::app) struct BrowserInstall {
    /// What waits, to ask about.
    offered: Option<Offer>,
    /// What the list fetched for the question gave it, and when.
    confirmed: Option<(Waiting, Instant)>,
    /// The list is being fetched for the question.
    confirming: bool,
    /// The list could not be fetched, or did not give the build: not asked on its own until
    /// the next check.
    unreachable: bool,
    /// What the person said `no` to in this instance, by [`Offer::key`]: not asked on its own
    /// again.
    declined: Vec<String>,
    /// What oso installed last and may roll back, as the note names it: a CEF version or
    /// `dist-N`.
    installed: Option<String>,
    /// The question, while open.
    open: Option<Opened>,
    /// A command asked for the question: it opens at once.
    asked: bool,
    /// This oso is a distribution, updated as a whole app: no CEF build is installed by itself
    /// (ADR 0205).
    whole_app: bool,
    /// What is being staged, and the step it reached.
    pub(super) staging: Option<Staging>,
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
    waiting: Asked,
}

/// `browser/` under the state directory.
fn browser_dir() -> Option<PathBuf> {
    oso_platform::privacy::state_dir().map(|dir| dir.join("browser"))
}

impl BrowserInstall {
    /// A check verified `build`, a newer dist: it is what the question asks about (ADR 0212).
    pub(super) fn offer_app(&mut self, build: AppBuild) {
        self.offered = Some(Offer::App(build));
        self.unreachable = false;
    }

    /// Whether this oso is a distribution, as the updater's thread found at start.
    pub(super) fn in_dist(&self) -> bool {
        self.whole_app
    }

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
                app,
                installed,
                whole_app,
                own,
                bundle,
            } => {
                if let Some(own) = own {
                    self.browser.install.own = own;
                }
                if let Some(bundle) = bundle {
                    self.note_bundle(bundle);
                }
                if let Some(whole_app) = whole_app {
                    self.browser.install.whole_app = whole_app;
                }
                if let Some(installed) = installed {
                    self.browser.install.installed = installed;
                }
                for line in said {
                    self.editor.message(line);
                }
                let offer = app.map(Offer::App).or(waiting.map(Offer::Cef));
                if offer.is_some() {
                    self.browser.install.offered = offer;
                    self.browser.install.unreachable = false;
                }
            }
            Event::Confirmed(result) => self.install_confirmed(result),
            Event::Step(step) => {
                if let Some(staging) = &mut self.browser.install.staging {
                    staging.step = Some(step);
                    let (named, prefix) = (&staging.named, staging.prefix);
                    self.editor
                        .echo(format!("{prefix}: installing {named}: {step}…"));
                }
            }
            Event::Staged(result) => {
                let staging = self.browser.install.staging.take();
                let (named, prefix, step) = staging.map_or_else(
                    || ("the update".to_owned(), "Browser", None),
                    |staging| (staging.named, staging.prefix, staging.step),
                );
                match result {
                    Ok(()) => {
                        self.browser.install.offered = None;
                        self.editor.message(format!(
                            "{prefix}: {named} is checked in oso.app.new; restarting to install it"
                        ));
                        self.begin_restart_unasked();
                    }
                    Err(why) => {
                        let at = step.map_or_else(String::new, |s| format!(" while {s}"));
                        self.editor.error(format!(
                            "{prefix}: installing {named} failed{at}: {why}; oso.app is unchanged"
                        ));
                    }
                }
            }
            Event::RolledBack(Ok(version)) => {
                let (prefix, named) = named_installed(&version);
                self.editor.message(format!(
                    "{prefix}: {named} will not be installed again; restarting to roll back from it"
                ));
                self.begin_restart_unasked();
            }
            Event::RolledBack(Err(why)) => {
                self.editor
                    .error(format!("Browser: nothing was rolled back: {why}"));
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
                BrowserRequest::RollBackQuestion => self.ask_rollback(),
                BrowserRequest::AddressPrompt { .. }
                | BrowserRequest::Open(_)
                | BrowserRequest::Go { .. }
                | BrowserRequest::ExtensionPrompt
                | BrowserRequest::ExtensionPage(_)
                | BrowserRequest::ExtensionList
                | BrowserRequest::ExtensionsReload
                | BrowserRequest::Stop(_)
                | BrowserRequest::ClearHistory
                | BrowserRequest::Hints { .. }
                | BrowserRequest::HintKey(_)
                | BrowserRequest::HintBack
                | BrowserRequest::HintCancel
                | BrowserRequest::Find { .. }
                | BrowserRequest::FindStep { .. }
                | BrowserRequest::FindDone(_)
                | BrowserRequest::PageAnswer { .. }
                | BrowserRequest::PageText(_)
                | BrowserRequest::FollowPageLink { .. }
                | BrowserRequest::UpdateCheck
                | BrowserRequest::Reload(_)
                | BrowserRequest::Back(_)
                | BrowserRequest::Forward(_)
                | BrowserRequest::Scroll { .. }
                | BrowserRequest::Zoom { .. }
                | BrowserRequest::CopyAddress(_)
                | BrowserRequest::Edit { .. }
                | BrowserRequest::OpenInBrave(_)
                | BrowserRequest::Lend(_)
                | BrowserRequest::EndLoan(_)
                | BrowserRequest::LendTo(_)
                | BrowserRequest::LendConfirmed
                | BrowserRequest::AgentSitesPrompt
                | BrowserRequest::ForgetAgentSite(_)
                | BrowserRequest::ShowSitesPrompt
                | BrowserRequest::ForgetShowSite(_)
                | BrowserRequest::ListPages { .. }
                | BrowserRequest::PageList(_)
                | BrowserRequest::Bookmark(_)
                | BrowserRequest::OwnPage(_)
                | BrowserRequest::PageKilled(_)
                | BrowserRequest::ListBookmarks
                | BrowserRequest::BookmarkDeleteConfirmed
                | BrowserRequest::ListDownloads
                | BrowserRequest::CancelDownload
                | BrowserRequest::Calendar
                | BrowserRequest::Version { .. }
                | BrowserRequest::QuoteNext
                | BrowserRequest::LeaveField(_) => {}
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

    fn declined(&mut self, waiting: &Asked) {
        self.browser.install.declined.push(waiting.key());
        let again = match waiting {
            Asked::Cef(_) => "browser-update-install",
            Asked::App(_) => "dist-update-install",
        };
        self.editor.message(format!(
            "{}: {} stays waiting; M-x {again} asks again",
            waiting.prefix(),
            waiting.named()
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
            self.editor.message("Browser: an update is being installed");
            return;
        }
        // A dist installs no CEF build by itself, only a newer dist (ADR 0212).
        if asked && install.whole_app && !matches!(install.offered, Some(Offer::App(_))) {
            self.browser.install.asked = false;
            self.editor.message(format!(
                "oso: no verified dist waits; dist-update-check looks for one ({})",
                update::DISTRIBUTION_SAYS
            ));
            return;
        }
        if asked && install.offered.is_none() {
            self.browser.install.asked = false;
            self.editor.message(
                "Browser: no verified CEF build waits; browser-update-check looks for one",
            );
            return;
        }
        let Some(offer) = install.offered.clone() else {
            return;
        };
        let busy = self.editor.prompt().is_some()
            || self.dispatcher.keys_in_progress()
            || self.editor.preedit().is_some()
            || self.restart_holds()
            || install.staging.is_some();
        let now = Instant::now();
        let on_its_own = Asking {
            declined: install.declined.contains(&offer.key()),
            typed_at: install.typed_at,
            focused: self.terminals.focused,
        };
        if !(asked || (!install.unreachable && on_its_own.due(now))) || busy {
            return;
        }
        // A dist was verified here, its SHA-256 with it: nothing is fetched for the question.
        let version = match offer {
            Offer::App(build) => {
                self.browser.install.asked = false;
                self.open_install_question(Asked::App(build));
                return;
            }
            Offer::Cef(version) => version,
        };
        let fresh = install
            .confirmed
            .as_ref()
            .filter(|(w, at)| w.version == version && at.elapsed() < FRESH)
            .map(|(w, _)| w.clone());
        match fresh {
            Some(waiting) => {
                self.browser.install.asked = false;
                self.open_install_question(Asked::Cef(waiting));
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
                let version = install.offered.as_ref().map(Offer::key).unwrap_or_default();
                let said = format!(
                    "Browser: CEF {version} waits, but oso does not ask about it now: {why}"
                );
                if std::mem::take(&mut install.asked) {
                    self.editor.error(said);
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
        let key = install.offered.as_ref()?.key();
        let open = install.open.is_none()
            && install.staging.is_none()
            && !install.unreachable
            && !install.declined.contains(&key);
        open.then(|| install.typed_at.map(|at| at + IDLE)).flatten()
    }

    fn open_install_question(&mut self, waiting: Asked) {
        let label = match &waiting {
            Asked::Cef(cef) => format!(
                "Install CEF {} (SHA-256 {}) and restart? (yes or no) ",
                cef.version, cef.sha256
            ),
            Asked::App(build) => format!(
                "Install oso {} (dist-{}, CEF {}, SHA-256 {}) and restart? (yes or no) ",
                build.version,
                build.number,
                build.cef,
                build.sha256.get(..16).unwrap_or(&build.sha256)
            ),
        };
        let sha256 = match &waiting {
            Asked::Cef(cef) => &cef.sha256,
            Asked::App(build) => &build.sha256,
        };
        self.editor.note(format!(
            "{}: asked whether to install {} (SHA-256 {sha256})",
            waiting.prefix(),
            waiting.named()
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
        // A page's question, opened on its own as this one is (B4e), the question whether to
        // lend a page to an agent (B6c), whether agents may read pages unlent (ADR 0293), and
        // whether the person's own extensions may load (ADR 0311).
        if self.page_question_drops(repeat)
            || self.lend_question_drops(repeat)
            || self.read_sites_question_drops(repeat)
            || self.own_question_drops(repeat)
        {
            return true;
        }
        let Some(open) = &self.browser.install.open else {
            return false;
        };
        let shown = self.editor.prompt().is_some_and(|p| p.id() == open.prompt);
        shown && drops(open.at, Instant::now(), repeat)
    }

    /// Starts staging `waiting` on a thread of its own.
    fn start_staging(&mut self, waiting: Asked) {
        let (Some(browser), Some(app)) = (browser_dir(), update::own_bundle()) else {
            self.editor
                .message("Browser: this oso is not an installed oso.app; nothing is installed");
            return;
        };
        let staging = waiting.staging();
        let waker = self.waker.clone();
        let started = std::thread::Builder::new()
            .name("oso-browser-install".into())
            .spawn(move || {
                let sender = waker.clone();
                let mut progress = |step| {
                    sender.send(UserEvent::Browser(Told::Install(Event::Step(step))));
                };
                let result = match &waiting {
                    Asked::Cef(cef) => update::stage(&browser, &app, cef, &mut progress),
                    Asked::App(build) => {
                        update::stage_app(&browser, &app, build.number, &mut progress).map(|_| ())
                    }
                };
                waker.send(UserEvent::Browser(Told::Install(Event::Staged(result))));
            });
        match started {
            Ok(_) => {
                let (prefix, named) = (staging.prefix, &staging.named);
                self.editor
                    .message(format!("{prefix}: installing {named}…"));
                self.browser.install.staging = Some(staging);
            }
            Err(e) => self
                .editor
                .error(format!("Browser: the install did not start: {e}")),
        }
    }
}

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
            app: None,
            installed: Some(None),
            whole_app: Some(false),
            own,
            bundle: None,
        };
    };
    // At start, before a rollback can change the bundle this process came from.
    let bundle = own.is_some().then(|| read_bundle(&app));
    let said = own.map_or_else(Vec::new, |own| update::startup(browser, &app, own).said);
    let whole_app = update::is_distribution(&app);
    Event::Found {
        said,
        waiting: update::waiting(browser, &app),
        app: whole_app
            .then(|| update::waiting_app(browser, &app))
            .flatten(),
        installed: Some(update::installed_by_oso(browser, &app)),
        whole_app: Some(whole_app),
        bundle,
        own,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use oso_browser::update::{AppBuild, Waiting};

    use super::{Asked, Asking, DEAF, IDLE, Offer, drops, named_installed};

    #[test]
    fn a_question_and_a_rollback_name_a_cef_build_or_a_dist() {
        let build = AppBuild {
            number: 8,
            version: "0.1.0".to_owned(),
            cef: "146.0.6+gabcdef0+chromium-146.0.7680.65".to_owned(),
            sha256: "a".repeat(64),
        };
        let app = Asked::App(build.clone());
        assert_eq!(app.named(), "oso 0.1.0 (dist-8)");
        assert_eq!(app.prefix(), "oso");
        assert_eq!(app.key(), Offer::App(build).key());
        let cef = Asked::Cef(Waiting {
            version: "146.0.6+gabcdef0+chromium-146.0.7680.65".to_owned(),
            sha256: "b".repeat(64),
        });
        assert_eq!(cef.named(), "CEF 146.0.6+gabcdef0+chromium-146.0.7680.65");
        assert_eq!(cef.prefix(), "Browser");
        assert_eq!(
            cef.key(),
            Offer::Cef("146.0.6+gabcdef0+chromium-146.0.7680.65".to_owned()).key()
        );
        assert_eq!(named_installed("dist-8"), ("oso", "oso dist-8".to_owned()));
        assert_eq!(
            named_installed("146.0.6+gabcdef0+chromium-146.0.7680.65"),
            (
                "Browser",
                "CEF 146.0.6+gabcdef0+chromium-146.0.7680.65".to_owned()
            )
        );
    }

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
