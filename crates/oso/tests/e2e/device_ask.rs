//! An agent of a session of oso's asks for a device in the running app (ADR 0382): one question, whose keys
//! show the device and lend it, ask about another, or refuse for that session from then on. An agent from
//! outside oso cannot ask. `simctl` is the stand-in of `device`, and the session that of `session_tools`.
//!
//! Must not depend on: the app's internals, or what the tests of the limits and of the names check.

use std::fs;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::agent::let_in;
use super::config::set_mode;
use super::device::SIMCTL;
use super::harness::App;
use super::images::bmp;
use super::session_tools::{Bridge, FAKE, answer, hosted_with};
use super::worktrees::Flow;

const PHONE: &str = "0A1B2C3D-0000-4000-8000-00000000000A";
const TABLET: &str = "0A1B2C3D-0000-4000-8000-00000000000C";

/// A session of oso's with its bridge, and simulators: a phone and a tablet that are on, and a phone that is
/// off.
fn asks(name: &str) -> (Flow, App, Bridge) {
    let flow = Flow::with_fake(name, "", FAKE);
    let at = flow.scratch.path().to_owned();
    let simctl = flow.scratch.write("simctl", SIMCTL.as_bytes());
    set_mode(&simctl, 0o755);
    flow.scratch.write("still", &bmp((300, 650), [255, 255, 0]));
    flow.scratch.write("list", list("Booted").as_bytes());
    fs::create_dir(at.join("xcode")).expect("a made-up Xcode");
    let (xcode, helper) = (at.join("xcode"), at.join("no-helper"));
    let env = [
        ("OSO_DEV_SIMCTL", simctl.as_os_str()),
        ("OSO_DEV_DEVICE_HELPER", helper.as_os_str()),
        ("DEVELOPER_DIR", xcode.as_os_str()),
    ];
    let (mut app, bridge) = hosted_with(&flow, &env);
    app.call("window-focus", None);
    (flow, app, bridge)
}

/// What `simctl` lists, with the tablet in `state`.
fn list(state: &str) -> String {
    let device =
        |udid: &str, name: &str, state: &str| json!({ "udid": udid, "name": name, "state": state });
    let all = [
        device(PHONE, "iPhone 17", "Booted"),
        device(TABLET, "iPad mini", state),
        device(
            "0A1B2C3D-0000-4000-8000-00000000000B",
            "iPhone 16",
            "Shutdown",
        ),
    ];
    json!({ "devices": { "com.apple.CoreSimulator.SimRuntime.iOS-26-5": all } }).to_string()
}

fn ask(bridge: &mut Bridge, device: Option<&str>) -> u64 {
    bridge.call(
        "device_ask",
        device.map_or(json!({}), |name| json!({ "device": name })),
    )
}

fn refused(bridge: &mut Bridge, device: Option<&str>) -> String {
    let id = ask(bridge, device);
    let (said, error) = bridge.result(id);
    assert!(error, "{said}");
    said.as_str()
        .map_or_else(|| said.to_string(), str::to_owned)
}

/// `C-g` in the list brings the question back at once, in front of a key already on its way: one that comes
/// within half a second is held. The key is none of the question's, so on a machine too slow to be that
/// quick it does nothing, and the list is opened and left again.
fn a_quick_key_is_held(app: &mut App, bridge: &Bridge) {
    let key = |app: &mut App, key: &str| app.try_call("send-keys", Some(json!({ "keys": key })));
    for _ in 0..5 {
        let left = Instant::now();
        key(app, "C-g").expect("the list closes");
        let held = key(app, "a");
        if left.elapsed() < Duration::from_millis(500) {
            let why = held.expect_err("a key half a second after the question came back");
            assert!(why.contains("it came by itself"), "{why}");
            return;
        }
        answer(app, bridge, "d");
        app.wait_for("the list", |state| {
            state["prompts"][0]["completion"]["rows"].is_array()
        });
    }
    app.send_keys("C-g");
}

/// How many windows the frame has.
fn windows(state: &Value) -> usize {
    state["windows"].as_array().map_or(0, Vec::len)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_yes_shows_the_device_and_lends_it() {
    let (_flow, mut app, mut bridge) = asks("device-ask");
    let before = windows(&app.state());
    let id = ask(&mut bridge, Some("iPhone 17"));
    let asked = answer(&mut app, &bridge, "y");
    assert!(
        asked.starts_with(
            "Agent: repo asks for iPhone 17 (iOS 26.5), which is on. Show it and lend it?"
        ),
        "{asked}"
    );
    let (said, error) = bridge.result(id);
    assert!(!error, "{said}");
    assert_eq!(said["udid"], PHONE);
    assert_eq!(
        (&said["lent"], &said["shown"]),
        (&json!("look"), &json!(true))
    );
    let state = app.wait_for("the loan", |state| {
        (state["echo"].as_str())
            .is_some_and(|echo| echo.contains("iPhone 17 is lent to session repo"))
    });
    assert_eq!(
        state["buffer"]["name"], "*claude: repo*",
        "the cursor stays"
    );
    assert_eq!(
        windows(&state),
        before + 1,
        "the device has a window of its own"
    );
    let has = refused(&mut bridge, Some("iPad mini"));
    assert!(has.contains("You have iPhone 17 already"), "{has}");
    // An agent from outside oso cannot ask.
    let mut outside = let_in(&mut app);
    let why = outside.call("device_ask", None).unwrap_err();
    assert!(why.contains("only for a session oso started"), "{why}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn another_device_is_asked_about_anew_and_lent_to_act() {
    let (_flow, mut app, mut bridge) = asks("device-ask-another");
    let id = ask(&mut bridge, Some("iPhone 17"));
    answer(&mut app, &bridge, "d");
    let state = app.wait_for("the list", |state| {
        state["prompts"][0]["completion"]["rows"].is_array()
    });
    // By name, as `simctl` lists them to oso. The one that is off is not there.
    let rows = &state["prompts"][0]["completion"]["rows"];
    assert_eq!(rows, &json!(["iPad mini", "iPhone 17"]));
    // `C-g` there comes back to the same question, which takes no key typed on.
    a_quick_key_is_held(&mut app, &bridge);
    let asked = answer(&mut app, &bridge, "d");
    assert!(asked.contains("asks for iPhone 17"), "{asked}");
    app.wait_for("the list again", |state| {
        state["prompts"][0]["completion"]["rows"].is_array()
    });
    app.send_keys("i P a d RET");
    let asked = answer(&mut app, &bridge, "A");
    assert!(asked.contains("asks for iPad mini (iOS 26.5)"), "{asked}");
    let (said, error) = bridge.result(id);
    assert!(!error, "{said}");
    assert_eq!(
        (&said["udid"], &said["lent"]),
        (&json!(TABLET), &json!("act"))
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_no_holds_and_what_cannot_be_asked_for_asks_nothing() {
    let (flow, mut app, mut bridge) = asks("device-ask-refused");
    let none = refused(&mut bridge, None);
    assert!(none.contains("Name a device"), "{none}");
    let unknown = refused(&mut bridge, Some("iPhone 99"));
    assert!(
        unknown.contains("No free simulator has that name"),
        "{unknown}"
    );
    let off = refused(&mut bridge, Some("iPhone 16"));
    assert!(off.contains("That simulator is off"), "{off}");
    assert_eq!(app.state()["prompts"], json!([]));

    let before = windows(&app.state());
    // `C-g` puts it off; one that went off meanwhile is not lent after a yes.
    let id = ask(&mut bridge, Some("iPad mini"));
    answer(&mut app, &bridge, "C-g");
    flow.scratch.write("list", list("Shutdown").as_bytes());
    answer(&mut app, &bridge, "y");
    let (said, error) = bridge.result(id);
    assert!(error && said.to_string().contains("went off"), "{said}");
    assert_eq!(windows(&app.state()), before, "and not shown");

    let id = ask(&mut bridge, Some("iPhone 17"));
    answer(&mut app, &bridge, "n");
    let (said, error) = bridge.result(id);
    assert!(
        error && said.to_string().contains("The person refused you a device"),
        "{said}"
    );
    for device in [Some("iPhone 17"), Some("iPad mini"), None] {
        let again = refused(&mut bridge, device);
        assert!(again.contains("The person refused you a device"), "{again}");
    }
    assert_eq!(app.state()["prompts"], json!([]), "and nothing is asked");
}

/// The label of a waiting question names a device, which no agent is told.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn no_agent_reads_which_device_is_asked_about() {
    let (_flow, mut app, mut bridge) = asks("device-ask-withheld");
    let mut outside = let_in(&mut app);
    let id = ask(&mut bridge, Some("iPad mini"));
    app.wait_for("the question to wait", |state| {
        state["agent_question"]["waits"] == 1
    });
    for what in ["state", "screen"] {
        let said = outside.call(what, None).expect(what).to_string();
        assert!(!said.contains("iPad"), "{what}: {said}");
    }
    answer(&mut app, &bridge, "n");
    assert!(bridge.result(id).1);
}
