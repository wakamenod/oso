//! Which device a run takes, and what is said at its end.
//!
//! Must not depend on: the daemon, a run's thread or the window.

use super::*;

fn device(id: &str, name: &str) -> Device {
    Device {
        id: id.into(),
        name: name.into(),
        platform: "ios".into(),
        emulator: None,
    }
}

fn chosen(id: &str, name: &str) -> Chosen {
    Chosen {
        id: id.into(),
        name: name.into(),
    }
}

#[test]
fn a_kept_device_runs_as_soon_as_it_is_there_and_else_the_choice_opens_at_the_end() {
    let kept = chosen("a", "Old name");
    let there = [device("b", "B"), device("a", "A")];
    let run = Settled::Run(chosen("a", "A"));
    assert_eq!(settle(Wanted::Kept(&kept), &there, false), run);
    assert_eq!(
        settle(Wanted::Kept(&kept), &there[..1], false),
        Settled::Wait
    );
    // The only one there is, but not the one chosen.
    assert_eq!(
        settle(Wanted::Kept(&kept), &there[..1], true),
        Settled::Choose
    );
}

#[test]
fn a_named_device_is_an_id_first_then_a_name() {
    let there = [device("x", "y"), device("y", "Phone")];
    let run = |named| settle(Wanted::Named(named), &there, true);
    assert_eq!(run("y"), Settled::Run(chosen("y", "Phone")));
    assert_eq!(run("Phone"), Settled::Run(chosen("y", "Phone")));
    assert_eq!(run("Tablet"), Settled::Choose);
}

#[test]
fn with_none_wanted_only_a_lone_device_runs_once_all_are_told() {
    let there = [device("a", "A"), device("b", "B")];
    let run = |devices: &[Device], whole| settle(Wanted::Only, devices, whole);
    assert_eq!(run(&there[..1], false), Settled::Wait);
    assert_eq!(run(&there[..1], true), Settled::Run(chosen("a", "A")));
    assert_eq!(run(&there, true), Settled::Choose);
    assert_eq!(run(&[], true), Settled::Choose);
}

#[test]
fn an_end_says_how() {
    let said = |ended| said_at_end("app", &ended);
    assert_eq!(said(Ended::Stopped), "app stopped");
    assert_eq!(
        said(Ended::NotStarted("no SDK".into())),
        "app did not start: no SDK"
    );
    assert_eq!(
        said(Ended::Failed("exit status: 1".into())),
        "app: flutter run failed (exit status: 1)"
    );
}
