//! How far an update is, as the header says it (ADR 0212): what the updater's thread and the
//! install's told last, in words, and the clock of the mark that turns while there is no share to
//! show. A daily look's download shows as an asked one's does, with no message, and a look that
//! found nothing shows nothing unless it was asked for.
//!
//! Must not depend on: files or threads; it says what it is told.

use std::time::Instant;

use oso_browser::update::{Build, Progress, Step};

use super::asks::Asks;
use crate::app::App;
use crate::app::draw::UpdateShown;
use crate::sessions::list::SPINNER;
use crate::sessions::spinner::Clock;

/// The mark of what goes on while it does not turn, as `*Spaces*` has it.
const STILL: char = '▶';

/// What is being installed, and the step it reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Staging {
    /// As the messages name it, `oso 0.1.0 (dist-9)` or `CEF <version>`.
    pub(super) named: String,
    /// How a line about it starts in `*Messages*`.
    pub(super) prefix: &'static str,
    /// As the header names it, `dist-9` or `CEF 158`.
    pub(super) build: String,
    pub(super) step: Option<Step>,
}

/// The mark that turns, and when it turns next.
#[derive(Debug, Default)]
pub(in crate::app) struct Mark {
    clock: Clock,
    frame: Option<usize>,
    due: Option<Instant>,
}

impl Mark {
    fn mark(&self) -> char {
        self.frame
            .map_or(STILL, |frame| SPINNER[frame % SPINNER.len()])
    }
}

/// What the header names `build` by: `dist-9`, or a CEF build's first number, `CEF 158`, or a font's
/// family.
pub(super) fn short(build: &Build) -> String {
    match build {
        Build::Dist(number) => format!("dist-{number}"),
        Build::Cef(version) => short_cef(version),
        Build::Font(family) => family.clone(),
    }
}

/// `CEF 158` for the CEF build `version`.
pub(super) fn short_cef(version: &str) -> String {
    format!("CEF {}", version.split('.').next().unwrap_or(version))
}

/// What an ask is told of `progress`: `dist-9: 118 of 281 MiB downloaded (42%)`.
pub(super) fn details(progress: &Progress) -> String {
    match progress {
        Progress::Downloading {
            build,
            received,
            size,
        } => format!(
            "{}: {} of {} MiB downloaded ({}%)",
            short(build),
            received >> 20,
            size >> 20,
            received.saturating_mul(100) / (*size).max(1)
        ),
        Progress::Verifying { build, step, of } => {
            format!("{}: downloaded; check {step} of {of} runs", short(build))
        }
    }
}

/// What the header says, `mark` before what has no share to show: the install, or else what a
/// check does.
fn shown(asks: &Asks, staging: Option<&Staging>, mark: char) -> Option<UpdateShown> {
    if let Some(staging) = staging {
        let build = &staging.build;
        let Some(step) = staging.step else {
            return Some(UpdateShown::goes(mark, &format!("{build} installing")));
        };
        let (at, of) = step.place();
        // macOS may ask for the key, and nothing goes on until it is answered.
        return Some(if step == Step::Sign {
            UpdateShown::MayWait(format!("⚠ {build} signing {at}/{of}: keychain"))
        } else {
            UpdateShown::goes(mark, &format!("{build} installing {at}/{of}"))
        });
    }
    match asks.progress() {
        Some(Progress::Downloading {
            build,
            received,
            size,
        }) => Some(UpdateShown::downloads(&short(build), *received, *size)),
        Some(Progress::Verifying { build, step, of }) => Some(UpdateShown::goes(
            mark,
            &format!("{} verifying {step}/{of}", short(build)),
        )),
        None if asks.waits() => Some(UpdateShown::goes(mark, "looking for updates")),
        None => None,
    }
}

impl App {
    /// What the header says of an update now, if one is under way.
    pub(in crate::app) fn update_shown(&self) -> Option<UpdateShown> {
        let asks = &self.browser.updates.as_ref()?.asked;
        let staging = self.browser.install.staging.as_ref();
        let shown = shown(asks, staging, self.browser.update_mark.mark());
        if self.configuration.marks_as_images() {
            return shown.map(UpdateShown::with_image);
        }
        shown
    }

    /// Before a frame: turns the mark, in step with `*Spaces*`', and returns what the header
    /// says. The clock runs only while a window in sight shows a mark that turns.
    pub(in crate::app) fn turn_update_mark(&mut self) -> Option<UpdateShown> {
        let now = Instant::now();
        let goes = matches!(self.update_shown(), Some(UpdateShown::Goes { .. }));
        // While a prompt is open no window has the look of a selected one, which says it.
        let turns = goes && !self.watch.out_of_sight() && self.editor.prompts().is_empty();
        let spaces = self.watch.clock();
        let mark = &mut self.browser.update_mark;
        mark.clock.set_spinner(spaces.spins());
        mark.clock.in_step(spaces);
        mark.frame = turns.then(|| mark.clock.frame(now)).flatten();
        mark.clock.drawn(turns, false, now);
        mark.due = mark.clock.due();
        self.update_shown()
    }

    /// When the mark turns next.
    pub(in crate::app) fn update_mark_deadline(&self) -> Option<Instant> {
        self.browser.update_mark.due
    }

    /// The mark turns, once its time came: the header is drawn again, once.
    pub(in crate::app) fn update_mark_due(&mut self) {
        let due = &mut self.browser.update_mark.due;
        if due.is_some_and(|due| Instant::now() >= due) {
            *due = None;
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests;
