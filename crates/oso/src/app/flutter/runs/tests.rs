//! Which device a run takes, and what is said at its end.
//!
//! Must not depend on: the daemon, a run's thread or the window.

use super::start::{Settled, Wanted, settle};
use super::*;
use crate::app::flutter::kept::Chosen;
use crate::app::flutter::simulators::Simulator;
use crate::app::flutter::wire::Device;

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
    assert_eq!(settle(Wanted::Kept(&kept), &there, &[], false), run);
    assert_eq!(
        settle(Wanted::Kept(&kept), &there[..1], &[], false),
        Settled::Wait
    );
    // The only one there is, but not the one chosen.
    assert_eq!(
        settle(Wanted::Kept(&kept), &there[..1], &[], true),
        Settled::Choose
    );
}

#[test]
fn a_named_device_is_an_id_first_then_a_name() {
    let there = [device("x", "y"), device("y", "Phone")];
    let run = |named| settle(Wanted::Named(named), &there, &[], true);
    assert_eq!(run("y"), Settled::Run(chosen("y", "Phone")));
    assert_eq!(run("Phone"), Settled::Run(chosen("y", "Phone")));
    assert_eq!(run("Tablet"), Settled::Choose);
}

#[test]
fn with_none_wanted_only_a_lone_device_runs_once_all_are_told() {
    let there = [device("a", "A"), device("b", "B")];
    let run = |devices: &[Device], whole| settle(Wanted::Only, devices, &[], whole);
    assert_eq!(run(&there[..1], false), Settled::Wait);
    assert_eq!(run(&there[..1], true), Settled::Run(chosen("a", "A")));
    assert_eq!(run(&there, true), Settled::Choose);
    assert_eq!(run(&[], true), Settled::Choose);
}

#[test]
fn a_simulator_that_is_not_listed_is_woken_once_all_are_told() {
    let phone = Simulator {
        id: "a".into(),
        name: "A".into(),
        system: "iOS 26.5".into(),
        on: false,
        android: false,
    };
    let known = std::slice::from_ref(&phone);
    let kept = chosen("a", "A");
    let wanted = Wanted::Kept(&kept);
    let there = [device("b", "B")];
    assert_eq!(settle(wanted, &there, known, false), Settled::Wait);
    let wake = Settled::Wake(phone.clone());
    assert_eq!(settle(wanted, &there, known, true), wake);
    assert_eq!(settle(Wanted::Named("A"), &there, known, true), wake);
    // One that Flutter lists runs at once.
    let listed = [device("a", "A")];
    let run = Settled::Run(chosen("a", "A"));
    assert_eq!(settle(wanted, &listed, known, false), run);
}

#[test]
fn an_emulator_is_run_on_by_the_serial_it_has_now() {
    let pixel = |on| Simulator {
        id: "Pixel_9".into(),
        name: "Pixel 9".into(),
        system: "Android 16".into(),
        on,
        android: true,
    };
    let listed = [
        device("macos", "macOS"),
        Device {
            emulator: Some("Pixel_9".into()),
            ..device("emulator-5556", "sdk gphone64 arm64")
        },
    ];
    let run = Settled::Run(chosen("emulator-5556", "Pixel 9"));
    let kept = chosen("Pixel_9", "Pixel 9");
    // One of before that was kept by its serial, too.
    let old = chosen("emulator-5556", "sdk gphone64 arm64");
    for wanted in [
        Wanted::Kept(&kept),
        Wanted::Kept(&old),
        Wanted::Named("Pixel 9"),
        Wanted::Named("Pixel_9"),
        Wanted::Pane(&pixel(true)),
    ] {
        assert_eq!(settle(wanted, &listed, &[pixel(true)], true), run);
        // oso cannot reach it, or has looked before it was on.
        assert_eq!(settle(wanted, &listed, &[pixel(false)], true), run);
    }
    let off = settle(Wanted::Kept(&kept), &listed[..1], &[pixel(false)], true);
    assert_eq!(off, Settled::Wake(pixel(false)));
    let gone = settle(Wanted::Kept(&old), &listed[..1], &[pixel(false)], true);
    assert_eq!(
        gone,
        Settled::Choose,
        "a serial says nothing of which it was"
    );
}

#[test]
fn a_reload_says_how_long_it_took_or_why_it_failed() {
    let said =
        |what, result, millis| said_of_reload("app", what, &result, Duration::from_millis(millis));
    assert_eq!(said(Reload::Saved, Ok(()), 340), "Reloaded app in 340 ms");
    assert_eq!(
        said(Reload::Restart, Ok(()), 1240),
        "Restarted app in 1.2 s"
    );
    let why = Err("no".to_owned());
    assert_eq!(
        said(Reload::ByHand, why.clone(), 1),
        "app: reload failed: no"
    );
    assert_eq!(said(Reload::Restart, why, 1), "app: restart failed: no");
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
