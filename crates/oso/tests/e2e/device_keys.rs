//! The person's keys on a device in the running app (ADR 0357, step 4): `i` hands them over and
//! `C-g` takes them back; what is typed reaches the device's helper whole and in order; neither the dev socket, an agent, the log nor a restart has any of it; and
//! `M-v` pastes, a secret kill too, through `simctl`'s standard input. `simctl` and the helper are the
//! stand-ins of `device`.
//!
//! Must not depend on: the app's internals, or what the tests of the dispatcher, of a key's code, of the
//! frames' thread and of the calls check.

use std::ffi::OsStr;
use std::fs;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::agent::let_in;
use super::device::{Flow, PATIENCE, RED, gone};
use super::harness::App;
use super::png::near;

/// A word no line of oso's holds, and the lines of its keys.
const WORD: &str = "q w z x v j q";
const PLAIN: &str = "qwzxvjq";
const CODES: [&str; 7] = ["20", "26", "29", "27", "25", "13", "20"];
const ORANGE: [u8; 3] = [0xff, 0x9d, 0x4d];
const UDID: &str = "0A1B2C3D-0000-4000-8000-00000000000A";

/// What the helper writes for the keys of `codes` with nothing held.
fn plain(codes: &[&str]) -> Vec<String> {
    codes.iter().map(|code| format!("key {code}")).collect()
}

impl Flow {
    /// The device has the person's keys, or not.
    fn device_has(&mut self, has: bool) {
        self.app.wait_for("who has the keys", |state| {
            state["keys"]["device"] == json!(has)
        });
    }

    fn hands_over(&mut self) {
        self.app.send_keys("i");
        self.device_has(true);
    }

    fn write(&self, name: &str) {
        self.scratch.write(name, b"");
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.scratch.path().join(name)).unwrap_or_default()
    }

    fn reads(&self, name: &str, wanted: &str) {
        let started = Instant::now();
        while self.read(name) != wanted {
            assert!(
                started.elapsed() < PATIENCE,
                "{name}: {:?} and not {wanted:?}",
                self.read(name)
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn echoes(&mut self, wanted: &str) {
        self.app.wait_for(wanted, |state| {
            (state["echo"].as_str()).is_some_and(|echo| echo.contains(wanted))
        });
    }

    /// The device's buffer, whose window is selected. It is oso's own, so no list has it.
    fn device_buffer(&mut self) -> Value {
        let buffer = self.app.state()["buffer"].clone();
        let name = buffer["name"].as_str().unwrap_or_default();
        assert!(name.starts_with("*device"), "{name}");
        buffer["id"].clone()
    }

    /// The next `lines` the device got, or that it gets nothing for a while with 0. That the keys went
    /// back is told only while the helper is not done with one, which it may or may not be by then.
    fn gets(&mut self, lines: usize) -> Vec<String> {
        let mut all = Vec::new();
        loop {
            let left = lines - all.len();
            let new = self.touched(left.min(1));
            all.extend(new.into_iter().filter(|line| line != "forget"));
            if left == 0 || all.len() >= lines {
                return all;
            }
        }
    }

    /// Makes the whole text of the new file `name` the newest kill, in the other window, which shows
    /// what it did again afterwards.
    fn kills(&mut self, name: &str, text: &str) {
        self.app.send_keys("C-x o");
        let before = self.app.state()["buffer"]["id"].clone();
        let file = self.scratch.write(name, text.as_bytes());
        self.app.open_file(&file);
        self.app.wait_for("the file", |state| {
            state["buffer"]["name"] == name && state["buffer"]["loading"].is_null()
        });
        self.app.send_keys("C-x h M-w");
        self.app.show_buffer(&before);
        self.app.send_keys("C-x o");
        self.says("iPhone 17 is live.");
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn what_is_typed_reaches_a_device_that_has_the_keys_and_nothing_else_has_it() {
    let levels =
        "warn,oso=trace,oso_core=trace,oso_device=trace,oso_platform=trace,oso_render=trace";
    let more = [("RUST_LOG", OsStr::new(levels))];
    let mut flow = Flow::with_env("device-keys", Some("red"), &more);
    let (middle, (_, height)) = flow.screen(RED);
    // Just under the middle of the screen's lower edge: the band, the line and then the ring.
    let ring = |shot: &super::png::Png| {
        let x = middle[0] as usize;
        let from = (middle[1] + f64::from(height) / 2.0) as usize;
        (from..shot.height as usize).any(|y| {
            let at = (y * shot.width as usize + x) * 4;
            near(&shot.rgba[at..at + 4], ORANGE, 24)
        })
    };
    assert!(!ring(&flow.app.screenshot()));
    flow.app.wait_for("the header", |state| {
        state.to_string().contains("live · keys: oso")
    });

    flow.hands_over();
    flow.app.send_keys(WORD);
    assert_eq!(flow.gets(CODES.len()), plain(&CODES));
    flow.app.send_keys("A RET C-a M-c <up>");
    let held = ["key 4 0xe1", "key 40", "key 4 0xe0", "key 6 0xe3", "key 82"];
    assert_eq!(flow.gets(held.len()), held);

    // The dev socket says who has them and no more.
    let refused = flow.app.try_call("screenshot", None);
    assert!(refused.is_err(), "a screenshot is refused");
    flow.app.call("take-timings", None);
    flow.app.send_keys(WORD);
    let timings = flow.app.call("take-timings", None);
    assert_eq!(timings["keys_waiting"], 0, "a key waits to be timed");
    assert_eq!(timings["key_latency_us"], json!([]), "a key was timed");
    let state = flow.app.state();
    assert_eq!(state["keys"]["device"], true);
    assert!(state.get("echo").is_none(), "{}", state["echo"]);
    assert_eq!(flow.gets(CODES.len()), plain(&CODES));

    // Only what reads the keys interrupts: they go on to the device after it.
    flow.app.send_keys("M-x");
    flow.app.send_keys("C-g");
    flow.device_has(true);
    flow.app.call("focus", Some(json!({ "focused": false })));
    flow.app.call("focus", Some(json!({ "focused": true })));
    flow.app.send_keys("a");
    assert_eq!(flow.gets(1), ["key 4"]);
    // One of oso's own.
    flow.app.send_keys("C-q");
    flow.app.send_keys("C-g");
    assert_eq!(flow.gets(1), ["key 10 0xe0"]);

    // Back: `h` is home again.
    flow.app.send_keys("C-g");
    flow.device_has(false);
    flow.app.send_keys("h");
    assert_eq!(flow.gets(1), ["home"]);
    // A key first: what was withheld around the device is so until then.
    flow.app.wait_for("the header", |state| {
        state.to_string().contains("live · keys: oso")
    });
    assert!(!ring(&flow.app.screenshot()));

    // Another window selected takes them back too.
    flow.hands_over();
    flow.app.send_keys("C-x o");
    flow.device_has(false);
    assert!(flow.gets(0).is_empty());

    flow.app
        .run_command("view-echo-area-messages", None)
        .expect("the messages");
    let messages = flow.app.state()["text"].to_string();
    assert!(!messages.contains(PLAIN), "{messages}");
    let log = flow.app.stop_and_read_log();
    assert!(!log.is_empty(), "the log is on");
    assert!(!log.contains(PLAIN) && !log.contains(WORD));
    // Nor is there a line for each key: no text but its numbers comes as often as the keys did.
    let mut lines: Vec<String> = (log.lines())
        .filter(|line| line.contains("key") || line.contains("Key") || line.contains("Typed"))
        .map(|line| line.replace(|c: char| c.is_ascii_digit(), ""))
        .collect();
    lines.sort();
    for same in lines.chunk_by(|a, b| a == b) {
        assert!(
            same.len() < CODES.len(),
            "{} times: {}",
            same.len(),
            same[0]
        );
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_learns_nothing_of_a_device_that_has_the_keys() {
    let mut flow = Flow::new("device-keys-agent", Some("red"));
    flow.shows(RED);
    let mut agent = let_in(&mut flow.app);
    let device = flow.device_buffer();
    let before = agent.call("screen", None).expect("the screen");
    let before = before["text"].as_str().expect("its text").to_owned();
    assert!(before.contains("withheld: the person's only"), "{before}");
    flow.hands_over();
    flow.app.send_keys(WORD);
    flow.gets(CODES.len());
    let text = agent.call("text", Some(json!({ "buffer": device })));
    assert!(text.is_err(), "{text:?}");
    let screen = agent.call("screen", None).expect("the screen");
    let screen = screen["text"].as_str().expect("its text").to_owned();
    assert!(screen.contains("withheld: the person's only"), "{screen}");
    let state = agent.call("state", None).expect("the state").to_string();
    for says in ["keys: ", "Keys go", "iPhone", PLAIN] {
        assert!(!screen.contains(says) && !state.contains(says), "{says}");
    }
    // What would open under their typing waits, however long they have not typed.
    std::thread::sleep(Duration::from_secs(4));
    let file = flow.scratch.write("notes.txt", b"notes\n");
    let opened = agent.call("open", Some(json!({ "path": file })));
    let why = opened.expect_err("the person is busy");
    assert!(why.contains("the person is typing"), "{why}");
    flow.device_has(true);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_has_neither_the_keys_nor_who_had_them() {
    let mut flow = Flow::new("device-keys-restart", Some("red"));
    flow.shows(RED);
    flow.hands_over();
    flow.app.send_keys("a");
    assert_eq!(flow.gets(1), ["key 4"]);
    let helper = *flow.helpers().last().expect("one runs");
    let before = flow.app.instances_beside();
    let _ = flow.app.run_command("oso-restart", None);
    let mut new = App::started_by_a_restart_of(&flow.app, &before);
    assert!(flow.app.wait_for_exit().success(), "the oso going exits");
    new.wait_until_ready();
    gone(helper);
    assert_eq!(new.state()["keys"]["device"], false);
    new.send_keys("b");
    assert!(flow.gets(0).is_empty(), "no key");
}

/// The keys go back when the device takes none any more, and another helper gets none of them.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_device_that_takes_none_any_more_loses_the_keys() {
    let mut flow = Flow::new("device-keys-lost", Some("red"));
    flow.shows(RED);
    flow.hands_over();
    flow.does("no-touch");
    flow.device_has(false);
    flow.app.send_keys("i");
    flow.echoes("iPhone 17 takes no touch");
    flow.device_has(false);
    flow.does("red");
    flow.app.wait_for("the header", |state| {
        state.to_string().contains("live · keys: oso")
    });
    flow.hands_over();
    // Its helper ends, and another starts: `a` is no key for that one.
    flow.does("dies-once");
    flow.device_has(false);
    flow.app.send_keys("a");
    flow.says("iPhone 17 is live.");
    assert!(flow.gets(0).is_empty(), "no key");
}

/// A helper that never says it is done gets 64 keys, and no more; `C-g` and a new hand-over begin
/// anew.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_helper_that_is_never_done_gets_64_keys_until_the_keys_are_handed_over_again() {
    let mut flow = Flow::new("device-keys-slow", Some("red"));
    flow.shows(RED);
    flow.does("never-done");
    // The word is read once a frame's time.
    std::thread::sleep(Duration::from_millis(300));
    flow.hands_over();
    for _ in 0..7 {
        flow.app.send_keys("a b c d e f g h i j");
    }
    assert_eq!(flow.touched(64).len(), 64);
    assert!(flow.touched(0).is_empty(), "the newest are dropped");
    flow.app.send_keys("C-g");
    flow.device_has(false);
    flow.hands_over();
    flow.app.send_keys("z");
    let touched = flow.touched(2);
    assert_eq!(touched, ["forget", "key 29"]);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_paste_reaches_the_pasteboard_whole_and_then_command_v_is_pressed() {
    let mut flow = Flow::new("device-paste", Some("red"));
    flow.shows(RED);
    let v = "key 25 0xe3";
    let given = format!("simctl pbcopy {UDID} en_US.UTF-8\n");
    // Whoever has the keys, and it changes nothing of that.
    let japanese = "あいう 漢字 \"$HOME\"\nq";
    flow.kills("plain.txt", japanese);
    flow.app.send_keys("M-v");
    assert_eq!(flow.gets(1), [v]);
    flow.reads("pasted", japanese);
    flow.echoes("Sent to iPhone 17. If it asks, allow the paste there");
    flow.device_has(false);
    assert_eq!(flow.read("pastes"), given);

    // A secret one goes as any other, and oso says where it stays.
    flow.kills(".env", "KEY=qwzxvjq\n");
    flow.app.send_keys("M-v");
    assert_eq!(flow.gets(1), [v]);
    flow.reads("pasted", "KEY=qwzxvjq\n");
    flow.echoes(
        "Sent to iPhone 17. The secret stays on its pasteboard. If it asks, allow the paste there",
    );
    assert_eq!(flow.read("pastes"), given.repeat(2), "no argument holds it");

    // Keys typed behind a paste wait for it, and a second paste is refused.
    flow.write("paste-waits");
    flow.hands_over();
    flow.app.send_keys("M-v");
    flow.app.send_keys("a b");
    assert!(flow.gets(0).is_empty(), "they wait");
    flow.app.send_keys("M-v");
    fs::remove_file(flow.scratch.path().join("paste-waits")).expect("it waited");
    assert_eq!(flow.gets(3), [v, "key 4", "key 5"]);
    assert_eq!(flow.read("pastes"), given.repeat(3), "one at a time");

    // The window is left before the text is there: nothing is pressed.
    flow.write("paste-waits");
    flow.app.send_keys("M-v");
    flow.app.send_keys("a");
    flow.app.send_keys("C-x o");
    flow.device_has(false);
    assert!(flow.gets(0).is_empty());
    fs::remove_file(flow.scratch.path().join("paste-waits")).expect("it waited");
    flow.echoes("Not pasted, but the text is on iPhone 17's pasteboard");
    assert!(flow.gets(0).is_empty());
}

/// The helper gets Command-V and never says it is done with it, so oso cannot know.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_paste_whose_keys_are_taken_back_too_late_is_said_to_be_uncertain() {
    let mut flow = Flow::new("device-paste-late", Some("red"));
    flow.shows(RED);
    flow.does("never-done");
    // The word is read once a frame's time.
    std::thread::sleep(Duration::from_millis(300));
    flow.kills("plain.txt", "plain\n");
    flow.hands_over();
    flow.app.send_keys("M-v");
    assert_eq!(flow.gets(1), ["key 25 0xe3"]);
    flow.app.send_keys("C-g");
    flow.echoes("The text is on iPhone 17's pasteboard. It may not have been pasted");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_paste_that_fails_presses_nothing_and_says_nothing_of_the_text() {
    let levels = "warn,oso=trace,oso_core=trace,oso_platform=trace";
    let more = [("RUST_LOG", OsStr::new(levels))];
    let mut flow = Flow::with_env("device-paste-fails", Some("red"), &more);
    flow.shows(RED);
    flow.write("paste-fails");
    flow.kills("plain.txt", &format!("{PLAIN}\n"));
    flow.app.send_keys("M-v");
    flow.echoes("Not pasted into iPhone 17: simctl failed");
    flow.reads("pasted", &format!("{PLAIN}\n"));
    assert!(flow.gets(0).is_empty());
    flow.app
        .run_command("view-echo-area-messages", None)
        .expect("the messages");
    let messages = flow.app.state()["text"].to_string();
    assert!(!messages.contains(PLAIN), "{messages}");
    let log = flow.app.stop_and_read_log();
    assert!(!log.is_empty() && !log.contains(PLAIN));
}
