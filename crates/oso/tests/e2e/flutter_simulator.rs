//! One choice of device for the device pane and a Flutter package, in the running app (ADR 0357,
//! step 6): a simulator that is off is chosen by its name, turned on in the pane and becomes the
//! package's device; a run turns its own on; `C-g`, a killed buffer and a project no longer trusted
//! end the wait; and with no device kept, the pane's is the one. `flutter` is the dev-only
//! `fake-flutter`, and `simctl` a script of the flow's over one list both read: no SDK, simulator or
//! program of Apple's is reached.
//!
//! Must not depend on: the app's internals, or what the units of the choice and of the daemon's
//! thread check.

use std::fs;
use std::os::unix::fs::symlink;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::config::set_mode;
use super::device::PATIENCE;
use super::flutter::{Flow, devices, echo_is, label, listed, quit, windows};
use super::harness::{App, bin};
use super::images::bmp;
use super::previews_compose::started_once;
use super::typing;

const PHONE: &str = "0A1B2C3D-0000-4000-8000-00000000000A";
const PAD: &str = "0A1B2C3D-0000-4000-8000-00000000000B";

/// What `simctl` answers over the file `list`, one device a line. A boot ends once `boot-waits`
/// is gone.
const SIMCTL: &str = r#"#!/bin/sh
[ $# -gt 0 ] || exit 0
at=${0%/*}
echo "$2 $3" >> "$at/calls"
case $2 in
  list) [ ! -e "$at/list-fails" ] && cat "$at/list" ;;
  boot) sed "/$3/s/Shutdown/Booted/" "$at/list" > "$at/list-new" && mv "$at/list-new" "$at/list" ;;
  bootstatus) while [ -e "$at/boot-waits" ]; do sleep 0.05; done ;;
  io) for into; do :; done; cat "$at/still" > "$into" ;;
esac
"#;

/// The Android SDK's emulator, which has no device, and notes that it was asked.
const ANDROID: &str = "#!/bin/sh\n[ $# -gt 0 ] || exit 0\n: > \"${0%/sdk/*}/android-asked\"\n";

/// Flutter's flow with an iPhone and an iPad that are both off.
fn flow(name: &str) -> Flow {
    let mut flow = Flow::new(name);
    let simctl = flow.scratch.write("simctl", SIMCTL.as_bytes());
    set_mode(&simctl, 0o755);
    started_once(&simctl);
    flow.scratch.write("still", &bmp((300, 650), [255, 255, 0]));
    // A live picture, so that no word of why there is none comes over what a flow waits for.
    let helper = flow.scratch.path().join("helper");
    let fake = bin(env!("CARGO_BIN_EXE_fake-device-helper"));
    fs::copy(fake, &helper).expect("the fake");
    set_mode(&helper, 0o755);
    started_once(&helper);
    flow.scratch.write("device-does", b"red");
    let android = flow.scratch.path().join("sdk");
    fs::create_dir_all(android.join("emulator")).expect("a made-up SDK");
    let emulator = flow
        .scratch
        .write("sdk/emulator/emulator", ANDROID.as_bytes());
    set_mode(&emulator, 0o755);
    started_once(&emulator);
    all_off(&flow);
    let list = flow.scratch.path().join("list");
    symlink(list, flow.sdk.join("bin/simulators")).expect("the list beside the fake");
    let xcode = flow.scratch.path().join("xcode");
    fs::create_dir(&xcode).expect("a made-up Xcode");
    flow.more = vec![
        ("OSO_DEV_SIMCTL", simctl),
        ("OSO_DEV_ANDROID_SDK", android),
        ("OSO_DEV_DEVICE_HELPER", helper),
        ("DEVELOPER_DIR", xcode),
    ];
    flow
}

fn all_off(flow: &Flow) {
    let list = format!(
        r#"{{"devices":{{"com.apple.CoreSimulator.SimRuntime.iOS-26-5":[
{{"udid":"{PHONE}","name":"iPhone 17","state":"Shutdown"}},
{{"udid":"{PAD}","name":"iPad mini","state":"Shutdown"}}
]}}}}"#
    );
    flow.scratch.write("list", list.as_bytes());
}

fn calls(flow: &Flow, call: &str) -> usize {
    let calls = fs::read_to_string(flow.scratch.path().join("calls")).unwrap_or_default();
    calls.lines().filter(|line| *line == call).count()
}

fn runs(flow: &Flow) -> usize {
    flow.asked().matches(&format!("run {PHONE}")).count()
}

/// Waits until the app was run on the iPhone `times` times.
fn ran(app: &mut App, flow: &Flow, times: usize) {
    app.wait_for("the app on the iPhone", |_| runs(flow) == times);
    echo_is(app, "app runs on iPhone 17");
}

fn run_app(app: &mut App) {
    app.send_keys(&format!("M-x {} RET", typing("flutter-run")));
}

/// Chooses the iPhone, which is off, and waits until the package has it.
fn choose_the_phone(app: &mut App) {
    let state = devices(app, 5, "Device: ");
    assert_eq!(
        state["prompts"][0]["completion"]["rows"],
        json!(["macOS", "iPhone 16", "iPad mini", "iPhone 17", "Pixel 8"]),
        "by their names, and not as Flutter's one row"
    );
    app.send_keys(&format!("{} RET", typing("17")));
}

/// Waits until the pane, in the other window, has a live picture.
fn is_live(app: &mut App) {
    pane_says(app, "iPhone 17 is live.");
}

fn pane_says(app: &mut App, wanted: &str) {
    app.send_keys("C-x o");
    app.wait_for(&format!("{wanted:?} in the pane"), |state| {
        state["text"].to_string().contains(wanted)
    });
    app.send_keys("C-x o");
}

fn quit_with_devices(mut app: App) {
    app.send_keys("C-x C-c");
    app.wait_for("the question about the device", |state| {
        label(state).contains("iPhone 17")
    });
    app.send_keys("n");
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_simulator_that_is_off_is_chosen_turned_on_in_the_pane_and_run_on() {
    let flow = flow("flutter-simulator");
    let mut app = flow.start();
    choose_the_phone(&mut app);
    echo_is(&mut app, "app runs on iPhone 17");
    let state = app.state();
    assert_eq!(windows(&state), 2, "the pane is open");
    assert_eq!(state["buffer"]["name"], "notes.txt", "and not selected");
    assert_eq!(calls(&flow, &format!("boot {PHONE}")), 1);
    assert!(!flow.asked().contains("emulator.launch"), "not by Flutter");

    // Turned off elsewhere: a run turns it on again, and then runs.
    all_off(&flow);
    run_app(&mut app);
    ran(&mut app, &flow, 1);
    assert_eq!(calls(&flow, &format!("boot {PHONE}")), 2);
    app.send_keys(&format!("M-x {} RET", typing("flutter-quit")));
    echo_is(&mut app, "app stopped");
    // On already: it runs at once.
    run_app(&mut app);
    ran(&mut app, &flow, 2);
    assert_eq!(calls(&flow, &format!("boot {PHONE}")), 2);
    app.send_keys(&format!("M-x {} RET", typing("flutter-quit")));
    echo_is(&mut app, "app stopped");

    // Until now nothing asked for Android's devices: only the pane's prompt does. It has the package's
    // device first.
    let asked = flow.scratch.path().join("android-asked");
    assert!(
        !asked.exists(),
        "Flutter's choice starts no Android emulator"
    );
    all_off(&flow);
    app.send_keys(&format!("M-x {} RET", typing("device-open")));
    app.wait_for("the package's device first", |state| {
        state["prompts"][0]["completion"]["rows"] == json!(["iPhone 17", "iPad mini"])
    });
    let started = Instant::now();
    while !asked.exists() {
        assert!(started.elapsed() < PATIENCE, "the prompt asks for them");
        std::thread::sleep(Duration::from_millis(20));
    }
    app.send_keys("C-g");
    quit_with_devices(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn what_ends_the_wait_for_a_simulator_leaves_the_app_not_run() {
    let flow = flow("flutter-simulator-stop");
    let mut app = flow.start();
    choose_the_phone(&mut app);
    echo_is(&mut app, "app runs on iPhone 17");
    let waits = |app: &mut App| {
        all_off(&flow);
        flow.scratch.write("boot-waits", b"");
        run_app(app);
        echo_is(app, "Turning on iPhone 17…");
    };
    let goes_on = || fs::remove_file(flow.scratch.path().join("boot-waits")).expect("it waits");
    let ended = "app is not run: the wait for iPhone 17 ended";
    // Each part ends with the pane's word that its boot is over: one still under way would write
    // that the iPhone is on after the next part wrote that it is off.

    waits(&mut app);
    app.send_keys("C-g");
    echo_is(&mut app, ended);
    pane_says(&mut app, "iPhone 17 is still turning on.");
    goes_on();

    waits(&mut app);
    app.send_keys(&format!("M-x {} RET", typing("flutter-quit")));
    echo_is(&mut app, "The app is not started");
    goes_on();
    is_live(&mut app);

    waits(&mut app);
    app.send_keys(&format!("M-x {} RET", typing("untrust-project")));
    app.wait_for("the trust taken back", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.ends_with(" is restricted again"))
    });
    goes_on();
    is_live(&mut app);
    assert_eq!(runs(&flow), 0, "{}", flow.asked());
    quit_with_devices(app);
    assert_eq!(runs(&flow), 0, "{}", flow.asked());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn with_no_device_kept_the_app_runs_on_the_panes() {
    let flow = flow("flutter-simulator-pane");
    let mut app = flow.start();
    app.send_keys(&format!("M-x {} RET", typing("device-open")));
    app.wait_for("the simulators", |state| listed(state, 2));
    app.send_keys(&format!("{} RET", typing("iphone")));
    app.wait_for("the pane", |state: &Value| windows(state) == 2);
    is_live(&mut app);
    run_app(&mut app);
    ran(&mut app, &flow, 1);
    app.send_keys(&format!("M-x {} RET", typing("flutter-quit")));
    echo_is(&mut app, "app stopped");
    // It is the pane's and not kept.
    devices(&mut app, 5, "Device: ");
    app.send_keys("C-g");
    quit_with_devices(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_simctl_that_fails_leaves_flutters_own_row() {
    let flow = flow("flutter-simulator-fails");
    flow.scratch.write("list-fails", b"");
    let mut app = flow.start();
    let state = devices(&mut app, 4, "Device: ");
    assert_eq!(
        state["prompts"][0]["completion"]["rows"],
        json!(["macOS", "iPhone 16", "Pixel 8", "iOS Simulator"])
    );
    app.send_keys("C-g");
    quit(app);
}
