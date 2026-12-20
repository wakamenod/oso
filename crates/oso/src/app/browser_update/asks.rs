//! The asks of `browser-update-check` and `dist-update-check` (ADR 0206, ADR 0212), as the UI
//! thread holds them: whether one still waits for its answer, which dist is being downloaded
//! meanwhile, and what a command that asks says at once. One ask waits at a time, from when it is
//! sent to when the results that answer it are said, so a check never ends with an ask
//! forgotten, and a second ask starts no second check.
//!
//! Must not depend on: the app, the threads or files; it says what it is told.

/// What was asked and is not answered yet, and what is known meanwhile.
#[derive(Debug, Default)]
pub(super) struct Asks {
    /// An ask went to the updater's thread, and its results are not in yet.
    waits: bool,
    /// The number of the dist a check, asked for or daily, is downloading and verifying.
    fetching: Option<u32>,
}

impl Asks {
    /// A command asks now, in a `dist` or not: what to say at once, and whether the ask goes to
    /// the updater's thread.
    pub(super) fn ask(&mut self, dist: bool) -> (String, bool) {
        let send = !self.waits;
        self.waits = true;
        let said = match (send, self.fetching) {
            // The daily look found it, and said nothing.
            (true, Some(number)) => found_said(number),
            (true, None) if dist => "Looking for a newer oso and a new CEF build…".to_owned(),
            (true, None) => "Looking for a new CEF build…".to_owned(),
            (false, Some(number)) => format!(
                "oso: a check is already running; dist-{number} is being downloaded and verified"
            ),
            (false, None) => {
                "A check for updates is already running; it says what it found once it ends"
                    .to_owned()
            }
        };
        (said, send)
    }

    /// A check is about to download the dist `number`: what to say, if an ask waits.
    pub(super) fn found(&mut self, number: u32) -> Option<String> {
        self.fetching = Some(number);
        self.waits.then(|| found_said(number))
    }

    /// A check ended, and its results answer an ask or not.
    pub(super) fn ended(&mut self, answers: bool) {
        self.fetching = None;
        if answers {
            self.waits = false;
        }
    }

    /// The updater's thread ended, so no ask is answered any more: whether one waited.
    pub(super) fn stopped(&mut self) -> bool {
        std::mem::take(self).waits
    }
}

fn found_said(number: u32) -> String {
    format!(
        "oso: dist-{number} was found and is being downloaded and verified; this can take minutes"
    )
}

#[cfg(test)]
mod tests {
    use super::Asks;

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
        assert_eq!(asks.found(9).as_deref(), Some(FOUND));
        assert_eq!(
            asks.ask(true),
            (
                "oso: a check is already running; dist-9 is being downloaded and verified"
                    .to_owned(),
                false
            )
        );
        // Answered: the next ask looks again.
        asks.ended(true);
        assert_eq!(asks.ask(true), (LOOKS.to_owned(), true));
    }

    #[test]
    fn a_daily_look_s_download_is_said_only_to_one_who_asks() {
        let mut asks = Asks::default();
        assert_eq!(asks.found(9), None);
        assert_eq!(asks.ask(true), (FOUND.to_owned(), true));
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
        asks.found(9);
        assert!(asks.stopped());
        assert_eq!(asks.ask(true), (LOOKS.to_owned(), true));
    }
}
