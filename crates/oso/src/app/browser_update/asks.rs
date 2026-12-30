//! The asks of `browser-update-check` and `dist-update-check` (ADR 0206, ADR 0212), as the UI
//! thread holds them: whether one still waits for its answer, how far a check is with the build it
//! fetches meanwhile, and what a command that asks says at once. One ask waits at a time, from when
//! it is sent to when the results that answer it are said, so a check never ends with an ask
//! forgotten, and a second ask starts no second check.
//!
//! Must not depend on: the app, the threads or files; it says what it is told.

use oso_browser::update::{Build, Progress};

use super::shown::details;

/// What was asked and is not answered yet, and what is known meanwhile.
#[derive(Debug, Default)]
pub(super) struct Asks {
    /// An ask went to the updater's thread, and its results are not in yet.
    waits: bool,
    /// How far a check, asked for or daily, is with the build it fetches.
    progress: Option<Progress>,
}

impl Asks {
    /// A command asks now, in a `dist` or not: what to say at once, and whether the ask goes to
    /// the updater's thread.
    pub(super) fn ask(&mut self, dist: bool) -> (String, bool) {
        let send = !self.waits;
        self.waits = true;
        // A theme's font is fetched on the same thread, and is no part of a check.
        let progress = self.progress.as_ref();
        let progress = progress.filter(|p| !matches!(build(p), Build::Font(_)));
        let said = match (send, progress) {
            // The daily look fetches it, and said nothing.
            (true, Some(progress)) => format!("{}: {}", prefix(progress), details(progress)),
            (true, None) if dist => "Looking for a newer oso and a new CEF build…".to_owned(),
            (true, None) => "Looking for a new CEF build…".to_owned(),
            (false, Some(progress)) => format!(
                "{}: a check is already running; {}",
                prefix(progress),
                details(progress)
            ),
            (false, None) => {
                "A check for updates is already running; it says what it found once it ends"
                    .to_owned()
            }
        };
        (said, send)
    }

    /// A check is as far as `progress` says, or fetches nothing now: what to say, if an ask waits
    /// and it is about to download a dist.
    pub(super) fn progressed(&mut self, progress: Option<Progress>) -> Option<String> {
        let dist = |progress: Option<&Progress>| match progress.map(build) {
            Some(Build::Dist(number)) => Some(*number),
            _ => None,
        };
        let found = dist(progress.as_ref());
        let new = found.filter(|_| found != dist(self.progress.as_ref()));
        self.progress = progress;
        new.filter(|_| self.waits).map(found_said)
    }

    /// How far a check is with the build it fetches, if it fetches one.
    pub(super) fn progress(&self) -> Option<&Progress> {
        self.progress.as_ref()
    }

    /// Whether an ask waits for its answer.
    pub(super) fn waits(&self) -> bool {
        self.waits
    }

    /// A check ended, and its results answer an ask or not.
    pub(super) fn ended(&mut self, answers: bool) {
        self.progress = None;
        if answers {
            self.waits = false;
        }
    }

    /// The updater's thread ended, so no ask is answered any more: whether one waited.
    pub(super) fn stopped(&mut self) -> bool {
        std::mem::take(self).waits
    }
}

fn build(progress: &Progress) -> &Build {
    match progress {
        Progress::Downloading { build, .. } | Progress::Verifying { build, .. } => build,
    }
}

/// How a line about `progress` starts in `*Messages*`.
fn prefix(progress: &Progress) -> &'static str {
    match build(progress) {
        Build::Dist(_) => "oso",
        Build::Cef(_) => "Browser",
        Build::Font(_) => "Font",
    }
}

fn found_said(number: u32) -> String {
    format!(
        "oso: dist-{number} was found and is being downloaded and verified; this can take minutes"
    )
}

#[cfg(test)]
mod tests {
    use oso_browser::update::{Build, Progress};

    use super::Asks;

    /// Half of `build`'s 200 MiB is here.
    fn half(build: Build) -> Option<Progress> {
        Some(Progress::Downloading {
            build,
            received: 100 << 20,
            size: 200 << 20,
        })
    }

    const LOOKS: &str = "Looking for a newer oso and a new CEF build…";
    const FOUND: &str =
        "oso: dist-9 was found and is being downloaded and verified; this can take minutes";

    #[test]
    fn an_ask_says_what_it_looks_for() {
        assert_eq!(Asks::default().ask(true), (LOOKS.to_owned(), true));
        assert_eq!(
            Asks::default().ask(false),
            ("Looking for a new CEF build…".to_owned(), true)
        );
    }

    #[test]
    fn a_second_ask_is_not_sent_and_says_that_a_check_runs() {
        let mut asks = Asks::default();
        assert!(asks.ask(true).1);
        assert_eq!(
            asks.ask(true),
            (
                "A check for updates is already running; it says what it found once it ends"
                    .to_owned(),
                false
            )
        );
        assert_eq!(
            asks.progressed(half(Build::Dist(9))).as_deref(),
            Some(FOUND)
        );
        assert_eq!(
            asks.ask(true),
            (
                "oso: a check is already running; dist-9: 100 of 200 MiB downloaded (50%)"
                    .to_owned(),
                false
            )
        );
        // Said once, however far it comes.
        let checks = Progress::Verifying {
            build: Build::Dist(9),
            step: 3,
            of: 4,
        };
        assert_eq!(asks.progressed(Some(checks)), None);
        assert_eq!(
            asks.ask(true).0,
            "oso: a check is already running; dist-9: downloaded; check 3 of 4 runs"
        );
        // Answered: the next ask looks again.
        asks.ended(true);
        assert_eq!(asks.ask(true), (LOOKS.to_owned(), true));
    }

    #[test]
    fn a_daily_look_s_download_is_said_only_to_one_who_asks() {
        let mut asks = Asks::default();
        assert_eq!(asks.progressed(half(Build::Dist(9))), None);
        let far = "oso: dist-9: 100 of 200 MiB downloaded (50%)";
        assert_eq!(asks.ask(true), (far.to_owned(), true));
        // The look ended just before the ask reached the thread: the ask still waits.
        asks.ended(false);
        assert!(!asks.ask(true).1);
        asks.ended(true);
        assert!(asks.ask(true).1);
    }

    #[test]
    fn an_ask_does_not_wait_for_a_thread_that_ended() {
        let mut asks = Asks::default();
        assert!(!asks.stopped());
        assert!(asks.ask(true).1);
        asks.progressed(half(Build::Dist(9)));
        assert!(asks.stopped());
        assert_eq!(asks.ask(true), (LOOKS.to_owned(), true));
    }

    #[test]
    fn a_cef_build_s_download_is_no_dist_found() {
        let mut asks = Asks::default();
        assert!(asks.ask(false).1);
        let cef = Build::Cef("158.0.9+gabcdef0+chromium-158.0.8127.99".to_owned());
        assert_eq!(asks.progressed(half(cef)), None);
        assert_eq!(
            asks.ask(false).0,
            "Browser: a check is already running; CEF 158: 100 of 200 MiB downloaded (50%)"
        );
        // The dist after it is said, though something was under way.
        assert_eq!(asks.progressed(None), None);
        assert!(asks.progressed(half(Build::Dist(9))).is_some());
    }
}
