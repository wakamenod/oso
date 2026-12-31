//! A device's live picture in the running app (ADR 0357, steps 2 and 3): its frames are drawn as
//! they come, at the size they have when the device turns; a hidden device's helper ends, and
//! another starts when it shows again; a device that goes off says so; and a live picture that
//! cannot be leaves stills, with its reason said once. The mouse, the wheel and its buttons' keys
//! touch it (step 3), and a finger comes up whatever ends its drag. `simctl` is a script of the
//! flow's, and the helper the dev-only `fake-device-helper`: no simulator, no Xcode's framework
//! and no real helper is reached.
//!
//! Must not depend on: the app's internals, or what the tests of the devices' and the frames'
//! threads and of the helper's client check.

use std::ffi::OsStr;
use std::fs;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch, bin, process_exists};
use super::images::bmp;
use super::png::{Png, near};
use super::previews_compose::started_once;
use super::typing;

pub(super) const PATIENCE: Duration = Duration::from_secs(20);
const UDID: &str = "0A1B2C3D-0000-4000-8000-00000000000A";

pub(super) const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
pub(super) const GREEN: [u8; 3] = [0, 255, 0];
/// How long a flow looks whether a device gets a touch it must not get.
const QUIET: Duration = Duration::from_millis(400);
/// How far a channel may be from the colour: a window that is not selected is dimmed a little.
const LEVELS: u8 = 24;
/// The stills' colour.
const YELLOW: [u8; 3] = [255, 255, 0];

/// What `simctl` answers: one iPhone that is on, yellow stills, and pastes, whose text goes into
/// `pasted` (step 4).
pub(super) const SIMCTL: &str = r#"#!/bin/sh
[ $# -gt 0 ] || exit 0
at=${0%/*}
echo "$2" >> "$at/calls"
[ "$1" = simctl ] || echo "$*" >> "$at/turns"
case $2 in
  list) cat "$at/list" ;;
  io) for into; do :; done; cat "$at/still" > "$into" ;;
  pbcopy)
    echo "$* $LC_ALL" >> "$at/pastes"
    cat > "$at/pasted"
    while [ -e "$at/paste-waits" ]; do sleep 0.05; done
    if [ -e "$at/paste-fails" ]; then cat "$at/pasted"; cat "$at/pasted" >&2; exit 1; fi ;;
esac
"#;

pub(super) struct Flow {
    pub(super) scratch: Scratch,
    pub(super) app: App,
    /// Where the finger was last, and how often it moved in its place.
    place: String,
    stirs: usize,
    /// How much of what the device got was read. The file is never emptied, as the helper may write
    /// between the look and that.
    read: usize,
}

impl Flow {
    /// oso with the device open beside its text, and that window selected. The helper does what
    /// `does` says; with none there is no helper.
    pub(super) fn new(name: &str, does: Option<&str>) -> Self {
        Self::with_env(name, does, &[])
    }

    /// [`Self::new`], with more variables set.
    pub(super) fn with_env(name: &str, does: Option<&str>, more: &[(&str, &OsStr)]) -> Self {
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
            started_once(&helper);
            scratch.write("device-does", does.as_bytes());
        }
        set_mode(&simctl, 0o755);
        started_once(&simctl);
        fs::create_dir(at.join("xcode")).expect("a made-up Xcode");
        let config = scratch.write("config.toml", b"");
        set_mode(&config, 0o644);
        let xcode = at.join("xcode");
        let mut set = vec![
            ("OSO_DEV_SIMCTL", simctl.as_os_str()),
            ("OSO_DEV_DEVICE_HELPER", helper.as_os_str()),
            ("DEVELOPER_DIR", xcode.as_os_str()),
        ];
        set.extend_from_slice(more);
        let mut app = App::start_with_config_and_env(&at, &config, &set);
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
        Self {
            scratch,
            app,
            place: String::new(),
            stirs: 0,
            read: 0,
        }
    }

    pub(super) fn does(&self, word: &str) {
        // Whole at once: the helper may read it at any time.
        let new = self.scratch.write("does-next", word.as_bytes());
        fs::rename(new, self.scratch.path().join("device-does")).expect("the word");
    }

    /// The process IDs of the helpers started, each told by its line, which names the device and
    /// the Xcode.
    pub(super) fn helpers(&self) -> Vec<u32> {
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

    /// The middle of the screen, whose picture is `colour`, and its width and height, in pixels
    /// of the window.
    pub(super) fn screen(&mut self, colour: [u8; 3]) -> ([f64; 2], (u32, u32)) {
        self.shows(colour);
        let [left, top, right, bottom] = edges(&self.app.screenshot(), colour).map(f64::from);
        let size = extent(&self.app.screenshot(), colour);
        (
            [f64::midpoint(left, right), f64::midpoint(top, bottom)],
            size,
        )
    }

    /// Whether the window's pixel there is `colour`.
    pub(super) fn is(&mut self, colour: [u8; 3], [x, y]: [f64; 2]) -> bool {
        let shot = self.app.screenshot();
        let at = (y as usize * shot.width as usize + x as usize) * 4;
        near(&shot.rgba[at..at + 4], colour, LEVELS)
    }

    pub(super) fn mouse(&mut self, action: &str, button: &str, [x, y]: [f64; 2]) {
        let mut params = json!({ "at": { "x": x, "y": y } });
        params[action] = if action == "move" {
            json!(true)
        } else {
            json!(button)
        };
        self.app.call("mouse", Some(params));
    }

    fn wheel(&mut self, down: f64, [x, y]: [f64; 2]) {
        let params = json!({ "pixels": [0, down], "at": { "x": x, "y": y } });
        self.app.call("wheel", Some(params));
    }

    /// Waits until the device got `lines` more than were read before, and takes them. A finger that
    /// rests stirs in its place: those moves are only counted.
    pub(super) fn touched(&mut self, lines: usize) -> Vec<String> {
        let path = self.scratch.path().join("device-touched");
        let started = Instant::now();
        loop {
            let all = fs::read_to_string(&path).unwrap_or_default();
            // A line without its end is still being written.
            let end = all.rfind('\n').map_or(self.read, |at| at + 1);
            let got = &all[self.read..end];
            let mut place = self.place.clone();
            let (new, stirs): (Vec<&str>, Vec<&str>) = got.lines().partition(|line| {
                let (does, at) = line.split_once(' ').unwrap_or((line, ""));
                let before = std::mem::replace(&mut place, at.to_owned());
                does != "moves" || before != at
            });
            if new.len() >= lines && (lines > 0 || started.elapsed() > QUIET) {
                self.read = end;
                self.stirs += stirs.len();
                let new = new.into_iter().map(str::to_owned).collect();
                self.place = place;
                return new;
            }
            assert!(started.elapsed() < PATIENCE, "{lines} touches: {got:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Puts the finger down in the middle of the screen, `at`.
    fn holds(&mut self, at: [f64; 2]) {
        self.mouse("press", "left", at);
        assert_eq!(self.touched(1), ["down 50 50"]);
    }

    pub(super) fn says(&mut self, wanted: &str) -> Value {
        (self.app).wait_for(wanted, |state| text(state).contains(wanted))
    }

    /// Waits until the window shows a picture of `colour`, and gives its width and height.
    pub(super) fn shows(&mut self, colour: [u8; 3]) -> (u32, u32) {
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
pub(super) fn text(state: &Value) -> String {
    let rows = state["text"]["rows"].as_array().into_iter().flatten();
    rows.filter_map(Value::as_str).collect()
}

/// The width and height of what is `colour`.
pub(super) fn extent(shot: &Png, colour: [u8; 3]) -> (u32, u32) {
    let [left, top, right, bottom] = edges(shot, colour);
    (right.saturating_sub(left), bottom.saturating_sub(top))
}

/// The first and the last pixel across and down of what is `colour`, each last one past it.
pub(super) fn edges(shot: &Png, colour: [u8; 3]) -> [u32; 4] {
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for (at, pixel) in (0_u32..).zip(shot.rgba.chunks_exact(4)) {
        if near(pixel, colour, LEVELS) {
            let (x, y) = (at % shot.width, at / shot.width);
            (left, top) = (left.min(x), top.min(y));
            (right, bottom) = (right.max(x + 1), bottom.max(y + 1));
        }
    }
    [left, top, right, bottom]
}

pub(super) fn gone(pid: u32) {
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

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_mouse_the_wheel_and_two_keys_touch_a_live_device() {
    let mut flow = Flow::new("device-touch", Some("red"));
    let (middle, (width, height)) = flow.screen(RED);
    let [x, y] = middle;
    let (width, height) = (f64::from(width), f64::from(height));
    // From the text's window: the first click touches at once, and selects the device's.
    flow.app.send_keys("C-x o");
    let selected = |flow: &mut Flow| flow.app.state()["buffer"].clone();
    let text = selected(&mut flow);
    flow.mouse("press", "left", middle);
    flow.mouse("release", "left", middle);
    assert_eq!(flow.touched(2), ["down 50 50", "up 50 50"]);
    assert_ne!(selected(&mut flow), text);

    // A circle shows under the finger while the button is held. A drag goes along the edge once it
    // is past it.
    assert!(flow.is(RED, middle));
    flow.holds(middle);
    assert!(!flow.is(RED, middle), "the circle");
    flow.mouse("move", "left", [x, y + height / 4.0]);
    assert_eq!(flow.touched(1), ["moves 50 75"]);
    // Held there, it stirs for a moment and then stays still for as long as the button is down.
    std::thread::sleep(Duration::from_millis(500));
    assert!(flow.touched(0).is_empty());
    let stirs = flow.stirs;
    assert!(stirs > 0, "it stirs at first");
    std::thread::sleep(Duration::from_secs(2));
    assert!(flow.touched(0).is_empty());
    assert_eq!(flow.stirs, stirs, "it is still");
    flow.mouse("move", "left", [x - width * 3.0, y]);
    assert_eq!(flow.touched(1), ["moves 0 50"]);
    flow.mouse("release", "left", [x - width * 3.0, y]);
    assert_eq!(flow.touched(1), ["up 0 50"]);
    assert!(flow.is(RED, middle), "the circle is gone");

    // The wheel is a finger under the pointer, which makes two short steps, goes on in steps of
    // some length at most and comes up when it rests.
    flow.wheel(-height / 5.0, middle);
    let stirs = flow.stirs;
    let way = [
        "down 50 50",
        "moves 50 48",
        "moves 50 47",
        "moves 50 40",
        "moves 50 34",
        "moves 50 30",
        "up 50 30",
    ];
    assert_eq!(flow.touched(7), way);
    assert!(flow.stirs > stirs, "it stirs before that");
    // One small turn is no tap.
    flow.wheel(-2.0, middle);
    // Nor are the other buttons, or a click on the frame around the screen.
    for button in ["right", "middle"] {
        flow.mouse("press", button, middle);
        flow.mouse("release", button, middle);
    }
    let frame = [x - width * 0.52, y];
    flow.mouse("press", "left", frame);
    flow.mouse("move", "left", middle);
    flow.mouse("release", "left", middle);
    assert!(flow.touched(0).is_empty());

    flow.app.send_keys("h l");
    assert_eq!(flow.touched(2), ["home", "lock"]);

    // A device that takes none says so, in its header and once it is clicked.
    flow.does("no-touch");
    flow.app.wait_for("the header", |state| {
        state.to_string().contains("live · no touch")
    });
    flow.mouse("press", "left", middle);
    flow.mouse("release", "left", middle);
    flow.app.wait_for("why", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.starts_with("iPhone 17 takes no touch"))
    });
    flow.app.send_keys("h");
    assert!(flow.touched(0).is_empty());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn o_turns_a_device_on_its_side_and_back() {
    let mut flow = Flow::new("device-turn", Some("red"));
    let (middle, _) = flow.screen(RED);
    // A finger does not stay down through a turn.
    flow.holds(middle);
    flow.app.send_keys("o o");
    assert_eq!(flow.touched(1), ["up 50 50"]);
    let turn = |way| format!("devicectl device orientation set --device {UDID} {way}");
    let turns = flow.scratch.path().join("turns");
    flow.app.wait_for("two turns", |_| {
        let turns = fs::read_to_string(&turns).unwrap_or_default();
        turns.lines().eq([turn("landscapeLeft"), turn("portrait")])
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_finger_comes_up_whatever_ends_its_drag() {
    let mut flow = Flow::new("device-finger", Some("red"));
    let (middle, _) = flow.screen(RED);
    let up = ["up 50 50"];

    // The window loses the focus.
    flow.holds(middle);
    flow.app.call("focus", Some(json!({ "focused": false })));
    assert_eq!(flow.touched(1), up, "the focus");
    flow.app.call("focus", Some(json!({ "focused": true })));
    // The button is still down, and moves nothing any more.
    flow.mouse("move", "left", [middle[0], middle[1] + 40.0]);
    flow.mouse("release", "left", middle);
    assert!(flow.touched(0).is_empty());

    // A prompt opens.
    flow.holds(middle);
    flow.app.send_keys("M-x");
    assert_eq!(flow.touched(1), up, "a prompt");
    // Nothing is touched while it is open.
    flow.mouse("release", "left", middle);
    flow.mouse("press", "left", middle);
    flow.mouse("release", "left", middle);
    flow.wheel(-200.0, middle);
    assert!(flow.touched(0).is_empty());
    flow.app.send_keys("C-g");

    // Another window is selected.
    flow.holds(middle);
    flow.app.send_keys("C-x o");
    assert_eq!(flow.touched(1), up, "another window");
    flow.mouse("release", "left", middle);
    flow.app.send_keys("C-x o");

    // The device turns under the finger.
    flow.holds(middle);
    flow.does("turned");
    assert_eq!(flow.touched(1), up, "a turn");
    flow.does("red");
    flow.shows(RED);

    // It is hidden: the helper, which ends then, still gets it.
    flow.holds(middle);
    let state = flow.app.state();
    let other = (state["buffers"].as_array().into_iter().flatten())
        .find(|buffer| buffer["name"] == "*scratch*")
        .map(|buffer| buffer["id"].clone())
        .expect("*scratch*");
    flow.app.show_buffer(&other);
    assert_eq!(flow.touched(1), up, "hidden");
    let helper = *flow.helpers().last().expect("one ran");
    gone(helper);
    flow.app.send_keys("C-x b RET");
    flow.shows(RED);

    // oso goes, as at a restart.
    flow.holds(middle);
    let _ = flow.app.exchange("exit", None);
    assert_eq!(flow.touched(1), up, "the exit");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_helper_that_dies_under_a_finger_leaves_the_next_one_untouched() {
    let mut flow = Flow::new("device-dies-held", Some("red"));
    let (middle, _) = flow.screen(RED);
    flow.holds(middle);
    flow.does("dies-once");
    let started = Instant::now();
    while flow.helpers().len() < 2 {
        assert!(started.elapsed() < PATIENCE, "another helper starts");
        std::thread::sleep(Duration::from_millis(20));
    }
    flow.says("iPhone 17 is live.");
    // The button is still down: neither its moves nor its end reach the new one.
    flow.mouse("move", "left", [middle[0], middle[1] + 40.0]);
    flow.mouse("release", "left", middle);
    assert!(flow.touched(0).is_empty());
    flow.holds(middle);
    flow.mouse("release", "left", middle);
    assert_eq!(flow.touched(1), ["up 50 50"]);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_finger_comes_up_when_its_buffer_is_killed_and_when_oso_restarts() {
    let mut flow = Flow::new("device-ends-held", Some("red"));
    let (middle, _) = flow.screen(RED);
    flow.holds(middle);
    let helper = *flow.helpers().last().expect("one runs");
    flow.app.send_keys("C-x k RET");
    assert_eq!(flow.touched(1), ["up 50 50"], "the kill");
    gone(helper);
    flow.mouse("move", "left", [middle[0], middle[1] + 40.0]);
    flow.mouse("release", "left", middle);
    assert!(flow.touched(0).is_empty());

    let mut flow = Flow::new("device-restarts-held", Some("red"));
    let (middle, _) = flow.screen(RED);
    flow.holds(middle);
    let helper = *flow.helpers().last().expect("one runs");
    let before = flow.app.instances_beside();
    // With no key, whose prompt would lift the finger first.
    let _ = flow.app.run_command("oso-restart", None);
    let mut new = App::started_by_a_restart_of(&flow.app, &before);
    assert!(flow.app.wait_for_exit().success(), "the oso going exits");
    new.wait_until_ready();
    assert_eq!(flow.touched(1), ["up 50 50"], "the restart");
    gone(helper);
    assert!(flow.touched(0).is_empty(), "the new oso touches nothing");
}
