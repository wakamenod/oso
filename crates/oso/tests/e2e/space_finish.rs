//! A space's finish (ADR 0275, section 4), with `git_agent`'s fake `claude`: a space holds two
//! worktrees, earlier sessions in each, one whose branch landed in `origin/main` with what git
//! ignores there, one with a commit on no remote; and a session of its own at work. `C-c a S f`
//! shows the plan: the landed one marked `x`, naming what its removal deletes, the other kept,
//! the busy session named. `y` asks once, naming it: `n` does nothing; `y` stops and archives
//! it, removes the landed worktree and keeps the other, and closes the space (the author's
//! answer to Q-b of step 5). `F` on the space's row of `*Spaces*` shows the plan too; `m`
//! turns the worktree whose commit is on no remote to removed and the landed one to kept (Q-c
//! (a)); `y` removes the first only, its branch kept, and the closed space's row says that it
//! kept a worktree (step 5b). The busy session's own `space_finish` shows the plan as its
//! request: `q` refuses it, and so does `n` to its question, which names the agent; after `m`
//! and `y` the call is answered at once, and the finish goes once the caller's turn ends (step
//! 6b).
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the plan's rows,
//! its question and its text have their own tests.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::git_agent::{FAKE, WORKING};
use super::harness::{App, emergency_dir};
use super::session_tools::{Bridge, DONE, run_in};
use super::sessions_tree::point_at;
use super::spaces::{echo, line_starting, show_readme, space, space_menu};
use super::worktrees::{Flow, asks, session_archived, terminal};

/// oso's state directory for an instance started in `cwd`: beside its emergency copies.
fn state_dir(cwd: &Path) -> PathBuf {
    emergency_dir(cwd)
        .parent()
        .expect("the emergency copies' directory has a parent")
        .to_path_buf()
}

/// Makes worktree `name` of the flow's repository on branch `name`, with a commit of its own.
fn worktree(flow: &Flow, name: &str) -> PathBuf {
    let path = flow.repo.join(format!(".claude/worktrees/{name}"));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let place = path.to_str().unwrap();
    flow.git(&flow.repo, &["worktree", "add", "-q", "-b", name, place]);
    flow.scratch.write(
        &format!("repo/.claude/worktrees/{name}/{name}.txt"),
        b"work\n",
    );
    flow.git(&path, &["add", &format!("{name}.txt")]);
    flow.git(&path, &["commit", "-q", "--no-gpg-sign", "-m", name]);
    fs::canonicalize(&path).unwrap()
}

/// An earlier oso's stopped session called `name` in each worktree: its space holds them.
fn remembered(flow: &Flow, sessions: &[(&str, &Path)]) {
    let state = state_dir(&flow.repo);
    fs::create_dir_all(&state).unwrap();
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).unwrap();
    let mut lines = String::new();
    for (n, (name, place)) in sessions.iter().enumerate() {
        let place = place.display();
        lines.push_str(&format!(
            r#"{{"id":"0000000{}-0000-4000-8000-000000000000","name":"{name}","directory":"{place}","root":"{place}","origin":"person","pinned":false,"archived":false,"changed":1794512815000}}"#,
            n + 1
        ));
        lines.push('\n');
    }
    let record = state.join("sessions");
    fs::write(&record, lines).unwrap();
    fs::set_permissions(&record, fs::Permissions::from_mode(0o600)).unwrap();
}

/// The session that is neither remembered one, if one is listed.
fn ours(state: &Value) -> Option<String> {
    (state["sessions"]["sessions"].as_array()?.iter())
        .filter_map(|row| row["name"].as_str())
        .find(|name| !["landed-work", "local-work"].contains(name))
        .map(str::to_owned)
}

/// Whether session `name` is in `state_is`, as the list shows it.
fn is(state: &Value, name: &str, state_is: &str) -> bool {
    (state["sessions"]["sessions"].as_array()).is_some_and(|rows| {
        rows.iter()
            .any(|row| row["name"] == name && row["state"] == state_is)
    })
}

/// The selected buffer's text.
fn text(app: &mut App) -> String {
    let text = app.call(
        "get-text",
        Some(serde_json::json!({ "start_row": 0, "rows": 60 })),
    );
    (text["rows"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}

/// [`space_of_two`], and a session of the space's own at work. Gives the instance, both
/// worktrees and the busy session's name.
fn space_at_work(flow: &Flow) -> (App, PathBuf, PathBuf, String) {
    let (mut app, landed, local) = space_of_two(flow);
    // A session of the space's own, at work.
    show_readme(&mut app);
    app.send_keys("C-c a c");
    let state = app.wait_for("its own session", |state| ours(state).is_some());
    let busy = ours(&state).unwrap();
    app.wait_for("idle", |state| is(state, &busy, "idle"));
    let working = format!("{}\n", WORKING.trim_end());
    flow.scratch.write("screen", working.as_bytes());
    app.wait_for("at work", |state| is(state, &busy, "working"));
    (app, landed, local, busy)
}

/// A space holding two worktrees, each with an earlier oso's stopped session: `landed`, whose
/// commit is in origin/main and where git ignores `.env`, and `local`, whose commit is on no
/// remote. Gives the instance and both worktrees.
fn space_of_two(flow: &Flow) -> (App, PathBuf, PathBuf) {
    // Landed: its commit is in origin/main, and git ignores its `.env`.
    let landed = worktree(flow, "landed");
    flow.git(&landed, &["push", "-q", "origin", "landed:main"]);
    flow.git(&flow.repo, &["fetch", "-q", "origin"]);
    flow.scratch
        .write("repo/.claude/worktrees/landed/.env", b"SECRET=1\n");
    // On this machine only: its commit is on no remote.
    let local = worktree(flow, "local");
    remembered(flow, &[("landed-work", &landed), ("local-work", &local)]);
    let (mut app, _) = flow.start();
    app.wait_for("the space of the repository, holding both", |state| {
        state["sessions"]["space"] == "repo"
            && session_archived(state, "landed-work") == Some(false)
            && session_archived(state, "local-work") == Some(false)
    });
    (app, landed, local)
}

/// `C-c a S f` from the README, then the plan's text once it is read.
fn plan(app: &mut App) -> String {
    show_readme(app);
    space_menu(app, "f");
    plan_read(app)
}

/// The plan's text, once `*finish: repo*` is selected and its plan read.
fn plan_read(app: &mut App) -> String {
    app.wait_for("the plan read", |state| {
        state["buffer"]["name"] == "*finish: repo*"
    });
    let mut plan = String::new();
    for _ in 0..200 {
        plan = text(app);
        if plan.contains("Then the space ") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    plan
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_space_s_finish_shows_its_plan_and_y_carries_it_out() {
    let flow = Flow::with_fake("space-finish", "", FAKE);
    let (mut app, landed, local, busy) = space_at_work(&flow);
    let plan = plan(&mut app);
    let (landed_at, local_at) = (landed.display(), local.display());
    assert!(
        plan.contains(&format!(
            "  x  {landed_at}  landed  merged (in origin/main)"
        )),
        "{plan}"
    );
    assert!(plan.contains("deletes what git ignores: .env"), "{plan}");
    assert!(
        plan.contains(&format!("  -  {local_at}  local  kept: not landed: ")),
        "{plan}"
    );
    assert!(
        plan.contains(&format!("1 busy (stopped first): {busy} (working)")),
        "{plan}"
    );

    // `n` does nothing.
    let question = format!(
        "Finish space \"repo\": stop busy sessions \"{busy}\" (working), remove 1 worktree, \
         archive 3 sessions"
    );
    let ask = |app: &mut App| {
        app.send_keys("y");
        app.wait_for("the question", |state| {
            asks(state).is_some_and(|asked| asked.starts_with(&question))
        });
    };
    ask(&mut app);
    app.send_keys("n");
    let state = app.wait_for("the question answered", |state| asks(state).is_none());
    assert!(is(&state, &busy, "working"));
    assert!(landed.exists());

    // `y` carries it out.
    ask(&mut app);
    app.send_keys("y");
    let state = app.wait_for("the space finished", |state| {
        echo(state).starts_with("Space repo finished: ")
    });
    assert_eq!(
        echo(&state),
        "Space repo finished: removed 1 worktree, kept 1 worktree; the space is closed"
    );
    assert!(!landed.exists(), "the landed worktree is removed");
    assert!(local.exists(), "the other is kept");
    assert!(space(&state, "repo").is_some_and(|s| s["archived"] == true));
    let state = app.wait_for(
        "its sessions archived, the busy one's terminal closed",
        |state| {
            [busy.as_str(), "landed-work", "local-work"]
                .iter()
                .all(|name| session_archived(state, name) == Some(true))
                && terminal(state, &format!("*claude: {busy}*")).is_none()
        },
    );
    assert!(is(&state, &busy, "stopped"));
    // The branch is kept.
    assert!(
        flow.git(&flow.repo, &["branch", "--list", "landed"])
            .contains("landed")
    );
    flow.exit_with(0);
}

/// `F` on the space's row of `*Spaces*`, `m` on both worktrees, then `y`: the one marked goes,
/// the one unmarked stays, and the closed space's row says so (ADR 0275, step 5b).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn f_shows_the_plan_and_m_turns_which_worktrees_a_finish_removes() {
    let flow = Flow::with_fake("space-finish-marks", "", FAKE);
    let (mut app, landed, local) = space_of_two(&flow);
    app.send_keys("C-c a s");
    let row = |state: &Value| {
        ["\u{25be}", "\u{25b8}"]
            .iter()
            .find_map(|fold| line_starting(state, &format!(" {fold} repo ")))
    };
    let state = app.wait_for("the space's row", |state| {
        state["buffer"]["name"] == "*Spaces*" && row(state).is_some()
    });
    point_at(&mut app, row(&state).unwrap());
    app.send_keys("F");
    let plan = plan_read(&mut app);
    let (landed_at, local_at) = (landed.display().to_string(), local.display().to_string());
    let plan = mark(
        &mut app,
        &plan,
        &format!("  -  {local_at}  local  kept: not landed"),
        "Marked: it is removed, its branch kept",
    );
    assert!(
        plan.contains(&format!(
            "  x  {local_at}  local  marked by you: not landed: "
        )),
        "{plan}"
    );
    let plan = mark(
        &mut app,
        &plan,
        &format!("  x  {landed_at}  landed  "),
        "Unmarked: it is kept",
    );
    assert!(
        plan.contains(&format!(
            "  -  {landed_at}  landed  kept: unmarked by you ("
        )),
        "{plan}"
    );

    app.send_keys("y");
    app.wait_for("the question", |state| {
        asks(state).is_some_and(|asked| {
            asked.starts_with(
                "Finish space \"repo\": remove 1 worktree (1 marked by you), archive 2 sessions",
            )
        })
    });
    app.send_keys("y");
    let state = app.wait_for("the space finished", |state| {
        echo(state).starts_with("Space repo finished: ")
    });
    assert_eq!(
        echo(&state),
        "Space repo finished: removed 1 worktree, kept 1 worktree; the space is closed"
    );
    assert!(!local.exists(), "the marked worktree is removed");
    assert!(landed.exists(), "the unmarked one is kept");
    assert!(
        flow.git(&flow.repo, &["branch", "--list", "local"])
            .contains("local")
    );

    closed_row_says(&mut app, "   \u{25a0} repo  1 worktree kept");
    flow.exit_with(0);
}

/// Puts point on the plan's line starting with `start` and sends `m`, then gives the plan once
/// the echo area says `said`.
fn mark(app: &mut App, plan: &str, start: &str, said: &str) -> String {
    let line = (plan.lines())
        .position(|line| line.starts_with(start))
        .unwrap_or_else(|| panic!("{start}: {plan}"));
    point_at(app, line);
    app.send_keys("m");
    app.wait_for(said, |state| echo(state) == said);
    text(app)
}

/// Opens `Archived spaces` in `*Spaces*` and waits for a row starting with `row`.
fn closed_row_says(app: &mut App, row: &str) {
    app.send_keys("C-c a s");
    let heading = " \u{25b8} Archived spaces \u{2500}";
    let state = app.wait_for("the closed spaces", |state| {
        line_starting(state, heading).is_some()
    });
    point_at(app, line_starting(&state, heading).unwrap());
    app.send_keys("TAB");
    app.wait_for(row, |state| line_starting(state, row).is_some());
}

/// An agent's `space_finish` of the space: the call's id, once its plan is shown and read.
fn agent_asks(app: &mut App, bridge: &mut Bridge) -> u64 {
    let id = bridge.call("space_finish", json!({ "space": "repo" }));
    plan_read(app);
    id
}

/// The busy session's own `space_finish`, the plan being the request (ADR 0275, Q6-2 (B)): `q`
/// refuses it, as `n` to its question does; `m` marks the plan as the person's own, and `y`
/// answers the call at once, as the space is the caller's, and finishes it once the caller's
/// turn ends, stopping and archiving it with the others.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_s_finish_is_a_plan_the_person_answers() {
    let flow = Flow::with_fake("space-finish-agent", "", FAKE);
    let (mut app, landed, local, busy) = space_at_work(&flow);
    let run = run_in(&flow, &flow.repo);
    let mut bridge = Bridge::start(&flow, &run);
    let (said, error) = bridge.tool("space_finish", json!({ "space": "nope" }));
    assert!(
        error && said.to_string().contains("no open space"),
        "{said}"
    );

    // `q` leaves the plan, refusing the call.
    let id = agent_asks(&mut app, &mut bridge);
    app.send_keys("q");
    let (said, error) = bridge.result(id);
    assert!(
        error && said.to_string().contains("left the plan unanswered"),
        "{said}"
    );

    // The question names the agent, and `n` refuses the call.
    let question = format!("Agent \"{busy}\" asks: Finish space \"repo\": ");
    let ask = |app: &mut App| {
        app.send_keys("y");
        app.wait_for("the agent's question", |state| {
            asks(state).is_some_and(|asked| asked.starts_with(&question))
        });
    };
    let id = agent_asks(&mut app, &mut bridge);
    ask(&mut app);
    app.send_keys("n");
    let (said, error) = bridge.result(id);
    assert!(error && said.to_string().contains("said no"), "{said}");
    assert!(landed.exists() && local.exists());

    own_finish_goes_once_its_turn_ends(&flow, &mut app, &mut bridge, (&landed, &local, &busy));
}

/// The person marks the worktree whose commit is on no remote and says `y`: the call is
/// answered at once, and nothing goes until the caller's turn ends.
fn own_finish_goes_once_its_turn_ends(
    flow: &Flow,
    app: &mut App,
    bridge: &mut Bridge,
    (landed, local, busy): (&Path, &Path, &str),
) {
    let id = agent_asks(app, bridge);
    let plan = text(app);
    mark(
        app,
        &plan,
        &format!("  -  {}  local  kept: not landed", local.display()),
        "Marked: it is removed, its branch kept",
    );
    app.send_keys("y");
    let question = format!("Agent \"{busy}\" asks: Finish space \"repo\": ");
    app.wait_for("the agent's question", |state| {
        asks(state).is_some_and(|asked| asked.starts_with(&question))
    });
    app.send_keys("y");
    let (said, error) = bridge.result(id);
    assert!(!error, "{said}");
    assert_eq!(said["finished"], false, "{said}");
    assert!(
        said["note"].as_str().unwrap().contains("End your turn now"),
        "{said}"
    );
    let rows = said["worktrees"].as_array().unwrap();
    assert!(
        rows.len() == 2 && rows.iter().all(|row| row["removed"] == true),
        "{said}"
    );
    assert!(
        landed.exists() && local.exists(),
        "nothing goes before its turn ends"
    );

    flow.scratch.write("screen", DONE.as_bytes());
    let state = app.wait_for("the space finished", |state| {
        echo(state).starts_with("Space repo finished: ")
    });
    assert_eq!(
        echo(&state),
        "Space repo finished: removed 2 worktrees; the space is closed"
    );
    assert!(!landed.exists() && !local.exists());
    app.wait_for("the caller archived", |state| {
        session_archived(state, busy) == Some(true)
    });
    flow.exit_with(0);
}
