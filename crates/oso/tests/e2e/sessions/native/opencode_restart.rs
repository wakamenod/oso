//! `oso-restart` with a session on opencode that has no host (ADR 0341, step 7.3): it waits for its turns, ends its process,
//! and the new oso resumes it, with the fake ACP agent and its plugin in their place.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::hosted::{echo_says, gone_within};
use super::hosted_replaced::Copied;
use super::opencode::{CONVERSATION, begun_with, read, script};
use super::opencode_resume::{line, load};
use super::opencode_turns::{CHILD, says};
use super::{Flow, MESSAGE, git_init, in_composer, text, tracked};

/// `opencode`, which notes in `two` each process before it that still runs as it starts.
pub(super) const WATCHED: &str = r#"#!/bin/sh
dir='DIR'
for pid in $(cat "$dir/pids" 2>/dev/null); do
  kill -0 "$pid" 2>/dev/null && echo "$pid" >> "$dir/two"
done
echo $$ >> "$dir/pids"
'AGENT' plug "$dir" < /dev/null > /dev/null 2>&1 &
RUN
"#;

/// Ends as it is told to.
pub(super) const ENDS: &str = r#"exec 'AGENT' "$dir/script.json" "$@" 2> "$dir/read""#;

/// Ends only once it is killed.
const STAYS: &str = r#"trap '' TERM
'AGENT' "$dir/script.json" "$@" 2> "$dir/read"
sleep 60"#;

/// [`script`], and it resumes and loads.
pub(super) fn resumable() -> Value {
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.push(json!({ "method": "session/resume", "do": [{ "reply": {} }] }));
    rules.push(load(&json!({ "reply": {} })));
    script
}

/// A session whose first message was answered and whose turn ended, on an opencode that `runs` so.
fn answered(test: &str, runs: &str) -> (Flow, App) {
    answered_by(test, runs, "2.6.7")
}

/// [`answered`], of an opencode that says it is `version`.
fn answered_by(test: &str, runs: &str, version: &str) -> (Flow, App) {
    let mut script = resumable();
    script["rules"][0]["do"][0]["reply"]["agentInfo"]["version"] = json!(version);
    let (flow, mut app) = begun_with(
        test,
        &script,
        &WATCHED.replace("RUN", runs),
        "host = false\n",
    );
    flow.scratch.write("plug", b"");
    app.send_keys(&keys(MESSAGE));
    app.send_keys("C-c C-c");
    app.send_keys("C-c C-o");
    app.wait_for("the reply", |state| {
        text(state).contains("There is one file.")
    });
    // The reply shows before the tracker hears that the turn ended, and `session-stop` asks till then.
    app.wait_for("the turn's end", |state| {
        matches!(tracked(state).as_str(), "done" | "ready for review")
    });
    (flow, app)
}

/// [`answered`], and resumed in another oso whose restart stops short at `fail`.
fn stays_at(test: &str, runs: &str, fail: &str) -> (Flow, App) {
    let (flow, app) = answered(test, runs);
    exit(app);
    let home = flow.scratch.path().join("home");
    let set = [
        ("HOME", home.as_os_str()),
        flow.runtime.variable(),
        ("OSO_DEV_RESTART_FAIL", OsStr::new(fail)),
    ];
    let mut app = App::start_with_config_and_env(&flow.project, &flow.config, &set);
    app.wait_until_ready();
    app.open_file(&flow.project.join("notes.md"));
    show(&mut app);
    app.run_command("session-resume", None).unwrap();
    app.send_keys("C-c C-o");
    shows(&mut app, "Resumed.");
    (flow, app)
}

/// Puts the opencode that `runs` so and its script in `flow`'s scratch: what `[sessions]` says of it.
pub(super) fn set_up(flow: &Flow, runs: &str) -> String {
    let dir = flow.scratch.path().display().to_string();
    let fake = (WATCHED.replace("RUN", runs).replace("DIR", &dir))
        .replace("AGENT", env!("CARGO_BIN_EXE_fake-acp-agent"));
    let fake = flow.scratch.write("fake-opencode", fake.as_bytes());
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    let script = resumable().to_string();
    flow.scratch.write("script.json", script.as_bytes());
    flow.scratch.write("plug", b"");
    format!("opencode = \"{}\"\n", fake.display())
}

/// Shows the session's transcript.
pub(super) fn show(app: &mut App) {
    app.send_keys(&format!("C-x b {} RET", keys("*opencode: proj*")));
    super::conversation(app, "*opencode: proj*");
}

/// The transcript on one line, once `words` are in it.
pub(super) fn shows(app: &mut App, words: &str) -> String {
    line(&app.wait_for(words, |state| line(state).contains(words)))
}

/// Runs `oso-restart`, which asks nothing.
fn restart(app: &mut App) {
    app.run_command("oso-restart", None).unwrap();
}

/// That no process of the session's ran beside another.
pub(super) fn never_two(flow: &Flow, processes: usize) {
    let of = |name: &str| fs::read_to_string(flow.scratch.path().join(name)).unwrap_or_default();
    assert_eq!(of("two"), "");
    assert_eq!(of("pids").lines().count(), processes);
}

pub(super) fn exit(mut app: App) {
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// Idle, it ends unasked, and the new oso shows its earlier turns once and says that it resumed. Nothing is
/// sent, and what the person was writing is there.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_ends_a_session_on_opencode_and_the_new_oso_resumes_it() {
    let (flow, mut old) = answered("opencode-restart", ENDS);
    old.send_keys("i");
    old.wait_for("the composer", in_composer);
    old.send_keys(&keys("half a thought"));
    old.send_keys("C-c C-o");
    let before = old.instances_beside();
    restart(&mut old);
    let mut new = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    show(&mut new);
    let shown = shows(&mut new, "Resumed after oso-restart.");
    assert_eq!(shown.matches("There was one before.").count(), 1, "{shown}");
    assert_eq!(
        shown.matches("Resumed after oso-restart.").count(),
        1,
        "{shown}"
    );
    assert!(
        shown.find("There was one before.") < shown.find("Resumed after"),
        "{shown}"
    );
    assert_eq!(read(&flow, "session/load").len(), 1);
    for never in ["session/new", "session/resume", "session/prompt"] {
        assert_eq!(read(&flow, never), Vec::<Value>::new());
    }
    new.send_keys("i");
    let state = new.wait_for("the composer", in_composer);
    assert_eq!(text(&state), "half a thought");
    never_two(&flow, 2);
    let _ = new.exchange("exit", None);
}

/// A version oso was not tested with is told once at a start and once at a resume, and not after a restart.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_version_oso_was_not_tested_with_is_told_at_a_start_and_a_resume_and_not_after_a_restart() {
    const ROW: &str = "oso was tested with opencode 2.6, and this is 2.7.0:";
    let (_flow, mut old) = answered_by("opencode-untested", ENDS, "2.7.0");
    let shown = shows(&mut old, ROW);
    assert_eq!(shown.matches(ROW).count(), 1, "{shown}");
    let before = old.instances_beside();
    restart(&mut old);
    let mut new = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    show(&mut new);
    let shown = shows(&mut new, "Resumed after oso-restart.");
    assert!(!shown.contains(ROW), "{shown}");
    new.run_command("session-stop", None).unwrap();
    new.wait_for("the session stopped", |state| tracked(state) == "stopped");
    new.run_command("session-resume", None).unwrap();
    show(&mut new);
    // The second row may come a moment after the first.
    shows(&mut new, "Resumed.");
    let shown = shows(&mut new, ROW);
    assert_eq!(shown.matches(ROW).count(), 1, "{shown}");
    let _ = new.exchange("exit", None);
}

/// A turn that only the plugin tells of holds the restart, and so does a subagent that started while it
/// waited.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_waits_for_a_turn_opencode_started_itself_and_for_a_subagent() {
    let (flow, mut old) = answered("opencode-restart-waits", ENDS);
    says(&flow, 1, CONVERSATION, "started");
    old.wait_for("its own turn", |state| tracked(state) == "working");
    let before = old.instances_beside();
    restart(&mut old);
    let waits = |old: &mut App| {
        // Longer than the 2 s that nothing may hold it for.
        std::thread::sleep(Duration::from_secs(4));
        let state = old.state();
        let echo = state["echo"].as_str().unwrap_or_default().to_owned();
        assert!(
            echo.contains("*opencode: proj*") && echo.contains("C-g"),
            "{state}"
        );
        assert_eq!(old.instances_beside(), before);
    };
    waits(&mut old);
    says(&flow, 2, CHILD, "started");
    std::thread::sleep(Duration::from_millis(300));
    says(&flow, 3, CONVERSATION, "succeeded");
    waits(&mut old);
    says(&flow, 4, CHILD, "succeeded");
    old.wait_for("nothing at work", |state| tracked(state) != "working");
    // The next process has a plugin that says nothing more.
    for nth in 1..=4 {
        fs::remove_file(flow.scratch.path().join(format!("say-{nth}"))).unwrap();
    }
    let mut new = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    show(&mut new);
    shows(&mut new, "Resumed after oso-restart.");
    never_two(&flow, 2);
    let _ = new.exchange("exit", None);
}

/// A restart that stays resumes the session here, with the rows it has.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_that_stays_resumes_the_session_on_opencode_here() {
    let (flow, mut app) = stays_at("opencode-restart-stays", ENDS, "hello");
    restart(&mut app);
    let shown = shows(&mut app, "oso-restart stayed here: resumed.");
    assert_eq!(shown.matches("There was one before.").count(), 1, "{shown}");
    assert_eq!(read(&flow, "session/resume").len(), 1);
    assert_eq!(read(&flow, "session/load"), Vec::<Value>::new());
    never_two(&flow, 3);
    exit(app);
}

/// While a session's process ends, after its stop, nothing says that it starts, and what is sent waits for a resume.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_on_opencode_being_stopped_says_so() {
    let (flow, mut app) = answered("opencode-stopping", STAYS);
    app.run_command("session-stop", None).unwrap();
    let state = app.wait_for("the session, stopping", |state| {
        state["composer"]["doing"] == "stopping…"
    });
    let sends = state["composer"]["sends"].as_str().unwrap_or_default();
    assert!(sends.contains("queues until it runs again"), "{state}");
    app.wait_for("the session stopped", |state| tracked(state) == "stopped");
    never_two(&flow, 1);
    exit(app);
}

/// A session that was stopped before `oso-restart` resumes in the new oso, whichever came there first, the record of the
/// sessions or the restart's state.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_stopped_session_resumes_after_a_restart() {
    let (_flow, mut old) = answered("opencode-stopped-restart", ENDS);
    old.run_command("session-stop", None).unwrap();
    old.wait_for("the session stopped", |state| tracked(state) == "stopped");
    let before = old.instances_beside();
    restart(&mut old);
    let mut new = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    show(&mut new);
    // Point goes to its composer.
    new.run_command("session-resume", None).unwrap();
    show(&mut new);
    shows(&mut new, "Resumed.");
    let pid = new.pid();
    let _ = new.exchange("exit", None);
    assert!(gone_within(pid, Duration::from_secs(30)), "{pid} runs on");
}

/// A process that does not end in time keeps the restart here, and is resumed by nobody while it runs.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_on_opencode_that_does_not_end_keeps_the_restart_here() {
    let (flow, mut app) = stays_at("opencode-restart-late", STAYS, "ending");
    let before = app.instances_beside();
    restart(&mut app);
    app.wait_for("which session ends", |state| {
        state["echo"] == "Restarting: *opencode: proj* ends and resumes in the new oso…"
    });
    shows(
        &mut app,
        "oso-restart stayed here before this session ended: session-resume resumes it",
    );
    let refused = app.run_command("session-resume", None);
    let said = format!("{refused:?} {}", app.state()["echo"]);
    assert!(said.contains("Session proj runs"), "{said}");
    app.wait_for("the session, killed", |state| tracked(state) == "stopped");
    assert_eq!(app.instances_beside(), before);
    never_two(&flow, 2);
    app.run_command("session-resume", None).unwrap();
    app.wait_for("the resume", |_| !read(&flow, "session/resume").is_empty());
    never_two(&flow, 3);
    exit(app);
}

/// What the first start of a restart ended is not lost when the new oso cannot attach another session's host:
/// it resumes here once the wait for the second is cancelled, and else in the new oso. The one on opencode has no
/// host, or it would be the second start's to end too.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_on_opencode_ended_by_the_first_of_two_starts_resumes_all_the_same() {
    const WAITS: &str = "oso-restart waits for *claude: other* to be idle";
    let copied = Copied::new("opencode-restart-twice");
    let flow = &copied.hosted.flow;
    let config = fs::read_to_string(&flow.config).unwrap() + &set_up(flow, ENDS);
    fs::write(&flow.config, config).unwrap();
    let other = flow.scratch.path().join("other");
    fs::create_dir(&other).unwrap();
    git_init(&other);
    fs::write(other.join("notes.md"), "notes\n").unwrap();

    let mut old = copied.start();
    copied.with_no_host(|| {
        old.open_file(&flow.project.join("notes.md"));
        trust_restricted(&mut old, "proj");
        for answer in [
            "C-u M-x c l a u d e RET",
            "o p e n c o d e RET",
            "RET",
            "RET",
        ] {
            old.send_keys(answer);
        }
        old.wait_for("the composer", in_composer);
        old.send_keys(&keys(MESSAGE));
        old.send_keys("C-c C-c");
        old.send_keys("C-c C-o");
        shows(&mut old, "There is one file.");
    });
    copied.session(&mut old, (&other, "other"), 1, "hold");
    copied.id(&other, 1, "hold");
    copied.replace_the_host();

    restart(&mut old);
    echo_says(&mut old, WAITS);
    show(&mut old);
    copied.with_no_host(|| {
        old.send_keys("C-g");
        shows(&mut old, "oso-restart stayed here: resumed.");
    });
    never_two(flow, 2);

    restart(&mut old);
    echo_says(&mut old, WAITS);
    let mut new = copied.second_start(&mut old, || copied.hosted.go());
    show(&mut new);
    shows(&mut new, "Resumed after oso-restart.");
    never_two(flow, 3);
    let _ = new.exchange("exit", None);
}
