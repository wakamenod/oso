//! A device's live picture in the running app (ADR 0357, step 2): its frames are drawn as they
//! come, at the size they have when the device turns; a hidden device's helper ends, and another
//! starts when it shows again; a device that goes off says so; and a live picture that cannot
//! be leaves stills, with its reason said once. `simctl` is a script of the flow's, and the
//! helper the dev-only `fake-device-helper`: no simulator, no Xcode's framework and no real
//! helper is reached.
//!
//! Must not depend on: the app's internals, or what the tests of the devices' and the frames'
//! threads and of the helper's client check.

use std::fs;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::config::set_mode;
use super::harness::{App, Scratch, bin, process_exists};
use super::images::bmp;
use super::png::{Png, near};
use super::typing;

const PATIENCE: Duration = Duration::from_secs(20);
const UDID: &str = "0A1B2C3D-0000-4000-8000-00000000000A";

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const GREEN: [u8; 3] = [0, 255, 0];
/// How far a channel may be from the colour: a window that is not selected is dimmed a little.
const LEVELS: u8 = 24;
/// The stills' colour.
const YELLOW: [u8; 3] = [255, 255, 0];

/// What `simctl` answers: one iPhone that is on, and yellow stills.
const SIMCTL: &str = r#"#!/bin/sh
at=${0%/*}
echo "$2" >> "$at/calls"
case $2 in
  list) cat "$at/list" ;;
  io) for into; do :; done; cat "$at/still" > "$into" ;;
esac
"#;

struct Flow {
    scratch: Scratch,
    app: App,
}

impl Flow {
    /// oso with the device open beside its text, and that window selected. The helper does what
    /// `does` says; with none there is no helper.
    fn new(name: &str, does: Option<&str>) -> Self {
        let scratch = Scratch::new(name);
        let at = scratch.path().to_owned();
        let simctl = scratch.write("simctl", SIMCTL.as_bytes());
        let list = format!(
            r#"{{"devices":{{"com.apple.CoreSimulator.SimRuntime.iOS-26-5":[{{"udid":"{UDID}","name":"iPhone 17","state":"Booted"}}]}}}}"#
        );
        scratch.write("list", list.as_bytes());
        scratch.write("still", &bmp((300, 650), YELLOW));
        let helper = at.join("helper");
        if let Some(does) = does {
            fs::copy(bin(env!("CARGO_BIN_EXE_fake-device-helper")), &helper).expect("the fake");
            set_mode(&helper, 0o755);
            scratch.write("device-does", does.as_bytes());
        }
        set_mode(&simctl, 0o755);
        fs::create_dir(at.join("xcode")).expect("a made-up Xcode");
        let config = scratch.write("config.toml", b"");
        set_mode(&config, 0o644);
        let mut app = App::start_with_config_and_env(
            &at,
            &config,
            &[
                ("OSO_DEV_SIMCTL", simctl.as_os_str()),
                ("OSO_DEV_DEVICE_HELPER", helper.as_os_str()),
                ("DEVELOPER_DIR", at.join("xcode").as_os_str()),
            ],
        );
        app.wait_until_ready();
        app.call("window-focus", None);
        app.send_keys(&format!("M-x {} RET", typing("device-open")));
        app.wait_for("the device listed", |state| {
            let completion = &state["prompts"][0]["completion"];
            completion["pending"] == false && completion["rows"][0] == "iPhone 17"
        });
        app.send_keys("RET");
        app.wait_for("the device's window", |state| {
            state["windows"]
                .as_array()
                .is_some_and(|all| all.len() == 2)
        });
        app.send_keys("C-x o");
        Self { scratch, app }
    }

    fn does(&self, word: &str) {
        // Whole at once: the helper may read it at any time.
        let new = self.scratch.write("does-next", word.as_bytes());
        fs::rename(new, self.scratch.path().join("device-does")).expect("the word");
    }

    /// The process IDs of the helpers started, each told by its line, which names the device and
    /// the Xcode.
    fn helpers(&self) -> Vec<u32> {
        let log = fs::read_to_string(self.scratch.path().join("device-log")).unwrap_or_default();
        let xcode = self.scratch.path().join("xcode");
        log.lines()
            .map(|line| {
                let rest = line.strip_prefix("started ").expect("a start");
                let (pid, args) = rest.split_once(' ').expect("its arguments");
                assert_eq!(args, format!("{UDID} {}", xcode.display()));
                pid.parse().expect("a process")
            })
            .collect()
    }

    /// How many stills were asked for.
    fn stills(&self) -> usize {
        let calls = fs::read_to_string(self.scratch.path().join("calls")).unwrap_or_default();
        calls.lines().filter(|call| *call == "io").count()
    }

    fn says(&mut self, wanted: &str) -> Value {
        (self.app).wait_for(wanted, |state| text(state).contains(wanted))
    }

    /// Waits until the window shows a picture of `colour`, and gives its width and height.
    fn shows(&mut self, colour: [u8; 3]) -> (u32, u32) {
        let started = Instant::now();
        loop {
            let size = extent(&self.app.screenshot(), colour);
            if size.0 > 50 && size.1 > 50 {
                return size;
            }
            assert!(
                started.elapsed() < PATIENCE,
                "{colour:?} is not shown: {size:?}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// The rows in view, as one line.
fn text(state: &Value) -> String {
    let rows = state["text"]["rows"].as_array().into_iter().flatten();
    rows.filter_map(Value::as_str).collect()
}

/// The width and height of what is `colour`.
fn extent(shot: &Png, colour: [u8; 3]) -> (u32, u32) {
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for (at, pixel) in (0_u32..).zip(shot.rgba.chunks_exact(4)) {
        if near(pixel, colour, LEVELS) {
            let (x, y) = (at % shot.width, at / shot.width);
            (left, top) = (left.min(x), top.min(y));
            (right, bottom) = (right.max(x + 1), bottom.max(y + 1));
        }
    }
    (right.saturating_sub(left), bottom.saturating_sub(top))
}

fn gone(pid: u32) {
    let started = Instant::now();
    while process_exists(pid) {
        assert!(started.elapsed() < PATIENCE, "the helper {pid} runs on");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_live_device_is_drawn_turns_hides_comes_back_and_goes_off() {
    let mut flow = Flow::new("device-live", Some("red"));
    let (width, height) = flow.shows(RED);
    assert!(height > width * 2, "upright: {width} x {height}");
    flow.says("iPhone 17 is live.");
    flow.does("blue");
    flow.shows(BLUE);
    assert_eq!(flow.shows(BLUE), (width, height));
    // Two windows on it: drawn in both, by one helper.
    flow.app.send_keys("C-x 1 C-x 3");
    flow.app.wait_for("two windows", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|all| all.len() == 2)
    });
    flow.does("red");
    let (both, _) = flow.shows(RED);
    assert!(both > width * 3 / 2, "in each window: {both} px across");
    flow.app.send_keys("C-x 1");
    // It turns: another size, on the same helper.
    flow.does("turned");
    let (width, height) = flow.shows(GREEN);
    assert!(width > height * 2, "on its side: {width} x {height}");
    let first = flow.helpers();
    assert_eq!(first.len(), 1);

    // Hidden: the helper goes. Shown again: the last frame at once, then another's.
    flow.app.send_keys("C-x b * s c r a t c h * RET");
    gone(first[0]);
    flow.does("red");
    flow.app.send_keys("C-x b RET");
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    let both = flow.helpers();
    assert_eq!(both.len(), 2, "one more");

    flow.does("off");
    flow.says("iPhone 17 is off.");
    assert_eq!(
        extent(&flow.app.screenshot(), RED),
        (0, 0),
        "no old picture"
    );
    gone(both[1]);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_live_picture_that_cannot_be_leaves_stills_until_g() {
    let mut flow = Flow::new("device-stills", Some("missing"));
    flow.app.wait_for("why", |state| {
        state["echo"] == "No live picture: this Xcode has no SimScreen"
    });
    flow.shows(YELLOW);
    flow.says("iPhone 17 as it was at");
    gone(flow.helpers()[0]);
    // Hidden and shown again, nothing is tried: only `g` does.
    flow.app.send_keys("C-x b * s c r a t c h * RET");
    flow.app.send_keys("C-x b RET");
    flow.shows(YELLOW);
    flow.does("moves");
    assert_eq!(flow.helpers().len(), 1);
    flow.app.send_keys("g");
    flow.says("iPhone 17 is live.");
    // No still is taken beside it: two would come in this time.
    let before = flow.stills();
    std::thread::sleep(Duration::from_secs(5));
    assert!(flow.stills() <= before + 1, "one may have been on its way");
    // It ends early three times: stills again.
    flow.does("dies");
    flow.app.wait_for("why", |state| {
        state["echo"] == "No live picture: its helper ended by itself"
    });
    flow.shows(YELLOW);
    // oso shuts it down with frames on their way: none of them turns it on again.
    flow.does("moves");
    flow.app.send_keys("g");
    flow.says("iPhone 17 is live.");
    let last = *flow.helpers().last().expect("one runs");
    flow.app
        .send_keys(&format!("M-x {} RET", typing("device-shutdown")));
    flow.app.wait_for("the question", |state| {
        state["prompts"][0]["prompt"] == "Shut down iPhone 17? (y or n)"
    });
    flow.app.send_keys("y");
    flow.says("iPhone 17 is off.");
    gone(last);
    // Its buffer killed with the picture live, the helper goes with it.
    flow.does("red");
    flow.app.send_keys("g");
    flow.shows(RED);
    let last = *flow.helpers().last().expect("one runs");
    flow.app.send_keys("C-x k RET");
    gone(last);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn with_no_helper_beside_oso_a_device_shows_stills_and_nothing_is_said() {
    let mut flow = Flow::new("device-no-helper", None);
    let echo = flow.app.state()["echo"].clone();
    flow.shows(YELLOW);
    flow.says("iPhone 17 as it was at");
    // They go on by themselves.
    let started = Instant::now();
    while flow.stills() < 3 {
        assert!(started.elapsed() < PATIENCE, "{} stills", flow.stills());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(flow.app.state()["echo"], echo, "nothing is said");
    assert!(flow.helpers().is_empty());
}
