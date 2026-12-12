//! `M`, moving a worktree to another space (ADR 0275, step 9), with `git_agent`'s fake
//! `claude`. A worktree on branch `billing/tax`, with an earlier oso's stopped session in it,
//! is in the repository's space; a space `Billing` is made, and the worktree's row says it may
//! be that space's. `M` on a space's row says it moves only a worktree. `M` on the worktree's
//! row opens the prompt holding `Billing`; `RET` moves the worktree there with its session,
//! which is then in `Billing`. Resumed, the session runs, and `M` again is refused until it is
//! stopped.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the prompt's
//! command, the pull requests' move and the row's mark have their own tests.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::git_agent::FAKE;
use super::harness::{App, emergency_dir};
use super::sessions_tree::point_at;
use super::spaces::{PrivateRoot, answer, echo, line_starting, list, show_readme};
use super::worktrees::{Flow, asks};

/// Makes worktree `tax` of the flow's repository, on branch `billing/tax`.
fn worktree(flow: &Flow) -> PathBuf {
    let path = flow.repo.join(".claude/worktrees/tax");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let place = path.to_str().unwrap();
    flow.git(
        &flow.repo,
        &["worktree", "add", "-q", "-b", "billing/tax", place],
    );
    fs::canonicalize(&path).unwrap()
}

/// An earlier oso's stopped session `tax-work` in `place`: the repository's space holds it.
fn remembered(flow: &Flow, place: &Path) {
    let state = emergency_dir(&flow.repo)
        .parent()
        .expect("the emergency copies' directory has a parent")
        .to_path_buf();
    fs::create_dir_all(&state).unwrap();
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).unwrap();
    let place = place.display();
    let line = format!(
        r#"{{"id":"00000001-0000-4000-8000-000000000000","name":"tax-work","directory":"{place}","root":"{place}","origin":"person","pinned":false,"archived":false,"changed":1794512815000}}"#
    );
    let record = state.join("sessions");
    fs::write(&record, format!("{line}\n")).unwrap();
    fs::set_permissions(&record, fs::Permissions::from_mode(0o600)).unwrap();
}

/// The hosted session `tax-work` as the dev state lists it.
fn tax_work(state: &Value) -> Option<&Value> {
    (state["sessions"]["sessions"].as_array()?.iter()).find(|s| s["name"] == "tax-work")
}

/// The first row of `*Spaces*` that holds `text`.
fn row_with(state: &Value, text: &str) -> Option<usize> {
    list(state).lines().position(|row| row.contains(text))
}

/// The worktree's row, if it is marked as maybe space Billing's: the tag is cut in its middle to
/// the pane's width, as `tax  billing/tax, b…illing?`, its start and its end kept.
fn marked(state: &Value) -> Option<usize> {
    let marked = |row: &str| row.contains("tax  billing/tax, b") && row.contains("illing?");
    list(state).lines().position(marked)
}

/// `*Spaces*`, its row holding `text` at point once it is there.
fn point_at_row(app: &mut App, text: &str) {
    if app.state()["buffer"]["name"] != "*Spaces*" {
        app.send_keys("C-c a s");
    }
    let state = app.wait_for(&format!("the row with {text}"), |state| {
        state["buffer"]["name"] == "*Spaces*" && row_with(state, text).is_some()
    });
    point_at(app, row_with(&state, text).unwrap());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_worktree_moves_to_the_space_its_branch_names_with_its_session() {
    let root = PrivateRoot::new("worktree-move-root");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", root.0.display());
    let flow = Flow::with_fake("worktree-move", &config, FAKE);
    let tax = worktree(&flow);
    remembered(&flow, &tax);
    let (mut app, _) = flow.start();
    app.wait_for("the session, in the repository's space", |state| {
        tax_work(state).is_some_and(|s| s["space"] == "repo")
    });

    // A space Billing: the worktree's row says it may be that space's.
    show_readme(&mut app);
    app.send_keys("C-c a O");
    answer(&mut app, "Describe the space:", "Billing");
    app.wait_for("Billing in front", |state| {
        state["sessions"]["space"] == "billing"
    });
    app.send_keys("C-c a s");
    let state = app.wait_for("the repository's space, folded behind", |state| {
        state["buffer"]["name"] == "*Spaces*" && line_starting(state, " ▸ repo").is_some()
    });
    point_at(&mut app, line_starting(&state, " ▸ repo").unwrap());
    app.send_keys("TAB");
    app.wait_for("the worktree's row, marked", |state| {
        marked(state).is_some()
    });

    // Off a worktree's row, `M` says what it moves.
    point_at_row(&mut app, " Billing ─");
    app.send_keys("M");
    app.wait_for("the refusal", |state| {
        echo(state) == "M moves a worktree: on a linked worktree's row"
    });

    // On it, the prompt holds Billing, and `RET` moves the worktree with its session.
    point_at_row(&mut app, "tax  billing/tax");
    app.send_keys("M");
    app.wait_for("the prompt, holding Billing", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("Move worktree to space:"))
            && state["prompts"][0]["text"] == "Billing"
    });
    app.send_keys("RET");
    let state = app.wait_for("moved", |state| {
        echo(state) == "Worktree tax moved to space Billing, with 1 session"
    });
    assert_eq!(tax_work(&state).unwrap()["space"], "Billing", "{state}");
    assert!(marked(&state).is_none(), "{}", list(&state));

    // Resumed, it runs: `M` is refused. Its row is under the worktree's, folded.
    point_at_row(&mut app, "tax  billing/tax");
    app.send_keys("TAB");
    point_at_row(&mut app, "tax-work");
    app.send_keys("r");
    app.wait_for("the session running", |state| {
        tax_work(state).is_some_and(|s| s["state"] != "stopped")
    });
    point_at_row(&mut app, "tax  billing/tax");
    app.send_keys("M");
    app.wait_for("refused while it runs", |state| {
        echo(state) == "Worktree tax has a session running: stop it first"
    });
    flow.exit_with(0);
}
