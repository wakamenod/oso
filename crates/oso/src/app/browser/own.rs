//! The person's own extensions (ADR 0311): those `[[browser.own_extensions]]` names at oso's
//! start load into every page of the person's, each only once the person said `y` to its ID
//! and package path; CEF does not start while one waits for that answer.
//!
//! Must not depend on: CEF's own types; `start` loads what this lets in.
//!
//! - The IDs and paths the person said `y` to are kept in `browser/own-extensions`
//!   (`remembered::OWN_EXTENSIONS`). An entry it holds loads at once; a new ID, or a known one
//!   at a new path, asks once the person is free, as `agent_read_sites` does (ADR 0293). A new
//!   package at the same path asks nothing: the key is what was allowed. The record is a file
//!   a process of the person's can write too: it spares a question, and is no lock.
//! - `y` lets every entry asked about in, and keeps it; `n` or a question closed otherwise
//!   loads only what the record held, and the next start asks again. Entries gone from
//!   `config.toml` go from the record once the start settles.
//! - `agent_pages` is said and does nothing until step O4 (ADR 0311, "The agent's pages").

use std::path::PathBuf;
use std::time::{Duration, Instant};

use oso_browser::extensions::{Own, Source};
use oso_core::minibuffer::PromptId;

use super::agent::remembered::{self, Remembered};
use crate::app::App;
use crate::config::OwnExtension;

/// The configuration file, as the person knows it.
const FILE_NAME: &str = "config.toml";
/// How long oso's window must have had the keyboard, with no key typed there, before the
/// question opens, as `agent_read_sites`' does.
const IDLE: Duration = Duration::from_secs(3);
/// What `y` and `n` do to the question.
const VERBS: [&str; 2] = ["allow", "refuse"];
/// The command `y` runs: it marks the answer, which the question's end reads, as
/// `agent_read_sites`' question does.
const YES: &str = "agent-channel-allow";

/// `own`'s line in the record.
fn line(own: &Own) -> String {
    format!("{}\t{}", own.id(), own.package().display())
}

/// The person's own extensions, as `config.toml` named them at oso's start and the person
/// let in.
#[derive(Default)]
pub(super) struct OwnExtensions {
    /// What the launch's look named, to tell a later look that changed it.
    launched: Option<Vec<OwnExtension>>,
    /// What the latest look named, which the next start of oso loads: none from a file other
    /// users in a group can change.
    latest: Vec<OwnExtension>,
    /// A reload verifies the packages now.
    verifying: bool,
    /// The entries not settled yet against the record and the person's answer: CEF waits.
    wanted: Option<Vec<Own>>,
    /// The entries let in, which load from CEF's start.
    allowed: Vec<Own>,
    /// Each entry left out, as `NAME was not loaded: why`, for `browser-extensions`.
    refused: Vec<String>,
    /// `*Browser extensions*`, once shown.
    pub(super) list_buffer: Option<oso_core::buffer::BufferId>,
    /// What the person said `y` to, kept in the state directory.
    confirmed: Remembered,
    /// The question, while it is open, and when it opened.
    asking: Option<(PromptId, Instant)>,
    /// The frame was too narrow to ask, which `*Messages*` said.
    narrow_said: bool,
    /// A page waits for the answer, which the echo area said.
    waiting_said: bool,
    /// Since when oso's window has had the keyboard, while it has.
    keyboard_since: Option<Instant>,
    /// When the loop was last asked to wake for the question.
    woken_for: Option<Instant>,
}

impl OwnExtensions {
    /// None let in, with what the person said `y` to read from `directory`, the state
    /// directory's `browser/`.
    pub(super) fn new(directory: Option<PathBuf>) -> Self {
        Self {
            confirmed: Remembered::start(directory, &remembered::OWN_EXTENSIONS),
            ..Self::default()
        }
    }
}

/// What CEF's start says of the person's own extensions.
pub(super) struct OwnSaid {
    /// The names of those let in, to tell their refusals.
    names: Vec<String>,
    /// `*Messages*`' lines for those that loaded, and the echo's.
    lines: Vec<String>,
    echo: Option<String>,
}

impl OwnSaid {
    /// Whether `why`, of what the start said, is that one of the person's own was refused.
    pub(super) fn refused(&self, why: &str) -> bool {
        (self.names.iter()).any(|name| why.starts_with(&format!("{name} was not loaded: ")))
    }

    /// Says it: into `*Messages*` always, as the person may not know which extension runs in
    /// their pages, and in the echo area unless CEF started ahead, saying nothing.
    pub(super) fn say(self, editor: &mut oso_core::editor::Editor, silent: bool) {
        for line in self.lines {
            editor.message(line);
        }
        if let Some(echo) = self.echo.filter(|_| !silent) {
            editor.echo(echo);
        }
    }
}

impl App {
    /// A look at `config.toml` gave `own` for `[[browser.own_extensions]]`: the launch's, or a
    /// later one's that changed it while CEF has not started and no question is open, is settled
    /// against what the person let in before, and what is new waits for their `y`; a later
    /// change past that applies from the next start of oso, as CEF loads extensions only when it
    /// starts (ADR 0311, B5a). What to say.
    pub(in crate::app) fn own_extensions_configured(
        &mut self,
        own: &[OwnExtension],
        launch: bool,
    ) -> Vec<String> {
        let off = matches!(self.browser.engine.borrow().phase, super::Phase::Off);
        let work = &mut self.browser.own;
        work.latest = own.to_vec();
        let changed = work.launched.as_deref() != Some(own);
        if !launch && !changed {
            return Vec::new();
        }
        if !launch && (!off || work.asking.is_some()) {
            return vec![format!(
                "{FILE_NAME}: [[browser.own_extensions]] applies from the next start"
            )];
        }
        work.launched = Some(own.to_vec());
        work.refused.clear();
        let mut said = Vec::new();
        let home = oso_platform::privacy::home();
        let mut wanted = Vec::new();
        for one in own {
            match entry_of(one, home.as_deref()) {
                Ok(entry) => wanted.push(entry),
                Err(why) => {
                    let why = format!("{} was not loaded: {why}", one.name);
                    said.push(format!("{FILE_NAME}: {why}"));
                    work.refused.push(why);
                }
            }
            if one.agent_pages {
                said.push(format!(
                    "{FILE_NAME}: {}'s agent_pages does nothing yet: it loads in your pages \
                     only (ADR 0311, step O4)",
                    one.name
                ));
            }
        }
        work.allowed.clear();
        work.wanted = Some(wanted);
        said
    }

    /// `own` came from a file other users in a group can change: none loads, and the record
    /// of what the person let in stays as it is, unless CEF started or a question is open.
    pub(in crate::app) fn own_extensions_withheld(&mut self, own: &[OwnExtension], launch: bool) {
        let off = matches!(self.browser.engine.borrow().phase, super::Phase::Off);
        let work = &mut self.browser.own;
        work.latest.clear();
        if !launch && (!off || work.asking.is_some()) {
            return;
        }
        work.launched = Some(Vec::new());
        work.wanted = None;
        work.allowed.clear();
        work.refused = (own.iter())
            .map(|one| {
                format!(
                    "{} was not loaded: other users in a group can change {FILE_NAME}",
                    one.name
                )
            })
            .collect();
    }

    /// The person's own extensions to give CEF's start, once settled: `None` while one waits
    /// for the person's answer, or the configuration was not looked at yet, so that CEF does
    /// not start without what they may still let in. A page that waits is told so, once.
    pub(super) fn own_extensions_ready(&mut self, page_waits: bool) -> Option<Vec<Own>> {
        if !self.configuration.looked() {
            return None;
        }
        let work = &mut self.browser.own;
        if work.wanted.is_some() {
            if page_waits && !std::mem::replace(&mut work.waiting_said, true) {
                self.editor
                    .echo("The browser starts once you answer whether your own extension may load");
            }
            return None;
        }
        Some(work.allowed.clone())
    }

    /// After each event: settles what the launch named against what the person said `y` to,
    /// once that is read, and asks about the rest once they are free; takes the answer once the
    /// question has closed.
    pub(super) fn own_extensions_due(&mut self) {
        let now = Instant::now();
        let focused = self.terminals.focused;
        let work = &mut self.browser.own;
        work.keyboard_since = focused.then(|| work.keyboard_since.unwrap_or(now));
        work.confirmed.take_read();
        if let Some((prompt, _)) = work.asking {
            if self.editor.prompts().iter().any(|open| open.id() == prompt) {
                return;
            }
            return self.own_extensions_answered();
        }
        let Some(wanted) = work.wanted.clone() else {
            return;
        };
        if !work.confirmed.is_read() {
            return;
        }
        let new = unasked(&wanted, work.confirmed.hosts());
        if new.is_empty() {
            work.wanted = None;
            work.allowed.clone_from(&wanted);
            // Entries gone from `config.toml` go from the record.
            let lines: Vec<String> = wanted.iter().map(line).collect();
            work.confirmed.replace(&lines);
            return;
        }
        // Once the window shows, and after an agent's question whether the browser starts.
        if self.view.is_none() || self.agent_start_waits() || !self.agent_question_may_open() {
            return;
        }
        let keyboard = self.browser.own.keyboard_since;
        let Some(free) = free_at(keyboard, self.agent_person_typed()) else {
            return;
        };
        if now < free {
            let work = &mut self.browser.own;
            if work.woken_for != Some(free) {
                work.woken_for = Some(free);
                self.wake_after(free - now);
            }
            return;
        }
        self.ask_about_own(&new);
    }

    /// What to say of the person's own extensions among `loaded`, which CEF's start got
    /// ready: each one's version, ID, path, SHA-256 and reach (ADR 0311, Q6).
    pub(super) fn own_extensions_said(
        &self,
        loaded: &[oso_browser::extensions::Loaded],
        silent: bool,
    ) -> OwnSaid {
        let names = (self.browser.own.allowed.iter())
            .map(|own| own.name().to_owned())
            .collect();
        let mut lines = Vec::new();
        let mut shown = Vec::new();
        for one in loaded {
            let Source::Own {
                package,
                sha256,
                reach,
            } = &one.source
            else {
                continue;
            };
            lines.push(loaded_line(one, package, sha256, reach));
            shown.push(format!("{} {}", one.title, one.version));
        }
        if silent && !shown.is_empty() {
            log::info!(
                "the browser, started ahead, loads your own {}",
                shown.join(", ")
            );
        }
        let echo = (!shown.is_empty()).then(|| {
            let what = if shown.len() == 1 {
                "extension"
            } else {
                "extensions"
            };
            format!(
                "Loaded your own {what} {}, not from the Chrome Web Store",
                shown.join(", ")
            )
        });
        OwnSaid { names, lines, echo }
    }

    /// Asks whether the person's `new` own extensions may load into every page of theirs:
    /// each in `*Messages*` first, and in the question if it fits, else how many.
    fn ask_about_own(&mut self, new: &[Own]) {
        let mut label = question(new, false);
        if !self.editor.question_fits(&label, VERBS) {
            label = question(new, true);
        }
        if !self.editor.question_fits(&label, VERBS) {
            let work = &mut self.browser.own;
            if !std::mem::replace(&mut work.narrow_said, true) {
                self.editor.message(format!(
                    "{FILE_NAME}: your own extensions wait for your y: the window is too narrow \
                     to ask"
                ));
            }
            return;
        }
        for own in new {
            self.editor.message(format!(
                "{FILE_NAME} asks to load your own extension {} ({}) from {}",
                own.name(),
                own.id(),
                own.package().display()
            ));
        }
        // The answer is this question's alone.
        let _ = self.editor.take_agent_allowed();
        match self.editor.ask_with(label, YES, VERBS) {
            Ok(prompt) => {
                self.browser.own.asking = Some((prompt, Instant::now()));
                self.request_redraw();
            }
            Err(why) => log::warn!("own_extensions could not ask: {why}"),
        }
    }

    /// The question closed: `y` lets every entry in and keeps it; anything else lets in only
    /// what the record held, and asks again at the next start. CEF may start either way.
    fn own_extensions_answered(&mut self) {
        let allowed = self.editor.take_agent_allowed();
        let work = &mut self.browser.own;
        work.asking = None;
        let wanted = work.wanted.take().unwrap_or_default();
        let names = |all: &[Own]| (all.iter().map(Own::name)).collect::<Vec<_>>().join(", ");
        let (kept, refused) = answered(wanted, work.confirmed.hosts(), allowed);
        let lines: Vec<String> = kept.iter().map(line).collect();
        work.confirmed.replace(&lines);
        let echo = if refused.is_empty() {
            format!(
                "Your own extensions load with the browser: {}",
                names(&kept)
            )
        } else {
            format!(
                "Not loaded: {}; {FILE_NAME} asks again at the next start",
                names(&refused)
            )
        };
        (work.refused).extend(
            refused
                .iter()
                .map(|own| format!("{} was not loaded: you did not say y to it", own.name())),
        );
        work.allowed = kept;
        self.editor.echo(echo);
        self.request_redraw();
    }

    /// CEF's start refused one of the person's own extensions, as `why` says.
    pub(super) fn own_refused(&mut self, why: String) {
        self.browser.own.refused.push(why);
    }

    /// What `*Browser extensions*` lists of the person's own: those let in, those that wait
    /// for the person's `y`, and each one left out, with why.
    pub(super) fn own_listed(&self) -> (&[Own], Vec<Own>, &[String]) {
        let work = &self.browser.own;
        let waiting = unasked(
            work.wanted.as_deref().unwrap_or_default(),
            work.confirmed.hosts(),
        );
        (&work.allowed, waiting, &work.refused)
    }

    /// Whether a key, as `y`, is dropped as the question just opened, or as a held key's
    /// repeat while it is open.
    pub(in crate::app) fn own_question_drops(&self, repeat: bool) -> bool {
        let Some((prompt, at)) = self.browser.own.asking else {
            return false;
        };
        let shown = self.editor.prompt().is_some_and(|open| open.id() == prompt);
        shown && crate::app::browser_update::drops(at, Instant::now(), repeat)
    }
}

/// Those of `wanted` the record's lines `held` do not hold: what the person is asked about.
fn unasked(wanted: &[Own], held: &[String]) -> Vec<Own> {
    (wanted.iter())
        .filter(|own| !held.contains(&line(own)))
        .cloned()
        .collect()
}

/// `wanted` after the person's answer, `yes` or not, with the record's lines `held`: those let
/// in, which the record keeps alone from now on, and those left out until the next start asks
/// again.
fn answered(wanted: Vec<Own>, held: &[String], yes: bool) -> (Vec<Own>, Vec<Own>) {
    if yes {
        return (wanted, Vec::new());
    }
    wanted
        .into_iter()
        .partition(|own| held.contains(&line(own)))
}

/// `*Messages*`' line for `one`, the person's own, from `package`.
fn loaded_line(
    one: &oso_browser::extensions::Loaded,
    package: &std::path::Path,
    sha256: &[u8; 32],
    reach: &[String],
) -> String {
    let hex: String = sha256.iter().map(|byte| format!("{byte:02x}")).collect();
    let reach = if reach.is_empty() {
        "nothing".to_owned()
    } else {
        reach.join(", ")
    };
    format!(
        "Browser: loaded your own extension {} {} ({}), not from the Chrome Web Store, from {}, \
         SHA-256 {hex}; it may reach {reach}",
        one.title,
        one.version,
        one.id,
        package.display()
    )
}

/// `one` with its package's path made absolute from `home`, if oso may load it and the record
/// can keep it.
fn entry_of(one: &OwnExtension, home: Option<&std::path::Path>) -> Result<Own, String> {
    let package = match one.package.strip_prefix("~/") {
        Some(rest) => home.ok_or("~/ needs a home directory")?.join(rest),
        None => PathBuf::from(&one.package),
    };
    let own = Own::new(&one.name, &one.id, &package)?;
    // What the record keeps, so that a `y` is kept too.
    let path = own.package().to_str().unwrap_or_default();
    if !crate::config::is_package(path) {
        return Err("its package's path holds what the record cannot keep".to_owned());
    }
    Ok(own)
}

/// When the question may open: once [`IDLE`] has passed since oso's window took the keyboard,
/// at `keyboard`, and since the person's last key, at `typed`; never while it lacks it.
fn free_at(keyboard: Option<Instant>, typed: Option<Instant>) -> Option<Instant> {
    let since = keyboard?;
    Some(typed.map_or(since, |typed| typed.max(since)) + IDLE)
}

/// The question whether `new` may load, naming each, or with `counted` only how many, as
/// `*Messages*` lists them.
fn question(new: &[Own], counted: bool) -> String {
    let what = match new {
        [one] if !counted => format!(
            "your own extension {} ({}) from {}",
            one.name(),
            one.id(),
            one.package().display()
        ),
        _ if counted => format!(
            "{} of your own extensions, as *Messages* lists them,",
            new.len()
        ),
        _ => format!(
            "your own extensions {}",
            (new.iter().map(Own::name)).collect::<Vec<_>>().join(", ")
        ),
    };
    format!("{FILE_NAME} loads {what} into every page of yours, 1Password's included. Allow it?")
}

#[path = "own_reload.rs"]
mod reload;

#[cfg(test)]
#[path = "own_tests.rs"]
mod tests;
