//! An archived session brought back (ADR 0275, section 5): its terminal closed with the
//! archive, `A` on its row under `Archived` brings it back stopped in a new one, which `RET`
//! shows and an orchestrator's `session_resume` resumes; `r` there brings it back and resumes
//! it at once. A session that runs is left as it runs, and with `archive_closes_buffers = false`
//! its terminal stays the one it was.
//!
//! Must not depend on: the app's internals.

use super::*;
use crate::harness::App;
use crate::sessions_tree::point_at;
use crate::spaces::{line_starting, list};

/// The line of the row of `*Spaces*` after `from` that holds `text`.
fn row_after(state: &Value, from: usize, text: &str) -> Option<usize> {
    (list(state).lines().enumerate())
        .find(|(at, row)| *at > from && row.contains(text))
        .map(|(at, _)| at)
}

/// Selects `*Spaces*`, unless it is.
pub(crate) fn select_pane(app: &mut App) {
    if app.state()["buffer"]["name"] != "*Spaces*" {
        app.send_keys("C-c a C-u s");
    }
    app.wait_for("the pane selected", |state| {
        state["buffer"]["name"] == "*Spaces*"
    });
}

/// Point on session `name`'s row in the space, its repository's folder unfolded.
fn on_row(app: &mut App, name: &str) {
    const FOLDED: &str = "   \u{25b8} repo/";
    select_pane(app);
    let state = app.wait_for("its repository's folder", |state| {
        row_after(state, 0, name).is_some() || line_starting(state, FOLDED).is_some()
    });
    if let Some(folded) = line_starting(&state, FOLDED) {
        point_at(app, folded);
        app.send_keys("TAB");
    }
    let state = app.wait_for("its row", |state| row_after(state, 0, name).is_some());
    point_at(app, row_after(&state, 0, name).unwrap());
}

/// Point on session `name`'s row under `Archived`, in the selected `*Spaces*`, unfolded.
pub(crate) fn on_archived_row(app: &mut App, name: &str) {
    select_pane(app);
    const FOLDED: &str = " \u{25b8} Archived";
    const OPEN: &str = " \u{25be} Archived";
    let state = app.wait_for("the archived ones' heading", |state| {
        line_starting(state, FOLDED).is_some() || line_starting(state, OPEN).is_some()
    });
    if let Some(folded) = line_starting(&state, FOLDED) {
        point_at(app, folded);
        app.send_keys("TAB");
    }
    let state = app.wait_for("its row under Archived", |state| {
        line_starting(state, OPEN).is_some_and(|open| row_after(state, open, name).is_some())
    });
    let open = line_starting(&state, OPEN).unwrap();
    point_at(app, row_after(&state, open, name).unwrap());
}

/// How many terminals are called `name`, or begin as another of the same name would.
fn terminals_of(state: &Value, name: &str) -> usize {
    (state["terminals"].as_array().into_iter().flatten())
        .filter(|terminal| {
            (terminal["name"].as_str())
                .is_some_and(|it| it.starts_with(&format!("*claude: {name}")))
        })
        .count()
}

/// Whether session `name` is back: not archived, stopped, in one terminal, which says so.
fn back(state: &Value, name: &str) -> bool {
    session_archived(state, name) == Some(false)
        && terminals_of(state, name) == 1
        && terminal(state, &format!("*claude: {name}*"))
            .is_some_and(|terminal| terminal["ended"] == "stopped: session-resume to continue")
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_archived_session_comes_back_with_a_terminal_by_a_and_by_r() {
    let spaces = PrivateRoot::new("brought-back");
    let config = format!(
        "agents_start_without_asking = true\nagents_start_limit = 4\n\n[spaces]\nroot = \"{}\"\n",
        spaces.0.display()
    );
    let flow = Flow::with_fake("brought-back", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);
    let (id, run) = worker(&flow, &mut bridge, "wa", None);
    stop(&flow, &mut bridge, &run, "wa");
    archive_of(&mut bridge, "wa");
    let closed = |state: &Value| {
        session_archived(state, "wa") == Some(true) && terminals_of(state, "wa") == 0
    };
    app.wait_for("its terminal closed with the archive", closed);

    // `A`: back, stopped, in a new terminal; nothing ran.
    on_archived_row(&mut app, "wa");
    app.send_keys("A");
    app.wait_for("back, stopped, in a terminal", |state| back(state, "wa"));
    assert_eq!(resumes_of(&flow, &id), 0);

    // `RET` on its row shows it.
    on_row(&mut app, "wa");
    app.send_keys("RET");
    app.wait_for("its terminal shown", |state| {
        state["buffer"]["name"] == "*claude: wa*"
    });

    // An orchestrator resumes it, as any stopped one.
    let (resumed, error) = bridge.tool_when_free("session_resume", &json!({ "session": "wa" }));
    assert!(!error, "{resumed}");
    let again = resumed_run(&flow, &id);
    assert_eq!(terminals_of(&app.state(), "wa"), 1);

    // Archived once more: `r` on its row brings it back and resumes it.
    select_pane(&mut app);
    stop(&flow, &mut bridge, &again, "wa");
    archive_of(&mut bridge, "wa");
    app.wait_for("its terminal closed again", closed);
    on_archived_row(&mut app, "wa");
    app.send_keys("r");
    let deadline = Instant::now() + DEADLINE;
    while resumes_of(&flow, &id) < 2 {
        assert!(Instant::now() < deadline, "r resumed nothing");
        thread::sleep(Duration::from_millis(100));
    }
    app.wait_for("it runs, in one terminal", |state| {
        session_archived(state, "wa") == Some(false)
            && terminals_of(state, "wa") == 1
            && terminal(state, "*claude: wa*").is_some_and(|t| t["running"] == true)
    });

    // A row that runs: `A` archives it, `A` again brings it back, and it runs on as it was.
    select_pane(&mut app);
    on_row(&mut app, "wa");
    app.send_keys("A");
    app.wait_for("archived while it runs", |state| {
        session_archived(state, "wa") == Some(true)
    });
    on_archived_row(&mut app, "wa");
    app.send_keys("A");
    app.wait_for("back, and it runs on", |state| {
        session_archived(state, "wa") == Some(false)
            && terminals_of(state, "wa") == 1
            && terminal(state, "*claude: wa*").is_some_and(|t| t["running"] == true)
    });
    assert_eq!(resumes_of(&flow, &id), 2, "nothing was started again");
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_archived_session_whose_terminal_stayed_keeps_it() {
    let spaces = PrivateRoot::new("brought-back-kept");
    let config = format!(
        "archive_closes_buffers = false\nagents_start_without_asking = true\n\n[spaces]\nroot = \"{}\"\n",
        spaces.0.display()
    );
    let flow = Flow::with_fake("brought-back-kept", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);
    let (id, run) = worker(&flow, &mut bridge, "wa", None);
    stop(&flow, &mut bridge, &run, "wa");
    let buffer = |state: &Value| {
        (state["buffers"].as_array().into_iter().flatten())
            .find(|buffer| buffer["name"] == "*claude: wa*")
            .map(|buffer| buffer["id"].clone())
    };
    let before = buffer(&app.state()).expect("its terminal's buffer");
    archive_of(&mut bridge, "wa");
    on_archived_row(&mut app, "wa");
    app.send_keys("A");
    let state = app.wait_for("back, in one terminal", |state| back(state, "wa"));
    assert_eq!(buffer(&state), Some(before), "the buffer it had");
    assert_eq!(resumes_of(&flow, &id), 0);
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_brings_back_an_archived_session_by_resuming_it() {
    let spaces = PrivateRoot::new("brought-back-tool");
    let config = format!(
        "agents_start_without_asking = true\nagents_start_limit = 4\n\n[spaces]\nroot = \"{}\"\n",
        spaces.0.display()
    );
    let flow = Flow::with_fake("brought-back-tool", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);
    let (id, run) = worker(&flow, &mut bridge, "wa", None);
    let closed = |state: &Value| {
        session_archived(state, "wa") == Some(true) && terminals_of(state, "wa") == 0
    };
    stop(&flow, &mut bridge, &run, "wa");
    archive_of(&mut bridge, "wa");
    app.wait_for("its terminal closed with the archive", closed);

    // No buffer has its worktree open: the space's trusted repository, and git, say it goes
    // without asking.
    let (resumed, error) = bridge.tool("session_resume", json!({ "session": "wa" }));
    assert!(!error, "{resumed}");
    assert_eq!(resumed["asked"], false, "{resumed}");
    assert!(
        (resumed["note"].as_str()).is_some_and(|note| note.contains("brought back")),
        "{resumed}"
    );
    let run = resumed_run(&flow, &id);
    let state = app.wait_for("back, and it runs", |state| {
        session_archived(state, "wa") == Some(false) && terminals_of(state, "wa") == 1
    });
    assert_eq!(state["prompts"], json!([]), "nobody was asked");
    app.wait_for("what it brought back is said", |state| {
        state["echo"].as_str().is_some_and(|echo| {
            echo.contains("brought back archived session \"wa\"")
                && echo.ends_with("without asking")
        })
    });

    // The person archived it, and another process runs its conversation: refused, no fork
    // offered, and it is archived as it was.
    stop(&flow, &mut bridge, &run, "wa");
    on_row(&mut app, "wa");
    app.send_keys("A");
    app.wait_for("its terminal closed again", closed);
    let mut other = live_elsewhere(&flow.home, &id, "wa");
    let (said, error) = bridge.tool("session_resume", json!({ "session": "wa" }));
    assert!(
        error && said.to_string().contains("stop it there first"),
        "{said}"
    );
    let state = app.wait_for("archived again, its terminal closed", closed);
    assert_eq!(state["prompts"], json!([]), "no fork is offered");
    assert_eq!(resumes_of(&flow, &id), 1, "nothing ran");
    let _ = other.kill();
    let _ = other.wait();

    // Asked, the question says that it is archived; `y` brings it back and resumes it.
    app.run_command("agent-starts-ask", None).unwrap();
    let call = bridge.call("session_resume", json!({ "session": id }));
    let question = answer(&mut app, &bridge, "y");
    assert!(
        question.contains("bring back archived session \"wa\" and resume it in"),
        "{question}"
    );
    let (resumed, error) = bridge.result(call);
    assert!(!error, "{resumed}");
    assert_eq!(resumed["asked"], true, "{resumed}");
    let deadline = Instant::now() + DEADLINE;
    while resumes_of(&flow, &id) < 2 {
        assert!(Instant::now() < deadline, "y resumed nothing");
        thread::sleep(Duration::from_millis(100));
    }
    let resume = format!("--resume={id}");
    let run = (runs(&flow).into_iter())
        .find(|it| it.pid != run.pid && it.args.contains(&resume))
        .expect("the second resume");

    // `n` leaves it archived, with no terminal.
    stop(&flow, &mut bridge, &run, "wa");
    archive_of(&mut bridge, "wa");
    app.wait_for("its terminal closed once more", closed);
    let call = bridge.call("session_resume", json!({ "session": id }));
    answer(&mut app, &bridge, "n");
    let (said, error) = bridge.result(call);
    assert!(error && said.to_string().contains("refused"), "{said}");
    assert!(closed(&app.state()), "it stays archived");
    assert_eq!(resumes_of(&flow, &id), 2, "nothing ran");
    flow.exit_with(0);
}
