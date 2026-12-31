//! An agent of a session of oso's asks for a device in the running app (ADR 0382): one question, whose keys
//! show the device and lend it, ask about another, or refuse for that session from then on. One that is off
//! is turned on after the yes, and each end of that boot ends the loan. With no name, the simulator kept for
//! the session's Flutter package is asked about. An agent from outside oso cannot ask. `simctl` is a script
//! of the flow's, and the session that of `session_tools`.
//!
//! Must not depend on: the app's internals, or what the tests of the limits and of the names check.

use std::ffi::OsStr;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::agent::let_in;
use super::config::set_mode;
use super::harness::App;
use super::images::bmp;
use super::previews_compose::started_once;
use super::session_tools::{Bridge, FAKE, answer, hosted_with};
use super::worktrees::Flow;

const PHONE: &str = "0A1B2C3D-0000-4000-8000-00000000000A";
pub(super) const OFF: &str = "0A1B2C3D-0000-4000-8000-00000000000B";
const TABLET: &str = "0A1B2C3D-0000-4000-8000-00000000000C";

/// What `simctl` answers over the file `list`, one device a line. A boot fails while `boot-fails` is there,
/// and ends once `boot-waits` is gone.
const SIMCTL: &str = r#"#!/bin/sh
[ $# -gt 0 ] || exit 0
at=${0%/*}
echo "$2 $3" >> "$at/calls"
case $2 in
  list) cat "$at/list" ;;
  boot)
    if [ -e "$at/boot-fails" ]; then echo "no such runtime" >&2; exit 1; fi
    sed "/$3/s/Shutdown/Booted/" "$at/list" > "$at/list-new" && mv "$at/list-new" "$at/list" ;;
  bootstatus) while [ -e "$at/boot-waits" ]; do sleep 0.05; done ;;
  io) for into; do :; done; cat "$at/still" > "$into" ;;
esac
"#;

/// A session of oso's with its bridge, and simulators: a phone and a tablet that are on, and a phone that is
/// off.
fn asks(name: &str) -> (Flow, App, Bridge) {
    asks_with(name, |_| ())
}

/// [`asks`], once `before` has made what the instance is to find.
fn asks_with(name: &str, before: impl FnOnce(&Flow)) -> (Flow, App, Bridge) {
    let flow = Flow::with_fake(name, "", FAKE);
    before(&flow);
    let (mut app, bridge) = hosted_with(&flow, &borrowed(&simulators(&flow)));
    app.call("window-focus", None);
    (flow, app, bridge)
}

/// Makes the simulators of `flow`, and gives the variables by which the instance finds them. It has a helper
/// only if the flow wrote one as `helper`.
pub(super) fn simulators(flow: &Flow) -> Vec<(&'static str, PathBuf)> {
    let at = flow.scratch.path().to_owned();
    let simctl = flow.scratch.write("simctl", SIMCTL.as_bytes());
    set_mode(&simctl, 0o755);
    started_once(&simctl);
    flow.scratch.write("still", &bmp((300, 650), [255, 255, 0]));
    flow.scratch.write("list", list("Booted").as_bytes());
    fs::create_dir(at.join("xcode")).expect("a made-up Xcode");
    vec![
        ("OSO_DEV_SIMCTL", simctl),
        ("OSO_DEV_DEVICE_HELPER", at.join("helper")),
        ("DEVELOPER_DIR", at.join("xcode")),
    ]
}

pub(super) fn borrowed<'a>(env: &'a [(&'static str, PathBuf)]) -> Vec<(&'static str, &'a OsStr)> {
    (env.iter())
        .map(|(name, path)| (*name, path.as_os_str()))
        .collect()
}

/// What `simctl` lists, with the tablet in `state`.
pub(super) fn list(state: &str) -> String {
    let all = [
        (PHONE, "iPhone 17", "Booted"),
        (TABLET, "iPad mini", state),
        (OFF, "iPhone 16", "Shutdown"),
    ];
    let lines = all.map(|(udid, name, state)| {
        json!({ "udid": udid, "name": name, "state": state }).to_string()
    });
    format!(
        "{{\"devices\":{{\"com.apple.CoreSimulator.SimRuntime.iOS-26-5\":[\n{}\n]}}}}",
        lines.join(",\n")
    )
}

/// How often `simctl` was called so.
pub(super) fn calls(flow: &Flow, call: &str) -> usize {
    let calls = fs::read_to_string(flow.scratch.path().join("calls")).unwrap_or_default();
    calls.lines().filter(|line| *line == call).count()
}

pub(super) fn echo_has(app: &mut App, wanted: &str) {
    app.wait_for(wanted, |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains(wanted))
    });
}

pub(super) fn ask(bridge: &mut Bridge, device: Option<&str>) -> u64 {
    bridge.call(
        "device_ask",
        device.map_or(json!({}), |name| json!({ "device": name })),
    )
}

fn refused(bridge: &mut Bridge, device: Option<&str>) -> String {
    let id = ask(bridge, device);
    let (said, error) = bridge.result(id);
    assert!(error, "{said}");
    said.as_str()
        .map_or_else(|| said.to_string(), str::to_owned)
}

/// `C-g` in the list brings the question back at once, in front of a key already on its way: one that comes
/// within half a second is held. The key is none of the question's, so on a machine too slow to be that
/// quick it does nothing, and the list is opened and left again.
fn a_quick_key_is_held(app: &mut App, bridge: &Bridge) {
    let key = |app: &mut App, key: &str| app.try_call("send-keys", Some(json!({ "keys": key })));
    for _ in 0..5 {
        let left = Instant::now();
        key(app, "C-g").expect("the list closes");
        let held = key(app, "a");
        if left.elapsed() < Duration::from_millis(500) {
            let why = held.expect_err("a key half a second after the question came back");
            assert!(why.contains("it came by itself"), "{why}");
            return;
        }
        answer(app, bridge, "d");
        app.wait_for("the list", |state| {
            state["prompts"][0]["completion"]["rows"].is_array()
        });
    }
    app.send_keys("C-g");
}

/// How many windows the frame has.
fn windows(state: &Value) -> usize {
    state["windows"].as_array().map_or(0, Vec::len)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_yes_shows_the_device_and_lends_it() {
    let (_flow, mut app, mut bridge) = asks("device-ask");
    let before = windows(&app.state());
    let id = ask(&mut bridge, Some("iPhone 17"));
    let asked = answer(&mut app, &bridge, "y");
    assert!(
        asked.starts_with(
            "Agent: repo asks for iPhone 17 (iOS 26.5), which is on. Show it and lend it?"
        ),
        "{asked}"
    );
    let (said, error) = bridge.result(id);
    assert!(!error, "{said}");
    assert_eq!(said["udid"], PHONE);
    assert_eq!(
        (&said["lent"], &said["shown"]),
        (&json!("look"), &json!(true))
    );
    let state = app.wait_for("the loan", |state| {
        (state["echo"].as_str())
            .is_some_and(|echo| echo.contains("iPhone 17 is lent to session repo"))
    });
    assert_eq!(
        state["buffer"]["name"], "*claude: repo*",
        "the cursor stays"
    );
    assert_eq!(
        windows(&state),
        before + 1,
        "the device has a window of its own"
    );
    let has = refused(&mut bridge, Some("iPad mini"));
    assert!(has.contains("You have iPhone 17 already"), "{has}");
    // An agent from outside oso cannot ask.
    let mut outside = let_in(&mut app);
    let why = outside.call("device_ask", None).unwrap_err();
    assert!(why.contains("only for a session oso started"), "{why}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn another_device_is_asked_about_anew_and_lent_to_act() {
    let (_flow, mut app, mut bridge) = asks("device-ask-another");
    let id = ask(&mut bridge, Some("iPhone 17"));
    answer(&mut app, &bridge, "d");
    let state = app.wait_for("the list", |state| {
        state["prompts"][0]["completion"]["rows"].is_array()
    });
    // Those that are on first, each part by name.
    let rows = &state["prompts"][0]["completion"]["rows"];
    assert_eq!(rows, &json!(["iPad mini", "iPhone 17", "iPhone 16"]));
    // `C-g` there comes back to the same question, which takes no key typed on.
    a_quick_key_is_held(&mut app, &bridge);
    let asked = answer(&mut app, &bridge, "d");
    assert!(asked.contains("asks for iPhone 17"), "{asked}");
    app.wait_for("the list again", |state| {
        state["prompts"][0]["completion"]["rows"].is_array()
    });
    app.send_keys("i P a d RET");
    let asked = answer(&mut app, &bridge, "A");
    assert!(asked.contains("asks for iPad mini (iOS 26.5)"), "{asked}");
    let (said, error) = bridge.result(id);
    assert!(!error, "{said}");
    assert_eq!(
        (&said["udid"], &said["lent"]),
        (&json!(TABLET), &json!("act"))
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_no_holds_and_what_cannot_be_asked_for_asks_nothing() {
    let (flow, mut app, mut bridge) = asks("device-ask-refused");
    let none = refused(&mut bridge, None);
    assert!(none.contains("Name a device"), "{none}");
    let unknown = refused(&mut bridge, Some("iPhone 99"));
    assert!(
        unknown.contains("No free simulator has that name"),
        "{unknown}"
    );
    assert_eq!(app.state()["prompts"], json!([]));

    let before = windows(&app.state());
    // `C-g` puts it off; one that went off meanwhile is not lent after a yes.
    let id = ask(&mut bridge, Some("iPad mini"));
    answer(&mut app, &bridge, "C-g");
    flow.scratch.write("list", list("Shutdown").as_bytes());
    answer(&mut app, &bridge, "y");
    let (said, error) = bridge.result(id);
    assert!(error && said.to_string().contains("went off"), "{said}");
    assert_eq!(windows(&app.state()), before, "and not shown");

    let id = ask(&mut bridge, Some("iPhone 17"));
    answer(&mut app, &bridge, "n");
    let (said, error) = bridge.result(id);
    assert!(
        error && said.to_string().contains("The person refused you a device"),
        "{said}"
    );
    for device in [Some("iPhone 17"), Some("iPad mini"), None] {
        let again = refused(&mut bridge, device);
        assert!(again.contains("The person refused you a device"), "{again}");
    }
    assert_eq!(app.state()["prompts"], json!([]), "and nothing is asked");
}

/// The label of a waiting question names a device, which no agent is told.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn no_agent_reads_which_device_is_asked_about() {
    let (_flow, mut app, mut bridge) = asks("device-ask-withheld");
    let mut outside = let_in(&mut app);
    let id = ask(&mut bridge, Some("iPad mini"));
    app.wait_for("the question to wait", |state| {
        state["agent_question"]["waits"] == 1
    });
    for what in ["state", "screen"] {
        let said = outside.call(what, None).expect(what).to_string();
        assert!(!said.contains("iPad"), "{what}: {said}");
    }
    answer(&mut app, &bridge, "n");
    assert!(bridge.result(id).1);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn one_that_is_off_is_turned_on_after_the_yes_and_stays_on_after_the_loan() {
    let (flow, mut app, mut bridge) = asks("device-ask-off");
    flow.scratch.write("boot-waits", b"");
    let id = ask(&mut bridge, Some("iPhone 16"));
    let asked = answer(&mut app, &bridge, "C-g");
    assert!(
        asked.contains("which is off. Turn it on, show it and lend it?"),
        "{asked}"
    );
    assert_eq!(
        calls(&flow, &format!("boot {OFF}")),
        0,
        "not before the yes"
    );
    answer(&mut app, &bridge, "y");
    // The loan begins with the boot, and the agent hears of it once that is over.
    echo_has(&mut app, "iPhone 16 is lent to session repo");
    app.wait_for("the boot", |_| {
        calls(&flow, &format!("bootstatus {OFF}")) == 1
    });
    assert!(!bridge.said().contains(OFF), "{}", bridge.said());
    fs::remove_file(flow.scratch.path().join("boot-waits")).expect("it waits");
    let (said, error) = bridge.result(id);
    assert!(!error, "{said}");
    assert_eq!(
        (&said["udid"], &said["turned_on"]),
        (&json!(OFF), &json!(true))
    );

    app.send_keys("C-x o");
    app.run_command("device-lend-end", None).unwrap();
    echo_has(
        &mut app,
        "The loan of iPhone 16 ended: you ended it. It is still on: k in its window shuts it down",
    );
    assert_eq!(calls(&flow, &format!("shutdown {OFF}")), 0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_boot_that_fails_or_is_waited_for_no_more_ends_the_loan() {
    let (flow, mut app, mut bridge) = asks("device-ask-boot-ends");
    flow.scratch.write("boot-fails", b"");
    let id = ask(&mut bridge, Some("iPhone 16"));
    answer(&mut app, &bridge, "y");
    let (said, error) = bridge.result(id);
    assert!(
        error && said.to_string().contains("It did not turn on"),
        "{said}"
    );
    assert!(
        !said.to_string().contains("runtime"),
        "not what simctl said: {said}"
    );
    echo_has(&mut app, "The loan of iPhone 16 ended: it did not turn on");
    fs::remove_file(flow.scratch.path().join("boot-fails")).expect("it was there");

    // The question takes at most half of the session's window, which the device's took a part of.
    app.run_command("delete-other-windows", None).unwrap();
    // The person waits no more. The boot goes on.
    flow.scratch.write("boot-waits", b"");
    let id = ask(&mut bridge, Some("iPhone 16"));
    answer(&mut app, &bridge, "A");
    app.wait_for("the boot", |_| {
        calls(&flow, &format!("bootstatus {OFF}")) == 1
    });
    app.run_command("keyboard-quit", None).unwrap();
    let (said, error) = bridge.result(id);
    assert!(
        error
            && said
                .to_string()
                .contains("The person stopped waiting for it"),
        "{said}"
    );
    echo_has(
        &mut app,
        "The loan of iPhone 16 ended: you stopped waiting for it",
    );
    fs::remove_file(flow.scratch.path().join("boot-waits")).expect("it waits");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn with_no_name_it_is_the_simulator_kept_for_the_sessions_package() {
    let (_flow, mut app, mut bridge) = asks_with("device-ask-kept", |flow| {
        let pubspec = "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n";
        fs::write(flow.repo.join("pubspec.yaml"), pubspec).unwrap();
        let state = flow.repo.join("state");
        let root = fs::canonicalize(&flow.repo).unwrap();
        fs::create_dir_all(state.join("flutter")).unwrap();
        let kept = json!({
            "root": root,
            "package": "",
            "used": 1,
            "cleared": 0,
            "device": { "id": OFF, "name": "iPhone 16", "at": 1 },
        });
        let file = state.join("flutter/projects");
        let head = json!({ "version": 1, "cleared": 0 });
        fs::write(&file, format!("{head}\n{kept}\n")).unwrap();
        for private in [&state, &state.join("flutter")] {
            set_mode(private, 0o700);
        }
        set_mode(&file, 0o600);
    });
    let id = ask(&mut bridge, None);
    let asked = answer(&mut app, &bridge, "n");
    assert!(
        asked.contains("asks for iPhone 16 (iOS 26.5), which is off"),
        "{asked}"
    );
    assert!(bridge.result(id).1);
}
