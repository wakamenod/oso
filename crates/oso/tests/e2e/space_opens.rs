//! Which spaces `*Spaces*` opens by itself behind the one in front (ADR 0140, "What opens and
//! what folds, as amended"), with a fake `claude` that draws the recorded screen a flow writes:
//! while a session of the first works it stays folded, with its state and count at the right; as
//! it asks for a permission the space opens to it alone, and folds again once it is answered;
//! done, it stays folded.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: what each state
//! shows, the order of the states at the right and the person's own folds have their own tests.

use serde_json::Value;

use super::harness::App;
use super::spaces::{PrivateRoot, answer, folded_row, list, show_readme};
use super::worktrees::Flow;

/// It draws an empty prompt box, as the TUI does at its start, then the screen the flow writes to
/// `screen-` and the name of its directory, which is its space's: two spaces' orchestrators run.
const FAKE: &str = r#"#!/bin/sh
dir='DIR'
screen="$dir/screen-$(basename "$PWD")"
printf 'fake ready\n'
printf '%s\n' '────────────────────' '❯ ' '────────────────────'
while [ ! -f "$dir/go" ]; do
  if [ -f "$screen" ]; then
    printf '\033[2J\033[H'
    cat "$screen"
    rm -f "$screen"
  fi
  sleep 0.1
done
exit "$(cat "$dir/go")"
"#;

const PERMISSION: &str = include_str!("../../src/sessions/screens/permission-bash.txt");
const WORKING: &str = include_str!("../../src/sessions/screens/working.txt");
const DONE: &str = include_str!("../../src/sessions/screens/done.txt");

/// Makes the space called `name`, of `slug`, whose orchestrator is then idle.
fn new_space(app: &mut App, name: &str, slug: &str) {
    show_readme(app);
    app.send_keys("C-c a O");
    answer(app, "Describe the space:", name);
    app.wait_for("the space in front, its orchestrator idle", |state| {
        state["sessions"]["space"] == slug && is(state, slug, "idle")
    });
}

/// Whether the state of session `name` starts with `said`.
fn is(state: &Value, name: &str, said: &str) -> bool {
    (state["sessions"]["sessions"].as_array()).is_some_and(|rows| {
        (rows.iter()).any(|row| {
            row["name"] == name && row["state"].as_str().is_some_and(|s| s.starts_with(said))
        })
    })
}

/// Whether the first space is folded, its row ending with `edge`.
fn folded(state: &Value, edge: &str) -> bool {
    folded_row(state, '▸', "Fix login").is_some_and(|at| {
        let list = list(state);
        list.lines().nth(at).is_some_and(|row| row.ends_with(edge))
    })
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_space_behind_opens_for_a_session_that_waits_not_for_one_that_works_or_is_done() {
    let root = PrivateRoot::new("space-opens");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", root.0.display());
    let flow = Flow::with_fake("space-opens", &config, FAKE);
    let (mut app, _) = flow.start();
    new_space(&mut app, "Fix login", "fix-login");
    new_space(&mut app, "Second", "second");
    app.wait_for("the first folded, idle", |state| {
        folded_row(state, '▾', "Second").is_some() && folded(state, "  1")
    });

    // Written aside first: the fake takes a screen only whole.
    let draw = |screen: &str| {
        flow.scratch.write("screen.new", screen.as_bytes());
        let scratch = flow.scratch.path();
        let to = scratch.join("screen-fix-login");
        std::fs::rename(scratch.join("screen.new"), to).unwrap();
    };
    draw(WORKING);
    app.wait_for("at work, folded", |state| {
        is(state, "fix-login", "working") && folded(state, "▶  1")
    });
    draw(PERMISSION);
    let state = app.wait_for("open to the session that asks", |state| {
        is(state, "fix-login", "needs input") && folded_row(state, '▾', "Fix login").is_some()
    });
    let shown = list(&state);
    let rows: Vec<&str> = shown.lines().collect();
    let at = folded_row(&state, '▾', "Fix login").unwrap();
    assert_eq!(rows[at], " ▾ Fix login", "nothing is hidden: {shown}");
    assert!(rows[at + 1].contains("⚠  orchestrator"), "{shown}");
    assert!(rows[at + 2].contains("approval"), "{shown}");

    draw(WORKING);
    app.wait_for("answered, folded again", |state| folded(state, "▶  1"));
    draw(DONE);
    app.wait_for("done and not seen, folded", |state| {
        is(state, "fix-login", "done") && folded(state, "●  1")
    });
    flow.exit_with(0);
}
