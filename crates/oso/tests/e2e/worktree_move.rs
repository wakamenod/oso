//! `M`, moving a worktree to another space (ADR 0275, step 9), with `git_agent`'s fake
//! `claude`. A worktree on branch `billing/tax`, with an earlier oso's stopped session in it,
//! is in the repository's space; a space `Billing` is made. `M` on a space's row says it moves
//! only a worktree. `M` on the worktree's row, which says nothing of `Billing` as its session's
//! row too (ADR 0140, as amended), opens the prompt holding `Billing`; `RET` moves the worktree
//! there with its session, which is then in `Billing`. Resumed, the session runs, and `M` again
//! is refused until it is stopped. The worktree and the session are one row (ADR 0140, "A calm
//! pane, as amended"): `k` on it stops the session and `A` archives it, each saying so, and the
//! worktree stays.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the prompt's
//! command, the pull requests' move and the row's mark have their own tests.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::git_agent::FAKE;
use super::harness::{App, emergency_dir};
use super::sessions_tree::point_at;
use super::spaces::{PrivateRoot, answer, channel_on, echo, folded_row, list, show_readme};
use super::worktrees::{Flow, asks, terminal};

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

/// What the row the worktree `tax` shares with its session holds: its name alone, which no
/// other row's has.
const TAX: &str = "  tax ";

/// The hosted session `tax-work` as the dev state lists it.
fn tax_work(state: &Value) -> Option<&Value> {
    (state["sessions"]["sessions"].as_array()?.iter()).find(|s| s["name"] == "tax-work")
}

/// The first row of `*Spaces*` that holds `text`.
fn row_with(state: &Value, text: &str) -> Option<usize> {
    list(state).lines().position(|row| row.contains(text))
}

/// `*Spaces*`, its row holding `text` at point once it is there.
fn point_at_row(app: &mut App, text: &str) {
    if app.state()["buffer"]["name"] != "*Spaces*" {
        app.send_keys("C-c a o");
    }
    let state = app.wait_for(&format!("the row with {text}"), |state| {
        state["buffer"]["name"] == "*Spaces*" && row_with(state, text).is_some()
    });
    point_at(app, row_with(&state, text).unwrap());
}

/// `M` on the worktree's row, until its prompt holds `Billing`. The row shows before the
/// repository's listing says the worktree's branch, which names the space, and the row no longer
/// says when it does (ADR 0140, as amended): so `C-g` and `M` again until then.
fn offers_billing(app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        point_at_row(app, TAX);
        app.send_keys("M");
        let state = app.wait_for("the prompt", |state| {
            asks(state).is_some_and(|prompt| prompt.starts_with("Move worktree to space:"))
        });
        if state["prompts"][0]["text"] == "Billing" {
            return;
        }
        assert!(Instant::now() < deadline, "the prompt never held Billing");
        app.send_keys("C-g");
        app.wait_for("the prompt gone", |state| asks(state).is_none());
        thread::sleep(Duration::from_millis(200));
    }
}

/// `k`, then `A`, on the row the worktree `tax` shares with its session: the session is stopped,
/// then archived, and the worktree stays.
fn stopped_then_archived(app: &mut App, tax: &Path) {
    // Not before its program runs, when there is nothing to stop.
    app.wait_for("the session idle, its program up", |state| {
        tax_work(state).is_some_and(|s| s["state"] == "idle")
            && terminal(state, "*claude: tax-work*")
                .and_then(|terminal| terminal["rows"].as_array())
                .is_some_and(|rows| rows.iter().any(|row| row == "fake ready"))
    });
    app.send_keys("k");
    app.wait_for("the session stopped", |state| {
        echo(state) == "Session tax-work stopped, its worktree kept: r on its row resumes it"
            && tax_work(state).is_some_and(|s| s["state"] == "stopped")
    });
    point_at_row(app, TAX);
    app.send_keys("A");
    let state = app.wait_for("the session archived", |state| {
        echo(state)
            == "Session tax-work archived, its worktree kept: A on it in Archived brings it back"
            && row_with(state, TAX).is_none()
    });
    assert!(tax.is_dir(), "the worktree stays");
    assert!(
        row_with(&state, "▸  1 other worktree").is_some(),
        "{}",
        list(&state)
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_worktree_moves_to_the_space_its_branch_names_with_its_session() {
    let root = PrivateRoot::new("worktree-move-root");
    // Named here: what `claude` makes of the name would be said over what the keys say.
    let config = format!(
        "\n[spaces]\nroot = \"{}\"\nnaming = \"local\"\n",
        root.0.display()
    );
    let flow = Flow::with_fake("worktree-move", &config, FAKE);
    let tax = worktree(&flow);
    remembered(&flow, &tax);
    let (mut app, _) = flow.start();
    app.wait_for("the session, in the repository's space", |state| {
        tax_work(state).is_some_and(|s| s["space"] == "repo")
    });

    // A space Billing.
    show_readme(&mut app);
    app.send_keys("C-c a O");
    answer(&mut app, "Describe the space:", "Billing");
    app.wait_for("Billing in front", |state| {
        state["sessions"]["space"] == "billing"
    });
    channel_on(&mut app);
    app.send_keys("C-c a o");
    let state = app.wait_for("the repository's space, folded behind", |state| {
        state["buffer"]["name"] == "*Spaces*" && folded_row(state, '▸', "repo").is_some()
    });
    point_at(&mut app, folded_row(&state, '▸', "repo").unwrap());
    app.send_keys("TAB");
    app.wait_for("the worktree's row", |state| row_with(state, TAX).is_some());

    // Off a worktree's or a session's row, `M` says what it moves.
    point_at_row(&mut app, " ▾ Billing");
    app.send_keys("M");
    app.wait_for("the refusal", |state| {
        echo(state) == "M moves a worktree or a session: on a linked worktree's or a session's row"
    });

    // On it, the prompt holds Billing, and `RET` moves the worktree with its session.
    offers_billing(&mut app);
    app.send_keys("RET");
    let state = app.wait_for("moved", |state| {
        echo(state) == "Worktree tax moved to space Billing, with 1 session"
    });
    assert_eq!(tax_work(&state).unwrap()["space"], "Billing", "{state}");

    // Resumed, it runs: `M` is refused.
    point_at_row(&mut app, TAX);
    app.send_keys("r");
    app.wait_for("the session running", |state| {
        tax_work(state).is_some_and(|s| s["state"] != "stopped")
    });
    point_at_row(&mut app, TAX);
    app.send_keys("M");
    app.wait_for("refused while it runs", |state| {
        echo(state) == "Worktree tax has a session running: stop it first"
    });

    stopped_then_archived(&mut app, &tax);
    flow.exit_with(0);
}
