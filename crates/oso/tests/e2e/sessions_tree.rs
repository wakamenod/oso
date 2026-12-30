//! The tree of `*Spaces*` (ADR 0131, step 2), with worktree sessions' trusted repository and
//! fake `claude`: the project, its main checkout and the session in it; a worktree made with
//! git outside oso is counted as one with no session once the sessions worker sees it, and listed
//! after `TAB`; an external session in it has one row with it, and one elsewhere is in `Other
//! projects`; `s` shows the list by state and back; a repository git cannot list shows its
//! worktrees once it is made good. Step 2b's keys: `n` to a worktree, `RET`
//! on it, `c` and `w` there, and a click on the list that was not selected. Step 3's width:
//! `[sessions] pane_width`, `<` and `>`.
//!
//! Must not depend on: the app's internals, or what the tree's own tests cover: its order,
//! its folds and its faces.

use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
use serde_json::{Value, json};

use super::worktrees::Flow;
use crate::harness::App;

/// The list's text, as the dev state gives it.
fn list(state: &Value) -> String {
    state["sessions"]["list"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// Whether the list has a row that starts, past its indent, with `start`.
fn has_row(state: &Value, start: &str) -> bool {
    (list(state).lines()).any(|row| row.trim_start().starts_with(start))
}

/// The row of the project's space, with that of its main checkout and the session in it, which
/// are one (ADR 0140, "A calm pane, as amended").
fn has_main(state: &Value) -> bool {
    has_row(state, "▾ repo") && list(state).lines().any(called("main"))
}

/// The row point is on, in the selected buffer.
pub(super) fn point_row(state: &Value) -> usize {
    state["cursor"]["row"]
        .as_u64()
        .and_then(|row| usize::try_from(row).ok())
        .expect("a cursor row")
}

/// Moves point in `*Spaces*`, which is selected, to line `target` with `n` and `p`, a row
/// at a time, as a person would.
pub(crate) fn point_at(app: &mut App, target: usize) {
    let mut at = point_row(&app.state());
    while at != target {
        let down = at < target;
        app.send_keys(if down { "n" } else { "p" });
        let state = app.wait_for("point on the next row", |state| {
            let row = point_row(state);
            if down { row > at } else { row < at }
        });
        at = point_row(&state);
        assert!(
            if down { at <= target } else { at >= target },
            "point passed line {target}: {}",
            list(&state)
        );
    }
}

/// A process that runs for a minute, for a registry entry to name.
fn sleeper() -> oso_platform::process::Child {
    spawn(&Spawn {
        executable: &Executable::absolute("/bin/sleep").unwrap(),
        args: &["60".into()],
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
    })
    .unwrap()
}

/// The external session in worktree `side`, on one row with it.
fn shown_with_its_worktree(app: &mut App) {
    app.wait_for("the external session and its worktree", |state| {
        has_row(state, "○  side  outside") && !has_row(state, "▸  1 other worktree")
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_tree_shows_the_project_its_worktrees_and_their_sessions() {
    let flow = Flow::new("sessions-tree", "");
    let (mut app, _) = flow.start();
    app.send_keys("C-c a c");
    app.wait_for("the project and its main checkout", has_main);

    // A worktree made with git, outside oso: listed again once the worker sees it.
    let side = flow.repo.join(".claude").join("worktrees").join("side");
    fs::create_dir_all(side.parent().unwrap()).unwrap();
    let side_text = side.to_str().unwrap();
    flow.git(
        &flow.repo,
        &["worktree", "add", "-q", "-b", "side-branch", side_text],
    );
    app.wait_for("the new worktree, counted", |state| {
        has_row(state, "▸  1 other worktree")
    });

    // An external session in it, and one elsewhere.
    let mut sleeper = sleeper();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let registry = flow.home.join(".claude").join("sessions");
    fs::create_dir_all(&registry).unwrap();
    let elsewhere = flow.scratch.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let entry = |dir: &std::path::Path, name: &str| {
        format!(
            r#"{{"pid":{},"cwd":"{}","startedAt":{now},"name":"{name}","kind":"interactive","status":"idle"}}"#,
            sleeper.id(),
            dir.display()
        )
    };
    fs::write(
        registry.join(format!("{}.json", sleeper.id())),
        entry(&side, "helper"),
    )
    .unwrap();
    shown_with_its_worktree(&mut app);
    fs::write(
        registry.join(format!("{}.json", sleeper.id())),
        entry(&elsewhere, "far"),
    )
    .unwrap();
    app.wait_for("the session elsewhere in Other projects", |state| {
        has_row(state, "▸ Other projects") && !has_row(state, "○  far")
    });

    // `s` in the list: by state, and back to the tree.
    select_list(&mut app);
    app.send_keys("s");
    app.wait_for("by state", |state| {
        has_row(state, "▾ Idle") || has_row(state, "▾ Working")
    });
    app.send_keys("s");
    app.wait_for("the tree again", |state| has_row(state, "▾ repo"));

    let _ = sleeper.kill();
    let _ = sleeper.wait();
    flow.exit_with(0);
}

/// Selects `*Spaces*` with `C-c a o`, from the tree's window.
fn select_list(app: &mut App) -> Value {
    app.send_keys("C-c a o");
    app.wait_for("the list selected", |state| {
        state["buffer"]["name"] == "*Spaces*"
    })
}

/// The line of the list's first row that `wanted` takes.
fn line_of(state: &Value, wanted: impl Fn(&str) -> bool) -> usize {
    list(state)
        .lines()
        .position(wanted)
        .unwrap_or_else(|| panic!("no such row: {}", list(state)))
}

/// A row called `name`, past its mark.
fn called(name: &str) -> impl Fn(&str) -> bool + '_ {
    move |row: &str| {
        let past = row.trim_start().split_once("  ");
        past.and_then(|(_, rest)| rest.strip_prefix(name))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with("  "))
    }
}

/// A left click on column `column` of line `line` of the side window's text.
fn click(app: &mut App, line: usize, column: u64) {
    let state = app.state();
    let side = &state["sessions"]["side"];
    let area = state["windows"]
        .as_array()
        .and_then(|windows| windows.iter().find(|w| w["id"] == *side))
        .map(|window| window["area"].clone())
        .expect("the side window");
    let at = json!({
        "row": area["row"].as_u64().unwrap() + u64::try_from(line).unwrap(),
        "column": area["column"].as_u64().unwrap() + column,
    });
    app.call("mouse", Some(json!({ "press": "left", "at": at })));
    app.call("mouse", Some(json!({ "release": "left", "at": at })));
}

/// The first prompt's label and text.
fn prompt(state: &Value) -> (String, String) {
    let first = &state["prompts"][0];
    let text = |key: &str| first[key].as_str().unwrap_or_default().to_owned();
    (text("prompt"), text("text"))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_repository_git_cannot_list_shows_its_worktrees_once_it_is_made_good() {
    let flow = Flow::new("sessions-tree-broken", "");
    let side = flow.scratch.path().join("side");
    let side = side.to_str().unwrap();
    flow.git(
        &flow.repo,
        &["worktree", "add", "-q", "-b", "side-branch", side],
    );
    let (git, aside) = (flow.repo.join(".git"), flow.scratch.path().join("aside"));
    fs::rename(&git, &aside).unwrap();
    fs::create_dir(&git).unwrap();
    let (mut app, _) = flow.start();
    app.send_keys("C-c a c");
    app.wait_for("the project and its main checkout", |state| {
        has_row(state, "▾ repo")
    });
    // Time for the listing to fail, again and again if it were asked for at once: nothing on the
    // screen says so.
    std::thread::sleep(Duration::from_secs(3));
    assert!(!has_row(&app.state(), "▸  1 other worktree"));

    fs::remove_dir(&git).unwrap();
    fs::rename(&aside, &git).unwrap();
    app.wait_for("its other worktree, counted", |state| {
        has_row(state, "▸  1 other worktree")
    });
    flow.exit_with(0);
    // Asked when it first showed and for each reason since: not again at once after each failure,
    // some 45 times a second.
    let log = app.stop_and_read_log();
    let failed = log.matches("the tree's worktrees were not listed").count();
    assert!((1..=6).contains(&failed), "it failed {failed} times");
}

/// `TAB` on the count of the worktrees with no session lists `side`; `RET` on its row, where no
/// session is, opens `C-x C-f`'s prompt in it; `c` starts a session there, which has one row with
/// it.
fn keys_on_a_new_worktree(app: &mut App) {
    let state = select_list(app);
    // The space's row, the first, under a blank one (ADR 0140).
    point_at(app, 1);
    let others = line_of(&state, |row| {
        row.trim_start().starts_with("▸  1 other worktree")
    });
    app.send_keys("M-n");
    app.wait_for("point on the worktrees with no session", |state| {
        point_row(state) == others
    });
    app.send_keys("TAB");
    let state = app.wait_for("side listed", |state| {
        list(state).lines().any(called("side"))
    });
    point_at(app, line_of(&state, called("side")));
    app.send_keys("RET");
    let state = app.wait_for("the file prompt", |state| prompt(state).0 == "Find file:");
    assert!(prompt(&state).1.ends_with("side/"), "{:?}", prompt(&state));
    app.send_keys("C-g");
    app.wait_for("no prompt", |state| {
        state["prompts"].as_array().is_none_or(Vec::is_empty)
    });
    app.send_keys("c");
    app.wait_for("a session in side, on its row", |state| {
        !has_row(state, "▾  1 other worktree") && list(state).lines().any(called("side"))
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_trees_keys_and_clicks_start_and_enter_worktrees() {
    let flow = Flow::new("sessions-tree-keys", "");
    let (mut app, _) = flow.start();
    app.send_keys("C-c a c");
    app.wait_for("the project and its main checkout", has_main);
    let side = flow.repo.join(".claude").join("worktrees").join("side");
    fs::create_dir_all(side.parent().unwrap()).unwrap();
    flow.git(
        &flow.repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "side-branch",
            side.to_str().unwrap(),
        ],
    );
    app.wait_for("the new worktree, counted", |state| {
        has_row(state, "▸  1 other worktree")
    });
    keys_on_a_new_worktree(&mut app);

    // `RET` on side now enters its space, the session's terminal in front.
    let state = select_list(&mut app);
    point_at(&mut app, line_of(&state, called("side")));
    app.send_keys("RET");
    app.wait_for("side's space", |state| {
        state["buffer"]["name"] == "*claude: side*"
    });

    // `w` on side reads a branch of the repository.
    let state = select_list(&mut app);
    point_at(&mut app, line_of(&state, called("side")));
    app.send_keys("w");
    app.wait_for("the branch prompt", |state| {
        prompt(state).0 == "Worktree branch:"
    });
    app.send_keys("C-g");

    // A click on the list, not selected, selects it and moves point there (ADR 0140, Q5); a
    // second click shows the main checkout's session, and a click on the space's fold mark
    // folds it, selected or not.
    app.send_keys("C-x o");
    let state = app.wait_for("the tree's window", |state| {
        state["buffer"]["name"] != "*Spaces*"
    });
    let at = line_of(&state, called("main"));
    click(&mut app, at, 10);
    let state = app.wait_for("the list selected by the click", |state| {
        state["buffer"]["name"] == "*Spaces*"
    });
    assert_eq!(point_row(&state), at, "{}", list(&state));
    click(&mut app, at, 10);
    app.wait_for("the main session shown", |state| {
        state["buffer"]["name"] == "*claude: repo*"
    });
    click(
        &mut app,
        line_of(&state, |row| row.starts_with(" ▾ repo")),
        1,
    );
    app.wait_for("the project folded", |state| has_row(state, "▸ repo"));
    flow.exit_with(0);
}

/// The columns of the side window's text.
fn side_columns(state: &Value) -> Option<u64> {
    let side = &state["sessions"]["side"];
    state["windows"]
        .as_array()?
        .iter()
        .find(|window| window["id"] == *side)?["columns"]
        .as_u64()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_pane_starts_at_pane_width_and_takes_4_columns_a_step_down_to_24() {
    let flow = Flow::new("sessions-tree-width", "pane_width = 30\n");
    let (mut app, _) = flow.start();
    app.send_keys("C-c a c");
    app.wait_for("the pane at pane_width", |state| {
        side_columns(state) == Some(30)
    });
    select_list(&mut app);
    app.send_keys(">");
    app.wait_for("4 columns wider", |state| {
        side_columns(state) == Some(34) && state["echo"].as_str() == Some("*Spaces*: 34 columns")
    });
    // Three steps narrower, kept at the narrowest.
    app.send_keys("C-u 3 <");
    app.wait_for("at 24", |state| side_columns(state) == Some(24));
    app.send_keys("<");
    app.wait_for("said to be the narrowest", |state| {
        state["echo"].as_str() == Some("*Spaces* is at its narrowest, 24 columns")
    });
    assert_eq!(side_columns(&app.state()), Some(24));
    flow.exit_with(0);
}
