//! A native session refused before its process runs: its buffers go, and what the person wrote to it
//! is in the kill ring.
//!
//! Must not depend on: the app's internals. The start is held at its baseline, which oso waits 2 s
//! for: git reads the repository's `info/attributes`, a FIFO here, while the flow writes in the
//! composer and takes the project's trust back.

use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::{Flow, asks, keys};
use super::super::adopt::run_elsewhere;
use super::in_composer;

const KEPT: &str = "what you wrote is in the kill ring: C-y yanks it";
/// Another app's copy, which nothing here may replace.
const COPIED: &str = "copied elsewhere";

/// A trusted repository's app, whose sessions are native.
fn native(test: &str) -> (Flow, App) {
    native_with(test, |_| String::new())
}

/// [`native`], with what `more` says in `[sessions]`.
fn native_with(test: &str, more: impl FnOnce(&Flow) -> String) -> (Flow, App) {
    let flow = Flow::new(test, "");
    let config = flow.scratch.path().join("config.toml");
    let set = fs::read_to_string(&config).unwrap();
    fs::write(&config, set.replace("mode = \"tui\"\n", "") + &more(&flow)).unwrap();
    let (app, _) = flow.start();
    (flow, app)
}

fn mkfifo(path: PathBuf) {
    let made = spawn(&Spawn {
        executable: &Executable::from_path("mkfifo", None).expect("mkfifo is on PATH"),
        args: &[path.into()],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    });
    assert!(made.unwrap().wait_with_output().unwrap().status.success());
}

/// Starts a session, has `write` write to it from its composer, and has its start refused, as
/// its project is no longer trusted by then; the state once it was.
fn refused(flow: &Flow, app: &mut App, write: impl FnOnce(&mut App)) -> Value {
    let attributes = flow.repo.join(".git/info/attributes");
    mkfifo(attributes.clone());
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);
    // It opens once git reads it, which then waits for its end.
    let (sender, opened) = mpsc::channel();
    let at = attributes.clone();
    std::thread::spawn(move || sender.send(fs::OpenOptions::new().write(true).open(at)));
    let held = opened.recv_timeout(Duration::from_secs(20));
    let held = held.expect("git reads the attributes").unwrap();
    write(app);
    app.send_keys("C-c C-o");
    app.wait_for("the transcript", |state| {
        (state["buffer"]["name"].as_str()).is_some_and(|name| name.ends_with(": repo*"))
    });
    app.send_keys(&format!("C-x b {} RET", keys("README.md")));
    app.wait_for("the project's file", |state| {
        state["buffer"]["name"] == "README.md"
    });
    app.run_command("untrust-project", None).unwrap();
    fs::remove_file(&attributes).unwrap();
    drop(held);
    app.wait_for("why it did not start", |state| {
        let echo = state["echo"].as_str().unwrap_or_default();
        echo.contains("no longer trusted") && state["buffer"]["name"] == "README.md"
    })
}

fn names(state: &Value) -> String {
    state["buffers"].to_string()
}

fn exit(mut app: App) {
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn what_was_written_to_a_session_that_did_not_start_is_in_the_kill_ring() {
    let (flow, mut app) = native("not-started");
    app.call("clipboard", Some(json!({ "text": COPIED })));
    let state = refused(&flow, &mut app, |app| {
        app.send_keys(&format!("{} C-c C-c", keys("the first")));
        app.wait_for("the message queued", |state| {
            (state["echo"].as_str()).is_some_and(|echo| echo.starts_with("Queued as 1"))
        });
        app.send_keys(&keys("a draft"));
    });
    assert!(!names(&state).contains("claude: "), "{state}");
    assert!(state["echo"].as_str().unwrap().contains(KEPT), "{state}");
    let kept = json!(["the first\n\na draft"]);
    assert_eq!(state["kill_ring"]["newest"]["pieces"], kept, "{state}");
    assert_eq!(app.call("clipboard", None)["text"], COPIED);
    exit(app);
}

/// The start's route is the same whatever it runs on; no opencode runs here, not even a fake one. On
/// macOS alone, as oso refuses opencode elsewhere before there is a composer.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_refused_start_on_opencode_says_why_and_keeps_what_was_written() {
    use std::os::unix::fs::PermissionsExt;

    let (flow, mut app) = native_with("not-started-opencode", |flow| {
        let program = flow.scratch.path().join("fake-opencode");
        fs::write(&program, "#!/bin/sh\n: > \"$0.ran\"\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        format!(
            "driver = \"opencode\"\nopencode = \"{}\"\n",
            program.display()
        )
    });
    let state = refused(&flow, &mut app, |app| {
        app.send_keys(&format!("{} C-c C-c", keys("the first")));
        app.wait_for("the message queued", |state| {
            (state["echo"].as_str()).is_some_and(|echo| echo.starts_with("Queued as 1"))
        });
        app.send_keys(&keys("a draft"));
    });
    assert!(!names(&state).contains("opencode: "), "{state}");
    assert!(state["echo"].as_str().unwrap().contains(KEPT), "{state}");
    let kept = json!(["the first\n\na draft"]);
    assert_eq!(state["kill_ring"]["newest"]["pieces"], kept, "{state}");
    assert!(!flow.scratch.path().join("fake-opencode.ran").exists());
    assert_eq!(flow.wait_for_runs(0).len(), 0, "Claude Code ran");
    exit(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn nothing_is_said_of_the_kill_ring_when_nothing_was_written() {
    let (flow, mut app) = native("not-started-unwritten");
    let state = refused(&flow, &mut app, |_| ());
    assert!(!state["echo"].as_str().unwrap().contains(KEPT), "{state}");
    assert_eq!(state["kill_ring"]["entries"], 0, "{state}");
    exit(app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_secret_draft_of_a_session_that_did_not_start_stays_secret() {
    let (flow, mut app) = native("not-started-secret");
    app.open_file(&flow.repo.join(".env"));
    // Secret by its name while it loads, when there is nothing to kill yet.
    app.wait_for("the secret file", |state| {
        state["buffer"]["loading"].is_null() && state["buffer"]["secret"] == true
    });
    app.send_keys("C-k");
    app.send_keys(&format!("C-x b {} RET", keys("README.md")));
    app.wait_for("the other file", |state| {
        state["buffer"]["name"] == "README.md"
    });
    let state = refused(&flow, &mut app, |app| {
        app.send_keys(&format!("{} C-y", keys("Use ")));
        app.wait_for("the secret text", |state| {
            in_composer(state) && state["buffer"]["secret"] == true
        });
    });
    assert!(state["echo"].as_str().unwrap().contains(KEPT), "{state}");
    // The state shows no entry that is secret.
    assert_eq!(state["kill_ring"]["entries"], 0, "{state}");
    assert!(!state.to_string().contains("E2E_SETTING"), "{state}");
    // Yanked, it turns the buffer it is in secret.
    app.send_keys("C-y");
    app.wait_for("the yank", |state| state["buffer"]["secret"] == true);
    exit(app);
}

/// The brief as it was written, without what oso put before it.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_brief_of_a_worktree_whose_session_did_not_start_is_in_the_kill_ring() {
    let (flow, mut app) = native("not-started-brief");
    fs::remove_file(flow.scratch.path().join("fake-claude")).unwrap();
    app.call("clipboard", Some(json!({ "text": COPIED })));
    app.send_keys("C-c a w");
    app.wait_for("the branch", |state| {
        (state["prompts"][0]["prompt"].as_str()).is_some_and(|p| p.starts_with("Worktree branch"))
    });
    app.send_keys(&format!("{} RET", keys("e2e-work")));
    app.wait_for("*Brief*", |state| state["buffer"]["name"] == "*Brief*");
    app.send_keys(&keys("Fix the parser"));
    app.send_keys("C-c C-c");
    let state = app.wait_for("why it did not start", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains("[sessions] claude"))
    });
    assert!(!names(&state).contains("*Brief*"), "{state}");
    assert!(state["echo"].as_str().unwrap().contains(KEPT), "{state}");
    let kept = json!(["Fix the parser"]);
    assert_eq!(state["kill_ring"]["newest"]["pieces"], kept, "{state}");
    assert_eq!(app.call("clipboard", None)["text"], COPIED);
    exit(app);
}

/// The start's own look at the registry finds a session oso does not host, which only the start
/// thread reads.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn another_programs_session_in_the_directory_is_asked_about_and_y_starts_there() {
    let (flow, mut app) = native("not-started-shared");
    let id = "5b0f5e0a-3c1d-4b7e-9a52-6f1f0c2d7e88";
    let mut other = run_elsewhere(&flow.home, id, &flow.repo, "elsewhere");
    // With `C-u`, as `C-c a c` alone may offer the sessions there first (ADR 0333).
    app.send_keys("C-u C-c a c");
    app.wait_for("the directory", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("Session in directory:"))
    });
    app.send_keys("RET");
    app.wait_for("the name", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("Session name:"))
    });
    app.send_keys("RET");
    let state = app.wait_for("the question", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("Another session"))
    });
    assert!(!names(&state).contains("claude: "), "{state}");
    assert!(!asks(&state).unwrap().contains("kill ring"), "{state}");
    app.send_keys("y");
    app.wait_for("the composer", in_composer);
    flow.wait_for_runs(1);
    let _ = other.kill();
    let _ = other.wait();
    exit(app);
}
