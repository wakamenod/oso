//! An agent whose session is not in front asks for a device in the running app (ADR 0382, step 5): it shows
//! beside the session in its own place, a space or the windows of no space, and the front stays as it was.
//! There the agent looks, and acts once the person went there and the device is ready, which it hears in
//! words of its own. `C-g` ends the wait for a boot in front alone, and a loan that ends elsewhere names
//! the place. `simctl` and the session are those of `device_ask`.
//!
//! Must not depend on: the app's internals, or what the tests of a visit to another place check.

use std::fs;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::config::set_mode;
use super::device_ask::{OFF, ask, borrowed, calls, echo_has, list, simulators};
use super::harness::{App, bin};
use super::no_space::spaces_go;
use super::previews_compose::started_once;
use super::session_tools::{Bridge, FAKE, answer, hosted_with, run_in};
use super::space_tools::{buffer_name, tree_windows};
use super::spaces::{PrivateRoot, answer as reply_with, answer_listed, show_readme};
use super::worktrees::{Flow, terminal};

const DEVICE: &str = "*device: iPhone 16*";

/// The names of the buffers that the windows in front show, and the selected one's: none for one of oso's own.
fn shown(state: &Value) -> (Vec<String>, String) {
    let windows = tree_windows(state);
    let name = |id: u64| buffer_name(state, id);
    let selected = (windows.iter()).find(|(_, _, selected)| *selected);
    (
        windows.iter().map(|(id, ..)| name(*id)).collect(),
        selected.map(|(id, ..)| name(*id)).unwrap_or_default(),
    )
}

/// A flow whose instance has a helper that gives a live picture.
fn with_helper(name: &str, root: &PrivateRoot) -> Flow {
    let config = format!("\n[spaces]\nroot = \"{}\"\n", root.0.display());
    let flow = Flow::with_fake(name, &config, FAKE);
    let helper = flow.scratch.path().join("helper");
    fs::copy(bin(env!("CARGO_BIN_EXE_fake-device-helper")), &helper).expect("the fake");
    set_mode(&helper, 0o755);
    started_once(&helper);
    flow.scratch.write("device-does", b"red");
    flow
}

/// The session `repo` in its repository's space, with its bridge, and another space in front.
fn away(name: &str) -> (PrivateRoot, Flow, App, Bridge) {
    let root = PrivateRoot::new(name);
    let flow = with_helper(name, &root);
    let (mut app, bridge) = hosted_with(&flow, &borrowed(&simulators(&flow)));
    app.call("window-focus", None);
    show_readme(&mut app);
    app.send_keys("C-c a O");
    reply_with(&mut app, "Describe the space:", "Second");
    app.wait_for("the second space in front", |state| {
        state["sessions"]["space"] == "second"
            && shown(state).0.contains(&"*claude: second*".to_owned())
    });
    (root, flow, app, bridge)
}

fn goes_to(app: &mut App, space: &str) -> Value {
    app.send_keys("C-c a j");
    answer_listed(app, "Space:", space);
    app.wait_for("the space in front", |state| {
        state["sessions"]["space"] == space
    })
}

/// Waits until the session `repo` is selected with one window beside it, and sees that this shows `device`.
/// The state names no buffer of oso's own but the selected window's.
fn beside_its_session(app: &mut App, device: &str) {
    app.wait_for("the session, selected, and a window beside it", |state| {
        state["buffer"]["name"] == "*claude: repo*" && tree_windows(state).len() == 2
    });
    app.send_keys("C-x o");
    app.wait_for("the device there", |state| {
        state["buffer"]["name"] == device
    });
    app.send_keys("C-x o");
}

fn boots(app: &mut App, flow: &Flow, times: usize) {
    app.wait_for("the boot", |_| {
        calls(flow, &format!("bootstatus {OFF}")) == times
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_device_shows_beside_its_session_in_another_space_and_the_front_stays() {
    let (_root, flow, mut app, mut bridge) = away("device-ask-away");
    flow.scratch.write("boot-waits", b"");
    let before = shown(&app.state());
    let id = ask(&mut bridge, Some("iPhone 16"));
    answer(&mut app, &bridge, "A");
    echo_has(
        &mut app,
        "iPhone 16 is lent to session repo, to act on, in space repo",
    );
    boots(&mut app, &flow, 1);
    // A `C-g` of the person's here has nothing to do with that boot.
    app.run_command("keyboard-quit", None).unwrap();
    assert_eq!(shown(&app.state()), before);
    fs::remove_file(flow.scratch.path().join("boot-waits")).expect("it waits");
    let (said, error) = bridge.result(id);
    assert!(!error, "{said}");
    assert_eq!(
        (&said["shown"], &said["turned_on"]),
        (&json!(false), &json!(true))
    );
    assert!(said["note"].to_string().contains("once they go there"));
    assert_eq!(shown(&app.state()), before, "the front is as it was");

    let (looked, error) = bridge.tool("device_look", json!({ "what": "elements" }));
    assert!(!error, "{looked}");
    // The stand-in has nothing on its screen, which is said in words.
    let nothing = "the device named nothing; if it only just turned on, look again in a moment";
    assert_eq!(looked["no_elements"], nothing, "{looked}");
    // Its next helper, which starts as the person goes there, says late whether it takes touches.
    does(&flow, "touch-late");
    let (acted, error) = bridge.tool("device_act", json!({ "act": "home" }));
    assert!(
        error
            && acted
                .to_string()
                .contains("Ask the person to show the device"),
        "{acted}"
    );

    goes_to(&mut app, "repo");
    beside_its_session(&mut app, DEVICE);
    acts_once_it_is_ready(&mut app, &flow, &mut bridge);
    flow.exit_with(0);
}

fn does(flow: &Flow, word: &str) {
    // Whole at once: the helper may read it at any time.
    let new = flow.scratch.write("does-next", word.as_bytes());
    fs::rename(new, flow.scratch.path().join("device-does")).expect("the word");
}

/// An act on the device that a window just began to show hears that it is not ready, and nothing else, until
/// the device has said that it takes touches. Then it goes.
fn acts_once_it_is_ready(app: &mut App, flow: &Flow, bridge: &mut Bridge) {
    const NOT_READY: &str = "The device is not ready yet; try again in a moment";
    let mut act = || bridge.tool("device_act", json!({ "act": "home" }));
    assert_eq!(act(), (json!(NOT_READY), true), "as it begins to show");
    app.send_keys("C-x o");
    app.wait_for("its live picture", |state| {
        state["text"].to_string().contains("iPhone 16 is live.")
    });
    app.send_keys("C-x o");
    assert_eq!(
        act(),
        (json!(NOT_READY), true),
        "live, and no word on touches"
    );
    does(flow, "red");
    let started = Instant::now();
    loop {
        let (acted, error) = act();
        if !error {
            break;
        }
        assert_eq!(acted, NOT_READY);
        assert!(started.elapsed() < Duration::from_secs(30), "{acted}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_g_ends_the_wait_in_front_alone_and_a_loan_that_ends_elsewhere_says_where() {
    let (_root, flow, mut app, mut bridge) = away("device-ask-two-boots");
    flow.scratch.write("list", list("Shutdown").as_bytes());
    flow.scratch.write("boot-fails", b"");
    let id = ask(&mut bridge, Some("iPhone 16"));
    answer(&mut app, &bridge, "y");
    let (said, error) = bridge.result(id);
    assert!(
        error && said.to_string().contains("It did not turn on"),
        "{said}"
    );
    echo_has(
        &mut app,
        "The loan of iPhone 16 in space repo ended: it did not turn on",
    );
    fs::remove_file(flow.scratch.path().join("boot-fails")).expect("it was there");

    // One boots there, and another that the person opened boots in front.
    flow.scratch.write("boot-waits", b"");
    let id = ask(&mut bridge, Some("iPhone 16"));
    answer(&mut app, &bridge, "y");
    boots(&mut app, &flow, 1);
    app.run_command("device-open", None).unwrap();
    app.wait_for("the devices", |state| {
        let completion = &state["prompts"][0]["completion"];
        completion["pending"] == false
            && (completion["rows"].as_array())
                .is_some_and(|rows| rows.contains(&json!("iPad mini")))
    });
    app.send_keys("i P a d RET");
    app.send_keys("C-x o");
    app.wait_for("the one in front to boot", |state| {
        state["text"]
            .to_string()
            .contains("iPad mini is turning on")
    });
    app.run_command("keyboard-quit", None).unwrap();
    app.wait_for("its wait to end", |state| {
        state["text"]
            .to_string()
            .contains("iPad mini is still turning on")
    });
    fs::remove_file(flow.scratch.path().join("boot-waits")).expect("it waits");
    let (said, error) = bridge.result(id);
    assert!(!error, "the other went on: {said}");
    assert_eq!(said["udid"], OFF);
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_in_no_space_has_its_device_in_the_windows_of_none() {
    let root = PrivateRoot::new("device-ask-no-space");
    let flow = with_helper("device-ask-no-space", &root);
    let (mut app, _) = flow.start_with(&borrowed(&simulators(&flow)));
    app.call("window-focus", None);
    // A space to be in front, and then spaces off.
    app.send_keys("C-c a O");
    reply_with(&mut app, "Describe the space:", "Second");
    app.wait_for("the space's session", |state| {
        terminal(state, "*claude: second*").is_some()
    });
    spaces_go(&mut app, false);
    app.open_file(&flow.repo.join("README.md"));
    app.wait_for("the README", |state| state["buffer"]["name"] == "README.md");
    app.send_keys("C-c a c");
    app.wait_for("its terminal", |state| {
        terminal(state, "*claude: repo*").is_some()
    });
    let mut bridge = Bridge::start(&flow, &run_in(&flow, &flow.repo));
    spaces_go(&mut app, true);
    let before = shown(&app.state());

    let id = ask(&mut bridge, Some("iPhone 17"));
    answer(&mut app, &bridge, "y");
    let (said, error) = bridge.result(id);
    assert!(!error, "{said}");
    assert_eq!(said["shown"], false);
    echo_has(&mut app, "iPhone 17 is lent to session repo, in no space");
    assert_eq!(shown(&app.state()), before, "the space's windows stay");
    spaces_go(&mut app, false);
    beside_its_session(&mut app, "*device: iPhone 17*");
    flow.exit_with(0);
}
