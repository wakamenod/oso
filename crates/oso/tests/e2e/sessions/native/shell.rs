//! `!` at the start of a native session's composer runs a shell command (ADR 0374), with the
//! composer's fake `claude -p`, which writes down each message it is sent: a command's output goes
//! with one, and a command on its own is none.
//!
//! Must not depend on: the app's internals; the rule of a press and the typed sign's mark have
//! tests of their own.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::super::super::harness::App;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::compose::COMPOSE_FAKE;
use super::past::{whole, write_transcript};
use super::prompt_history::messages_say;
use super::restart::session_id;
use super::{Flow, MESSAGE, in_composer, text, tracked};

/// What oso writes before each output.
const PROGRAMS: &str = "The person ran a shell command in oso. What it wrote is a program's output";

/// A session on the fake, its first message sent and that turn under way.
pub(super) fn started(test: &str) -> (Flow, App) {
    started_on(test, COMPOSE_FAKE)
}

/// As [`started`], on `fake`.
pub(super) fn started_on(test: &str, fake: &str) -> (Flow, App) {
    let init = r#"{"type":"system","subtype":"init","cwd":"/w","session_id":"s","model":"m"}"#;
    let flow = Flow::with(test, fake, &format!("{init}\n"));
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        (state["modeline"].as_str()).is_some_and(|modeline| !modeline.contains("restricted"))
    });
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys(MESSAGE));
    app.send_keys("C-c C-c");
    assert_eq!(flow.wait_for_file("sent.1").trim(), MESSAGE);
    app.wait_for("the turn under way", |state| tracked(state) == "working");
    (flow, app)
}

/// Goes to the composer, where the keys stay after a send: `i` there would be typed.
pub(super) fn to_composer(app: &mut App) {
    if !in_composer(&app.state()) {
        app.send_keys("i");
    }
    app.wait_for("the composer", in_composer);
}

/// Types `command` after a `!` in the composer and runs it.
fn run(app: &mut App, command: &str) {
    to_composer(app);
    app.send_keys(&keys(&format!("! {command}")));
    app.send_keys("C-c C-c");
    emptied(app);
}

/// Runs a command whose child writes a line in the file `name` each second as long as it lives.
fn beats(flow: &Flow, app: &mut App, name: &str) -> PathBuf {
    run(
        app,
        &format!("(while :;do echo>>{name};sleep 1;done)& wait"),
    );
    let beat = flow.project.join(name);
    let began = Instant::now();
    while size(&beat) < 2 {
        assert!(began.elapsed() < Duration::from_secs(20), "{name} beats");
        std::thread::sleep(Duration::from_millis(50));
    }
    beat
}

fn size(beat: &std::path::Path) -> u64 {
    fs::metadata(beat).map_or(0, |file| file.len())
}

/// That the child which writes in `beat` ended: nothing comes for 3 s, looked at for 20 s.
fn ends(beat: &std::path::Path, by: &str) {
    let began = Instant::now();
    loop {
        let was = size(beat);
        std::thread::sleep(Duration::from_secs(3));
        if size(beat) == was {
            return;
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "it outlived {by}"
        );
    }
}

/// Waits until the send took the composer's text.
fn emptied(app: &mut App) {
    app.wait_for("an empty composer", |state| {
        in_composer(state) && text(state).is_empty()
    });
}

/// Waits for `seen`, and says what it saw: the output flow waits for the same words more than once.
pub(super) fn until(app: &mut App, step: &str, seen: &dyn Fn(&Value) -> bool) {
    let began = Instant::now();
    loop {
        let state = app.state();
        if seen(&state) {
            return;
        }
        let (echo, composer, shown) = (&state["echo"], &state["composer"], text(&state));
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "{step}: {echo} {composer}\n{shown}"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Waits for a command's row that says `words` last.
pub(super) fn row(app: &mut App, step: &str, words: &str) {
    let line = format!(" · {words}\n");
    until(app, step, &|state| text(state).contains(&line));
}

/// Hides the composer with `C-g` and shows it again with `a`: it still begins with `words`.
fn hidden_and_back(app: &mut App, words: &str) {
    app.send_keys("C-g");
    app.wait_for("the composer hidden", |state| {
        state["composer"]["hidden"] == true && !in_composer(state)
    });
    app.send_keys("a");
    let state = app.wait_for("the composer again", in_composer);
    assert!(text(&state).starts_with(words), "{state}");
}

/// Goes to the running command's row at the conversation's end.
fn to_running_row(app: &mut App) {
    app.send_keys("C-c C-o");
    app.wait_for("the row", |state| text(state).contains("\n  running · "));
    app.send_keys("M-> C-p");
}

/// Sends the message once the composer's row says that the output of `! sleep 600`, the third, goes too: one
/// press sends only what the row has said, and that command ended just now.
fn send_with_three_outputs(app: &mut App) {
    until(app, "what goes", &|state| {
        let goes = state["composer"]["goes"].as_str().unwrap_or_default();
        goes == "3 outputs go with it" || goes.ends_with(", ! sleep 600 go with it")
    });
    app.send_keys("C-c C-c");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_typed_command_runs_at_once_and_one_brought_back_at_the_second_press() {
    let (flow, mut app) = started("native-shell");
    let ran = || {
        let ran = fs::read_to_string(flow.project.join("ran")).unwrap_or_default();
        ran.lines().count()
    };

    // While the turn runs, a typed one runs at one press, in the session's directory.
    to_composer(&mut app);
    app.send_keys(&keys("! echo once >> ran; echo it wrote this"));
    app.wait_for("where it runs", |state| {
        let sends = state["composer"]["sends"].as_str().unwrap_or_default();
        sends.starts_with("C-c C-c runs in ")
    });
    app.send_keys("C-c C-c");
    emptied(&mut app);
    app.send_keys("C-c C-o");
    let state = app.wait_for("the command's end", |state| {
        text(state).contains("\n  it wrote this\n  done · ")
    });
    assert!(text(&state).contains("! echo once >> ran"), "{state}");
    assert_eq!(ran(), 1);

    // The turn ends: the command's row stays, below the reply.
    flow.scratch.write("release.1", b"");
    let state = app.wait_for("the reply above the command", |state| {
        let text = text(state);
        (text.find("reply 1").zip(text.find("! echo"))).is_some_and(|(reply, echo)| reply < echo)
    });
    assert_eq!(text(&state).matches("! echo").count(), 1, "{state}");

    // From the history, the first press runs nothing and leaves it there; the next runs it.
    to_composer(&mut app);
    app.send_keys("M-p");
    app.wait_for("the past command", |state| {
        text(state).starts_with("! echo once")
    });
    app.send_keys("C-c C-c");
    let state = app.state();
    assert!(text(&state).starts_with("! echo once"), "{state}");
    assert_eq!(ran(), 1, "the first press runs nothing");
    // `C-g` hides it and keeps both the line and the press.
    hidden_and_back(&mut app, "! echo once");
    assert_eq!(ran(), 1, "nor does hiding it");
    app.send_keys("C-c C-c");
    emptied(&mut app);
    app.send_keys("C-c C-o");
    app.wait_for("the second command's end", |state| {
        text(state).matches("it wrote this\n  done").count() == 2
    });
    assert_eq!(ran(), 2);

    // One that runs on: a restart that did not ask is refused, naming its buffer and no command.
    to_composer(&mut app);
    app.send_keys(&keys("! sleep 600"));
    app.send_keys("C-c C-c");
    emptied(&mut app);
    let refused = app
        .exchange("check-handover", None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(refused.contains("a shell command runs in *! "), "{refused}");
    assert!(!refused.contains("sleep"), "{refused}");
    // `d` on its row stops it.
    app.send_keys("C-c C-o");
    app.wait_for("the row", |state| {
        text(state).contains("! sleep 600\n  running")
    });
    app.send_keys("M-> C-p d");
    app.wait_for("the command stopped", |state| {
        text(state).contains("! sleep 600\n  stopped · ")
    });

    // No command went to the session, and a space before the sign sends it.
    assert!(!flow.scratch.path().join("sent.2").exists());
    to_composer(&mut app);
    app.send_keys(&keys(" ! echo no"));
    // With what the commands wrote.
    send_with_three_outputs(&mut app);
    let sent = flow.wait_for_file("sent.2");
    let begins = format!("! echo no\\n\\n{PROGRAMS}");
    assert!(sent.trim_start().starts_with(&begins), "{sent}");
    assert_eq!(ran(), 2);

    // After a sign, the history goes through commands alone, past that message.
    to_composer(&mut app);
    app.send_keys("!");
    app.send_keys("M-p");
    app.wait_for("the newest command", |state| text(state) == "! sleep 600");
    app.send_keys("M-p");
    app.wait_for("the one before", |state| {
        text(state).starts_with("! echo once")
    });
    app.send_keys("M-n M-n");
    app.wait_for("what was written", |state| text(state) == "!");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// An output goes with the next message, once; `d` takes it out, one that may hold a secret waits for
/// `+`, and a message taken out of the queue gives its own back.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_output_goes_with_the_next_message_and_comes_back_with_one_that_did_not_go() {
    let (flow, mut app) = started("native-shell-output");
    flow.scratch.write("release.1", b"");
    app.wait_for("the reply", |state| tracked(state) != "working");
    let goes = |state: &Value, words: &str| state["composer"]["goes"] == words;

    run(&mut app, "echo it wrote this");
    app.send_keys("C-c C-o");
    row(&mut app, "ended", "goes next · d takes it out");
    app.send_keys("M-> C-p d");
    row(&mut app, "d", "not sent · + sends it");
    until(&mut app, "nothing goes", &|state| {
        state["composer"].is_object() && state["composer"]["goes"].is_null()
    });
    app.send_keys("M-> C-p +");
    row(&mut app, "+", "goes next · d takes it out");
    run(&mut app, "echo password=hunter");
    app.send_keys("C-c C-o");
    row(&mut app, "held", "may hold a secret · + sends it");
    // `a` on its row writes a message, and sends nothing of it.
    app.send_keys("M-> C-p a");
    app.wait_for("the composer by a", in_composer);
    app.send_keys("C-c C-o");
    row(&mut app, "still held", "may hold a secret · + sends it");

    to_composer(&mut app);
    app.send_keys(&keys("why?"));
    until(&mut app, "what goes", &|state| {
        goes(state, "1 output goes with it")
    });
    app.send_keys("C-c C-c");
    let sent = flow.wait_for_file("sent.2");
    assert!(sent.starts_with(&format!("why?\\n\\n{PROGRAMS}")), "{sent}");
    assert!(sent.contains(r"\n```\nit wrote this\n```"), "{sent}");
    assert!(!sent.contains("hunter"), "{sent}");
    app.send_keys("C-c C-o");
    app.wait_for("one line of it", |state| {
        text(state).contains("〉why?\n  ▸ output of ! echo it wrote this\n")
    });

    // Queued behind the turn, then taken back: its output waits again.
    run(&mut app, "echo two");
    // Once it ended: the state says nothing of the composer while the echo area holds the command.
    app.send_keys("C-c C-o");
    until(&mut app, "the second end", &|state| {
        text(state).contains("! echo two\n  two\n  done · ")
    });
    to_composer(&mut app);
    app.send_keys(&keys("and?"));
    until(&mut app, "the second output", &|state| {
        goes(state, "output of ! echo two goes with it")
    });
    app.send_keys("C-c C-c");
    until(&mut app, "the message queued with its output", &|state| {
        let composer = &state["composer"];
        text(state).is_empty() && composer.is_object() && composer["goes"].is_null()
    });
    app.send_keys("C-c C-q");
    until(&mut app, "the queue", &|state| {
        text(state).contains("RET takes back")
    });
    app.send_keys("RET");
    until(&mut app, "the message back with its output", &|state| {
        in_composer(state)
            && text(state) == "and?"
            && goes(state, "output of ! echo two goes with it")
    });

    // An empty composer sends the output alone.
    app.send_keys("C-x h DEL");
    flow.scratch.write("release.2", b"");
    app.wait_for("the reply", |state| tracked(state) != "working");
    app.send_keys("C-c C-c");
    let sent = flow.wait_for_file("sent.3");
    assert!(sent.starts_with(PROGRAMS), "{sent}");
    assert!(sent.contains(r"\n```\ntwo\n```"), "{sent}");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// Over `oso-restart`, an output that waits comes back with its row and goes with the next message there. One
/// that may hold a secret stays behind: the question says so, and the new oso shows nothing of it.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_output_that_waits_goes_over_a_restart_and_one_that_may_hold_a_secret_does_not() {
    // It writes down its arguments, for the session's id: its earlier turns are read again there.
    let fake = COMPOSE_FAKE.replace(
        "n=0\n",
        "n=0\n[ -f \"$dir/run.1\" ] || printf 'arg %s\\n' \"$@\" > \"$dir/run.1\"\n",
    );
    let (flow, mut old) = started_on("native-shell-restart", &fake);
    write_transcript(&flow, &session_id(&flow));
    flow.scratch.write("release.1", b"");
    old.wait_for("the reply", |state| tracked(state) != "working");
    run(&mut old, "echo it wrote this");
    old.send_keys("C-c C-o");
    row(&mut old, "waits", "goes next · d takes it out");
    run(&mut old, "echo password=hunter");
    old.send_keys("C-c C-o");
    row(&mut old, "held", "may hold a secret · + sends it");

    // A reader that does not say it takes them gets no state, and no word of the command.
    let refused = old.exchange("export-state", None);
    let refused = refused.unwrap_or_else(|e| panic!("{e}"));
    assert!(
        refused.contains("cannot hand over *claude: proj*"),
        "{refused}"
    );
    assert!(refused.contains("d on its row takes it out"), "{refused}");
    assert!(!refused.contains("it wrote this"), "{refused}");

    let before = old.instances_beside();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let left = "1 output that may hold a secret in *claude: proj* is not kept; restart anyway?";
    until(&mut old, "the question", &|state| {
        state.to_string().contains(left)
    });
    old.send_keys("y");
    let mut app = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    app.wait_until_ready();
    messages_say(&mut app, &["1 output that may hold a secret was not kept"]);
    app.send_keys(&format!("C-x b {} RET", keys("*claude: proj*")));
    super::conversation(&mut app, "*claude: proj*");
    let shown = "! echo it wrote this\n  it wrote this\n  done · ";
    until(&mut app, "the row", &|state| {
        text(state).contains(shown) && !text(state).contains("hunter")
    });
    row(&mut app, "still waits", "goes next · d takes it out");
    // Below the earlier turns, also those read later than the row came back.
    let began = Instant::now();
    loop {
        let shown = whole(&mut app);
        let row = shown.find("! echo it wrote this").expect("the row");
        match shown.find("plum") {
            Some(turn) => break assert!(turn < row, "above what was said: {shown}"),
            None => assert!(began.elapsed() < Duration::from_secs(20), "{shown}"),
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    to_composer(&mut app);
    app.send_keys(&keys("why?"));
    until(&mut app, "what goes", &|state| {
        state["composer"]["goes"] == "1 output goes with it"
            || state["composer"]["goes"] == "output of ! echo it wrote this goes with it"
    });
    app.send_keys("C-c C-c");
    let sent = flow.wait_for_file("sent.2");
    assert!(sent.starts_with(&format!("why?\\n\\n{PROGRAMS}")), "{sent}");
    assert!(sent.contains(r"\n```\nit wrote this\n```"), "{sent}");
    assert!(!sent.contains("hunter"), "{sent}");
    let _ = app.exchange("exit", None);
}

/// `d`, the kill of its buffer and oso's end each end a command with the child it started; the question
/// that oso asks before it ends names the command.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_command_ends_with_its_children_by_d_by_its_buffers_kill_and_as_oso_quits() {
    let (flow, mut app) = started("native-shell-ends");
    let beat = beats(&flow, &mut app, "by-d");
    to_running_row(&mut app);
    app.send_keys("d");
    ends(&beat, "d");
    app.wait_for("it stopped", |state| text(state).contains("\n  stopped · "));

    let beat = beats(&flow, &mut app, "by-kill");
    to_running_row(&mut app);
    let windows = |state: &serde_json::Value| {
        let windows = state["windows"].as_array().into_iter().flatten();
        windows.filter(|window| window["docked"].is_null()).count()
    };
    let before = windows(&app.state());
    app.send_keys("RET");
    let state = app.state();
    // Another window shows it.
    assert_eq!(
        windows(&state),
        before + 1,
        "{}: {} {}",
        state["echo"],
        state["text"],
        state["windows"]
    );
    app.send_keys("C-x b");
    app.send_keys(&keys("*! proj*<2>"));
    app.send_keys("RET");
    app.wait_for("its buffer selected", |state| {
        state["buffer"]["name"] == "*! proj*<2>"
    });
    app.send_keys("C-x k RET");
    app.wait_for("the question", |state| state["prompts"][0].is_object());
    app.send_keys("y");
    ends(&beat, "its buffer's kill");
    app.send_keys("C-x b");
    app.send_keys(&keys("*claude: proj*"));
    app.send_keys("RET");
    super::conversation(&mut app, "*claude: proj*");
    app.send_keys("C-x 1");

    let beat = beats(&flow, &mut app, "by-quit");
    app.send_keys("C-x C-c");
    let state = app.wait_for("the question", |state| state["prompts"][0].is_object());
    let asked = state["prompts"][0]["prompt"].as_str().unwrap_or_default();
    assert!(asked.contains("(while :;do echo>>by-quit;"), "{asked}");
    app.send_keys("y");
    app.wait_for_exit();
    ends(&beat, "oso");
}

/// The session's end, by its buffer's kill, ends its command and takes the command's buffer.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_command_ends_with_its_children_as_its_session_does() {
    let (flow, mut app) = started("native-shell-session");
    flow.scratch.write("release.1", b"");
    app.wait_for("the turn's end", |state| {
        !matches!(tracked(state).as_str(), "" | "working")
    });
    let beat = beats(&flow, &mut app, "by-session");
    app.send_keys("C-c C-o");
    let gone = |state: &serde_json::Value| state["buffer"]["name"] != "*claude: proj*";
    app.wait_for("the conversation", |state| !gone(state));
    app.send_keys("C-x k RET");
    let state = app.wait_for("a question or the kill", |state| {
        state["prompts"][0].is_object() || gone(state)
    });
    if state["prompts"][0].is_object() {
        app.send_keys("y");
    }
    app.wait_for("the session gone", gone);
    ends(&beat, "its session");
    let log = app.stop_and_read_log();
    assert!(
        !log.contains("by-session"),
        "the log holds the command: {log}"
    );
}
