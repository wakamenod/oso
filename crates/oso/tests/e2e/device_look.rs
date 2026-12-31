//! An agent looks at the device lent to it in the running app (ADR 0357, step 7): the picture and the
//! elements, shown or not, while the person types there too, and nothing before a loan, for another
//! agent or after its end. `simctl` and the helper are the stand-ins of `device`.
//!
//! Must not depend on: the app's internals, or what the tests of a look and its answer check.

use std::fs;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::agent::{Agent, let_in};
use super::agent_picture::picture;
use super::device::{Flow, RED, gone};

pub(super) const NOT_LENT: &str = "No device is lent to you. The person lends one with M-x device-lend, or ask for one with device_ask";
/// Longer than it takes until a look may follow two others.
const PACE: Duration = Duration::from_millis(1100);

impl Flow {
    /// The device has these named things, or does what the word says.
    pub(super) fn names(&self, names: &str) {
        // Whole at once: the helper may read it at any time.
        let new = self.scratch.write("names-next", names.as_bytes());
        fs::rename(new, self.scratch.path().join("device-names")).expect("the names");
    }

    /// Waits until the helper was asked `line`.
    pub(super) fn helper_got(&self, line: &str) {
        let path = self.scratch.path().join("device-searched");
        let started = Instant::now();
        while !(fs::read_to_string(&path).unwrap_or_default().lines()).any(|got| got == line) {
            assert!(started.elapsed() < Duration::from_secs(30), "no {line:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The rows of `*Device log*`, in the one window there is then.
    pub(super) fn log(&mut self) -> String {
        (self.app).send_keys("C-x 1 C-x b * D e v i c e SPC l o g * RET");
        let state =
            (self.app).wait_for("the log", |state| state["buffer"]["name"] == "*Device log*");
        let rows = state["text"]["rows"].as_array().into_iter().flatten();
        rows.filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub(super) fn look(agent: &mut Agent, what: &str) -> Result<Value, String> {
    agent.call("device_look", Some(json!({ "what": what })))
}

/// The answer's picture is all red: neither oso's frame nor a letter is in it.
fn is_red(answer: &Value) {
    let png = picture(answer);
    assert_eq!((png.width, png.height), (300, 650));
    assert_eq!(png.count(RED), 300 * 650);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_sees_the_device_lent_to_it_and_no_other_agent_does() {
    let mut flow = Flow::new("device-look", Some("red"));
    flow.names("button Sign in\nfield Name\npassword");
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    let mut agent = let_in(&mut flow.app);
    assert_eq!(look(&mut agent, "both").unwrap_err(), NOT_LENT);
    flow.lends();
    let mut other = let_in(&mut flow.app);

    let answer = look(&mut agent, "both").unwrap();
    is_red(&answer);
    let elements = answer["elements"].as_str().unwrap();
    let rows: Vec<&str> = elements.lines().collect();
    assert!(rows[0].starts_with("<<<device screen "), "{elements}");
    assert!(rows[1].ends_with(": Sign in"), "{elements}");
    assert!(rows[1].starts_with("1 button 29,64 "), "{elements}");
    assert!(rows[2].starts_with("2 field ") && rows[2].ends_with(": Name"));
    assert!(rows[3].starts_with("3 password field "), "{elements}");
    assert!(!rows[3].contains(':'), "{elements}");
    assert_eq!((rows.len(), &answer["device"]), (5, &json!("iPhone 17")));
    assert!(answer.get("look").is_none(), "nothing to act by: {answer}");
    assert_eq!(look(&mut other, "both").unwrap_err(), NOT_LENT);

    let alone = look(&mut agent, "elements").unwrap();
    assert!(alone.get("image").is_none(), "{alone}");
    let often = look(&mut agent, "picture").unwrap_err();
    assert!(often.starts_with("wait: "), "{often}");
    std::thread::sleep(PACE);
    let alone = look(&mut agent, "picture").unwrap();
    is_red(&alone);
    assert!(alone.get("elements").is_none(), "{alone}");

    flow.app.run_command("device-lend-end", None).unwrap();
    flow.header_says(false);
    assert_eq!(look(&mut agent, "both").unwrap_err(), NOT_LENT);
    let log = flow.log();
    for what in ["picture and elements", "elements", "picture"] {
        let row = format!("  iPhone 17  looked at: {what}, shown");
        assert_eq!(log.matches(&row).count(), 1, "{log}");
    }
    assert!(!log.contains("Sign in"), "{log}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_device_no_window_shows_is_seen_by_a_helper_for_that_look_alone() {
    let mut flow = Flow::new("device-look-hidden", Some("red"));
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    let mut agent = let_in(&mut flow.app);
    flow.lends();
    flow.app.send_keys("C-x 1 C-x b * s c r a t c h * RET");
    let [first] = flow.helpers()[..] else {
        panic!("one helper");
    };
    gone(first);
    is_red(&look(&mut agent, "both").unwrap());
    let [_, second] = flow.helpers()[..] else {
        panic!("one more helper");
    };
    gone(second);
    // One that is off by then is not seen, and its loan ends.
    flow.does("off");
    std::thread::sleep(PACE);
    assert_eq!(look(&mut agent, "both").unwrap_err(), "The device is off");
    flow.echo_says("The loan of iPhone 17 ended: the device is off");
    assert_eq!(look(&mut agent, "both").unwrap_err(), NOT_LENT);
    let log = flow.log();
    // The window cuts the row.
    let row = "looked at: picture and elements, not ";
    assert_eq!(log.matches(row).count(), 2, "{log}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_looks_while_the_device_has_the_keys_and_the_letters_show() {
    let mut flow = Flow::new("device-look-keys", Some("red"));
    flow.names("field Name");
    let new = flow.scratch.write("device-elements", b"20");
    assert!(new.exists());
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    let mut agent = let_in(&mut flow.app);
    flow.lends();
    flow.app.send_keys("i");
    flow.app
        .wait_for("the keys", |state| state["keys"]["device"] == true);
    let answer = look(&mut agent, "both").unwrap();
    is_red(&answer);
    let said = answer.to_string();
    for word in ["keys", "typed", "hint"] {
        assert!(!said.contains(word), "{word}");
    }
    flow.app.send_keys("C-g f");
    flow.echo_says("Hint: type its letters");
    // The letters are oso's, over the picture.
    is_red(&look(&mut agent, "both").unwrap());
    // The person's search comes first.
    flow.names("stopped");
    std::thread::sleep(PACE);
    let alone = look(&mut agent, "both").unwrap();
    is_red(&alone);
    let why = alone["no_elements"].as_str().unwrap();
    assert!(why.contains("came first"), "{why}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_loan_that_ends_under_a_look_gives_nothing() {
    let mut flow = Flow::new("device-look-ends", Some("red"));
    flow.names("waits");
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    let mut agent = let_in(&mut flow.app);
    flow.lends();
    agent.send("device_look", None);
    flow.helper_got("names");
    flow.app.send_keys("a");
    flow.echo_says("The loan of iPhone 17 ended: you ended it");
    let refused = agent.reply().expect("an answer").unwrap_err();
    assert!(refused.starts_with("The loan ended"), "{refused}");
    flow.helper_got("leave names");
    assert_eq!(look(&mut agent, "both").unwrap_err(), NOT_LENT);
}
