//! An archived native session brought back (ADR 0275, section 5): its transcript and composer
//! closed with the archive, `A` on its row under `Archived` brings both back, stopped; `r`
//! there resumes it natively, and on an archived row brings it back first.
//!
//! Must not depend on: the app's internals.

use serde_json::Value;

use super::super::super::sessions_tree::point_at;
use super::super::super::spaces::list;
use super::super::super::worktrees::session_archived;
use super::resume::spoken_and_stopped;
use super::{Flow, tracked};
use crate::harness::App;
use crate::space_tools::brought_back::{on_archived_row, select_pane};

/// How many composers the session has. `get-state` lists no transcript among the buffers.
fn composers(state: &Value) -> usize {
    (state["buffers"].as_array().into_iter().flatten())
        .filter(|buffer| {
            (buffer["name"].as_str()).is_some_and(|name| name.starts_with("*compose: proj"))
        })
        .count()
}

/// Point on the stopped session's row, in the selected `*Spaces*`.
fn on_stopped_row(app: &mut App) {
    select_pane(app);
    let stopped = |state: &Value| list(state).lines().position(|row| row.contains("stopped"));
    let state = app.wait_for("its row", |state| stopped(state).is_some());
    point_at(app, stopped(&state).unwrap());
}

/// `A` on the stopped session's row archives it, and its buffers close.
fn archive(app: &mut App) {
    on_stopped_row(app);
    app.send_keys("A");
    app.wait_for("archived, its buffers closed", |state| {
        session_archived(state, "proj") == Some(true) && composers(state) == 0
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_archived_native_session_comes_back_with_its_buffers_by_a_and_by_r() {
    let flow = Flow::new("native-brought-back");
    let mut app = spoken_and_stopped(&flow);
    archive(&mut app);
    on_archived_row(&mut app, "proj");
    app.send_keys("A");
    app.wait_for("back, stopped, with one composer", |state| {
        session_archived(state, "proj") == Some(false)
            && composers(state) == 1
            && tracked(state) == "stopped"
    });
    // `RET` on its row shows its transcript.
    on_stopped_row(&mut app);
    app.send_keys("RET");
    app.wait_for("its transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });

    // Archived once more, `r` on its row brings it back and resumes it natively.
    archive(&mut app);
    on_archived_row(&mut app, "proj");
    app.send_keys("r");
    let args = flow.wait_for_file("run.2");
    assert!(args.contains("arg --resume="), "{args}");
    assert!(args.contains("arg --input-format=stream-json"), "{args}");
    app.wait_for("it runs, with one composer", |state| {
        session_archived(state, "proj") == Some(false)
            && composers(state) == 1
            && tracked(state) != "stopped"
    });
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
