//! A turn that ends behind an open view, on the worker (ADR 0121, "The views of Claude Code 2.1.358,
//! as amended"): the bundled rules on recorded views, the title made to spin or to rest.
//!
//! Must not depend on: `app` or `dispatch`; these tests drive the sessions' own
//! parts, with no window and no terminal.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::super::Core;
use super::{ms, states};
use crate::sessions::engine::UNHURRIED;
use crate::sessions::rules::RuleSet;
use crate::sessions::screen::Evidence;
use crate::sessions::send::{Standing, refusal};
use crate::sessions::state::{GRACE, Reason, State};
use crate::sessions::worker::{Job, Out};

const SPINS: &str = "◐ Claude Code";
const RESTS: &str = "✳ Claude Code";
const WORKING: &str = include_str!("../../../screens/working.txt");
const PERMISSION: &str = include_str!("../../../screens/permission-bash.txt");
const VIEWS: [(&str, &str); 5] = [
    ("help", include_str!("../../../screens/views/help.txt")),
    ("model", include_str!("../../../screens/views/model.txt")),
    ("resume", include_str!("../../../screens/views/resume.txt")),
    ("config", include_str!("../../../screens/views/config.txt")),
    ("viewer", include_str!("../../../screens/viewer-idle.txt")),
];

/// The five views, each as recorded at 48 columns.
fn views() -> impl Iterator<Item = (&'static str, &'static str)> {
    VIEWS.into_iter().map(|(name, file)| {
        let mut sizes = file.split("=== ");
        let view = sizes.find_map(|size| size.strip_prefix("48x50\n"));
        (name, view.unwrap())
    })
}

/// A session on the worker, past its grace period, and its clock.
struct Hosted {
    core: Core,
    at: Instant,
    /// Whether a hold rule matched the newest look, as the app was told.
    held: bool,
}

impl Hosted {
    fn new() -> Self {
        let at = Instant::now();
        let mut core = Core::with_budget(Arc::new(RuleSet::bundled()), UNHURRIED);
        core.handle(Job::Start(1, false), at);
        let at = at + GRACE;
        Self {
            core,
            at,
            held: false,
        }
    }

    /// Shows `text` under `title` for `time`: the states told, each with whether a turn ended.
    /// The screen comes once, so any later look is the worker's own wake-up.
    fn shows(&mut self, text: &str, title: &str, time: Duration) -> Vec<(State, bool)> {
        let evidence = Evidence::new(text.lines(), title, None);
        self.core.handle(Job::Screen(1, evidence), self.at);
        let end = self.at + time;
        let mut told = Vec::new();
        while self.at < end {
            for out in self.core.tick(self.at) {
                match out {
                    Out::Changed(1, change) => told.push((change.state, change.turn_ended)),
                    Out::Judged(1, held) => self.held = held == Some(true),
                    _ => {}
                }
            }
            self.at += ms(50);
        }
        told
    }

    /// Why a paste is refused now, in `state`.
    fn refused(&self, state: State) -> Option<String> {
        let standing = Standing {
            running: true,
            state: Some(state),
            echo_off: false,
            held: self.held,
        };
        refusal("api", standing)
    }
}

#[test]
fn a_turn_that_ends_behind_a_view_is_told_once_and_pastes_stay_refused() {
    for (name, view) in views() {
        let mut session = Hosted::new();
        let told = session.shows(WORKING, SPINS, ms(500));
        assert_eq!(told, [(State::Working, false)], "{name}");
        assert_eq!(
            session.shows(view, SPINS, ms(5000)),
            [],
            "{name}: it goes on"
        );
        let told = session.shows(view, RESTS, ms(5000));
        assert_eq!(told, [(State::Done, true)], "{name}: it ended");
        assert!(session.held, "{name}");
        let why = session.refused(State::Done).unwrap();
        assert!(why.contains("full-screen view"), "{name}: {why}");
        // A next turn behind the same view: told by the title, but for the viewer, whose rule
        // ranks above it.
        let told = session.shows(view, SPINS, ms(1000));
        let next: &[_] = if name == "viewer" {
            &[]
        } else {
            &[(State::Working, false)]
        };
        assert_eq!(told, next, "{name}: the next turn");
    }
}

#[test]
fn a_title_that_spins_again_within_three_looks_ends_no_turn() {
    for (name, view) in views() {
        let mut session = Hosted::new();
        session.shows(WORKING, SPINS, ms(500));
        session.shows(view, SPINS, ms(500));
        for _ in 0..5 {
            assert_eq!(session.shows(view, RESTS, ms(150)), [], "{name}");
            assert_eq!(session.shows(view, SPINS, ms(150)), [], "{name}");
        }
    }
}

/// Claude Code 2.1.322 left its title at rest in a turn: such a title says nothing.
#[test]
fn a_title_that_never_spun_ends_no_turn() {
    for (name, view) in views() {
        let mut session = Hosted::new();
        let told = session.shows(WORKING, RESTS, ms(500));
        assert_eq!(told, [(State::Working, false)], "{name}");
        assert_eq!(session.shows(view, RESTS, ms(5000)), [], "{name}");
    }
}

#[test]
fn no_title_and_one_of_another_kind_end_no_turn() {
    for (name, view) in views() {
        for title in ["", "Claude Code", "api-fix ✳", "* Claude Code"] {
            let mut session = Hosted::new();
            session.shows(WORKING, SPINS, ms(500));
            assert_eq!(
                session.shows(view, title, ms(5000)),
                [],
                "{name}, {title:?}"
            );
        }
    }
}

#[test]
fn a_wait_before_the_view_is_not_ended_by_the_title() {
    for (name, view) in views() {
        let mut session = Hosted::new();
        session.shows(WORKING, SPINS, ms(500));
        let told = session.shows(PERMISSION, RESTS, ms(500));
        let waits = State::NeedsInput(Reason::Permission);
        assert_eq!(told, [(waits, true)], "{name}");
        assert_eq!(session.shows(view, RESTS, ms(5000)), [], "{name}");
    }
}

#[test]
fn a_view_opened_while_nothing_goes_on_tells_nothing() {
    let done = include_str!("../../../screens/done.txt");
    for (name, view) in views() {
        let mut session = Hosted::new();
        session.shows(WORKING, SPINS, ms(500));
        let told = session.shows(done, RESTS, ms(2000));
        assert_eq!(told, [(State::Done, true)], "{name}");
        assert_eq!(
            session.shows(view, RESTS, ms(5000)),
            [],
            "{name}: no second end"
        );
        session.core.handle(Job::Seen(1), session.at);
        let resting = session.shows(done, RESTS, ms(500));
        assert_eq!(resting, [], "{name}");
        assert_eq!(session.shows(view, RESTS, ms(5000)), [], "{name}: idle");
    }
}

/// A look the rules ran out of time on holds too, but no view was seen: a dialog may be there.
#[test]
fn a_look_that_ran_late_ends_no_turn() {
    let (_, view) = views().next().unwrap();
    let mut session = Hosted::new();
    session.shows(WORKING, SPINS, ms(500));
    session.core.budget = Duration::ZERO;
    assert_eq!(session.shows(view, RESTS, ms(5000)), []);
    assert_eq!(states(&session.core.tick(session.at)), []);
}
