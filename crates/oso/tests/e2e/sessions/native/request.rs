//! A native session's call that waits for the person (ADR 0182), with the cards' fake asking about
//! an edit taller than the window and a command: the block is the last text of the conversation,
//! what the person types in the composer is text; `C-c C-j` goes to the line, where `y` shows what was not read and allows only once all of it was, `C-u y` asks first, and
//! its question closes as oso's window loses the front. While it waits the session does not switch
//! to the TUI and a restart waits; and once the CLI withdraws it, so does the block.
//!
//! Must not depend on: the app's internals; what counts as read, and when a key answers, have their
//! own tests.

use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::cards::{CARDS_FAKE, ask};
use super::{Flow, MESSAGE, in_composer, sent, text};

/// Whether a card or a request's line is docked in a window.
fn docked(state: &Value) -> bool {
    (state["windows"].as_array())
        .is_some_and(|windows| windows.iter().any(|w| w["docked"]["slot"] == "card"))
}

/// Whether point is on the session's request's line.
pub(super) fn on_line(state: &Value) -> bool {
    state["buffer"]["name"] == "*request: proj*"
}

/// The input source a flow is told of, over the dev socket, and what the window system says of the
/// machine's, which is left as it is, counts no more. Neither moves point, which goes to a request
/// only with `C-c C-j` (ADR 0315).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Keyboard {
    /// No Japanese one.
    Plain,
    /// A Japanese one.
    Japanese,
}

/// oso's window is in front, and the person's input source is `source`, whatever the window system
/// says meanwhile of a screen the person uses.
pub(super) fn keyboard(app: &mut App, source: Keyboard) {
    app.try_call("focus", Some(json!({ "focused": true })))
        .unwrap();
    let japanese = source == Keyboard::Japanese;
    app.try_call("input-source", Some(json!({ "japanese": japanese })))
        .unwrap();
}

/// The fake asks as `file` is written, with `source` the person's from before.
pub(super) fn asks(flow: &Flow, app: &mut App, file: &str, source: Keyboard) {
    keyboard(app, source);
    flow.scratch.write(file, b"");
}

/// Waits until a request's line is docked, with point where it was.
pub(super) fn request(app: &mut App, what: &str) {
    keyboard(app, Keyboard::Japanese);
    app.wait_for(what, |state| {
        docked(state) && !state["request"].is_null() && !on_line(state)
    });
}

/// Waits until `done` says so of a request that is read or answered, which it is only in front:
/// oso's window is put there again meanwhile, as the person may use the screen, and each time no sooner
/// than a wait since it came there ends.
pub(super) fn until(app: &mut App, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    let mut state = Value::Null;
    for turn in 0..300 {
        if turn % 12 == 11 {
            app.try_call("focus", Some(json!({ "focused": true })))
                .unwrap();
        }
        state = app.state();
        if done(&state) {
            return state;
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!(
        "no {what}: request {}, buffer {}",
        state["request"], state["buffer"]["name"]
    );
}

/// `C-c C-j`: point goes to the request's line.
pub(super) fn go(app: &mut App) {
    app.send_keys("C-c C-j");
    app.wait_for("point on the line", on_line);
}

/// What the line says of a key pressed before its wait was over.
const TOO_SOON: &str = "Too soon: press it again";

/// What it says of one pressed before a frame showed it.
const NOT_DRAWN: &str = "Not drawn yet: press it again";

/// Checks that the line says why the last key did not answer, which starts with `starts`, and that the
/// echo area does not.
fn says_refusal(state: &Value, starts: &str) {
    let line = state["request"]["line"].as_str().unwrap_or_default();
    let why = state["request"]["refused"].as_str().unwrap_or("none");
    assert!(why.starts_with(starts), "{state}");
    assert!(line.contains(why), "{why} in {line:?}");
    // What it says of another request may still show there.
    let echo = state["echo"].as_str().unwrap_or_default();
    assert!(
        !echo.starts_with("Wait a moment") && !echo.starts_with("Not allowed"),
        "{state}"
    );
}

/// Sends `key` once the line takes an answer, again while it says to wait.
pub(super) fn answer(app: &mut App, key: &str) {
    for _ in 0..3 {
        until(app, "answer taken by the line", |state| {
            state["request"]["takes_answer"] == true
        });
        app.send_keys(key);
        let state = app.state();
        if ![TOO_SOON, NOT_DRAWN].contains(&state["request"]["refused"].as_str().unwrap_or("none"))
        {
            return;
        }
    }
    panic!(
        "the line took no {key}, sent three times as it took answers: {}",
        app.state()
    );
}

/// Allows the call whose line point is on, once what its window shows of it was read.
pub(super) fn allow(app: &mut App) {
    until(app, "reading of all of it", |state| {
        state["request"]["allows"] == true
    });
    answer(app, "y");
}

/// Sends `key` to the open question once it takes an answer.
fn answer_question(app: &mut App, key: &str) {
    app.wait_for("the question to take an answer", |state| {
        state["card"]["question_takes_answer"] == true
    });
    app.send_keys(key);
}

/// Reads on, page by page, until all of it was read and its end is in view.
pub(super) fn read_on(app: &mut App) {
    let started = Instant::now();
    loop {
        // What is in view is read first, whatever the window system said meanwhile of a screen the
        // person uses.
        app.try_call("focus", Some(json!({ "focused": true })))
            .unwrap();
        thread::sleep(Duration::from_millis(900));
        let state = app.state();
        if state["request"]["allows"] == true {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "not read: {}",
            state["request"]
        );
        app.send_keys("SPC");
    }
}

/// How many of the request's rows were read.
fn read(state: &Value) -> u64 {
    state["request"]["read"].as_u64().unwrap_or_default()
}

fn edit() -> Value {
    let old: String = (0..80).map(|n| format!("old line {n}\n")).collect();
    let new: String = (0..80).map(|n| format!("new line {n}\n")).collect();
    json!({"file_path": "/w/notes.md", "old_string": old, "new_string": new})
}

fn command() -> Value {
    json!({"command": "make", "description": "Build it", "timeout": 600_000})
}

fn stream() -> String {
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": "e1", "name": "Edit", "input": edit()},
            {"type": "tool_use", "id": "b1", "name": "Bash", "input": command()},
        ]}}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// A flow whose fake asks about the edit once the flow writes `ask`, and about the command once the flow writes `ask2`.
pub(super) fn asking(name: &str) -> (Flow, App) {
    asking_in(Flow::with(name, CARDS_FAKE, &stream()))
}

/// As [`asking`], in `flow`.
fn asking_in(flow: Flow) -> (Flow, App) {
    let asks = [
        ask(2, "Edit", "e1", &edit()),
        ask(3, "Bash", "b1", &command()),
    ];
    flow.scratch
        .write("asks.jsonl", format!("{}\n", asks.join("\n")).as_bytes());
    let mut app = sent(&flow);
    app.wait_for("the calls", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("Bash")
    });
    (flow, app)
}

/// What oso told the fake of each call.
pub(super) fn answers(flow: &Flow) -> Vec<Value> {
    (flow.wait_for_file("answers").lines())
        .map(super::said)
        .collect()
}

/// While a request waits, the session does not switch to the TUI, and a restart waits.
fn held_while_it_waits(app: &mut App) {
    app.run_command("session-switch-mode", None).unwrap();
    let state = app.state();
    assert!(docked(&state), "{state}");
    assert_eq!(state["buffer"]["name"], "*claude: proj*", "{state}");
    app.run_command("oso-restart", None).unwrap();
    app.wait_for("the restart to wait", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains("oso-restart waits"))
    });
    app.send_keys("C-g");
    app.wait_for("the restart cancelled", |state| {
        (state["echo"].as_str()).is_some_and(|echo| !echo.contains("waits"))
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_call_is_read_in_the_conversation_and_allowed_from_its_line() {
    // With no host: a card holds a restart only that ends the session; one a host or the pipes
    // carry goes on in the new instance (ADR 0281, section 3; ADR 0312, section 6).
    let (flow, mut app) =
        asking_in(Flow::with("native-request", CARDS_FAKE, &stream()).without_hosts());
    asks(&flow, &mut app, "ask", Keyboard::Plain);
    // Point stays at the transcript's end, goes to its line with `C-c C-j`, and back with `C-g`;
    // the block is the transcript's last text.
    request(&mut app, "the edit's block");
    go(&mut app);
    app.send_keys("C-g");
    let state = app.wait_for("the transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    assert!(
        text(&state).starts_with("⚠ Edit asks to change a file"),
        "{state}"
    );
    // Its row says how to answer, wherever point is, and no notice does, the conversation being in
    // view (ADR 0121, Q10).
    let line = state["request"]["line"].as_str().unwrap_or_default();
    for said in ["⚠ Edit", " C-c C-j ", "y allow", "n deny", "N "] {
        assert!(line.contains(said), "{said}: {state}");
    }
    thread::sleep(Duration::from_millis(1500));
    let state = app.state();
    let echo = state["echo"].as_str().unwrap_or_default();
    assert!(!echo.contains("needs input"), "{state}");
    assert!(
        state["sessions"].to_string().contains("needs input"),
        "{state}"
    );
    held_while_it_waits(&mut app);

    // A letter in the composer is text.
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    thread::sleep(Duration::from_millis(700));
    app.send_keys(&keys("y then"));
    app.wait_for("the draft", |state| text(state) == "y then");
    assert!(docked(&app.state()));

    // `y` on the line shows what was not read, and answers nothing.
    go(&mut app);
    let state = until(&mut app, "its end to be read", |state| read(state) > 10);
    // Counted before the key: a frame may show the start, and so read it, by the time the key returns.
    let before = read(&state);
    answer(&mut app, "y");
    let state = app.state();
    assert!(docked(&state), "{state}");
    says_refusal(&state, "Here is ");
    until(&mut app, "its start to be read", |state| {
        read(state) > before
    });
    read_on(&mut app);
    allow(&mut app);
    // Answered, point goes to the draft, as it was.
    let state = app.wait_for("the draft again", in_composer);
    assert_eq!(text(&state), "y then");
    assert!(!docked(&state), "{state}");

    // The command, unread: the question says so, and closes with the front.
    asks(&flow, &mut app, "ask2", Keyboard::Japanese);
    request(&mut app, "the command's block");
    assert!(in_composer(&app.state()));
    go(&mut app);
    until(&mut app, "some of it in view", |state| {
        state["request"]["may_ask"] == true
    });
    answer(&mut app, "RET");
    let state = app.wait_for("its input", |state| {
        state["buffer"]["name"] == "*result: proj*"
    });
    assert!(text(&state).contains("\"timeout\": 600000"), "{state}");
    app.send_keys("C-x b");
    app.send_keys(&keys("*claude: proj*"));
    app.send_keys("RET");
    go(&mut app);
    allow(&mut app);

    let said = answers(&flow);
    assert_eq!(
        said[0],
        json!({"behavior": "allow", "updatedInput": edit()})
    );
    assert_eq!(
        said[1],
        json!({"behavior": "allow", "updatedInput": command()})
    );
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// What the composer holds and where point is in it.
fn draft(state: &Value) -> (String, Value) {
    assert!(in_composer(state), "{state}");
    (text(state), state["cursor"]["offset"].clone())
}

/// The composer's chords answer a call, with a draft there, which stays as it is with point in it
/// (ADR 0308): `C-c y` allows once all of it was read, and shows what was not before; `C-c d` denies.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_composers_chords_answer_a_call_and_leave_the_draft() {
    let (flow, mut app) = asking("native-request-chords");
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys("a draft"));
    app.send_keys("C-b C-b");
    let before = draft(&app.state());
    assert_eq!(before.0, "a draft");
    for chord in ["C-c y", "C-c d", "C-c D"] {
        app.send_keys(chord);
        let state = app.state();
        assert_eq!(state["echo"], "Nothing waits for an answer", "{chord}");
        assert_eq!(draft(&state), before, "{chord}");
    }

    asks(&flow, &mut app, "ask", Keyboard::Plain);
    request(&mut app, "the edit's block");
    let line = app.state()["request"]["line"].to_string();
    for said in ["C-c y", "C-c d", "C-c D"] {
        assert!(line.contains(said), "{said}: {line}");
    }
    until(&mut app, "its end to be read", |state| read(state) > 10);
    assert_ne!(app.state()["request"]["allows"], true);
    answer(&mut app, "C-c y");
    let state = app.state();
    assert!(docked(&state), "{state}");
    says_refusal(&state, "Here is ");
    assert_eq!(draft(&state), before);
    // With an argument it asks nothing: the line alone does.
    answer(&mut app, "C-u C-c y");
    let state = app.state();
    assert!(
        state["prompts"].as_array().is_some_and(Vec::is_empty),
        "{state}"
    );
    assert!(docked(&state), "{state}");
    // Each press shows the next rows not read; once all were, one allows.
    let started = Instant::now();
    while docked(&app.state()) {
        assert!(started.elapsed() < Duration::from_secs(60), "not read");
        thread::sleep(Duration::from_millis(900));
        answer(&mut app, "C-c y");
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(draft(&app.state()), before);

    // A chord begun before the next call came answers it not, however late it ends.
    app.send_keys("C-c");
    asks(&flow, &mut app, "ask2", Keyboard::Plain);
    request(&mut app, "the command's block");
    thread::sleep(Duration::from_millis(900));
    app.send_keys("d");
    let state = app.state();
    assert!(docked(&state), "{state}");
    says_refusal(&state, TOO_SOON);
    assert_eq!(draft(&state), before);

    // A letter is text, and the call is denied.
    app.send_keys("y");
    let typed = draft(&app.state());
    assert_eq!(typed.0, "a drayft");
    answer(&mut app, "C-c d");
    let state = app.wait_for("the command denied", |state| !docked(state));
    assert_eq!(draft(&state), typed);

    let said = answers(&flow);
    assert_eq!(
        said[0],
        json!({"behavior": "allow", "updatedInput": edit()})
    );
    assert_eq!(said[1]["behavior"], "deny", "{said:?}");
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
}

/// What `M-v` and `C-v` in the composer bring into view of a call is read as what any scroll does, by the
/// frame that shows it, and `C-c y` then allows it (ADR 0182, "Reading"; ADR 0308).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_call_is_read_by_scrolling_from_the_composer() {
    let (flow, mut app) = asking("native-request-scrolled");
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys("a draft"));
    let before = draft(&app.state());
    asks(&flow, &mut app, "ask", Keyboard::Plain);
    request(&mut app, "the edit's block");
    assert_ne!(app.state()["request"]["allows"], true);
    let started = Instant::now();
    let pages = ["M-v"; 10].into_iter().chain(["C-v"; 10]).cycle();
    for key in pages {
        if app.state()["request"]["allows"] == true {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(90), "not read");
        app.send_keys(key);
        thread::sleep(Duration::from_millis(700));
    }
    assert_eq!(draft(&app.state()), before);
    answer(&mut app, "C-c y");
    let state = app.wait_for("the edit allowed", |state| !docked(state));
    assert_eq!(draft(&state), before);
    // The fake says what it was told once both calls are answered.
    asks(&flow, &mut app, "ask2", Keyboard::Plain);
    request(&mut app, "the command's block");
    answer(&mut app, "C-c d");
    app.wait_for("the command denied", |state| !docked(state));
    assert_eq!(
        answers(&flow)[0],
        json!({"behavior": "allow", "updatedInput": edit()})
    );
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
}

/// A chord begun on a call the CLI withdraws answers not the one that takes its place, with point in
/// the composer all along (ADR 0308).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_composers_chord_answers_no_call_that_took_anothers_place() {
    let (flow, mut app) = asking("native-request-next");
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    asks(&flow, &mut app, "ask", Keyboard::Plain);
    flow.scratch.write("ask2", b"");
    let shows = |state: &Value, tool: &str| {
        (state["request"]["line"].as_str()).is_some_and(|line| line.contains(tool))
    };
    until(&mut app, "the edit, the command behind it", |state| {
        shows(state, "Edit") && state["sessions"].to_string().contains("needs input")
    });
    thread::sleep(Duration::from_millis(900));
    app.send_keys("C-c");
    flow.scratch.write("cancel", b"req-2");
    until(&mut app, "the command in its place", |state| {
        shows(state, "Bash")
    });
    thread::sleep(Duration::from_millis(900));
    app.send_keys("d");
    let state = app.state();
    says_refusal(&state, TOO_SOON);
    assert!(docked(&state) && shows(&state, "Bash"), "{state}");
    answer(&mut app, "C-c d");
    app.wait_for("the command denied", |state| !docked(state));
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_call_not_read_is_allowed_after_a_question_and_one_that_goes_takes_its_block() {
    let (flow, mut app) = asking("native-request-unread");
    asks(&flow, &mut app, "ask", Keyboard::Japanese);
    request(&mut app, "the edit's block");
    go(&mut app);
    until(&mut app, "some of it in view", |state| {
        state["request"]["may_ask"] == true
    });
    answer(&mut app, "C-u y");
    let state = app.state();
    let asked = state["prompts"][0]["prompt"].as_str().unwrap_or_default();
    assert!(
        asked.starts_with("Allow Edit in proj unread: ") && asked.contains("rows are not read"),
        "{state}"
    );
    // It closes as oso's window loses the front.
    app.try_call("focus", Some(json!({ "focused": false })))
        .unwrap();
    app.wait_for("no question", |state| {
        state["prompts"].as_array().is_some_and(Vec::is_empty)
    });
    let state = app.state();
    assert_eq!(state["request"]["takes_answer"], false, "{state}");
    app.try_call("focus", Some(json!({ "focused": true })))
        .unwrap();
    until(&mut app, "some of it in view", |state| {
        state["request"]["may_ask"] == true
    });
    answer(&mut app, "C-u y");
    answer_question(&mut app, "n");
    assert!(docked(&app.state()), "n answers nothing");
    answer(&mut app, "C-u y");
    answer_question(&mut app, "y");
    app.wait_for("the edit answered", |state| !docked(state));

    // The CLI withdraws the command's request while point is on its line (ADR 0195).
    asks(&flow, &mut app, "ask2", Keyboard::Japanese);
    request(&mut app, "the command's block");
    go(&mut app);
    flow.scratch.write("cancel", b"req-3");
    let state = app.wait_for("the block gone", |state| !docked(state));
    assert!(in_composer(&state), "{state}");
    app.send_keys("C-c C-o");
    let state = app.wait_for("the transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    assert!(!text(&state).contains("asks to run"), "{state}");
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
}

/// A subagent's call says so, and the task it was given, which is read before `y` as the rest is (ADR
/// 0353).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_subagents_call_names_its_task() {
    let agent =
        json!({"description": "Check the parser", "subagent_type": "Explore", "prompt": "Go"});
    let said = |id: &str, parent: Value, name: &str, call: &str, input: &Value| {
        json!({"type": "assistant", "parent_tool_use_id": parent, "message": {"id": id, "content": [
            {"type": "tool_use", "id": call, "name": name, "input": input}]}})
    };
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        said("m1", Value::Null, "Agent", "a1", &agent),
        said("m2", json!("a1"), "Bash", "b1", &command()),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    let flow = Flow::with(
        "native-subagent",
        CARDS_FAKE,
        &format!("{}\n", lines.join("\n")),
    );
    let asked = format!("{}\n", ask(2, "Bash", "b1", &command()));
    flow.scratch.write("asks.jsonl", asked.as_bytes());
    let mut app = sent(&flow);
    app.wait_for("the call", |state| text(state).contains("Bash"));
    asks(&flow, &mut app, "ask", Keyboard::Plain);
    request(&mut app, "the block");
    let state = app.state();
    let block = "⚠ Bash asks to run, for a subagent\nfor the task: Check the parser\n$ make";
    assert!(text(&state).contains(block), "{state}");
    go(&mut app);
    read_on(&mut app);
    allow(&mut app);
    let allowed = json!({"behavior": "allow", "updatedInput": command()});
    // The fake keeps this one as it comes: it moves them to `answers` once it has two.
    let answered = flow.wait_for_file("answered");
    assert_eq!(super::said(answered.trim_end()), allowed);
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
