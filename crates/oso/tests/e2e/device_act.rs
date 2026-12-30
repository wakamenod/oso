//! An agent acts on the device lent to it for that in the running app (ADR 0357, step 8): what reaches
//! the device for a tap, a scroll and Home, which elements count, the person who comes first, and each
//! end. `simctl` and the helper are the stand-ins of `device`.
//!
//! Must not depend on: the app's internals, or what the tests of an act and of its request check.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::agent::{Agent, let_in};
use super::device::{Flow, RED};
use super::device_look::{NOT_LENT, look};

const OLD: &str = "That look does not count any more: look again";
/// Longer than it takes until an act or a look may follow two others.
const PACE: Duration = Duration::from_millis(1100);
/// How long an act waits for the person.
const WAITS: Duration = Duration::from_secs(10);

/// A live device with these named things, lent to act on.
fn lent(name: &str, names: &str) -> (Flow, Agent) {
    let mut flow = Flow::new(name, Some("red"));
    flow.names(names);
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    let agent = let_in(&mut flow.app);
    flow.lends_to_act();
    (flow, agent)
}

/// The word of a new look, for its elements.
fn looks(agent: &mut Agent) -> String {
    let answer = look(agent, "elements").unwrap();
    answer["look"].as_str().expect("a word").to_owned()
}

fn tap(word: &str, element: u16) -> Value {
    json!({ "act": "tap", "look": word, "element": element })
}

fn acts(agent: &mut Agent, act: Value) -> Result<Value, String> {
    std::thread::sleep(PACE);
    agent.call("device_act", Some(act))
}

fn done(said: &str) -> Result<Value, String> {
    Ok(json!({ "done": said }))
}

impl Flow {
    /// What the device got up to a finger's end.
    fn a_drag(&mut self) -> Vec<String> {
        let mut got = self.touched(1);
        while !got.last().is_some_and(|last| last.starts_with("up ")) {
            got.extend(self.touched(1));
        }
        got
    }

    /// What the helper says of the look before an act.
    fn name_is(&self, word: &str) {
        self.scratch.write("device-name-still", word.as_bytes());
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_taps_scrolls_and_presses_home_and_the_log_says_what_by_its_kind() {
    let (mut flow, mut agent) = lent("device-act", "button Sign in\nfield Name");
    let word = looks(&mut agent);
    assert_eq!(acts(&mut agent, tap(&word, 1)), done("tapped: button"));
    assert_eq!(flow.touched(2), ["down 50 12", "up 50 12"]);
    flow.helper_got("look name 0");
    // The same look counts on.
    assert_eq!(acts(&mut agent, tap(&word, 2)), done("tapped: field"));
    assert_eq!(flow.touched(2), ["down 50 22", "up 50 22"]);

    let down = json!({ "act": "scroll", "direction": "down" });
    assert_eq!(acts(&mut agent, down), done("scrolled down: screen"));
    let drag = flow.a_drag();
    assert_eq!(drag.first().unwrap(), "down 50 75", "{drag:?}");
    assert_eq!(drag.last().unwrap(), "up 50 25", "{drag:?}");
    let home = json!({ "act": "home" });
    assert_eq!(acts(&mut agent, home), done("pressed home"));
    assert_eq!(flow.touched(1), ["home"]);

    flow.app.run_command("device-lend-end", None).unwrap();
    flow.header_says(false);
    assert_eq!(acts(&mut agent, tap(&word, 1)).unwrap_err(), NOT_LENT);
    let log = flow.log();
    for what in [
        "lent to act",
        "tapped: button",
        "tapped: field",
        "scrolled down: screen",
        "pressed home",
    ] {
        let row = format!("  iPhone 17  {what}");
        assert_eq!(log.matches(&row).count(), 1, "{what}: {log}");
    }
    assert!(!log.contains("Sign in") && !log.contains("Name"), "{log}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_loan_to_look_and_another_agent_touch_nothing() {
    let mut flow = Flow::new("device-act-look", Some("red"));
    flow.names("button Sign in");
    flow.shows(RED);
    flow.says("iPhone 17 is live.");
    let mut agent = let_in(&mut flow.app);
    flow.lends();
    let answer = look(&mut agent, "elements").unwrap();
    assert!(answer.get("look").is_none(), "{answer}");
    for act in [json!({ "act": "home" }), tap("ab12", 1)] {
        let refused = acts(&mut agent, act).unwrap_err();
        assert!(refused.contains("not to act on"), "{refused}");
    }
    let mut other = let_in(&mut flow.app);
    let home = json!({ "act": "home" });
    assert_eq!(acts(&mut other, home).unwrap_err(), NOT_LENT);
    assert!(flow.touched(0).is_empty());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn only_an_element_of_the_last_look_that_is_still_there_is_tapped() {
    let (mut flow, mut agent) = lent("device-act-old", "button Sign in");
    let first = looks(&mut agent);
    let second = looks(&mut agent);
    assert_ne!(first, second);
    assert_eq!(acts(&mut agent, tap(&first, 1)).unwrap_err(), OLD);
    let none = acts(&mut agent, tap(&second, 2)).unwrap_err();
    assert!(none.contains("no such element"), "{none}");
    flow.name_is("gone");
    let moved = acts(&mut agent, tap(&second, 1)).unwrap_err();
    assert_eq!(moved, "It is not there any more: look again");
    flow.name_is("silent");
    let silent = acts(&mut agent, tap(&second, 1)).unwrap_err();
    assert!(silent.contains("nothing was touched"), "{silent}");
    // A look at the picture alone ends the one before too.
    flow.name_is("there");
    look(&mut agent, "picture").unwrap();
    assert_eq!(acts(&mut agent, tap(&second, 1)).unwrap_err(), OLD);
    assert!(flow.touched(0).is_empty());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_act_waits_while_the_person_uses_the_device_and_is_then_refused() {
    let (mut flow, mut agent) = lent("device-act-waits", "button Sign in");
    let word = looks(&mut agent);
    flow.app.send_keys("i");
    (flow.app).wait_for("the keys", |state| state["keys"]["device"] == true);
    agent.send("device_act", Some(tap(&word, 1)));
    assert!(flow.touched(0).is_empty(), "it waits");
    flow.app.send_keys("C-g");
    let answer = agent.reply().expect("an answer");
    assert_eq!(answer, done("tapped: button"));
    assert_eq!(flow.touched(2), ["down 50 12", "up 50 12"]);

    flow.app.send_keys("i");
    (flow.app).wait_for("the keys", |state| state["keys"]["device"] == true);
    let started = Instant::now();
    let refused = acts(&mut agent, tap(&word, 1)).unwrap_err();
    assert_eq!(refused, "The person is using the device");
    assert!(started.elapsed() >= WAITS);
    assert!(flow.touched(0).is_empty());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_act_needs_a_window_and_a_loan_until_it_is_done() {
    let (mut flow, mut agent) = lent("device-act-ends", "button Sign in");
    let word = looks(&mut agent);
    // The loan ends while the helper looks.
    flow.name_is("waits");
    agent.send("device_act", Some(tap(&word, 1)));
    flow.helper_got("look name 0");
    flow.app.send_keys("a");
    flow.echo_says("The loan of iPhone 17 ended: you ended it");
    let ended = agent.reply().expect("an answer").unwrap_err();
    assert!(ended.starts_with("The loan ended"), "{ended}");
    flow.helper_got("leave names");
    assert!(flow.touched(0).is_empty());

    flow.name_is("there");
    flow.lends_to_act();
    std::thread::sleep(PACE);
    let word = looks(&mut agent);
    flow.app.send_keys("C-x 1 C-x b * s c r a t c h * RET");
    let hidden = "Ask the person to show the device";
    assert_eq!(acts(&mut agent, tap(&word, 1)).unwrap_err(), hidden);
    let home = json!({ "act": "home" });
    assert_eq!(acts(&mut agent, home).unwrap_err(), hidden);
    // What was seen with no window showing the device is not acted on.
    let answer = look(&mut agent, "elements").unwrap();
    assert!(answer.get("look").is_none(), "{answer}");
    assert!(flow.touched(0).is_empty());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_act_is_done_only_once_the_helper_says_that_it_went_on_to_the_device() {
    let unknown = "The device did not say whether it got that. It may have happened: look before you do anything again";
    let (mut flow, mut agent) = lent("device-act-handed", "button Sign in");
    let word = looks(&mut agent);
    let home = || json!({ "act": "home" });
    flow.scratch.write("device-handed", b"late");
    assert_eq!(acts(&mut agent, tap(&word, 1)), done("tapped: button"));
    flow.touched(2);
    flow.scratch.write("device-handed", b"no");
    assert_eq!(acts(&mut agent, home()).unwrap_err(), unknown);
    flow.touched(1);

    flow.scratch.write("device-handed", b"waits");
    std::thread::sleep(PACE);
    let started = Instant::now();
    agent.send("device_act", Some(tap(&word, 1)));
    assert_eq!(flow.touched(2), ["down 50 12", "up 50 12"]);
    assert_eq!(agent.reply().expect("an answer").unwrap_err(), unknown);
    assert!(started.elapsed() >= Duration::from_secs(1));
    let down = json!({ "act": "scroll", "direction": "down" });
    assert_eq!(acts(&mut agent, down).unwrap_err(), unknown);
    assert_eq!(flow.a_drag().last().unwrap(), "up 50 25");

    // The helper dies between its look and the touch.
    flow.scratch.write("device-handed", b"dies");
    assert_eq!(acts(&mut agent, tap(&word, 1)).unwrap_err(), unknown);
    assert!(flow.touched(0).is_empty());
    let log = flow.log();
    for (row, times) in [
        ("tapped: button", 1),
        ("not known: home: ", 1),
        ("not known: tap: button: ", 2),
        ("not known: scroll down: screen: ", 1),
        ("refused: ", 0),
    ] {
        let row = format!("  iPhone 17  {row}");
        assert_eq!(log.matches(&row).count(), times, "{row}: {log}");
    }
}

/// The keys of `Ab 1`, as the device gets them, and Return.
const TEXT: &str = "Ab 1";
const KEYS: [&str; 5] = ["key 4 0xe1", "key 5", "key 44", "key 30", "key 40"];

fn types(word: &str, element: u16, text: &str) -> Value {
    json!({ "act": "type", "look": word, "element": element, "text": text, "enter": true })
}

impl Flow {
    /// How the helper does with a text.
    fn typing_is(&self, word: &str) {
        self.scratch.write("device-typing", word.as_bytes());
    }

    /// The tap on element `n`, counted from 0, and the text after it.
    fn got_text(&mut self, n: u16) {
        let mut wanted = vec![format!("down 50 {}", 12 + n * 10)];
        wanted.push(format!("up 50 {}", 12 + n * 10));
        wanted.extend(KEYS.map(str::to_owned));
        assert_eq!(self.touched(7), wanted);
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_types_into_a_field_and_what_it_typed_is_told_nowhere() {
    let (mut flow, mut agent) = lent("device-act-type", "field Name\npassword\nbutton Sign in");
    let word = looks(&mut agent);
    assert_eq!(
        acts(&mut agent, types(&word, 1, TEXT)),
        done("typed: field")
    );
    flow.got_text(0);
    let password = acts(&mut agent, types(&word, 2, TEXT));
    assert_eq!(password, done("typed: password field"));
    flow.got_text(1);

    let mut told = Vec::new();
    for (how, says) in [
        ("no-focus", "The field did not take the keys"),
        (
            "no-english",
            "The device has no English keyboard that oso can switch to",
        ),
        ("partly", "Not all was typed: look again"),
    ] {
        flow.typing_is(how);
        let refused = acts(&mut agent, types(&word, 1, TEXT)).unwrap_err();
        assert_eq!(refused, says);
        flow.touched(if how == "partly" { 7 } else { 2 });
        told.push(refused);
    }
    // What is no field, and a sign no US keyboard has, are refused before a touch.
    told.push(acts(&mut agent, types(&word, 3, TEXT)).unwrap_err());
    told.push(acts(&mut agent, types(&word, 1, "Ab 1é")).unwrap_err());
    assert!(flow.touched(0).is_empty());
    told.push(flow.app.state().to_string());
    told.push(flow.log());
    let log = told.last().unwrap();
    assert!(log.contains("typed: field") && log.contains("typed: password field"));
    for told in told {
        assert!(!told.contains(TEXT), "{told}");
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_person_and_the_loans_end_stop_a_text() {
    let (mut flow, mut agent) = lent("device-act-type-ends", "field Name");
    let word = looks(&mut agent);
    flow.typing_is("waits");
    std::thread::sleep(PACE);
    agent.send("device_act", Some(types(&word, 1, TEXT)));
    flow.got_text(0);
    // Another look would end the one it types for.
    let busy = look(&mut agent, "elements");
    assert!(busy.is_err(), "{busy:?}");
    flow.app.send_keys("i");
    let ended = agent.reply().expect("an answer").unwrap_err();
    assert_eq!(ended, "The person is using the device: not all was typed");
    flow.helper_got("stop typing person");
    flow.app.send_keys("C-g");

    std::thread::sleep(PACE);
    agent.send("device_act", Some(types(&word, 1, TEXT)));
    flow.got_text(0);
    flow.app.send_keys("a");
    let ended = agent.reply().expect("an answer").unwrap_err();
    assert!(ended.starts_with("The loan ended"), "{ended}");
    flow.helper_got("stop typing");
}
