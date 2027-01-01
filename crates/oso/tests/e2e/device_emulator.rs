//! An Android emulator in the running app (ADR 0380, step 3): `device-open` lists it beside the simulators and
//! starts it without a window; its live picture is drawn and touched, it is typed at and pasted into, and what it does not have yet says so; a shutdown says
//! whether it is off; one that ends early says what to do; and it outlives oso, whose restart still knows it.
//! The SDK's emulator and the helper's short runs are scripts of the flow's, and its picture is the dev-only
//! `fake-device-helper`'s: no SDK, no real emulator and no `adb` is reached.
//!
//! Must not depend on: the app's internals, or what the tests of the devices' thread and of the helper check.

use std::ffi::OsStr;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use serde_json::json;

use super::config::set_mode;
use super::device::{self, GREEN, PATIENCE, RED};
use super::harness::{App, Scratch, bin, process_exists};
use super::png::{Png, near};
use super::previews_compose::started_once;
use super::typing;

/// Notes its process and its words, and runs until there is a file `over`; at once with one `refuses`.
pub(super) const EMULATOR: &str = r#"#!/bin/sh
[ $# -gt 0 ] || exit 0
at=${0%/sdk/*}
[ "$1" = -list-avds ] && { echo Pixel_9; exit 0; }
echo "$$ $*" >> "$at/starts"
[ -e "$at/refuses" ] && exit 1
echo Pixel_9 > "$at/running"
while [ ! -e "$at/over" ]; do sleep 0.05; done
rm -f "$at/running"
"#;

/// With a file `shut` it finds no emulator, as one whose port was taken.
/// The picture is the fake's, once there is no file `holds`. `up` waits for a file `is-up`; `off` ends the emulator, unless there is one `stays`.
pub(super) const HELPER: &str = r#"#!/bin/sh
[ $# -gt 0 ] || exit 0
at=${0%/*}
[ "$1" = emulator ] || exit 2
echo "$2" >> "$at/calls"
[ -e "$at/shut" ] && case $2 in up|off) exit 3 ;; esac
case $2 in
  show|watch) while [ -e "$at/holds" ]; do sleep 0.05; done; exec "$at/fake" "$@" ;;
  list) [ ! -e "$at/running" ] || cat "$at/running" ;;
  turn) echo "$3" >> "$at/turns" ;;
  fold) shift 2; echo "$*" >> "$at/folds"
       case "$* $(cat "$at/hinge" 2>/dev/null)" in
         *' 90 '*) echo 0; echo half > "$at/hinge"; echo "silent open" > "$at/device-does" ;;
         *' closed') echo 1; echo open > "$at/hinge"; echo "silent open" > "$at/device-does" ;;
         *) echo 0; echo closed > "$at/hinge"; echo "silent red" > "$at/device-does" ;;
       esac
       # The hinge takes a moment, in which the picture's helper hears of it.
       sleep 0.5 ;;
  paste) echo "$*" >> "$at/pastes"; cat > "$at/pasted" ;;
  up) while [ ! -e "$at/is-up" ]; do sleep 0.05; done ;;
  off) [ ! -e "$at/stays" ] || exit 4
       : > "$at/over"; while [ -e "$at/running" ]; do sleep 0.05; done ;;
esac
"#;

pub(super) const SETTINGS: &str =
    "avd.ini.displayname=Pixel 9\nimage.sysdir.1=system-images/android-36/a/b/\n";

const SIMCTL: &str = "#!/bin/sh\n[ $# -gt 0 ] || exit 0\necho '{\"devices\":{}}'\n";

pub(super) struct Flow {
    pub(super) scratch: Scratch,
    pub(super) app: App,
}

impl Flow {
    /// oso with the prompt of `device-open`, in which the emulator is.
    pub(super) fn new(name: &str) -> Self {
        Self::with(name, "")
    }

    /// [`Self::new`], with more in the emulator's own settings.
    fn with(name: &str, more: &str) -> Self {
        let scratch = Scratch::new(name);
        let at = scratch.path().to_owned();
        fs::create_dir_all(at.join("sdk/emulator")).expect("a made-up SDK");
        fs::create_dir_all(at.join("avd/Pixel_9.avd")).expect("a made-up device");
        let settings = format!("{SETTINGS}{more}");
        scratch.write("avd/Pixel_9.avd/config.ini", settings.as_bytes());
        for (file, text) in [
            ("sdk/emulator/emulator", EMULATOR),
            ("helper", HELPER),
            ("simctl", SIMCTL),
        ] {
            let program = scratch.write(file, text.as_bytes());
            set_mode(&program, 0o755);
            started_once(&program);
        }
        let fake = at.join("fake");
        fs::copy(bin(env!("CARGO_BIN_EXE_fake-device-helper")), &fake).expect("the fake");
        set_mode(&fake, 0o755);
        started_once(&fake);
        scratch.write("device-does", b"red");
        let config = scratch.write("config.toml", b"");
        set_mode(&config, 0o644);
        let paths = ["simctl", "helper", "sdk", "avd"].map(|name| at.join(name));
        let [simctl, helper, sdk, avd] = paths.each_ref().map(|path: &PathBuf| path.as_os_str());
        let set: [(&str, &OsStr); 4] = [
            ("OSO_DEV_SIMCTL", simctl),
            ("OSO_DEV_DEVICE_HELPER", helper),
            ("OSO_DEV_ANDROID_SDK", sdk),
            ("ANDROID_AVD_HOME", avd),
        ];
        let mut app = App::start_with_config_and_env(&at, &config, &set);
        app.wait_until_ready();
        app.call("window-focus", None);
        let mut flow = Self { scratch, app };
        flow.lists();
        flow
    }

    /// Opens the prompt, whose one row has the name from the emulator's settings.
    fn lists(&mut self) {
        self.app
            .send_keys(&format!("M-x {} RET", typing("device-open")));
        self.app.wait_for("the emulator listed", |state| {
            let completion = &state["prompts"][0]["completion"];
            completion["pending"] == false && completion["rows"][0] == "Pixel 9"
        });
    }

    pub(super) fn has(&self, file: &str) {
        self.scratch.write(file, b"");
    }

    /// The processes that were started, and with what.
    fn starts(&self) -> Vec<(u32, String)> {
        let starts = fs::read_to_string(self.scratch.path().join("starts")).unwrap_or_default();
        (starts.lines())
            .map(|line| {
                let (pid, args) = line.split_once(' ').expect("its words");
                (pid.parse().expect("a process"), args.to_owned())
            })
            .collect()
    }

    /// Waits until the device's buffer says `text`, which is what its empty screen shows.
    pub(super) fn says(&mut self, text: &str) {
        (self.app).wait_for(text, |state| device::text(state).contains(text));
    }

    pub(super) fn echoes(&mut self, text: &str) {
        self.app.wait_for(text, |state| state["echo"] == text);
    }

    /// Waits until a pixel of the window is red, as the picture is.
    pub(super) fn shows(&mut self) {
        let started = Instant::now();
        while !(self.app.screenshot().rgba.chunks_exact(4)).any(|pixel| near(pixel, RED, 24)) {
            assert!(started.elapsed() < PATIENCE, "no picture");
        }
    }

    /// A click, the wheel, each button and a turn go to the device.
    fn is_pressed_and_turned(&mut self) {
        let shot = self.app.screenshot();
        let [left, top, right, bottom] = device::edges(&shot, RED);
        let at = json!({ "x": left.midpoint(right), "y": top.midpoint(bottom) });
        for action in ["press", "release"] {
            self.app
                .call("mouse", Some(json!({ "at": at, action: "left" })));
        }
        self.touched("down 50 50\nup 50 50\n");
        self.app
            .call("wheel", Some(json!({ "at": at, "pixels": [0, -60] })));
        self.touched("up 50 50\ndown 50 50\nmoves ");
        self.app.send_keys("h b t l");
        self.touched("home\nback\nrecents\nlock\n");
        self.app.send_keys("o");
        let started = Instant::now();
        while fs::read_to_string(self.scratch.path().join("turns")).unwrap_or_default()
            != "Pixel_9\n"
        {
            assert!(started.elapsed() < PATIENCE, "no turn");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// The keys go there until `C-g`, and a paste by the helper's own run, with Control-V behind it.
    fn is_typed_at_and_pasted_into(&mut self) {
        self.app.send_keys("C-x o q w z C-SPC C-a M-w C-x o i");
        self.has_the_keys(true);
        self.app.send_keys("A `");
        self.touched("key 4 0xe1\nkey 53\n");
        self.app.send_keys("M-v b");
        self.touched("key 25 0xe0\nkey 5\n");
        self.app.send_keys("C-g");
        self.has_the_keys(false);
        // Whoever has the keys. What oso says is hidden from the flow while the device has them.
        self.app.send_keys("M-v");
        self.echoes("Sent to Pixel 9");
        let at = self.scratch.path().to_owned();
        let read = |file| fs::read_to_string(at.join(file)).unwrap_or_default();
        assert_eq!(read("pasted"), "qwz");
        let pastes = "emulator paste Pixel_9\n".repeat(2);
        assert_eq!(read("pastes"), pastes, "no argument holds it");
        // Android would keep none of it, and paste what it had before.
        let long = json!({ "text": "a".repeat(100_001) });
        self.app.call("clipboard", Some(long));
        self.app.send_keys("M-v");
        self.echoes("Not pasted: Pixel 9 may not take more than 100,000 bytes of text");
        assert_eq!(read("pastes"), pastes, "nothing was sent");
    }

    fn has_the_keys(&mut self, has: bool) {
        self.app
            .wait_for("who has the keys", |state| state["keys"]["device"] == has);
    }

    /// Waits until the device was touched so.
    pub(super) fn touched(&self, what: &str) {
        let started = Instant::now();
        loop {
            let all = fs::read_to_string(self.scratch.path().join("device-touched"));
            let all = all.unwrap_or_default();
            if all.contains(what) {
                return;
            }
            assert!(started.elapsed() < PATIENCE, "no {what} in {all}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Asks for the shutdown, and says yes to `question`.
    pub(super) fn shuts_down(&mut self, question: &str) {
        self.app.send_keys("k");
        let question = format!("{question} (y or n)");
        self.app.wait_for("the question", |state| {
            state["prompts"][0]["prompt"] == *question
        });
        self.app.send_keys("y");
    }
}

impl Drop for Flow {
    fn drop(&mut self) {
        // The emulator outlives oso, and ends by this.
        self.has("over");
        let started = Instant::now();
        while self.starts().iter().any(|(pid, _)| process_exists(*pid))
            && started.elapsed() < PATIENCE
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_emulator_is_started_shown_and_shut_down_from_the_pane() {
    let mut flow = Flow::new("emulator-whole");
    assert!(flow.starts().is_empty(), "a list starts nothing");
    flow.app.send_keys("RET");
    flow.app.wait_for("the device's window", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|all| all.len() == 2)
    });
    flow.app.send_keys("C-x o");
    flow.says("Pixel 9 is turning on…");
    flow.has("is-up");
    flow.shows();
    let [(pid, args)] = &flow.starts()[..] else {
        panic!("one start: {:?}", flow.starts());
    };
    let (pid, words) = (*pid, args.split(' ').collect::<Vec<_>>());
    assert_eq!(words[..4], ["-avd", "Pixel_9", "-no-window", "-grpc"]);
    assert_eq!(words[5..], ["-grpc-use-token"]);
    // Its picture was asked for in the window's size, once.
    let sizes = fs::read_to_string(flow.scratch.path().join("device-touched")).unwrap_or_default();
    assert_eq!(sizes.matches("fit ").count(), 1, "{sizes}");
    flow.app.send_keys("f");
    flow.echoes("An Android emulator has no hint letters: click what you want to press");
    flow.app.send_keys("z");
    flow.echoes("Pixel 9 does not fold");

    flow.is_pressed_and_turned();
    flow.is_typed_at_and_pasted_into();

    flow.has("stays");
    flow.shuts_down("Shut down Pixel 9?");
    flow.says("Pixel 9 is still on.");
    assert!(process_exists(pid));
    flow.app.send_keys("g");
    flow.shows();
    fs::remove_file(flow.scratch.path().join("stays")).expect("it stays no more");
    flow.shuts_down("Shut down Pixel 9?");
    flow.says("Pixel 9 is off.");
    assert_eq!(flow.starts().len(), 1);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_emulator_that_cannot_be_reached_is_not_called_off_after_a_restart() {
    const SAYS: &str = "It runs, but oso cannot reach it.";
    let mut flow = Flow::new("emulator-shut");
    flow.has("shut");
    flow.scratch.write("device-does", b"off");
    flow.app.send_keys("RET");
    flow.app.wait_for("the device's window", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|all| all.len() == 2)
    });
    flow.app.send_keys("C-x o C-x 1");
    flow.says(SAYS);
    let (pid, _) = flow.starts()[0];
    let before = flow.app.instances_beside();
    let _ = flow.app.run_command("oso-restart", None);
    let mut new = App::started_by_a_restart_of(&flow.app, &before);
    assert!(flow.app.wait_for_exit().success(), "the oso going exits");
    new.wait_until_ready();
    new.wait_for(SAYS, |state| device::text(state).contains(SAYS));
    new.send_keys("k");
    new.wait_for("the question", |state| {
        state["prompts"][0]["prompt"] == "Shut down Pixel 9? (y or n)"
    });
    new.send_keys("y");
    new.wait_for("still on", |state| {
        device::text(state).contains("Pixel 9 is still on.")
    });
    assert!(process_exists(pid));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_wide_emulators_frame_is_right_before_its_picture_comes() {
    // The shape of the fake's turned picture.
    let mut flow = Flow::with("emulator-wide", "hw.lcd.width=2600\nhw.lcd.height=1200\n");
    flow.scratch.write("device-does", b"turned");
    for file in ["is-up", "holds"] {
        flow.has(file);
    }
    flow.app.send_keys("RET");
    flow.app.wait_for("the device's window", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|all| all.len() == 2)
    });
    flow.app.send_keys("C-x o");
    flow.says("The first picture of Pixel 9");
    let before = flow.app.screenshot();
    fs::remove_file(flow.scratch.path().join("holds")).expect("it holds no more");
    let started = Instant::now();
    let (after, [left, top, right, bottom]) = loop {
        let shot = flow.app.screenshot();
        let edges = device::edges(&shot, GREEN);
        if edges[2] > edges[0] {
            break (shot, edges);
        }
        assert!(started.elapsed() < PATIENCE, "no picture");
    };
    assert!(right - left > (bottom - top) * 2, "it is wide");
    // From outside its frame to its screen, from the left and from above.
    let (x, y) = (left.midpoint(right), top.midpoint(bottom));
    let around = |shot: &Png| -> Vec<Vec<u8>> {
        let at = |x: u32, y: u32| {
            let at = (y * shot.width + x) as usize * 4;
            shot.rgba[at..at + 4].to_vec()
        };
        let beside = (left - 12..left - 1).map(|x| at(x, y));
        beside
            .chain((top - 12..top - 1).map(|y| at(x, y)))
            .collect()
    };
    let (before, after) = (around(&before), around(&after));
    assert!(
        after.iter().any(|pixel| *pixel != after[0]),
        "the frame's line"
    );
    assert_eq!(before, after, "the frame did not move");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_emulator_that_ends_early_says_what_to_do() {
    let mut flow = Flow::new("emulator-early");
    flow.has("refuses");
    flow.app.send_keys("RET");
    flow.app.wait_for("the device's window", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|all| all.len() == 2)
    });
    // The whole width, as only what fits is read: the rest of the words has a test of its own.
    flow.app.send_keys("C-x o C-x 1");
    flow.says("The emulator ended by itself.");
    assert_eq!(flow.starts().len(), 1, "it is not tried again by itself");
    flow.app.send_keys("k");
    flow.echoes("Nothing to shut down: the emulator that oso started has ended");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_emulator_outlives_oso_whose_restart_still_asks_about_it() {
    let mut flow = Flow::new("emulator-restart");
    flow.has("is-up");
    flow.app.send_keys("RET");
    flow.shows();
    let (pid, _) = flow.starts()[0];
    let before = flow.app.instances_beside();
    let _ = flow.app.run_command("oso-restart", None);
    let mut new = App::started_by_a_restart_of(&flow.app, &before);
    assert!(flow.app.wait_for_exit().success(), "the oso going exits");
    new.wait_until_ready();
    assert!(process_exists(pid));
    new.send_keys("C-x C-c");
    new.wait_for("the question of the exit", |state| {
        let asks = state["prompts"][0]["prompt"].as_str();
        asks.is_some_and(|asks| asks.contains("Pixel 9"))
    });
    new.send_keys("y");
    let started = Instant::now();
    while process_exists(pid) {
        assert!(started.elapsed() < PATIENCE, "it was not shut down");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(flow.starts().len(), 1, "a restart starts none");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_turn_that_the_device_does_not_draw_is_shown_all_the_same() {
    let mut flow = Flow::new("emulator-turns");
    flow.has("is-up");
    flow.app.send_keys("RET");
    flow.shows();
    flow.app.send_keys("C-x o");
    flow.says("Pixel 9 is live.");
    let does = |flow: &Flow, word: &str| {
        flow.scratch.write("device-does", word.as_bytes());
        // Long enough for the helper to read it, and to send what it would by itself.
        std::thread::sleep(std::time::Duration::from_millis(500));
    };
    let wide = |flow: &mut Flow| {
        let edges = device::edges(&flow.app.screenshot(), GREEN);
        edges[2] > edges[0] && edges[2] - edges[0] > (edges[3] - edges[1]) * 2
    };
    does(&flow, "silent turned");
    for _ in 0..3 {
        assert!(!wide(&mut flow), "nothing says so by itself");
    }
    flow.app.send_keys("o");
    let started = Instant::now();
    while !wide(&mut flow) {
        assert!(started.elapsed() < PATIENCE, "it is not on its side");
    }
    does(&flow, "silent red");
    flow.app.send_keys("o");
    flow.shows();
    assert!(!wide(&mut flow));
    // Turned elsewhere, as by hand in the emulator's own settings.
    does(&flow, "silent turned");
    assert!(!wide(&mut flow));
    flow.app.send_keys("g");
    let started = Instant::now();
    while !wide(&mut flow) {
        assert!(started.elapsed() < PATIENCE, "`g` brings no new picture");
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_foldable_closes_opens_and_stands_half_open_and_its_header_says_so() {
    let hinge = "hw.sensor.hinge.count=1\nhw.sensor.posture_list=1, 2, 3\n\
                 hw.sensor.hinge_angles_posture_definitions=0-30, 30-150, 150-180\n\
                 hw.device.name=pixel_fold\n";
    let mut flow = Flow::with("emulator-folds", hinge);
    flow.scratch.write("device-does", b"open");
    flow.has("is-up");
    flow.app.send_keys("RET");
    flow.app.wait_for("the device's window", |state| {
        state["windows"]
            .as_array()
            .is_some_and(|all| all.len() == 2)
    });
    flow.app.send_keys("C-x o C-x 1");
    flow.says("Pixel 9 is live.");
    flow.app.send_keys("z");
    flow.echoes(
        "Pixel 9 was not folded: the emulator tells its Android of that only from a window of its own",
    );
    let image = "sdk/system-images/android-36/a/b";
    fs::create_dir_all(flow.scratch.path().join(image)).unwrap();
    let features = format!("{image}/advancedFeatures.ini");
    (flow.scratch).write(&features, b"SupportPixelFold = on\n");
    for (keys, word, colour) in [
        ("z", "-- device  closed  Pixel 9", RED),
        ("C-u z", "-- device  half open  Pixel 9", GREEN),
        ("z", "-- device  closed  Pixel 9", RED),
        ("z", "-- device  Pixel 9", GREEN),
    ] {
        flow.app.send_keys(keys);
        flow.app.wait_for(word, |state| {
            (state["modeline"].as_str()).is_some_and(|header| header.contains(word))
        });
        let started = Instant::now();
        loop {
            let [left, top, right, bottom] = device::edges(&flow.app.screenshot(), colour);
            if right > left {
                // Closed it is a phone, open almost square.
                let narrow = (right - left) * 2 < bottom - top + 9;
                assert_eq!(narrow, colour == RED, "{word}");
                break;
            }
            assert!(started.elapsed() < PATIENCE, "no picture of {word}");
        }
    }
    let folds = fs::read_to_string(flow.scratch.path().join("folds")).unwrap();
    assert_eq!(
        folds,
        "Pixel_9 0 180\nPixel_9 90\nPixel_9 0 180\nPixel_9 0 180\n"
    );
}
