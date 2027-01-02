//! The prompts' histories in the running app (ADR 0395): the commands chosen at `M-x` and the
//! files named at a prompt come back after a quit, what was searched for and run does not, and
//! `input-history-clear` empties them for good; `oso-restart` keeps their order.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Which histories are
//! kept, the file's format and its merge have their own tests.
//!
//! A list's prompt that is open as a socket request ends is taken for an agent's, and its answer
//! enters no history (ADR 0076). So a prompt's key and its whole answer go in one request here.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::harness::{App, Scratch, sockets};
use super::typing;

/// Starts oso on the flow's own state directory.
fn start(scratch: &Scratch, config: &Path) -> App {
    let state = scratch.path().join("state");
    let env = [("OSO_STATE_DIR", state.as_os_str())];
    let mut app = App::start_with_config_and_env(scratch.path(), config, &env);
    app.wait_until_ready();
    app
}

fn quit(mut app: App) {
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

fn file(scratch: &Scratch) -> PathBuf {
    scratch.path().join("state/input/input-history")
}

/// Opens the prompt of `keys`, which says `label`, and gives the state.
fn open(app: &mut App, keys: &str, label: &str) -> Value {
    app.send_keys(keys);
    app.wait_for(label, |state| {
        (state["prompts"][0]["prompt"].as_str()).is_some_and(|prompt| prompt.starts_with(label))
    })
}

/// Gives `answer` at the prompt of `keys`, in one request.
fn give(app: &mut App, keys: &str, answer: &str) {
    app.send_keys(&format!("{keys} {} RET", typing(answer)));
    app.wait_for("the prompt closed", |state| {
        state["prompts"] == serde_json::json!([])
    });
}

/// Waits until `name` is shown, loaded.
fn shows(app: &mut App, name: &str) {
    app.wait_for("the file loaded", |state| {
        state["buffer"]["name"] == name && state["buffer"]["loading"].is_null()
    });
}

/// The first rows of `M-x`, once the first is `first`, as the read at the start may still be on
/// its way.
fn first_rows(app: &mut App, first: &str) -> Vec<String> {
    let started = Instant::now();
    loop {
        let state = open(app, "M-x", "M-x");
        app.send_keys("C-g");
        let rows = state["prompts"][0]["completion"]["rows"].as_array();
        let rows: Vec<String> = (rows.into_iter().flatten())
            .filter_map(|row| row.as_str().map(str::to_owned))
            .collect();
        if rows.first().is_some_and(|row| row == first) {
            return rows;
        }
        let late = started.elapsed() > Duration::from_secs(10);
        assert!(!late, "{first} never came first: {rows:?}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// What the prompt of `keys` holds after `M-p`, and whether that changed it.
fn older(app: &mut App, keys: &str, label: &str) -> (String, bool) {
    let before = open(app, keys, label)["prompts"][0]["text"].clone();
    app.send_keys("M-p");
    let after = app.state()["prompts"][0]["text"].clone();
    app.send_keys("C-g");
    (
        after.as_str().unwrap_or_default().to_owned(),
        after != before,
    )
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn commands_and_files_come_back_after_a_quit_and_searches_do_not_until_a_clear() {
    let scratch = Scratch::new("input-history");
    let config = scratch.write("conf/config.toml", b"");
    let plan = scratch.write("plan.md", b"a needle here\n");
    let notes = scratch.write("notes.md", b"notes\n");
    let mut app = start(&scratch, &config);
    for (file, name) in [(&plan, "plan.md"), (&notes, "notes.md")] {
        app.open_file(file);
        shows(&mut app, name);
    }
    give(&mut app, "C-x C-r", "plan");
    shows(&mut app, "plan.md");
    give(&mut app, "M-x", "beginning-of-buffer");
    app.send_keys("C-s n e e d l e RET");
    give(&mut app, "M-!", ":>made-by-shell");
    app.wait_for("the command ended", |state| {
        state["echo"] == "(Shell command succeeded with no output)"
    });
    // Until the quit, it comes back.
    let (command, _) = older(&mut app, "M-!", "Shell command");
    assert_eq!(command, ":>made-by-shell");
    // At once: the exit looks for the places and writes what waits itself.
    quit(app);

    let held = fs::read_to_string(file(&scratch)).unwrap();
    assert!(held.contains("beginning-of-buffer"), "{held}");
    assert!(held.contains("plan.md"), "{held}");
    for left in ["needle", "made-by-shell"] {
        assert!(!held.contains(left), "{left}: {held}");
    }
    let mode = |path: &Path| fs::metadata(path).unwrap().mode() & 0o777;
    assert_eq!(mode(&file(&scratch)), 0o600);
    assert_eq!(mode(file(&scratch).parent().unwrap()), 0o700);

    let mut again = start(&scratch, &config);
    first_rows(&mut again, "beginning-of-buffer");
    let (path, walked) = older(&mut again, "C-x C-r", "Open recent file:");
    assert!(walked && path.ends_with("/plan.md"), "{path}");
    assert_eq!(
        older(&mut again, "M-!", "Shell command"),
        (String::new(), false)
    );

    give(&mut again, "M-x", "input-history-clear");
    again.wait_for("the clear said", |state| {
        state["echo"] == "Cleared the history of every prompt"
    });
    let held = fs::read_to_string(file(&scratch)).unwrap();
    assert_eq!(held.lines().count(), 1, "{held}");
    assert!(!older(&mut again, "C-x C-r", "Open recent file:").1);
    quit(again);

    let mut third = start(&scratch, &config);
    assert!(!older(&mut third, "C-x C-r", "Open recent file:").1);
    let held = fs::read_to_string(file(&scratch)).unwrap();
    assert_eq!(held.lines().count(), 1, "{held}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_keeps_the_order_of_the_commands_chosen_each_once() {
    let scratch = Scratch::new("input-history-restart");
    let config = scratch.write("conf/config.toml", b"");
    let mut old = start(&scratch, &config);
    for command in ["end-of-buffer", "beginning-of-buffer", "end-of-buffer"] {
        give(&mut old, "M-x", command);
    }
    let before = sockets();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart(&before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    let rows = first_rows(&mut new, "end-of-buffer");
    assert_eq!(rows[1], "beginning-of-buffer", "{rows:?}");
    let once = (rows.iter()).filter(|row| *row == "end-of-buffer").count();
    assert_eq!(once, 1, "{rows:?}");
}
