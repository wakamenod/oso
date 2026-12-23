//! The permission mode's rules (ADR 0165, part 3b): what is shown and carried, the cycle, and a
//! switch from its request to its fallback, a resume in the new mode, or refused.
//!
//! Must not depend on: the app or a process; the tests give the instants.

use std::time::Instant;

use super::{ANSWER_WAIT, ModeState, Process, Refusal, Then};
use crate::channel::protocol::mode::PermissionMode::{self, AcceptEdits, Auto, Default, Plan};
use crate::sessions::driver::claude::wire::control::{self, INITIALIZE};
use crate::sessions::driver::claude::wire::{Own, parse};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::request::Request;
use crate::sessions::native::control::tests::{ok, on};
use crate::sessions::native::control::{Answered, Control};

pub(super) const IDLE: Process = Process {
    idle: true,
    spoke: true,
    resumable: true,
};
const BUSY: Process = Process {
    idle: false,
    ..IDLE
};

pub(super) fn in_mode(name: &str) -> ModeState {
    let mut modes = ModeState::default();
    assert!(modes.said(name, false));
    modes
}

/// A control layer whose `initialize` was refused: tier 1.
fn tier_one(now: Instant) -> Control {
    let mut control = Control::started(now);
    let answered = control.answered(&crate::sessions::native::control::tests::refused(
        INITIALIZE,
    ));
    assert!(matches!(answered, Answered::Initialize(Some(_))));
    control
}

/// The id and mode a switch begun on tier 2 asks with.
pub(super) fn asked(
    modes: &mut ModeState,
    control: &mut Control,
    now: Instant,
) -> (u64, PermissionMode) {
    match modes.begin(Some(control), IDLE, now) {
        Ok(Then::Request(id, mode)) => (id, mode),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_cycle_is_the_terminals_and_a_mode_oso_never_sends_goes_to_default() {
    let now = Instant::now();
    for (from, to) in [
        ("default", AcceptEdits),
        ("acceptEdits", Plan),
        ("plan", Auto),
        ("auto", Default),
        ("bypassPermissions", Default),
        ("dontAsk", Default),
    ] {
        let mut modes = in_mode(from);
        let mut control = on(now);
        assert_eq!(asked(&mut modes, &mut control, now).1, to, "from {from}");
    }
    let mut control = on(now);
    assert_eq!(
        ModeState::default().begin(Some(&mut control), IDLE, now),
        Err(Refusal::Unknown)
    );
}

#[test]
fn the_mode_shown_is_the_clis_and_odd_text_is_not_shown() {
    let mut modes = in_mode("plan");
    assert_eq!(modes.shown(), Some("plan"));
    assert!(!modes.said("plan", false), "the same");
    assert!(!modes.said("", false), "says nothing");
    assert!(modes.said("bypassPermissions", false));
    assert!(!modes.said("bypassPermissions", false), "the same");
    assert_eq!(modes.shown(), Some("bypassPermissions"));
    assert!(modes.said("plan\u{202e}", false));
    assert_eq!(modes.shown(), None, "not readable as itself");
    assert!(modes.said("acceptEdits", false));
    assert_eq!(modes.shown(), Some("acceptEdits"));
}

#[test]
fn a_new_process_carries_a_mode_that_asks_or_one_the_person_chose_and_none_else() {
    assert_eq!(in_mode("plan").for_start(), Some(Plan));
    assert_eq!(in_mode("default").for_start(), Some(Default));
    // The stream is not authenticated: a line a tool wrote can say a mode that asks less.
    assert_eq!(in_mode("auto").for_start(), None, "not the person's");
    assert_eq!(in_mode("acceptEdits").for_start(), None, "not the person's");
    assert_eq!(in_mode("bypassPermissions").for_start(), None);
    assert_eq!(in_mode("dontAsk").for_start(), None);
    assert_eq!(ModeState::default().for_start(), None, "the settings' mode");

    // Chosen by the person's switch, it is carried while the CLI says it.
    let now = Instant::now();
    let (mut control, mut modes) = (on(now), in_mode("default"));
    let (id, _) = asked(&mut modes, &mut control, now);
    assert_eq!(modes.answered(&mut control, id, None, IDLE), Vec::new());
    assert!(modes.said("acceptEdits", false));
    assert_eq!(modes.for_start(), Some(AcceptEdits));
    assert!(
        modes.said("acceptEdits", false),
        "the new process says it: none of its was shown before"
    );
    assert!(modes.said("auto", false), "a line no switch asked for");
    assert_eq!(
        modes.for_start(),
        Some(Default),
        "not the settings' mode either"
    );
    assert!(modes.said("bypassPermissions", false));
    assert_eq!(modes.carried(), Some(Default));
}

#[test]
fn a_fork_starts_as_its_source_would() {
    let source = in_auto();
    let mut fork = source.forked();
    assert_eq!(fork.shown(), None, "until the fork says one");
    assert_eq!(fork.for_start(), Some(Auto));
    assert!(!fork.ended(false), "it ended before it spoke");
    assert_eq!(
        fork.carried(),
        Some(Auto),
        "the person chose it in the source"
    );
    assert!(fork.said("auto", false));
    assert_eq!(fork.carried(), Some(Auto));
    assert_eq!(in_mode("auto").forked().carried(), None, "nobody switched");
}

#[test]
fn a_mode_oso_gave_is_carried_and_switched_from_until_the_process_says_one() {
    let now = Instant::now();
    // Tier 2: a second switch before the CLI's word goes on from the first.
    let (mut control, mut modes) = (on(now), in_mode("default"));
    let (id, _) = asked(&mut modes, &mut control, now);
    assert_eq!(modes.answered(&mut control, id, None, IDLE), Vec::new());
    assert_eq!(asked(&mut modes, &mut control, now).1, Plan);

    // Tier 1: a step down from `auto` stays down, though the process ends before it speaks.
    let mut control = tier_one(now);
    let mut modes = in_auto();
    assert_eq!(modes.carried(), Some(Auto), "the person chose it");
    assert_eq!(
        modes.begin(Some(&mut control), IDLE, now),
        Ok(Then::Respawn(Default))
    );
    assert_eq!(modes.for_start(), Some(Default));
    assert!(!modes.ended(false), "the process ended before it spoke");
    assert_eq!(modes.carried(), Some(Default), "not the `auto` it left");
    assert!(modes.said("default", false), "the next process says it");
    assert_eq!(modes.shown(), Some("default"));
    assert_eq!(modes.carried(), Some(Default));
}

/// A session the person's switch put in `auto` on tier 2, as the CLI then says.
fn in_auto() -> ModeState {
    let now = Instant::now();
    let mut control = on(now);
    let mut modes = in_mode("plan");
    let (id, mode) = asked(&mut modes, &mut control, now);
    assert_eq!(mode, Auto);
    assert_eq!(modes.answered(&mut control, id, None, IDLE), Vec::new());
    assert!(modes.said("auto", false));
    modes
}

#[test]
fn a_switch_whose_process_ends_without_resuming_is_over() {
    let now = Instant::now();
    let mut control = tier_one(now);
    let mut modes = in_mode("plan");
    assert_eq!(
        modes.begin(Some(&mut control), IDLE, now),
        Ok(Then::Respawn(Auto))
    );
    assert!(!modes.ended(true), "resumes");
    assert!(modes.respawns());
    assert!(modes.ended(false), "came to nothing");
    assert!(!modes.respawns());
    assert_eq!(modes.carried(), Some(Plan), "the mode it was in");
    assert_eq!(modes.begin(None, IDLE, now), Err(Refusal::NotRunning));

    let (mut control, mut modes) = (on(now), in_mode("default"));
    asked(&mut modes, &mut control, now);
    assert!(!modes.ended(false));
    assert_eq!(modes.deadline(), None, "a request that waited is over");
    let held = Process {
        resumable: false,
        ..IDLE
    };
    let mut control = tier_one(now);
    assert_eq!(
        modes.begin(Some(&mut control), held, now),
        Err(Refusal::Held)
    );
}

#[test]
fn on_tier_two_a_switch_is_a_request_that_changes_nothing_shown() {
    let now = Instant::now();
    let mut control = on(now);
    let mut modes = in_mode("default");
    let (id, mode) = asked(&mut modes, &mut control, now);
    assert_eq!(mode, AcceptEdits);
    let line: serde_json::Value =
        serde_json::from_str(&control::request(id, Request::SetPermissionMode(mode))).unwrap();
    assert_eq!(line["request"]["subtype"], "set_permission_mode");
    assert_eq!(line["request"]["mode"], "acceptEdits");
    assert_eq!(
        modes.begin(Some(&mut control), IDLE, now),
        Err(Refusal::Already)
    );
    assert_eq!(modes.deadline(), Some(now + ANSWER_WAIT));
    assert_eq!(
        modes.answered(&mut control, id + 1, None, IDLE),
        Vec::new(),
        "not its answer"
    );
    assert_eq!(modes.answered(&mut control, id, None, IDLE), Vec::new());
    assert_eq!(modes.deadline(), None);
    assert_eq!(modes.shown(), Some("default"), "until the CLI says so");
    assert!(!modes.respawns());
    assert!(modes.said("acceptEdits", false));
    assert_eq!(asked(&mut modes, &mut control, now).1, Plan);
}

#[test]
fn a_request_unanswered_or_refused_falls_back_to_a_resume_while_idle() {
    let now = Instant::now();
    let resumed = |why: &str| vec![Then::Log(why.to_owned()), Then::Respawn(AcceptEdits)];

    let (mut control, mut modes) = (on(now), in_mode("default"));
    let (id, _) = asked(&mut modes, &mut control, now);
    assert_eq!(modes.due(&mut control, IDLE, now), Vec::new(), "not yet");
    assert_eq!(
        modes.due(&mut control, IDLE, now + ANSWER_WAIT),
        resumed("set_permission_mode was not answered")
    );
    assert!(modes.respawns());
    assert_eq!(control.answered(&ok(id)), Answered::Other, "forgotten");
    assert_eq!(modes.deadline(), None);
    assert_eq!(modes.shown(), Some("default"));
    assert_eq!(modes.for_start(), Some(AcceptEdits), "the resume's mode");
    assert!(!modes.respawns());
    assert_eq!(
        modes.for_start(),
        Some(AcceptEdits),
        "until the process says one"
    );
    assert!(modes.said("acceptEdits", false));
    assert_eq!(modes.for_start(), Some(AcceptEdits), "the person chose it");

    let (mut control, mut modes) = (on(now), in_mode("default"));
    let (id, _) = asked(&mut modes, &mut control, now);
    assert_eq!(
        modes.answered(&mut control, id, Some("invalid_mode"), IDLE),
        resumed("set_permission_mode was refused: invalid_mode")
    );

    let (mut control, mut modes) = (on(now), in_mode("default"));
    asked(&mut modes, &mut control, now);
    assert_eq!(
        modes.not_written(&mut control, IDLE),
        resumed("the set_permission_mode request was not written")
    );
}

#[test]
fn during_a_turn_a_fallback_is_refused_until_idle() {
    let now = Instant::now();
    let (mut control, mut modes) = (on(now), in_mode("default"));
    asked(&mut modes, &mut control, now);
    assert_eq!(
        modes.due(&mut control, BUSY, now + ANSWER_WAIT),
        vec![
            Then::Log("set_permission_mode was not answered".to_owned()),
            Then::Refused(Refusal::Busy)
        ]
    );
    assert!(!modes.respawns());
    assert_eq!(modes.deadline(), None, "fired once");
    assert_eq!(modes.due(&mut control, BUSY, now + ANSWER_WAIT), Vec::new());
    let (id, _) = asked(&mut modes, &mut control, now);
    assert!(id > 0, "a new switch may begin");
}

#[test]
fn on_tier_one_a_switch_resumes_an_idle_session_and_is_refused_else() {
    let now = Instant::now();
    let mut control = tier_one(now);
    let mut modes = in_mode("plan");
    assert_eq!(
        modes.begin(Some(&mut control), BUSY, now),
        Err(Refusal::Busy)
    );
    let unspoken = Process {
        spoke: false,
        ..IDLE
    };
    assert_eq!(
        modes.begin(Some(&mut control), unspoken, now),
        Err(Refusal::Unspoken)
    );
    assert_eq!(
        modes.begin(Some(&mut control), IDLE, now),
        Ok(Then::Respawn(Auto))
    );
    assert!(modes.respawns());
    assert_eq!(
        modes.begin(Some(&mut control), IDLE, now),
        Err(Refusal::Already)
    );
    assert_eq!(modes.for_start(), Some(Auto));
}

#[test]
fn with_no_process_or_one_starting_nothing_changes() {
    let now = Instant::now();
    let mut modes = in_mode("default");
    assert_eq!(modes.begin(None, IDLE, now), Err(Refusal::NotRunning));
    let mut starting = Control::started(now);
    assert_eq!(
        modes.begin(Some(&mut starting), IDLE, now),
        Err(Refusal::Starting)
    );
    assert!(!modes.respawns());
}

#[test]
fn a_new_process_ends_a_request_that_waited() {
    let now = Instant::now();
    let (mut control, mut modes) = (on(now), in_mode("plan"));
    asked(&mut modes, &mut control, now);
    assert_eq!(modes.for_start(), Some(Plan));
    assert_eq!(modes.deadline(), None);
    let mut control = on(now);
    assert_eq!(asked(&mut modes, &mut control, now).1, Auto);
}

#[test]
fn initialize_says_the_mode_the_session_is_in() {
    let answer = |line: &str| match parse(line.as_bytes()) {
        Event::Claude(Own::Answer(answer)) => answer.mode,
        other => panic!("{other:?}"),
    };
    let plan = r#"{"type":"control_response","response":{"subtype":"success","request_id":"oso-0","response":{"current_permission_mode":"plan"}}}"#;
    assert_eq!(answer(plan), Some("plan".to_owned()));
    let none = r#"{"type":"control_response","response":{"subtype":"success","request_id":"oso-0","response":{}}}"#;
    assert_eq!(answer(none), None);
}

#[test]
fn a_mode_the_cli_says_after_an_answer_wins_over_the_one_asked() {
    let now = Instant::now();
    let (mut control, mut modes) = (on(now), in_mode("default"));
    let (id, _) = asked(&mut modes, &mut control, now);
    assert_eq!(modes.answered(&mut control, id, None, IDLE), Vec::new());
    assert!(modes.said("plan", false));
    assert_eq!(modes.carried(), Some(Plan));
    assert_eq!(asked(&mut modes, &mut control, now).1, Auto);
}

#[test]
fn a_plan_approved_with_a_mode_is_the_persons_choice() {
    let mut modes = in_mode("plan");
    modes.chose(AcceptEdits);
    assert_eq!(modes.carried(), Some(AcceptEdits), "before the CLI says it");
    assert!(modes.said("acceptEdits", false));
    assert_eq!(modes.for_start(), Some(AcceptEdits));
    assert!(modes.said("acceptEdits", false), "the new process says it");
    assert!(modes.said("auto", false), "no approval asked for it");
    assert_eq!(modes.carried(), Some(Default));
}

#[test]
fn a_session_an_oso_restart_resumes_starts_in_the_mode_carried_and_keeps_it() {
    let mut modes = ModeState::restarted(Some(AcceptEdits));
    assert_eq!(modes.for_start(), Some(AcceptEdits));
    assert!(modes.said("acceptEdits", false));
    assert_eq!(
        modes.carried(),
        Some(AcceptEdits),
        "the person's, before the restart"
    );
    // A mode that asks less, which the stream alone says, is not carried.
    assert!(modes.said("auto", false));
    assert_eq!(modes.carried(), Some(Default));
    let mut none = ModeState::restarted(None);
    assert_eq!(
        none.for_start(),
        None,
        "nobody switched it: the settings' mode"
    );
    assert!(none.said("auto", false));
    assert_eq!(none.carried(), None);
}

/// A process is stopped to resume only idle, given a message and free to resume, whatever the
/// respawn is for.
#[test]
fn a_respawn_waits_for_an_idle_spoken_free_process() {
    assert_eq!(IDLE.respawn_refusal(), None);
    assert_eq!(BUSY.respawn_refusal(), Some(Refusal::Busy));
    let unspoken = Process {
        spoke: false,
        ..IDLE
    };
    assert_eq!(unspoken.respawn_refusal(), Some(Refusal::Unspoken));
    let held = Process {
        resumable: false,
        ..IDLE
    };
    assert_eq!(held.respawn_refusal(), Some(Refusal::Held));
}

/// The phone's, or a forged line's, is shown while Remote Control is asked for, and never
/// carried (ADR 0181).
#[test]
fn a_mode_no_switch_here_gave_is_not_carried_while_remote_control_is_asked_for() {
    for (chosen, said, carried) in [
        // The person's `auto`, put to `default` from the phone, then to `auto` again.
        (Some(Auto), &["default"][..], Default),
        (Some(Auto), &["default", "auto"], Default),
        (Some(Auto), &["plan", "auto"], Default),
        (Some(Auto), &["bypassPermissions"], Default),
        (Some(Auto), &["plan\u{202e}", "auto"], Default),
        (Some(Default), &["auto"], Default),
        (Some(Plan), &["auto"], Plan),
        (Some(Plan), &["default"], Plan),
        (Some(Plan), &["auto", "plan", "auto"], Plan),
        (Some(AcceptEdits), &["plan"], Default),
        // Nobody switched: the settings' mode is not gone back to.
        (None, &["auto"], Default),
        (None, &["default", "acceptEdits"], Default),
    ] {
        let mut modes = in_mode("acceptEdits");
        if let Some(mode) = chosen {
            modes.chose(mode);
            modes.said(mode.name(), false);
            assert_eq!(modes.carried(), Some(mode));
        }
        for text in said {
            modes.said(text, true);
        }
        let shown = said.last().copied().filter(|text| text.is_ascii());
        assert_eq!(modes.shown(), shown, "it is shown");
        assert_eq!(modes.carried(), Some(carried), "{chosen:?} {said:?}");
        assert_eq!(modes.forked().carried(), Some(carried));
        assert_eq!(modes.for_start(), Some(carried));
        // In the next process too, whatever its stream says.
        modes.said(carried.name(), false);
        modes.said("auto", false);
        assert_eq!(modes.carried(), Some(Default), "{chosen:?} {said:?}");
    }
}

#[test]
fn the_persons_switch_here_is_carried_while_remote_control_is_asked_for() {
    let now = Instant::now();
    let (mut control, mut modes) = (on(now), in_mode("default"));
    assert!(!modes.said("default", true), "said again");
    assert_eq!(modes.carried(), Some(Default));
    let (id, mode) = asked(&mut modes, &mut control, now);
    assert_eq!(mode, AcceptEdits);
    // Said before the answer, it is not the switch's until that comes.
    assert!(modes.said("acceptEdits", true));
    assert_eq!(modes.carried(), Some(Default));
    assert_eq!(modes.answered(&mut control, id, None, IDLE), Vec::new());
    assert!(!modes.said("acceptEdits", true));
    assert_eq!(modes.carried(), Some(AcceptEdits));
    // The phone's, and the person's again after it.
    assert!(modes.said("auto", true));
    assert_eq!(modes.carried(), Some(Default));
    modes.chose(AcceptEdits);
    assert!(modes.said("acceptEdits", true));
    assert_eq!(modes.carried(), Some(AcceptEdits));
}

/// A mode said while a switch to it is in flight is not the switch's once that comes to nothing.
#[test]
fn a_mode_said_while_a_switch_to_it_comes_to_nothing_is_not_carried() {
    let now = Instant::now();
    for chosen in [None, Some(Auto)] {
        for end in 0..5 {
            let (mut control, mut modes) = (on(now), in_mode("plan"));
            if let Some(mode) = chosen {
                modes.chose(mode);
                modes.said(mode.name(), false);
                modes.said("plan", false);
            }
            let (id, mode) = asked(&mut modes, &mut control, now);
            assert_eq!(mode, Auto);
            assert!(modes.said("auto", true));
            let refused = vec![Then::Refused(Refusal::Busy)];
            match end {
                0 => {
                    let then = modes.answered(&mut control, id, Some("no"), BUSY);
                    assert_eq!(then[1..], refused);
                }
                1 => {
                    let then = modes.due(&mut control, BUSY, now + ANSWER_WAIT);
                    assert_eq!(then[1..], refused);
                }
                2 => assert!(!modes.ended(false)),
                3 => assert_eq!(modes.forked().carried(), Some(Plan)),
                _ => {}
            }
            assert_eq!(modes.carried(), Some(Plan), "{chosen:?} {end}");
            assert_eq!(modes.for_start(), Some(Plan));
            modes.said("plan", false);
            modes.said("auto", false);
            assert_eq!(modes.carried(), Some(Default));
        }
    }
}

#[test]
fn the_mode_not_carried_stays_so_through_a_restart_and_a_respawn_that_fails() {
    let now = Instant::now();
    let mut modes = in_mode("auto");
    modes.chose(Auto);
    modes.said("auto", false);
    modes.said("default", true);
    modes.said("auto", true);
    let mut next = ModeState::restarted(modes.carried());
    assert_eq!(next.for_start(), Some(Default));
    next.said("auto", false);
    assert_eq!(next.carried(), Some(Default));
    // A tier-1 switch is the person's, until it comes to nothing.
    let mut control = tier_one(now);
    let then = modes.begin(Some(&mut control), IDLE, now);
    assert_eq!(then, Ok(Then::Respawn(Default)));
    assert!(modes.ended(false));
    assert_eq!(modes.carried(), Some(Default));
    // One from elsewhere while the person's is pending.
    let mut modes = in_mode("default");
    modes.chose(Auto);
    modes.said("acceptEdits", true);
    modes.said("auto", true);
    assert_eq!(modes.carried(), Some(Default));
}

/// Whatever the stream says in a process that may be connected, the next start asks, unless the
/// person's last choice was what the process was in ever since.
mod any {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn mode_from_elsewhere_is_not_carried(
            steps in prop::collection::vec((0..4u8, 0..6usize), 0..40),
        ) {
            let names = ["default", "acceptEdits", "plan", "auto", "bypassPermissions", "dontAsk"];
            let mut modes = ModeState::default();
            modes.said("default", false);
            // The person's choice, while nothing else was said since.
            let mut held = None;
            for (step, at) in steps {
                match step {
                    0 | 1 => {
                        modes.said(names[at], true);
                        held = held.filter(|mode: &PermissionMode| mode.name() == names[at]);
                    }
                    2 => {
                        let mode = PermissionMode::ALL[at % 4];
                        modes.chose(mode);
                        held = Some(mode);
                    }
                    _ => {
                        let carried = modes.for_start();
                        held = held.filter(|mode| Some(*mode) == carried);
                    }
                }
                let carried = modes.carried();
                if let Some(mode @ (AcceptEdits | Auto)) = carried {
                    prop_assert_eq!(held, Some(mode));
                }
                prop_assert_eq!(modes.forked().carried(), carried);
            }
        }
    }
}
