//! Hint letters on a device in the running app (ADR 0357, step 5): `f` shows them over its picture and
//! they tap; a field gets the keys and what was typed for it; what is typed early is nowhere to be read;
//! each end taps nothing, and a late answer shows nothing; and a device that is busy says how to go on.
//! `simctl` and the helper are the stand-ins of `device`.
//!
//! Must not depend on: the app's internals, or what the tests of the letters, of the frames' thread and of
//! the helper's client check.

use std::ffi::OsStr;
use std::fs;
use std::time::{Duration, Instant};

use serde_json::json;

use super::agent::let_in;
use super::device::{Flow, PATIENCE, RED, extent, gone};
use super::typing;

/// The boxes' colour, a page's hints'.
const YELLOW: [u8; 3] = [0xff, 0xd8, 0x4d];
/// Where the second of the things is tapped, whose letter is `a`, and the first, `s`.
const SECOND: [&str; 2] = ["down 36 7", "up 36 7"];
const FIRST: [&str; 2] = ["down 11 7", "up 11 7"];

impl Flow {
    /// What the next searches find, or how the next looks go, whole at once.
    fn finds(&self, name: &str, words: &str) {
        let new = self.scratch.write("finds-next", words.as_bytes());
        fs::rename(new, self.scratch.path().join(name)).expect("the words");
    }

    /// The device counts as having the keys, or not.
    fn counts(&mut self, has: bool) {
        self.app.wait_for("who has the keys", |state| {
            state["keys"]["device"] == json!(has)
        });
    }

    fn header(&mut self, says: &str) {
        self.app
            .wait_for(says, |state| state.to_string().contains(says));
    }

    fn said(&mut self, wanted: &str) {
        self.app.wait_for(wanted, |state| {
            (state["echo"].as_str()).is_some_and(|echo| echo.contains(wanted))
        });
    }

    /// Waits until the helper was asked for all of `lines`, in this order, since the flow began.
    fn searched(&self, lines: &[&str]) {
        let path = self.scratch.path().join("device-searched");
        let started = Instant::now();
        loop {
            let all = fs::read_to_string(&path).unwrap_or_default();
            if all.lines().eq(lines.iter().copied()) {
                return;
            }
            assert!(started.elapsed() < PATIENCE, "{all:?} and not {lines:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// What the selected window shows, once it is of this buffer.
    fn text_of(&mut self, buffer: &str) -> String {
        let state = self
            .app
            .wait_for(buffer, |state| state["buffer"]["name"] == json!(buffer));
        state["text"].to_string()
    }

    fn letters_show(&mut self) -> bool {
        extent(&self.app.screenshot(), YELLOW) != (0, 0)
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn letters_show_over_the_picture_and_tap_what_they_name() {
    let mut flow = Flow::new("device-hints", Some("red"));
    flow.finds("device-elements", "20");
    flow.shows(RED);
    flow.header("live · keys: oso");
    assert!(!flow.letters_show());
    flow.app.send_keys("f");
    flow.said("Hint: type its letters");
    flow.counts(false);
    // From the first column to the last.
    let (across, _) = extent(&flow.app.screenshot(), YELLOW);
    let (width, _) = flow.shows(RED);
    assert!(across > width / 2, "{across} of {width}");
    flow.app.send_keys("a");
    // What is typed of them is the person's alone.
    flow.app
        .wait_for("no echo", |state| state.get("echo").is_none());
    let (fewer, _) = extent(&flow.app.screenshot(), YELLOW);
    assert!(fewer > 0, "those that go on so stay");
    flow.app.send_keys("DEL s a");
    assert_eq!(flow.touched(2), SECOND);
    flow.header("live · keys: oso");
    assert!(!flow.letters_show());
    flow.searched(&["search", "look 1", "leave"]);
    // The keys are oso's again.
    flow.app.send_keys("h");
    assert_eq!(flow.touched(1), ["home"]);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_field_gets_the_keys_and_what_was_typed_early_which_is_nowhere_else() {
    let levels =
        "warn,oso=trace,oso_core=trace,oso_device=trace,oso_platform=trace,oso_render=trace";
    let more = [("RUST_LOG", OsStr::new(levels))];
    let mut flow = Flow::with_env("device-hints-field", Some("red"), &more);
    flow.finds("device-elements", "waits");
    flow.shows(RED);
    flow.header("live · keys: oso");
    // All at once, before the host has seen the first.
    flow.app.send_keys("f a q w z x v j q");
    flow.counts(true);
    let state = flow.app.state();
    assert!(state.get("echo").is_none(), "{}", state["echo"]);
    assert!(flow.app.try_call("screenshot", None).is_err(), "refused");
    assert!(flow.touched(0).is_empty(), "nothing yet");
    flow.finds("device-elements", "3 field 1");
    let got = flow.touched(9);
    assert_eq!(got[..2], SECOND);
    let codes = ["20", "26", "29", "27", "25", "13", "20"];
    assert_eq!(got[2..], codes.map(|code| format!("key {code}")));
    // It goes on so, until `C-g`.
    flow.app.send_keys("b");
    assert_eq!(flow.touched(1), ["key 5"]);
    flow.counts(true);
    flow.app.send_keys("C-g");
    flow.counts(false);

    flow.app
        .run_command("view-lossage", None)
        .expect("the recent keys");
    // It shows beside, and is not selected.
    flow.app.send_keys("C-x o");
    let keys = flow.text_of("*Lossage*");
    assert!(
        keys.contains("<hidden>") && !keys.contains("a q w"),
        "{keys}"
    );
    flow.app
        .run_command("view-echo-area-messages", None)
        .expect("the messages");
    let messages = flow.text_of("*Messages*");
    assert!(!messages.contains("qwz"), "{messages}");
    let log = flow.app.stop_and_read_log();
    assert!(!log.is_empty(), "the log is on");
    assert!(!log.contains("qwzxvjq") && !log.contains("q w z"));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn each_end_of_a_search_taps_nothing_and_a_late_answer_shows_nothing() {
    let mut flow = Flow::new("device-hints-ends", Some("red"));
    let (middle, _) = flow.screen(RED);
    flow.header("live · keys: oso");
    // Of `h` and `k` neither goes home nor shuts it down: every key is the letters'.
    for (keys, says) in [
        ("f C-x", "The search ended, and that key did nothing"),
        ("f s 1 C-x", "The search ended, and that key did nothing"),
        ("f s h k C-g", "Quit"),
        ("f ESC", "Quit"),
    ] {
        flow.finds("device-elements", "waits");
        flow.app.send_keys(keys);
        flow.said(says);
        flow.counts(false);
        flow.finds("device-elements", "3");
        std::thread::sleep(Duration::from_millis(200));
        assert!(!flow.letters_show(), "{keys}");
    }
    assert!(flow.touched(0).is_empty());

    // Nothing answers: 4.5 seconds, and it is said.
    flow.finds("device-elements", "waits");
    flow.app.send_keys("f");
    flow.counts(true);
    flow.said("iPhone 17 did not answer");
    // A click does what it does, the letters gone.
    flow.finds("device-elements", "3");
    flow.app.send_keys("f");
    flow.said("Hint: type its letters");
    flow.mouse("press", "left", middle);
    flow.mouse("release", "left", middle);
    assert_eq!(flow.touched(2), ["down 50 50", "up 50 50"]);
    assert!(!flow.letters_show());
    // So does another window.
    flow.app.send_keys("f");
    flow.said("Hint: type its letters");
    flow.app
        .run_command("other-window", None)
        .expect("another window");
    assert!(!flow.letters_show());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_app_that_is_slow_to_answer_is_waited_for_and_each_end_still_ends_it() {
    // Longer than a search that goes as ever.
    let long = || std::thread::sleep(Duration::from_millis(2500));
    let mut flow = Flow::new("device-hints-slow", Some("red"));
    flow.finds("device-elements", "waits");
    flow.shows(RED);
    flow.header("live · keys: oso");
    // What is typed is kept for the field, and the second `f` is text and no second search.
    flow.app.send_keys("f a q f");
    long();
    flow.counts(true);
    assert!(flow.app.state().get("echo").is_none());
    flow.searched(&["search"]);
    flow.finds("device-elements", "3 field 1");
    let got = flow.touched(4);
    assert_eq!(got, [SECOND[0], SECOND[1], "key 20", "key 9"]);
    flow.app.send_keys("C-g");
    flow.counts(false);

    flow.finds("device-elements", "waits");
    flow.app.send_keys("f s");
    long();
    flow.app.send_keys("C-g");
    flow.said("Quit");
    flow.counts(false);
    flow.searched(&["search", "look 1", "leave", "search", "leave"]);
    flow.finds("device-elements", "3");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!flow.letters_show() && flow.touched(0).is_empty());

    // A screen that turns ends it.
    flow.finds("device-elements", "waits");
    flow.app.send_keys("f s");
    long();
    flow.counts(true);
    flow.does("turned");
    flow.counts(false);
    flow.finds("device-elements", "3");
    std::thread::sleep(Duration::from_millis(200));
    assert!(!flow.letters_show() && flow.touched(0).is_empty());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn what_moved_is_not_tapped_and_a_field_that_moved_gets_no_key() {
    let mut flow = Flow::new("device-hints-moved", Some("red"));
    flow.finds("device-elements", "3 field 1 cut");
    flow.shows(RED);
    flow.header("live · keys: oso");
    flow.finds("device-still", "gone");
    flow.app.send_keys("f");
    flow.said("Not the whole screen was searched");
    flow.app.send_keys("s");
    flow.said("It moved: nothing was tapped");
    flow.finds("device-still", "waits");
    flow.app.send_keys("f");
    flow.said("Not the whole screen was searched");
    flow.app.send_keys("a");
    flow.counts(true);
    flow.app.send_keys("7 8");
    flow.finds("device-still", "gone");
    flow.said("It moved: nothing was tapped, and what was typed was dropped");
    flow.counts(false);
    assert!(flow.touched(0).is_empty());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_device_that_is_busy_says_so_and_opened_again_it_has_a_new_helper() {
    let mut flow = Flow::new("device-hints-busy", Some("red"));
    flow.finds("device-elements", "busy");
    flow.shows(RED);
    flow.header("live · keys: oso");
    flow.app.send_keys("f");
    flow.said("close its window with q, and M-x device-open starts a new helper");
    let first = flow.helpers();
    assert_eq!(first.len(), 1);
    flow.app.send_keys("q");
    gone(first[0]);
    flow.finds("device-elements", "3");
    flow.app
        .send_keys(&format!("M-x {} RET", typing("device-open")));
    flow.app.wait_for("the device listed", |state| {
        let completion = &state["prompts"][0]["completion"];
        completion["pending"] == false && completion["rows"][0] == "iPhone 17"
    });
    flow.app.send_keys("RET");
    flow.shows(RED);
    assert_eq!(flow.helpers().len(), 2, "a new one");
    flow.app.send_keys("C-x o");
    flow.header("live · keys: oso");
    flow.app.send_keys("f");
    flow.said("Hint: type its letters");
    flow.app.send_keys("s");
    assert_eq!(flow.touched(2), FIRST);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_sees_no_letter_and_waits_while_they_show() {
    let mut flow = Flow::new("device-hints-agent", Some("red"));
    flow.finds("device-elements", "20");
    flow.shows(RED);
    flow.header("live · keys: oso");
    let mut agent = let_in(&mut flow.app);
    flow.app.send_keys("f");
    flow.said("Hint: type its letters");
    flow.app.send_keys("a");
    flow.app
        .wait_for("no echo", |state| state.get("echo").is_none());
    let screen = agent.call("screen", None).expect("the screen");
    let state = agent.call("state", None).expect("the state");
    for said in [screen.to_string(), state.to_string()] {
        assert!(!said.contains("Hint") && !said.contains("iPhone"), "{said}");
    }
    let asked = agent.call("run", Some(json!({ "command": "device-hints" })));
    assert!(asked.is_err(), "{asked:?}");
    std::thread::sleep(Duration::from_secs(4));
    let file = flow.scratch.write("notes.txt", b"notes\n");
    let opened = agent.call("open", Some(json!({ "path": file })));
    let why = opened.expect_err("the person is busy");
    assert!(why.contains("the person is typing"), "{why}");
    assert!(flow.letters_show());
}
