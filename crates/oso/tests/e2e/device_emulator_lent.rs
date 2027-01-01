//! An Android emulator lent to an agent in the running app (ADR 0380, step 7): the question's words, a look that
//! gives the picture alone, the acts there are and those that touch nothing, a press that got lost, a device no
//! window shows, and the loan's end with the device. The emulator and the helper are the stand-ins of
//! `device_emulator`.
//!
//! Must not depend on: the app's internals, or what `device_act` and `device_look` check of every device: who
//! comes first, how often, and each other end.

use std::fs;
use std::time::Duration;

use serde_json::{Value, json};

use super::agent::{Agent, let_in};
use super::agent_picture::picture;
use super::device::RED;
use super::device_emulator::Flow;
use super::device_look::{NOT_LENT, look};

/// Longer than it takes until an act or a look may follow two others.
const PACE: Duration = Duration::from_millis(1100);
const LOST: &str = "The device did not say whether it got that. It may have happened: look before you do anything again";
/// On the device's clipboard before the agent comes.
const COPIED: &str = "made-up-and-copied";

fn acts(agent: &mut Agent, act: Value) -> Result<Value, String> {
    std::thread::sleep(PACE);
    let answer = agent.call("device_act", Some(act));
    assert!(!format!("{answer:?}").contains(COPIED), "{answer:?}");
    answer
}

fn act(what: &str) -> Value {
    json!({ "act": what })
}

fn done(said: &str) -> Result<Value, String> {
    Ok(json!({ "done": said }))
}

/// Its picture, all red, and in words that there are no elements.
fn sees(agent: &mut Agent) {
    std::thread::sleep(PACE);
    let answer = look(agent, "both").unwrap();
    let png = picture(&answer);
    assert_eq!(png.count(RED), 300 * 650);
    assert_eq!(answer["device"], "Pixel 9");
    let none = "oso knows none on an Android device";
    assert_eq!(answer["no_elements"], none);
    for no in ["elements", "look"] {
        assert!(answer.get(no).is_none(), "{no}");
    }
    assert!(!answer.to_string().contains(COPIED));
}

impl Flow {
    /// How often a helper was started so.
    fn helpers(&self, how: &str) -> usize {
        let calls = self.read("calls");
        calls.lines().filter(|of| *of == how).count()
    }

    /// Lends the device with this answer to the question, whose words it gives.
    fn lends(&mut self, answer: &str, header: &str) -> String {
        self.app.send_keys("a");
        let state = self.app.wait_for("the question", |state| {
            (state["prompts"].as_array()).is_some_and(|all| all.len() == 1)
        });
        let asked = state["prompts"][0]["prompt"].as_str().unwrap_or_default();
        // It drops keys at first.
        std::thread::sleep(Duration::from_millis(600));
        self.app.send_keys(answer);
        // A narrow window's header leaves the first word out.
        let headers = ["", "device  "].map(|word| format!("-- {word}{header}  "));
        self.app.wait_for(header, |state| {
            let says = state["modeline"].as_str().unwrap_or_default();
            headers.iter().any(|header| says.contains(header))
        });
        asked.to_owned()
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.scratch.path().join(file)).unwrap_or_default()
    }

    fn echo_has(&mut self, wanted: &str) {
        self.app.wait_for(wanted, |state| {
            (state["echo"].as_str()).is_some_and(|echo| echo.contains(wanted))
        });
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_sees_a_lent_emulator_and_does_only_what_needs_no_element() {
    let mut flow = Flow::new("emulator-lent");
    flow.has("is-up");
    flow.app.send_keys("RET");
    flow.shows();
    flow.app.send_keys("C-x o");
    flow.says("Pixel 9 is live.");
    let copied = json!({ "text": COPIED });
    flow.app.call("clipboard", Some(copied));
    flow.app.send_keys("M-v");
    flow.echoes("Sent to Pixel 9");
    let mut agent = let_in(&mut flow.app);
    assert_eq!(look(&mut agent, "both").unwrap_err(), NOT_LENT);

    // Only to look.
    let asked = flow.lends("y", "lent");
    assert!(
        asked.starts_with("Lend Pixel 9 (Android 16) to "),
        "{asked}"
    );
    assert!(
        asked.contains("With A it also presses Home, Back and Recents and scrolls there as you")
            && !asked.contains("taps")
            && !asked.contains("password"),
        "{asked}"
    );
    sees(&mut agent);
    let alone = look(&mut agent, "elements").unwrap_err();
    assert_eq!(
        alone,
        "oso knows no elements on an Android device: ask for the picture"
    );
    let before = flow.read("device-touched");
    let refused = acts(&mut agent, act("back")).unwrap_err();
    assert!(refused.contains("not to act on"), "{refused}");
    flow.app.run_command("device-lend-end", None).unwrap();
    flow.echo_has("The loan of Pixel 9 ended");

    // To act too.
    flow.lends("A", "lent to act");
    for of_an_element in [
        json!({ "act": "tap", "look": "ab12", "element": 1 }),
        json!({ "act": "type", "look": "ab12", "element": 1, "text": "a" }),
        json!({ "act": "scroll", "direction": "up", "look": "ab12", "element": 1 }),
    ] {
        let refused = acts(&mut agent, of_an_element).unwrap_err();
        assert!(
            refused.starts_with("oso knows no elements on an Android device"),
            "{refused}"
        );
    }
    assert_eq!(flow.read("device-touched"), before, "nothing was touched");
    for (what, said) in [
        ("back", "pressed back"),
        ("recents", "pressed recents"),
        ("home", "pressed home"),
    ] {
        assert_eq!(acts(&mut agent, act(what)), done(said));
    }
    flow.touched("back\nrecents\nhome\n");
    // It comes to its end by itself: nothing else happens meanwhile.
    let down = json!({ "act": "scroll", "direction": "down" });
    assert_eq!(acts(&mut agent, down), done("scrolled down: screen"));
    flow.touched("home\ndown 50 75\nmoves ");
    flow.touched("moves 50 25\nup 50 25\n");
    sees(&mut agent);
    // Each look had a helper of its own, which only watches, beside the one of the window.
    assert_eq!((flow.helpers("show"), flow.helpers("watch")), (1, 2));
    sees_a_turn_that_the_window_does_not_show(&mut flow, &mut agent);
    // The way to the device was lost with the press.
    flow.scratch.write("device-handed", b"no");
    assert_eq!(acts(&mut agent, act("back")).unwrap_err(), LOST);
    assert_eq!(flow.read("device-searched"), "", "no names were asked for");

    is_seen_without_a_window_and_not_touched(&mut flow, &mut agent);
    flow.app
        .send_keys("C-x b * d e v i c e : SPC P i x e l SPC 9 * RET");
    flow.says("Pixel 9 is live.");
    flow.shuts_down("Shut down Pixel 9?");
    flow.echo_has("The loan of Pixel 9 ended: the device is off");
    assert_eq!(acts(&mut agent, act("home")).unwrap_err(), NOT_LENT);
    logs(&mut flow);
}

/// The device turned and drew nothing, so the window's picture is from before.
fn sees_a_turn_that_the_window_does_not_show(flow: &mut Flow, agent: &mut Agent) {
    // Its helper can read the file while it is being written.
    flow.scratch.write("device-does", b"");
    std::thread::sleep(PACE);
    flow.scratch.write("device-does", b"silent turned");
    std::thread::sleep(PACE);
    let png = picture(&look(agent, "picture").unwrap());
    assert_eq!((png.width, png.height), (650, 300));
    flow.shows();
    flow.scratch.write("device-does", b"red");
}

/// A helper starts for that look alone.
fn is_seen_without_a_window_and_not_touched(flow: &mut Flow, agent: &mut Agent) {
    let before = flow.read("device-touched");
    flow.app.send_keys("C-x 1 C-x b * s c r a t c h * RET");
    let hidden = acts(agent, act("home")).unwrap_err();
    assert_eq!(hidden, "Ask the person to show the device");
    sees(agent);
    assert_eq!(flow.read("device-touched"), before);
}

/// Each act is a row, with nothing of what the device showed or holds.
fn logs(flow: &mut Flow) {
    (flow.app).send_keys("C-x 1 C-x b * D e v i c e SPC l o g * RET");
    let state = (flow.app).wait_for("the log", |state| state["buffer"]["name"] == "*Device log*");
    let rows = state["text"]["rows"].as_array().into_iter().flatten();
    let log: Vec<&str> = rows.filter_map(Value::as_str).collect();
    let log = log.join("\n");
    for (what, times) in [
        ("looked at: picture, shown", 3),
        ("pressed recents", 1),
        ("pressed home", 1),
        ("scrolled down: screen", 1),
        ("not known: back", 1),
    ] {
        let row = format!("  Pixel 9  {what}");
        assert_eq!(log.matches(&row).count(), times, "{what}: {log}");
    }
    assert!(!log.contains(COPIED), "{log}");
}
