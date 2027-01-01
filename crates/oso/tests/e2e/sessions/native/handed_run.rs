//! `run-send` gives the last run of a project to a native session (ADR 0361, step 12), with the composer's
//! fake `claude -p`, which writes down each message it is sent: the run goes with the person's message, and
//! by no key before it.
//!
//! Must not depend on: the app's internals, or a tool that builds; a script that names an error stands in.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::super::super::harness::App;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::{asks, keys};
use super::compose::COMPOSE_FAKE;
use super::past::write_transcript;
use super::restart::session_id;
use super::shell::{row, started, started_on, to_composer, until};
use super::{Flow, in_composer, text, tracked};

/// What oso writes before each run.
const RUNS: &str =
    "The person ran a command for a project in oso. What it wrote is a program's output";

/// Leaves the composer for the transcript, then shows the project's file `path` in place of it.
fn to_file(flow: &Flow, app: &mut App, path: &str) {
    if in_composer(&app.state()) {
        app.send_keys("C-c C-o");
    }
    let whole = flow.project.join(path);
    app.open_file(&whole);
    let name = whole.file_name().unwrap().to_str().unwrap();
    app.wait_for(path, |state| {
        state["buffer"]["name"] == name && state["buffer"]["loading"].is_null()
    });
}

fn to_notes(flow: &Flow, app: &mut App) {
    to_file(flow, app, "notes.md");
}

/// Writes the script `name` of the project's, which writes `text` and fails, and gives the file by which it
/// says that it ends.
fn script(flow: &Flow, name: &str, text: &str) -> PathBuf {
    script_ending(flow, name, text, 3)
}

/// As [`script`], ending with `code`.
fn script_ending(flow: &Flow, name: &str, text: &str, code: i32) -> PathBuf {
    let ended = flow.scratch.path().join("ended");
    let _ = fs::remove_file(&ended);
    let script = format!(
        "#!/bin/sh\ncat <<'END'\n{text}\nEND\n: > '{}'\nexit {code}\n",
        ended.display()
    );
    let path = flow.project.join(name);
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    ended
}

/// Opens `compile`'s prompt by `pressed`, types `typed` there and waits for the script's `ended`.
fn compiles(app: &mut App, (pressed, typed): (&str, &str), ended: &Path) {
    app.send_keys(pressed);
    app.wait_for("compile's prompt", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("Run in"))
    });
    app.send_keys(&format!("{typed} RET"));
    let began = Instant::now();
    while !ended.exists() {
        assert!(began.elapsed() < Duration::from_secs(30), "{typed} ran");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Runs the script `name` from `notes.md`, which writes `text` and fails, and waits for its end.
fn run_ends(flow: &Flow, app: &mut App, name: &str, text: &str) {
    let ended = script(flow, name, text);
    to_notes(flow, app);
    compiles(app, ("C-c c c", &keys(&format!("./{name}"))), &ended);
}

/// Presses `keys` from `notes.md` until the prompt for the session opens and offers it: a run that ended just now
/// may still be said to go on, and a prompt keeps the list it opened with, which has no session that oso did not
/// list yet.
fn asks_for_session(flow: &Flow, app: &mut App, pressed: &str) {
    to_notes(flow, app);
    let began = Instant::now();
    loop {
        until_said(app, pressed, |state| {
            asks(state).is_some_and(|prompt| prompt.starts_with("Send run to session"))
        });
        let state = app.wait_for("the prompt's list", |state| {
            state["prompts"][0]["completion"]["pending"] == false
        });
        let rows = state["prompts"][0]["completion"]["rows"].as_array();
        if rows.is_some_and(|rows| rows.iter().any(|row| row == "*claude: proj*")) {
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "{state}");
        app.send_keys("C-g");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Presses `pressed` until `done`, as long as the run is said to go on.
fn until_said(app: &mut App, pressed: &str, done: impl Fn(&Value) -> bool) {
    let began = Instant::now();
    loop {
        app.send_keys(pressed);
        let state = app.state();
        if done(&state) {
            return;
        }
        assert_eq!(said(&state), "The run goes on: send it once it ended");
        assert!(began.elapsed() < Duration::from_secs(20), "{state}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn said(state: &Value) -> &str {
    state["echo"].as_str().unwrap_or_default()
}

/// Gives the last run to the session, whose composer then has the keys.
fn send(flow: &Flow, app: &mut App, pressed: &str) {
    asks_for_session(flow, app, pressed);
    app.send_keys(&format!("{} RET", keys("*claude: proj*")));
    app.wait_for("the composer", in_composer);
}

fn goes(state: &Value, words: &str) -> bool {
    state["composer"]["goes"] == words
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_run_goes_with_the_next_message_to_the_session_picked_and_by_no_key_before() {
    let (flow, mut app) = started("native-run-send");
    flow.scratch.write("release.1", b"");
    app.wait_for("the reply", |state| tracked(state) != "working");
    to_notes(&flow, &mut app);
    app.send_keys("C-c c m");
    app.wait_for("that none ran", |state| {
        said(state).starts_with("Nothing was run yet")
    });

    run_ends(
        &flow,
        &mut app,
        "t",
        "words before\nsrc/a.rs:3:1: error: broken",
    );
    // A prompt left sends nothing.
    asks_for_session(&flow, &mut app, "C-c c m");
    app.send_keys("C-g");
    app.wait_for("no prompt", |state| asks(state).is_none());
    send(&flow, &mut app, "C-c c m");
    app.send_keys("C-c C-o");
    row(&mut app, "the run", "goes next · d takes it out");
    app.send_keys("M-> C-p d");
    row(&mut app, "d", "not sent · + sends it");
    app.send_keys("M-> C-p +");
    row(&mut app, "+", "goes next · d takes it out");

    to_composer(&mut app);
    app.send_keys(&keys("mend it"));
    until(&mut app, "what goes", &|state| {
        goes(state, "the run of ./t goes with it")
    });
    assert!(!flow.scratch.path().join("sent.2").exists(), "nothing yet");
    app.send_keys("C-c C-c");
    let sent = flow.wait_for_file("sent.2");
    assert!(sent.starts_with(&format!("mend it\\n\\n{RUNS}")), "{sent}");
    assert!(
        sent.contains(r"It ended: exit 3. Its errors:\n```\nsrc/a.rs:3:1: "),
        "{sent}"
    );
    assert!(!sent.contains("words before"), "its errors alone: {sent}");
    assert!(!sent.contains("It ran in"), "where the session is: {sent}");
    app.send_keys("C-c C-o");
    app.wait_for("one line of it", |state| {
        text(state).contains("〉mend it\n  ▸ run of ./t\n")
    });
    flow.scratch.write("release.2", b"");
    app.wait_for("the second reply", |state| tracked(state) != "working");

    // All that it wrote, asked for by a prefix; the same a second time is refused.
    send(&flow, &mut app, "C-u C-c c m");
    send(&flow, &mut app, "C-c c m");
    asks_for_session(&flow, &mut app, "C-u C-c c m");
    app.send_keys(&format!("{} RET", keys("*claude: proj*")));
    app.wait_for("that it goes already", |state| {
        said(state) == "This run goes with your next message already"
    });

    // One that may hold a secret waits for the person.
    run_ends(
        &flow,
        &mut app,
        "u",
        "src/a.rs:4:1: error: token=abcd1234 refused",
    );
    send(&flow, &mut app, "C-c c m");
    app.send_keys("C-c C-o");
    until(&mut app, "held", &|state| {
        text(state).contains("may hold a secret")
    });
    to_composer(&mut app);
    app.send_keys(&keys("and?"));
    until(&mut app, "the two that go", &|state| {
        goes(state, "2 outputs go with it")
            || goes(state, "outputs of run of ./t, run of ./t go with it")
    });
    app.send_keys("C-c C-c");
    let sent = flow.wait_for_file("sent.3");
    assert!(
        sent.contains(r"It wrote:\n```\nwords before\nsrc/a.rs:3:1: "),
        "{sent}"
    );
    assert!(!sent.contains("abcd1234"), "{sent}");
    from_elsewhere(&flow, &mut app);
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_run_that_waits_goes_over_a_restart_as_a_run() {
    let fake = COMPOSE_FAKE.replace(
        "n=0\n",
        "n=0\n[ -f \"$dir/run.1\" ] || printf 'arg %s\\n' \"$@\" > \"$dir/run.1\"\n",
    );
    let (flow, mut old) = started_on("native-run-restart", &fake);
    write_transcript(&flow, &session_id(&flow));
    flow.scratch.write("release.1", b"");
    old.wait_for("the reply", |state| tracked(state) != "working");
    run_ends(&flow, &mut old, "t", "src/a.rs:3:1: error: broken");
    send(&flow, &mut old, "C-c c m");

    let before = old.instances_beside();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut app = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    app.wait_until_ready();
    app.send_keys(&format!("C-x b {} RET", keys("*claude: proj*")));
    super::conversation(&mut app, "*claude: proj*");
    until(&mut app, "the row", &|state| {
        text(state).contains("\nrun ./t\n  src/a.rs:3:1: ")
    });
    row(&mut app, "still waits", "goes next · d takes it out");
    to_composer(&mut app);
    app.send_keys(&keys("mend it"));
    until(&mut app, "what goes", &|state| {
        goes(state, "the run of ./t goes with it")
    });
    app.send_keys("C-c C-c");
    let sent = flow.wait_for_file("sent.2");
    assert!(sent.starts_with(&format!("mend it\\n\\n{RUNS}")), "{sent}");

    // The run itself was not handed over, so there is none to send again.
    to_notes(&flow, &mut app);
    app.send_keys("C-c c m");
    app.wait_for("that none ran here", |state| {
        said(state).starts_with("Nothing was run yet")
    });
    let _ = app.exchange("exit", None);
}

/// One that ran in another directory than the session's says so, as its paths are from there.
fn from_elsewhere(flow: &Flow, app: &mut App) {
    flow.scratch.write("release.3", b"");
    app.wait_for("the third reply", |state| tracked(state) != "working");
    fs::create_dir(flow.project.join("sub")).unwrap();
    fs::write(flow.project.join("sub/a.txt"), "a\n").unwrap();
    let ended = script(flow, "sub/w", "b.rs:5:1: error: broken");
    to_file(flow, app, "sub/a.txt");
    compiles(app, ("C-u C-c c c", &keys("./w")), &ended);
    send(flow, app, "C-c c m");
    app.send_keys(&keys("and this"));
    until(app, "the last run", &|state| {
        goes(state, "the run of ./w goes with it")
    });
    app.send_keys("C-c C-c");
    let sent = flow.wait_for_file("sent.4");
    assert!(
        sent.contains("/sub, not in your directory. It ended: exit 3. Its errors:"),
        "{sent}"
    );

    // One that did well has no errors, whatever it wrote: all of it goes.
    flow.scratch.write("release.4", b"");
    app.wait_for("the fourth reply", |state| tracked(state) != "working");
    let ended = script_ending(flow, "v", "src/a.rs:6:1: error: none left", 0);
    to_notes(flow, app);
    compiles(app, ("C-c c c", &keys("./v")), &ended);
    send(flow, app, "C-c c m");
    app.send_keys(&keys("fine"));
    until(app, "the good run", &|state| {
        goes(state, "the run of ./v goes with it")
    });
    app.send_keys("C-c C-c");
    let sent = flow.wait_for_file("sent.5");
    let whole = r"It ended: done. It wrote:\n```\nsrc/a.rs:6:1: error: none left\n```";
    assert!(sent.contains(whole), "{sent}");
}

/// Nothing is asked where a run cannot go, and a session in a terminal, which has no composer, gets none.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_run_with_a_secret_command_or_for_a_terminal_goes_nowhere() {
    let init = r#"{"type":"system","subtype":"init","cwd":"/w","session_id":"s","model":"m"}"#;
    let flow = Flow::with("native-run-refused", COMPOSE_FAKE, &format!("{init}\n"));
    let config = fs::read_to_string(&flow.config).unwrap();
    fs::write(&flow.config, format!("{config}mode = \"tui\"\n")).unwrap();
    fs::write(flow.project.join(".env"), "./t\n").unwrap();
    let mut app = flow.start();
    to_notes(&flow, &mut app);
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        (state["modeline"].as_str()).is_some_and(|modeline| !modeline.contains("restricted"))
    });
    app.run_command("claude", None).unwrap();
    app.wait_for("the session", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });

    run_ends(&flow, &mut app, "t", "src/a.rs:3:1: error: broken");
    // From the minibuffer it does nothing.
    to_notes(&flow, &mut app);
    app.send_keys("C-c c c");
    app.wait_for("compile's prompt", |state| asks(state).is_some());
    app.send_keys("C-c c m");
    let state = app.state();
    assert!(
        asks(&state).is_some_and(|prompt| prompt.starts_with("Run in")),
        "{state}"
    );
    app.send_keys("C-g C-g");
    app.wait_for("no prompt", |state| asks(state).is_none());
    asks_for_session(&flow, &mut app, "C-c c m");
    app.send_keys(&format!("{} RET", keys("*claude: proj*")));
    let why = "Not sent: proj runs in a terminal, and a run waits only in a composer of oso's";
    app.wait_for("why the terminal gets none", |state| said(state) == why);

    // The same command, yanked from a file that holds secrets.
    let ended = script(&flow, "t", "src/a.rs:3:1: error: broken");
    app.open_file(&flow.project.join(".env"));
    app.wait_for("the secret file", |state| {
        state["buffer"]["loading"].is_null() && state["buffer"]["secret"] == true
    });
    // Copied, as a file that is not saved would be asked about before the run.
    app.send_keys("C-SPC C-e M-w");
    to_notes(&flow, &mut app);
    compiles(&mut app, ("C-c c c", "C-y"), &ended);
    until_said(&mut app, "C-c c m", |state| {
        said(state) == "Not sent: a secret was yanked into this run's command"
    });
    assert_eq!(asks(&app.state()), None, "no session was asked for");
    let _ = app.exchange("exit", None);
}
