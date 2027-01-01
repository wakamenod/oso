//! An agent of a session of oso's asks for an Android emulator in the running app (ADR 0382, ADR 0380): the
//! question's words, nothing started before the yes but the list of names, the boot and the answer after it,
//! one that is on, one that does not turn on, and no list of simulators beside it. The emulator and the
//! helper are the stand-ins of `device_emulator`, and the session that of `device_ask`.
//!
//! Must not depend on: the app's internals, or what the flows of `device_ask` check of every device.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::json;

use super::config::set_mode;
use super::device_ask::{ask, borrowed, echo_has, simulators};
use super::device_emulator::{EMULATOR, HELPER, SETTINGS};
use super::harness::{App, bin, process_exists};
use super::previews_compose::started_once;
use super::session_tools::{Bridge, FAKE, answer, hosted_with};
use super::worktrees::Flow;

const PATIENCE: Duration = Duration::from_secs(30);

/// The flow, whose emulator ends with it.
struct Asks {
    flow: Flow,
    app: App,
    bridge: Bridge,
}

impl Asks {
    /// A session of oso's with its bridge, the simulators of `device_ask`, and an emulator that is off.
    fn new(name: &str) -> Self {
        let flow = Flow::with_fake(name, "", FAKE);
        let at = flow.scratch.path().to_owned();
        for folder in ["sdk/emulator", "avd/Pixel_9.avd"] {
            fs::create_dir_all(at.join(folder)).expect("a made-up SDK and device");
        }
        flow.scratch
            .write("avd/Pixel_9.avd/config.ini", SETTINGS.as_bytes());
        for (file, text) in [("sdk/emulator/emulator", EMULATOR), ("helper", HELPER)] {
            let program = flow.scratch.write(file, text.as_bytes());
            set_mode(&program, 0o755);
            started_once(&program);
        }
        let fake = at.join("fake");
        fs::copy(bin(env!("CARGO_BIN_EXE_fake-device-helper")), &fake).expect("the fake");
        set_mode(&fake, 0o755);
        started_once(&fake);
        flow.scratch.write("device-does", b"red");
        let mut env: Vec<(&'static str, PathBuf)> = simulators(&flow);
        env.push(("OSO_DEV_ANDROID_SDK", at.join("sdk")));
        env.push(("ANDROID_AVD_HOME", at.join("avd")));
        let (mut app, bridge) = hosted_with(&flow, &borrowed(&env));
        app.call("window-focus", None);
        Self { flow, app, bridge }
    }

    fn has(&self, file: &str) {
        self.flow.scratch.write(file, b"");
    }

    /// The numbers of the emulators that were started.
    fn starts(&self) -> Vec<u32> {
        let starts = fs::read_to_string(self.flow.scratch.path().join("starts"));
        (starts.unwrap_or_default().lines())
            .map(|line| line.split(' ').next().unwrap().parse().unwrap())
            .collect()
    }
}

impl Drop for Asks {
    fn drop(&mut self) {
        self.has("over");
        let started = Instant::now();
        while self.starts().iter().any(|pid| process_exists(*pid)) && started.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_emulator_is_started_after_the_yes_and_lent_once_it_is_on() {
    let mut asks = Asks::new("ask-emulator");
    let id = ask(&mut asks.bridge, Some("Pixel 9"));
    let asked = answer(&mut asks.app, &asks.bridge, "C-g");
    let wanted = "asks for Pixel 9 (Android 16), which is off. Turn it on, show it and lend it? On, it \
                  takes about 5 GB of memory. Until you end the loan";
    assert!(asked.contains(wanted), "{asked}");
    let wanted = "With A it also presses Home, Back and Recents and scrolls there";
    assert!(asked.contains(wanted), "{asked}");
    assert!(asks.starts().is_empty(), "nothing before the yes");
    answer(&mut asks.app, &asks.bridge, "y");
    echo_has(&mut asks.app, "Pixel 9 is lent to session repo");
    let started = Instant::now();
    while asks.starts().is_empty() {
        assert!(started.elapsed() < PATIENCE, "it was not started");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!asks.bridge.said().contains("turned_on"), "it is not on");
    asks.has("is-up");
    let (said, error) = asks.bridge.result(id);
    assert!(!error, "{said}");
    assert_eq!(
        (&said["avd"], &said["turned_on"], &said["lent"]),
        (&json!("Pixel_9"), &json!(true), &json!("look"))
    );
    assert!(said.get("udid").is_none(), "{said}");
    let note = said["note"].as_str().unwrap();
    assert!(note.contains("adb devices"), "{said}");

    // With no name it is the one that is on in the pane, which takes no more memory by a yes.
    asks.app.send_keys("C-x o");
    asks.app.run_command("device-lend-end", None).unwrap();
    echo_has(
        &mut asks.app,
        "The loan of Pixel 9 ended: you ended it. It is still on",
    );
    asks.app.send_keys("C-x o");
    asks.app.run_command("delete-other-windows", None).unwrap();
    let id = ask(&mut asks.bridge, None);
    let asked = answer(&mut asks.app, &asks.bridge, "A");
    assert!(
        asked.contains("which is on. Show it and lend it? Until") && !asked.contains("5 GB"),
        "{asked}"
    );
    let (said, error) = asks.bridge.result(id);
    assert!(!error, "{said}");
    assert_eq!(
        (&said["avd"], &said["turned_on"], &said["lent"]),
        (&json!("Pixel_9"), &json!(true), &json!("act"))
    );
    assert_eq!(asks.starts().len(), 1, "one start");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn one_that_does_not_turn_on_ends_the_loan_also_where_no_simulator_can_be_listed() {
    let mut asks = Asks::new("ask-emulator-ends");
    asks.flow.scratch.write("simctl", b"#!/bin/sh\nexit 1\n");
    asks.has("refuses");
    let id = ask(&mut asks.bridge, Some("Pixel_9"));
    answer(&mut asks.app, &asks.bridge, "y");
    let (said, error) = asks.bridge.result(id);
    let why = said.to_string();
    assert!(error && why.contains("It did not turn on"), "{said}");
    echo_has(
        &mut asks.app,
        "The loan of Pixel 9 ended: it did not turn on",
    );
    assert_eq!(asks.starts().len(), 1, "it is not tried again by itself");
    let id = ask(&mut asks.bridge, Some("Pixel 10"));
    let (said, error) = asks.bridge.result(id);
    let why = said.to_string();
    assert!(
        error && why.contains("No free device has that name"),
        "{said}"
    );
}
