//! One choice of device for the device pane and a Flutter package, with an Android emulator, in the
//! running app (ADR 0380, step 6): one that is off is chosen by its name, started in the pane and not by
//! Flutter, and kept by its own ID; a run gives Flutter the serial it has then, and starts it by itself;
//! `C-g` ends the wait. `flutter` is the dev-only `fake-flutter`, and the SDK's emulator and the helper
//! are scripts of the flow's: no SDK, emulator or `adb` is reached.
//!
//! Must not depend on: the app's internals, or what the units of the choice check.

use std::fs;
use std::os::unix::fs::symlink;
use std::time::{Duration, Instant};

use serde_json::json;

use super::config::set_mode;
use super::device::PATIENCE;
use super::device_emulator::{EMULATOR, HELPER};
use super::flutter::{Flow, devices, echo_is, label, windows};
use super::harness::{App, bin};
use super::previews_compose::started_once;
use super::typing;

/// Flutter's flow with an emulator that is off. A file `is-up` lets its device start.
fn flow(name: &str) -> Flow {
    let mut flow = Flow::new(name);
    let at = flow.scratch.path().to_owned();
    fs::create_dir_all(at.join("sdk/emulator")).expect("a made-up SDK");
    fs::create_dir_all(at.join("avd/Pixel_8.avd")).expect("a made-up device");
    flow.scratch.write(
        "avd/Pixel_8.avd/config.ini",
        b"avd.ini.displayname=Pixel 8\nimage.sysdir.1=system-images/android-36/a/b/\n",
    );
    let emulator = EMULATOR.replace("Pixel_9", "Pixel_8");
    for (file, text) in [("sdk/emulator/emulator", &*emulator), ("helper", HELPER)] {
        let program = flow.scratch.write(file, text.as_bytes());
        set_mode(&program, 0o755);
        started_once(&program);
    }
    let fake = at.join("fake");
    fs::copy(bin(env!("CARGO_BIN_EXE_fake-device-helper")), &fake).expect("the fake");
    set_mode(&fake, 0o755);
    started_once(&fake);
    flow.scratch.write("device-does", b"red");
    flow.scratch.write("is-up", b"");
    // The fake Flutter sees what the script says that it runs.
    symlink(at.join("running"), flow.sdk.join("bin/running")).expect("the list beside the fake");
    flow.more = vec![
        ("OSO_DEV_ANDROID_SDK", at.join("sdk")),
        ("OSO_DEV_DEVICE_HELPER", at.join("helper")),
        ("ANDROID_AVD_HOME", at.join("avd")),
    ];
    flow
}

fn starts(flow: &Flow) -> usize {
    let starts = fs::read_to_string(flow.scratch.path().join("starts")).unwrap_or_default();
    starts.lines().count()
}

fn runs(flow: &Flow) -> usize {
    flow.asked().matches("run emulator-5556").count()
}

/// Shuts the emulator down elsewhere.
fn goes_off(flow: &Flow) {
    let at = flow.scratch.path();
    flow.scratch.write("over", b"");
    let started = Instant::now();
    while at.join("running").exists() {
        assert!(started.elapsed() < PATIENCE, "it runs on");
        std::thread::sleep(Duration::from_millis(20));
    }
    fs::remove_file(at.join("over")).expect("it was written");
}

fn run_app(app: &mut App) {
    app.send_keys(&format!("M-x {} RET", typing("flutter-run")));
}

fn quit_app(app: &mut App) {
    app.send_keys(&format!("M-x {} RET", typing("flutter-quit")));
    echo_is(app, "app stopped");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_emulator_that_is_off_is_chosen_started_in_the_pane_and_run_on() {
    let flow = flow("flutter-emulator");
    let mut app = flow.start();
    let state = devices(&mut app, 3, "Device: ");
    assert_eq!(
        state["prompts"][0]["completion"]["rows"],
        json!(["macOS", "iPhone 16", "Pixel 8"])
    );
    app.send_keys(&format!("{} RET", typing("pixel")));
    echo_is(&mut app, "app runs on Pixel 8");
    let state = app.state();
    assert_eq!(windows(&state), 2, "the pane is open");
    assert_eq!(state["buffer"]["name"], "notes.txt", "and not selected");
    assert_eq!(starts(&flow), 1);
    assert!(!flow.asked().contains("emulator.launch"), "not by Flutter");

    // It is kept by its own ID, and Flutter gets the serial. On, it has one row, by its name.
    run_app(&mut app);
    app.wait_for("the app on it", |_| runs(&flow) == 1);
    echo_is(&mut app, "app runs on Pixel 8");
    quit_app(&mut app);
    let state = devices(&mut app, 3, "Device (now Pixel 8): ");
    let rows = &state["prompts"][0]["completion"]["rows"];
    assert_eq!(*rows, json!(["macOS", "iPhone 16", "Pixel 8"]));
    app.send_keys("C-g");

    // Off again: a run starts it, and then runs.
    goes_off(&flow);
    run_app(&mut app);
    app.wait_for("the app on it again", |_| runs(&flow) == 2);
    echo_is(&mut app, "app runs on Pixel 8");
    assert_eq!(starts(&flow), 2);
    quit_app(&mut app);

    // `C-g` ends the wait for one that is turning on, and the emulator goes on.
    goes_off(&flow);
    fs::remove_file(flow.scratch.path().join("is-up")).expect("it was there");
    run_app(&mut app);
    echo_is(&mut app, "Turning on Pixel 8…");
    app.wait_for("the third start", |_| starts(&flow) == 3);
    app.send_keys("C-g");
    echo_is(&mut app, "app is not run: the wait for Pixel 8 ended");
    flow.scratch.write("is-up", b"");
    assert_eq!(runs(&flow), 2, "{}", flow.asked());
    assert!(flow.scratch.path().join("running").exists());

    app.send_keys("C-x C-c");
    app.wait_for("the question about the device", |state| {
        label(state).contains("Pixel 8")
    });
    app.send_keys("n");
    app.wait_for_exit();
    goes_off(&flow);
}
