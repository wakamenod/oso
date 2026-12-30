//! The font of the theme in use, downloaded after the person's yes (ADR 0377), on the UI
//! thread: when to look whether one is missing and can be had, the question, once a run for each
//! family, its download's end, and the fonts loaded again once macOS says that they changed. The
//! looks and the download run on the updater's thread ([`work`]), as an update's do.
//!
//! Must not depend on: the keychain, curl or the fonts folder, but in [`work`]; the fonts' own
//! module knows which family is drawn in.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use oso_browser::update::{self, FontError, Package, Progress};
use oso_core::editor::{BrowserRequest, Editor, ThemeFontRequest};
use oso_core::minibuffer::{PromptError, PromptId};

use super::Ask;
use crate::app::browser::Told;
use crate::app::input::drops;
use crate::app::{App, UserEvent};
use crate::commands::browser::theme_font::CONFIRMED;

/// How long after the last key the question opens by itself after a start.
const QUIET: Duration = Duration::from_secs(2);

/// How long after an install macOS may take to say that the fonts changed.
const NOTICE: Duration = Duration::from_secs(10);

/// What the updater's thread does for a font.
#[derive(Debug)]
pub(super) enum Job {
    /// Looks whether the family is missing, and where it could come from.
    Look(&'static Package),
    /// Downloads and installs it, until the flag says to stop.
    Fetch(&'static Package, Arc<AtomicBool>),
}

/// What the updater's thread tells of a font.
#[derive(Debug)]
pub enum Event {
    /// A look ended.
    Looked { family: &'static str, found: Found },
    /// A download ended: where the README and licence texts are, or why it was not installed.
    Fetched {
        family: &'static str,
        result: Result<PathBuf, FontError>,
    },
    /// The installed fonts changed, by oso or anyone.
    Changed,
}

/// What a look found of a family.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// All of it is installed.
    Installed,
    /// It is missing, and can come from this repository.
    In(String),
    /// It is missing, and this Mac has no token for a repository.
    Nowhere,
    /// It could not be found out, and why.
    Failed(String),
}

/// Why a family is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    /// oso started in the theme.
    Start,
    /// The person picked the theme.
    Pick,
    /// `theme-font-install`.
    Command,
    /// Nothing is to be asked, only the line on the missing font said, which names it if it can
    /// be had: after `oso-restart`, or a change of `config.toml`.
    Line,
}

/// What to do about the line on the theme's missing font.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    /// Nothing yet: a question about the font is open or may come, or it is being installed.
    Wait,
    /// Look first whether this oso can download it.
    Look,
    /// Say it, naming the font if this oso can download it.
    Say { fetchable: bool },
}

/// A family looked for, to ask about.
#[derive(Debug, Clone)]
struct Wanted {
    package: &'static Package,
    /// The theme that names it.
    theme: &'static str,
    by: By,
    /// Where it can come from, once the look ended.
    repository: Option<String>,
}

/// The font of the theme in use, as the UI thread holds it.
#[derive(Default)]
pub(in crate::app) struct ThemeFont {
    /// The look after the start was done, or is not to be.
    started: bool,
    /// Whether this oso can download fonts, as the last look found.
    can_fetch: Option<bool>,
    /// The families asked about in this run, whatever the answer was.
    asked: Vec<&'static str>,
    wanted: Option<Wanted>,
    /// The question, while open, and since when.
    open: Option<(PromptId, Instant, Wanted)>,
    /// The download under way, and what stops it.
    fetching: Option<(&'static str, Arc<AtomicBool>)>,
    /// A family installed that is not drawn in yet, and until when macOS may tell of it.
    awaited: Option<(&'static str, Instant)>,
    /// oso hears from macOS when the fonts change.
    hears: bool,
    /// How many keys and texts the dispatcher had received, and when that last changed.
    received: u64,
    typed_at: Option<Instant>,
}

/// `job`, on the updater's thread, for the state directory's `browser`, telling `send`, which
/// gives whether anyone is left to tell. Gives the same.
pub(super) fn work(job: Job, browser: Option<&Path>, send: &dyn Fn(Told) -> bool) -> bool {
    let folder = oso_platform::privacy::home().map(|home| home.join("Library/Fonts"));
    let places = browser.zip(folder.as_deref());
    match job {
        Job::Look(package) => {
            let found = places.map_or_else(
                || Found::Failed("oso has no state directory".to_owned()),
                |(browser, folder)| look(package.family, browser, folder),
            );
            let family = package.family;
            send(Told::Font(Event::Looked { family, found }))
        }
        Job::Fetch(package, stop) => {
            let stop = || stop.load(Ordering::Relaxed);
            let tell = |progress: Progress| {
                send(Told::Progress(Some(progress)));
            };
            let result = places.map_or_else(
                || Err(FontError::Failed("oso has no state directory".to_owned())),
                |(browser, folder)| {
                    let now = SystemTime::now();
                    update::fetch_font(browser, folder, package, now, &tell, &stop)
                        .map(|installed| installed.texts)
                },
            );
            send(Told::Progress(None));
            let family = package.family;
            send(Told::Font(Event::Fetched { family, result }))
        }
    }
}

/// Looks whether `family` is missing, or there in part after a crash, and where it could come
/// from. The keychain is asked only if it is.
fn look(family: &str, browser: &Path, folder: &Path) -> Found {
    let part = match update::unfinished_fonts(browser, folder) {
        Ok(unfinished) => unfinished.contains(&family),
        Err(e) => return Found::Failed(e.to_string()),
    };
    if !part && oso_platform::text::is_installed(family) {
        return Found::Installed;
    }
    match update::font_repository() {
        Ok(Some(repository)) => Found::In(repository),
        Ok(None) => Found::Nowhere,
        Err(why) => Found::Failed(why),
    }
}

/// The question about `package`, the font of `theme`, from `repository`.
fn question(package: &Package, theme: &str, repository: &str) -> String {
    let megabytes = |bytes: u64| (bytes + 500_000) / 1_000_000;
    format!(
        "Download {}, the font of {theme}? {} MB from {repository} on github.com, {} MB in ~/Library/Fonts",
        package.family,
        megabytes(package.size),
        megabytes(package.installed_size())
    )
}

/// Asks `question`, which `y` answers with [`CONFIRMED`]. It names the private repository, so
/// its words are withheld from agents.
fn ask(editor: &mut Editor, question: String) -> Result<PromptId, PromptError> {
    let prompt = editor.ask(question, CONFIRMED)?;
    editor.withhold_prompt_label_from_agents(prompt);
    Ok(prompt)
}

impl Wanted {
    /// Whether it is still to be asked about, with `theme` in use: `drawn_in`, that a theme's
    /// font would be, counts for a question by itself, as `[theme] font = false` or a family
    /// `set-font` chose may have come since the look began.
    fn is_of_use(&self, theme: Option<&str>, drawn_in: bool) -> bool {
        theme == Some(self.theme) && (self.by == By::Command || drawn_in)
    }
}

impl ThemeFont {
    /// Whether a look or a question waits, or a download goes on.
    fn is_busy(&self) -> bool {
        self.wanted.is_some() || self.open.is_some() || self.fetching.is_some()
    }

    /// What to do about the line on a missing font that has a package.
    fn line(&self) -> Line {
        if !self.started || self.is_busy() || self.awaited.is_some() {
            return Line::Wait;
        }
        self.can_fetch
            .map_or(Line::Look, |fetchable| Line::Say { fetchable })
    }

    /// Whether nothing was typed for [`QUIET`] at `now`.
    fn quiet(&self, now: Instant) -> bool {
        self.quiet_at().is_some_and(|at| now >= at)
    }

    fn quiet_at(&self) -> Option<Instant> {
        self.typed_at.map(|at| at + QUIET)
    }

    /// When something is due by itself, after `now`.
    fn next(&self, now: Instant) -> Option<Instant> {
        let by_start = |wanted: &Wanted| wanted.by == By::Start && wanted.repository.is_some();
        let quiet = (!self.started || self.wanted.as_ref().is_some_and(by_start))
            .then(|| self.quiet_at())
            .flatten();
        let awaited = self.awaited.map(|(_, until)| until);
        // One in the past waits for something else, such as the keyboard, which is an event.
        [quiet, awaited]
            .into_iter()
            .flatten()
            .filter(|at| *at > now)
            .min()
    }
}

impl App {
    /// After each event: takes what was asked about the theme's font in `requests`.
    pub(in crate::app) fn sync_theme_font(&mut self, requests: &[BrowserRequest]) {
        for request in requests {
            let BrowserRequest::ThemeFont(request) = request else {
                continue;
            };
            match request {
                ThemeFontRequest::Picked => self.look_for_theme_font(By::Pick),
                ThemeFontRequest::Ask => self.look_for_theme_font(By::Command),
                ThemeFontRequest::Fetch => self.fetch_theme_font(),
                ThemeFontRequest::Cancel => self.cancel_theme_font(),
            }
        }
        let font = &mut self.browser.theme_font;
        // Closed by `n` or `C-g`: it was asked about, which is all that is kept.
        if (font.open.as_ref())
            .is_some_and(|(prompt, ..)| !self.editor.prompts().iter().any(|p| p.id() == *prompt))
        {
            font.open = None;
        }
    }

    /// Looks whether the first family of the theme in use is missing and can be had. By itself
    /// only where the theme's font would be drawn in, and once a run for each family.
    fn look_for_theme_font(&mut self, by: By) {
        let named = self.editor.theme_name().zip(self.theme_family());
        let found = named.and_then(|(theme, family)| {
            update::font_package(&family).map(|package| (theme, package))
        });
        let Some((theme, package)) = found else {
            // A look for the theme before it is of no use now.
            self.browser.theme_font.wanted = None;
            if by == By::Command {
                let theme = self.editor.theme_name().unwrap_or("this theme");
                self.editor
                    .message(format!("Font: {theme} names no font that oso can download"));
            }
            return;
        };
        let drawn_in = self.draws_by_theme();
        let font = &mut self.browser.theme_font;
        if by == By::Command {
            if let Some((family, _)) = &font.fetching {
                let said = format!("Font: {family} is being downloaded already");
                self.editor.message(said);
                return;
            }
        } else if !drawn_in
            || font.fetching.is_some()
            || (by != By::Line && font.asked.contains(&package.family))
        {
            font.wanted = None;
            return;
        }
        font.wanted = Some(Wanted {
            package,
            theme,
            by,
            repository: None,
        });
        if !self.ask_updater(Ask::Font(Job::Look(package))) {
            self.browser.theme_font.wanted = None;
            self.browser.theme_font.can_fetch = Some(false);
            if by == By::Command {
                self.editor
                    .message("Font: the updater is not running; the log says why");
            }
        }
    }

    /// Whether the theme's font would be drawn in if it were there: with it off, or a family
    /// `set-font` chose in use, oso asks nothing by itself.
    fn draws_by_theme(&self) -> bool {
        self.configuration.theme_font() && self.editor.chosen_font().is_none()
    }

    /// Sends `ask` to the updater's thread: whether it is there to hear it.
    fn ask_updater(&self, ask: Ask) -> bool {
        let updates = self.browser.updates.as_ref();
        updates.is_some_and(|updates| updates.asks.send(ask).is_ok())
    }

    /// The updater's thread, or macOS, told of a font.
    pub(in crate::app) fn theme_font_event(&mut self, event: Event) {
        match event {
            Event::Looked { family, found } => self.theme_font_looked(family, found),
            Event::Fetched { family, result } => self.theme_font_fetched(family, result),
            Event::Changed => {
                self.reload_wanted_font(true);
                let font = &self.browser.theme_font;
                if (font.awaited).is_some_and(|(family, _)| self.draws_in(family)) {
                    self.browser.theme_font.awaited = None;
                }
            }
        }
        self.request_redraw();
    }

    fn theme_font_looked(&mut self, family: &'static str, found: Found) {
        if found == Found::Installed {
            // By hand, since the fonts were loaded.
            self.reload_wanted_font(false);
            self.theme_font_was_said(family);
        }
        let font = &mut self.browser.theme_font;
        if found != Found::Installed {
            font.can_fetch = Some(matches!(found, Found::In(_)));
        }
        if found != Found::Installed && !std::mem::replace(&mut font.hears, true) {
            // Also when it is installed by hand.
            let waker = self.waker.clone();
            oso_platform::text::on_fonts_changed(Box::new(move || {
                waker.send(UserEvent::Browser(Told::Font(Event::Changed)));
            }));
        }
        let Some(wanted) = font.wanted.as_mut().filter(|w| w.package.family == family) else {
            return;
        };
        let said = match found {
            Found::In(_) if wanted.by == By::Line => {
                font.wanted = None;
                return;
            }
            Found::In(repository) => {
                wanted.repository = Some(repository);
                return;
            }
            Found::Installed => format!("Font: {family} is installed already"),
            Found::Nowhere => format!(
                "Font: {family} cannot be downloaded: the keychain has no item {}",
                update::TOKEN_SERVICE
            ),
            Found::Failed(why) => format!("Font: {family} cannot be downloaded: {why}"),
        };
        let by = wanted.by;
        font.wanted = None;
        if by == By::Command {
            self.editor.message(said);
        } else {
            log::info!("{said}");
        }
    }

    /// Before waiting: notes whether the person typed, looks once after a start, and opens the
    /// question when it is due.
    pub(in crate::app) fn theme_font_due(&mut self) {
        let now = Instant::now();
        let received = self.dispatcher.received();
        let font = &mut self.browser.theme_font;
        if received != font.received || font.typed_at.is_none() {
            font.received = received;
            font.typed_at = Some(now);
        }
        if let Some((family, _)) = font.awaited.take_if(|(_, until)| now >= *until) {
            let said = format!("Font: {family} is installed, and shows after the next start");
            self.editor.message(said);
            self.request_redraw();
        }
        if !self.browser.theme_font.started {
            let font = &self.browser.theme_font;
            // `note_first_frame` takes it.
            let drawn = self.view.is_some() && self.started.is_none();
            if self.restarted_into() || font.is_busy() {
                // A restart asks nothing, and a theme picked meanwhile was looked at.
                self.browser.theme_font.started = true;
            } else if drawn && font.quiet(now) {
                self.browser.theme_font.started = true;
                self.look_for_theme_font(By::Start);
            }
        }
        self.open_theme_font_question(now);
        self.say_missing_theme_font();
    }

    /// Says once that the theme's font is missing: never while oso asks about it or may, so
    /// after an `n`, and at once where it cannot be downloaded.
    fn say_missing_theme_font(&mut self) {
        if self.theme_line(false).is_none() {
            return;
        }
        let family = self.theme_family();
        let has_package = family.is_some_and(|family| update::font_package(&family).is_some());
        let line = if has_package && self.browser.updates.is_some() {
            self.browser.theme_font.line()
        } else {
            Line::Say { fetchable: false }
        };
        match line {
            Line::Wait => {}
            Line::Look => self.look_for_theme_font(By::Line),
            Line::Say { fetchable } => {
                self.say_theme_font(fetchable);
                self.request_redraw();
            }
        }
    }

    fn open_theme_font_question(&mut self, now: Instant) {
        let font = &self.browser.theme_font;
        let Some(wanted) = &font.wanted else {
            return;
        };
        let Some(repository) = &wanted.repository else {
            return;
        };
        if !wanted.is_of_use(self.editor.theme_name(), self.draws_by_theme()) {
            self.browser.theme_font.wanted = None;
            return;
        }
        let busy = self.editor.prompt().is_some()
            || self.dispatcher.keys_in_progress()
            || self.editor.preedit().is_some()
            || self.restart_holds()
            || !self.terminals.focused;
        if busy || (wanted.by == By::Start && !font.quiet(now)) {
            return;
        }
        let label = question(wanted.package, wanted.theme, repository);
        let asked = ask(&mut self.editor, label);
        let font = &mut self.browser.theme_font;
        let Some(wanted) = font.wanted.take() else {
            return;
        };
        match asked {
            Ok(prompt) => {
                font.asked.push(wanted.package.family);
                font.open = Some((prompt, now, wanted));
            }
            Err(e) => log::warn!("the question about a font did not open: {e}"),
        }
        self.request_redraw();
    }

    /// Whether a key is dropped, as the question just opened or the key is held.
    pub(super) fn theme_font_question_drops(&self, repeat: bool) -> bool {
        let Some((prompt, opened, _)) = &self.browser.theme_font.open else {
            return false;
        };
        let shown = self.editor.prompt().is_some_and(|p| p.id() == *prompt);
        shown && drops(*opened, Instant::now(), repeat)
    }

    /// When something about the font is due by itself.
    pub(in crate::app) fn theme_font_deadline(&self) -> Option<Instant> {
        self.browser.theme_font.next(Instant::now())
    }

    /// The person said `y`.
    fn fetch_theme_font(&mut self) {
        let Some((_, _, wanted)) = self.browser.theme_font.open.take() else {
            self.editor
                .message("Nothing was asked: M-x theme-font-install asks");
            return;
        };
        let family = wanted.package.family;
        let stop = Arc::new(AtomicBool::new(false));
        if self.ask_updater(Ask::Font(Job::Fetch(wanted.package, Arc::clone(&stop)))) {
            self.browser.theme_font.fetching = Some((family, stop));
            self.editor.message(format!(
                "Font: downloading {family}; M-x theme-font-cancel stops it"
            ));
        } else {
            self.editor.error("Font: the updater has stopped");
        }
    }

    fn cancel_theme_font(&mut self) {
        let said = match &self.browser.theme_font.fetching {
            Some((family, stop)) => {
                stop.store(true, Ordering::Relaxed);
                format!("Font: stopping the download of {family}…")
            }
            None => "Font: no font is being downloaded".to_owned(),
        };
        self.editor.message(said);
    }

    fn theme_font_fetched(&mut self, family: &'static str, result: Result<PathBuf, FontError>) {
        self.browser.theme_font.fetching = None;
        // What is said below names it.
        self.theme_font_was_said(family);
        match result {
            Ok(texts) => {
                self.editor.message(format!(
                    "Font: {family} is installed in ~/Library/Fonts; its README and licences are in {}",
                    texts.display()
                ));
                let is_wanted = self.wanted_family().is_some_and(|wanted| wanted == family);
                if is_wanted && !self.draws_in(family) {
                    self.browser.theme_font.awaited = Some((family, Instant::now() + NOTICE));
                }
            }
            Err(FontError::Stopped) => {
                self.editor
                    .message(format!("Font: the download of {family} was stopped"));
            }
            Err(why) => self.editor.error(format!(
                "Font: {family} was not installed: {why}; M-x theme-font-install tries again"
            )),
        }
    }

    /// The updater's thread ended: no look or download goes on.
    pub(super) fn theme_font_updater_ended(&mut self) {
        let font = &mut self.browser.theme_font;
        font.wanted = None;
        font.can_fetch = Some(false);
        if let Some((family, _)) = font.fetching.take() {
            self.editor.error(format!(
                "Font: the updater stopped before {family} was installed; the log says why"
            ));
        }
    }
}

#[cfg(test)]
#[path = "theme_font_tests.rs"]
mod tests;
