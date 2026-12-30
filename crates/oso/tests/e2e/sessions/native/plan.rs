//! A native session's plan, edited before it is approved, and approved with a mode after it
//! (ADR 0165, part 3d), with the plans' fake asking about three `ExitPlanMode` calls. The first
//! is edited in `*plan: proj*`, where an approval at once only waits, and approved with auto by
//! `C-c C-A`, after `n` and then `y` to its question, its edit going back in the call's input.
//! The second's edit is approved by `C-c C-c`, which asks first too. The third's edit is given
//! up with `C-c C-k`, back to its line, where `Y` approves it as Claude wrote it with accept
//! edits after it. Once the session stopped, its resume starts in accept edits, the mode the
//! person chose last (part 3b).
//!
//! Must not depend on: the app's internals; the answer's shape, the question's text and the
//! rows' marks have their own tests.

use std::fs;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::worktrees::keys;
use super::cards::{CARDS_FAKE, ask};
use super::request::{allow, answer, read_on, until};
use super::{Flow, MESSAGE, in_composer, plan_asked, plan_saying, sent, text};

/// The plans' fake, asking about three calls, the last two once the flow writes `ask2`.
fn fake() -> String {
    CARDS_FAKE.replace("wanted=2", "wanted=3")
}

/// The stream: the message replayed, and the three plans' calls, with no input, as the CLI
/// writes them (measured).
pub(super) fn stream() -> String {
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": "p1", "name": "ExitPlanMode", "input": {}},
            {"type": "tool_use", "id": "p2", "name": "ExitPlanMode", "input": {}},
            {"type": "tool_use", "id": "p3", "name": "ExitPlanMode", "input": {}},
        ]}}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

fn plan(text: &str) -> Value {
    json!({"plan": text, "planFilePath": "/plans/p.md"})
}

/// Waits for `*plan: proj*` in place of the transcript: its text.
fn editing(app: &mut App, what: &str) -> String {
    let state = app.wait_for(what, |state| state["buffer"]["name"] == "*plan: proj*");
    text(&state)
}

/// Waits until all of the plan was read, which it is only with oso's window in front (ADR
/// 0182, "Reading"), so that its edit's question says nothing of it.
fn all_read(app: &mut App) {
    until(app, "the plan read", |state| {
        let request = &state["request"];
        request["plan"] == true && request["allows"] == true
    });
}

/// Its line says `says`.
fn line_says(app: &mut App, says: &str) {
    until(app, "the line's keys", |state| {
        let line = state["request"]["line"].as_str();
        line.is_some_and(|line| line.contains(says))
    });
}

/// Waits for the question asked before an approval of an edit, whose text starts with `says`.
fn asked(app: &mut App, what: &str, says: &str) {
    app.wait_for(what, |state| {
        state["prompts"][0]["prompt"]
            .as_str()
            .is_some_and(|prompt| prompt.starts_with(says) && prompt.ends_with("(y or n)"))
    });
}

/// Sends `key` in the plan's edit once it takes an approval.
fn approve_after_quiet(app: &mut App, key: &str) {
    app.wait_for("the edit to take an approval", |state| {
        state["answering"]["plan_takes_answer"] == true
    });
    app.send_keys(key);
}

/// Answers the question open `y` once it takes it.
fn yes_after_quiet(app: &mut App) {
    app.wait_for("the question to take its y", |state| {
        state["answering"]["question_takes_answer"] == true
    });
    app.send_keys("y");
}

/// Answers the question open `n`, which leaves the edit in front.
fn no(app: &mut App) {
    app.send_keys("n");
    let state = app.wait_for("the question closed", |state| state["prompts"][0].is_null());
    assert_eq!(state["buffer"]["name"], "*plan: proj*");
}

/// An approval as the edit opens is refused before a frame showed the edit, or in the wait after oso's
/// window came in front; else it asks. What was typed is taken back.
fn an_approval_at_once_answers_nothing(app: &mut App) {
    app.send_keys("x C-c C-c");
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "*plan: proj*", "{state}");
    if state["prompts"][0].is_null() {
        let refusals = [
            "Not drawn yet: press it again",
            "Wait a moment, then approve the plan",
        ];
        assert!(
            refusals.iter().any(|says| state["echo"] == *says),
            "{state}"
        );
    } else {
        no(app);
    }
    app.send_keys("M-<");
    app.send_keys("C-d");
}

/// What oso told the fake, as the CLI reads it.
fn answers(flow: &Flow) -> Vec<Value> {
    flow.wait_for_file("answers")
        .lines()
        .map(super::said)
        .collect()
}

/// What the fake was told of the three plans: the first edited, with auto after it, the second
/// edited, and the third as Claude wrote it, with accept edits after it.
fn check_answers(flow: &Flow) {
    let said = answers(flow);
    assert_eq!(
        said[0],
        json!({
            "behavior": "allow",
            "updatedInput": plan("Write hello.txt.\nThen write pelican.txt."),
            "updatedPermissions": [
                {"type": "setMode", "mode": "auto", "destination": "session"},
            ],
        }),
    );
    assert_eq!(
        said[1],
        json!({"behavior": "allow", "updatedInput": plan("Now Run the tests.")}),
    );
    assert_eq!(
        said[2],
        json!({
            "behavior": "allow",
            "updatedInput": plan("Tidy up."),
            "updatedPermissions": [
                {"type": "setMode", "mode": "acceptEdits", "destination": "session"},
            ],
        }),
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_plan_is_edited_before_it_is_approved_and_approved_with_a_mode() {
    let flow = Flow::with("native-plan", &fake(), &stream());
    let asks = [
        ask(2, "ExitPlanMode", "p1", &plan("Write hello.txt.")),
        ask(3, "ExitPlanMode", "p2", &plan("Run the tests.")),
        ask(4, "ExitPlanMode", "p3", &plan("Tidy up.")),
    ];
    flow.scratch
        .write("asks.jsonl", format!("{}\n", asks.join("\n")).as_bytes());
    let mut app = sent(&flow);
    app.wait_for("the calls", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("ExitPlanMode")
    });
    flow.scratch.write("ask", b"");

    // `e` shows Claude's plan, to edit, in place of the transcript; `C-c C-A` approves the edit
    // with auto, once `y` answered its question.
    let first = plan_asked(&mut app, "the first plan");
    assert!(first.starts_with("  Write hello.txt."), "{first}");
    line_says(&mut app, "e edit");
    all_read(&mut app);
    answer(&mut app, "e");
    assert_eq!(
        editing(&mut app, "the plan's edit").trim_end(),
        "Write hello.txt."
    );
    an_approval_at_once_answers_nothing(&mut app);
    app.send_keys("M->");
    app.send_keys(&format!("RET {}", keys("Then write pelican.txt.")));
    app.wait_for("the edit", |state| {
        text(state).trim_end().ends_with("pelican.txt.")
    });
    let auto = "Approve proj's plan as you edited it (+2 −1 lines) and leave it in auto mode";
    approve_after_quiet(&mut app, "C-c C-A");
    asked(&mut app, "the question before auto", auto);
    no(&mut app);
    approve_after_quiet(&mut app, "C-c C-A");
    asked(&mut app, "the question asked again", auto);
    yes_after_quiet(&mut app);
    app.wait_for("the edited plan approved", in_composer);

    // The second: its edit approved by `C-c C-c`, which asks too.
    flow.scratch.write("ask2", b"");
    let second = plan_asked(&mut app, "the second plan");
    assert!(second.starts_with("  Run the tests."), "{second}");
    all_read(&mut app);
    answer(&mut app, "e");
    editing(&mut app, "the second plan's edit");
    app.send_keys(&keys("Now "));
    let manual = "Approve proj's plan as you edited it (+1 −1 lines)? ";
    approve_after_quiet(&mut app, "C-c C-c");
    asked(&mut app, "the question before the edit", manual);
    no(&mut app);
    approve_after_quiet(&mut app, "C-c C-c");
    asked(&mut app, "that question again", manual);
    yes_after_quiet(&mut app);

    // The third: its edit given up, back to its line, which approves it with accept edits.
    plan_saying(&mut app, "the third plan", "Tidy up.");
    line_says(&mut app, "e edit");
    all_read(&mut app);
    answer(&mut app, "e");
    editing(&mut app, "the third plan's edit");
    app.send_keys(&keys("x"));
    app.send_keys("C-c C-k");
    plan_saying(&mut app, "the third plan again", "Tidy up.");
    all_read(&mut app);
    answer(&mut app, "Y");

    check_answers(&flow);
    app.wait_for("the third approved", in_composer);
    let _ = fs::remove_file(flow.scratch.path().join("go"));
    flow.scratch.write("go", b"0");
    the_next_process_starts_in_the_approved_mode(&flow, &mut app);
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// The fake's runs' arguments, by its `run.PID` files.
fn runs(flow: &Flow) -> Vec<String> {
    let entries = fs::read_dir(flow.scratch.path()).unwrap();
    let names = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    let runs = names.filter(|name| name.starts_with("run."));
    runs.filter_map(|name| fs::read_to_string(flow.scratch.path().join(name)).ok())
        .collect()
}

/// Once the session stopped, its resume is given the mode its last plan was approved with,
/// `Y`'s accept edits, as `--resume` keeps none (part 3b); its first process was given none.
fn the_next_process_starts_in_the_approved_mode(flow: &Flow, app: &mut App) {
    app.send_keys("C-c C-o");
    app.wait_for("the session stopped", |state| {
        state["buffer"]["name"] == "*claude: proj*"
            && state["modeline"]
                .as_str()
                .is_some_and(|modeline| modeline.contains("stopped"))
    });
    let first = runs(flow);
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(!first[0].contains("--permission-mode"), "{}", first[0]);
    app.run_command("session-resume", None).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let resumed = loop {
        let runs = runs(flow);
        if let Some(run) = runs.iter().find(|run| run.contains("arg --resume=")) {
            break run.clone();
        }
        assert!(std::time::Instant::now() < deadline, "no resume: {runs:?}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    assert!(
        resumed.contains("arg --permission-mode=acceptEdits"),
        "{resumed}"
    );
}

/// How many of the plan's rows were read.
fn read(state: &Value) -> u64 {
    state["request"]["read"].as_u64().unwrap_or(0)
}

/// The rows of a plan of 120 steps, a blank one between each two, with oso's row under them and the other
/// field of its request, its file's path, which is read as the plan is.
const ROWS: u64 = 241;

/// The first rows of a plan were read, and its end was not.
fn begun(app: &mut App) {
    let state = until(app, "its first rows read", |state| {
        state["request"]["plan"] == true && read(state) > 0
    });
    assert!(read(&state) < ROWS, "{state}");
    assert_eq!(state["request"]["of"], ROWS, "{state}");
}

/// The last key approved nothing, and the plan's line says why.
fn shows_what_is_left(app: &mut App, key: &str) {
    let state = app.state();
    let refused = state["request"]["refused"].as_str().unwrap_or("none");
    assert!(
        refused.starts_with("Here is what was not read"),
        "{key}: {state}"
    );
    assert_eq!(state["request"]["plan"], true, "{key}: {state}");
}

/// The composer's chord shows the first row not read and answers nothing, and the plan's line says the
/// chords while point is there.
fn the_composers_chord_shows_what_is_left(app: &mut App) {
    begun(app);
    line_says(app, "C-c d");
    answer(app, "C-c y");
    shows_what_is_left(app, "C-c y");
    app.send_keys("C-c C-j");
    until(app, "the line's own keys", |state| {
        let line = state["request"]["line"].as_str().unwrap_or_default();
        super::request::on_line(state) && line.contains("e edit") && !line.contains("C-c")
    });
    app.send_keys("C-x o");
    line_says(app, "C-c d");
}

/// On its line none of `y`, `Y` and `A` approves a plan not all read.
fn the_lines_keys_approve_nothing_unread(app: &mut App) {
    plan_asked(app, "the plan");
    for key in ["y", "Y", "A"] {
        answer(app, key);
        shows_what_is_left(app, key);
        assert_eq!(app.state()["prompts"], json!([]), "{key}");
    }
}

/// `RET` shows the plan as written, and again as drawn, and what was read of it stays read.
fn ret_keeps_what_was_read(app: &mut App) {
    let before = until(app, "it read on", |state| read(state) > 0);
    for (first, says) in [("  - **Step** 0.", "drawn"), ("  • Step 0.", "written")] {
        app.send_keys("RET");
        let state = until(app, "the plan the other way", |state| {
            let text = state["request"]["text"].as_str().unwrap_or_default();
            text.starts_with(first)
        });
        assert!(read(&state) >= read(&before), "{state}");
        line_says(app, says);
    }
}

/// A plan of several pages is approved once all of it was read (ADR 0182, "Reading"): before, `C-c y` and
/// `y` show what was not, `Y` grants nothing, and `C-u y` asks, naming how much that is. `a` on its line
/// goes to the composer and approves nothing, though all of it was read.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_plan_is_read_to_its_end_before_it_is_approved() {
    let flow = Flow::with("native-plan-read", &fake(), &stream());
    let long = (0..120).map(|n| format!("- **Step** {n}."));
    let long = long.collect::<Vec<_>>().join("\n\n");
    let asks = [
        ask(2, "ExitPlanMode", "p1", &plan(&long)),
        ask(3, "ExitPlanMode", "p2", &plan(&long)),
        ask(4, "ExitPlanMode", "p3", &plan("Tidy up.")),
    ];
    flow.scratch
        .write("asks.jsonl", format!("{}\n", asks.join("\n")).as_bytes());
    let mut app = sent(&flow);
    app.wait_for("the calls", |state| {
        state["buffer"]["name"] == "*claude: proj*" && text(state).contains("ExitPlanMode")
    });
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    flow.scratch.write("ask", b"");

    the_composers_chord_shows_what_is_left(&mut app);
    the_lines_keys_approve_nothing_unread(&mut app);
    ret_keeps_what_was_read(&mut app);
    let says = "Approve proj's plan, ";
    answer(&mut app, "C-u y");
    asked(&mut app, "the question of an unread plan", says);
    let state = app.state();
    let asks = state["prompts"][0]["prompt"].as_str().unwrap_or_default();
    assert!(
        asks.contains(&format!(" of its {ROWS} rows not read")),
        "{state}"
    );
    app.send_keys("n");
    app.wait_for("the question closed", |state| state["prompts"][0].is_null());

    // Read to its end, page by page, `a` writes and leaves it waiting, and `Y` approves it.
    app.send_keys("M-<");
    read_on(&mut app);
    assert_eq!(read(&app.state()), ROWS);
    answer(&mut app, "a");
    let state = app.wait_for("the composer, the plan waiting", in_composer);
    assert_eq!(state["request"]["plan"], true, "{state}");
    assert!(!flow.scratch.path().join("answers").exists(), "{state}");
    app.send_keys("C-c C-j");
    until(&mut app, "the plan's line again", super::request::on_line);
    answer(&mut app, "Y");
    app.wait_for("the plan approved", in_composer);

    // The next is approved unread, once `y` answered that question.
    flow.scratch.write("ask2", b"");
    plan_saying(&mut app, "the second plan", "Step 0.");
    begun(&mut app);
    answer(&mut app, "C-u y");
    asked(&mut app, "the question again", says);
    yes_after_quiet(&mut app);
    plan_saying(&mut app, "the third plan", "Tidy up.");
    allow(&mut app);
    let said = answers(&flow);
    assert_eq!(said[0]["behavior"], "allow");
    assert_eq!(said[0]["updatedPermissions"][0]["mode"], "acceptEdits");
    assert_eq!(
        said[1],
        json!({"behavior": "allow", "updatedInput": plan(&long)})
    );
    let _ = app.exchange("exit", None);
}
