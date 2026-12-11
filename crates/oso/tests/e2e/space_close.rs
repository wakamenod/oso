//! Closing a chosen space (ADR 0136, "A chosen space is closed, as amended"), with `git_agent`'s
//! fake `claude`: one that is not in front, with a session at work, is refused by name, from the
//! prompt and from its row; an idle one is closed by `A` on its row, its session stopped, with
//! the front and the selected pane as they were; and so is the one in front, which leaves the
//! other in front; a closed space's session is archived and its terminal closed (ADR 0275). A
//! space the person marked permanent is listed first and saying so, and
//! closing it asks: `n` keeps it open, `y` closes it (ADR 0275). `sessions-tidy` lists a stopped
//! session of an open space and not a pinned one; `n` keeps it, `y` archives it and closes its
//! terminal (ADR 0275).
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the prompt's order,
//! its default and what an answer names have their own tests.

use serde_json::Value;

use super::git_agent::{FAKE, WORKING};
use super::harness::App;
use super::sessions_tree::{point_at, point_row};
use super::spaces::{
    PrivateRoot, answer, answer_listed, echo, line_starting, show_readme, space, space_menu,
};
use super::worktrees::Flow;

/// Makes the space called `name`, of `slug`, whose orchestrator is then idle.
fn new_space(app: &mut App, name: &str, slug: &str) {
    show_readme(app);
    app.send_keys("C-c a O");
    answer(app, "Describe the space:", name);
    app.wait_for("the space in front, its orchestrator idle", |state| {
        state["sessions"]["space"] == slug && is(state, slug, "idle")
    });
}

/// Whether session `name` is in `state_is`, as the list shows it.
fn is(state: &Value, name: &str, state_is: &str) -> bool {
    (state["sessions"]["sessions"].as_array()).is_some_and(|rows| {
        rows.iter()
            .any(|row| row["name"] == name && row["state"] == state_is)
    })
}

fn archived(state: &Value, name: &str) -> bool {
    space(state, name).is_some_and(|s| s["archived"] == true)
}

/// Puts point on the row of the space called `name` in the selected `*Spaces*`, folded or not.
fn on_space(app: &mut App, name: &str) {
    let row = |state: &Value| {
        ["▾", "▸"]
            .iter()
            .find_map(|fold| line_starting(state, &format!(" {fold} {name} ")))
    };
    let state = app.wait_for("the space's row", |state| row(state).is_some());
    let row = row(&state).unwrap();
    point_at(app, row);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_chosen_space_is_closed_and_one_at_work_is_refused_by_name() {
    let root = PrivateRoot::new("space-close");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", root.0.display());
    let flow = Flow::with_fake("space-close", &config, FAKE);
    let (mut app, _) = flow.start();
    new_space(&mut app, "Fix login", "fix-login");
    // Its orchestrator alone runs now, so the screen is its. Without the blank rows that pad it
    // to a tall terminal, which in a short window would scroll what it says out of sight.
    let working = format!("{}\n", WORKING.trim_end());
    flow.scratch.write("screen", working.as_bytes());
    app.wait_for("at work", |state| is(state, "fix-login", "working"));
    new_space(&mut app, "Second", "second");
    new_space(&mut app, "Third", "third");

    // Chosen while not in front, with a session at work: refused, both named, nothing changed.
    let refused = "Session fix-login of space Fix login is working or needs input; the space \
                   stays open";
    space_menu(&mut app, "c");
    answer_listed(&mut app, "Close space:", "Fix login");
    let state = app.wait_for("the refusal", |state| echo(state) == refused);
    assert!(!archived(&state, "fix-login"));
    assert!(is(&state, "fix-login", "working"));
    assert_eq!(state["sessions"]["space"], "third");

    // From its row too.
    app.send_keys("C-c a s");
    app.wait_for("the list selected", |state| {
        state["buffer"]["name"] == "*Spaces*"
    });
    on_space(&mut app, "Fix login");
    app.send_keys("A");
    let state = app.wait_for("the refusal from the row", |state| echo(state) == refused);
    assert!(!archived(&state, "fix-login"));

    // An idle one that is not in front: closed, its session stopped, the front kept.
    on_space(&mut app, "Second");
    app.send_keys("A");
    let state = app.wait_for("the second closed, its session stopped", |state| {
        archived(state, "second") && is(state, "second", "stopped")
    });
    assert_eq!(state["sessions"]["space"], "third", "the front stays");
    assert_eq!(
        state["buffer"]["name"], "*Spaces*",
        "the pane stays selected"
    );
    assert_eq!(
        echo(&state),
        "Space Second closed; space-reopen opens it again"
    );
    assert!(is(&state, "third", "idle") && is(&state, "fix-login", "working"));
    // Its stopped session is archived too, and its terminal closed (ADR 0275).
    app.wait_for("its session archived, its terminal closed", |state| {
        super::worktrees::session_archived(state, "second") == Some(true)
            && super::worktrees::terminal(state, "*claude: second*").is_none()
    });
    let state = app.wait_for("its row under the closed ones", |state| {
        line_starting(state, " ▸ Archived spaces ─").is_some()
            && line_starting(state, " ▾ Second ").is_none()
            && line_starting(state, " ▸ Second ").is_none()
    });

    // Point is on the closed ones' heading, not the next space, so a second `A` closes none.
    assert_eq!(
        line_starting(&state, " ▸ Archived spaces ─"),
        Some(point_row(&state))
    );
    app.send_keys("A");
    let state = app.state();
    assert!(!archived(&state, "third") && !archived(&state, "fix-login"));

    // The one in front: the other open one is in front, the pane selected still.
    on_space(&mut app, "Third");
    app.send_keys("A");
    let state = app.wait_for("the third closed", |state| {
        archived(state, "third")
            && is(state, "third", "stopped")
            && state["sessions"]["space"] == "fix-login"
    });
    assert_eq!(state["buffer"]["name"], "*Spaces*");
    assert_eq!(
        echo(&state),
        "Space Third closed; space-reopen opens it again"
    );

    // `A` on a closed one's row closes nothing more.
    let archived_row = line_starting(&state, " ▸ Archived spaces ─");
    point_at(&mut app, archived_row.expect("the closed spaces"));
    app.send_keys("TAB");
    let state = app.wait_for("the closed spaces open", |state| {
        line_starting(state, "   ■ Third").is_some()
    });
    let row = line_starting(&state, "   ■ Third").unwrap();
    point_at(&mut app, row);
    app.send_keys("A");
    app.wait_for("what opens it", |state| echo(state) == "RET opens it again");
    flow.exit_with(0);
}

/// A permanent space (ADR 0275): `P` in the space menu marks the one in front, its row says so
/// and comes before a space made earlier, and `A` on it asks: `n` keeps it open, `y` closes it.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_permanent_space_is_listed_first_and_its_close_asks() {
    let root = PrivateRoot::new("space-permanent");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", root.0.display());
    let flow = Flow::with_fake("space-permanent", &config, FAKE);
    let (mut app, _) = flow.start();
    new_space(&mut app, "Fix login", "fix-login");
    new_space(&mut app, "Keep", "keep");
    space_menu(&mut app, "P");
    app.wait_for("the mark said", |state| {
        echo(state) == "Space Keep is now permanent: no agent closes it"
    });

    app.send_keys("C-c a s");
    app.wait_for("the list selected", |state| {
        state["buffer"]["name"] == "*Spaces*"
    });
    let row = |state: &Value, name: &str| {
        ["▾", "▸"]
            .iter()
            .find_map(|fold| line_starting(state, &format!(" {fold} {name} ")))
    };
    let state = app.wait_for("both rows", |state| {
        row(state, "Keep (permanent)").is_some() && row(state, "Fix login").is_some()
    });
    assert!(
        row(&state, "Keep (permanent)") < row(&state, "Fix login"),
        "the permanent one first"
    );

    // `A` asks first; `n` keeps it open.
    let question = "Space Keep is permanent: close it anyway? (y or n)";
    on_space(&mut app, "Keep (permanent)");
    app.send_keys("A");
    app.wait_for("the question", |state| {
        state["prompts"][0]["prompt"] == question
    });
    app.send_keys("n");
    let state = app.wait_for("the question answered", |state| {
        state["prompts"] == serde_json::json!([])
    });
    assert!(!archived(&state, "keep") && is(&state, "keep", "idle"));

    // `y` closes it, its session stopped.
    on_space(&mut app, "Keep (permanent)");
    app.send_keys("A");
    app.wait_for("the question again", |state| {
        state["prompts"][0]["prompt"] == question
    });
    app.send_keys("y");
    let state = app.wait_for("the space closed, its session stopped", |state| {
        archived(state, "keep") && is(state, "keep", "stopped")
    });
    assert_eq!(
        echo(&state),
        "Space Keep closed; space-reopen opens it again"
    );
    assert!(!archived(&state, "fix-login"));
    flow.exit_with(0);
}

/// `C-u 0 C-c a T` (ADR 0275): of an open space's two stopped sessions, the pinned one is not
/// listed; `n` archives nothing, and `y` archives the other and closes its terminal.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn sessions_tidy_lists_stopped_sessions_but_pinned_ones_and_y_archives_them() {
    let root = PrivateRoot::new("sessions-tidy");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", root.0.display());
    let flow = Flow::with_fake("sessions-tidy", &config, FAKE);
    let (mut app, _) = flow.start();
    new_space(&mut app, "Fix login", "fix-login");
    // A second session of the space, in its repository.
    show_readme(&mut app);
    app.send_keys("C-c a c");
    let state = app.wait_for("a second session, idle", |state| other(state).is_some());
    let second = other(&state).unwrap();
    app.wait_for("it idle", |state| is(state, &second, "idle"));
    // The orchestrator pinned, both stopped.
    for (name, pin) in [("fix-login", true), (second.as_str(), false)] {
        show(&mut app, &format!("*claude: {name}*"));
        if pin {
            app.run_command("session-pin", None).unwrap();
        }
        app.run_command("session-stop", None).unwrap();
        app.wait_for("stopped", |state| is(state, name, "stopped"));
    }
    show_readme(&mut app);

    let question = "Archive 1 session and close their buffers? (y or n)";
    let tidy = |app: &mut App| {
        app.send_keys("C-u 0 C-c a T");
        app.wait_for("the plan and its question", |state| {
            state["prompts"][0]["prompt"] == question
        });
    };
    tidy(&mut app);
    let plan = app.call(
        "get-text",
        Some(serde_json::json!({ "start_row": 0, "rows": 40 })),
    );
    let plan = plan["rows"].to_string();
    assert!(plan.contains(&format!("  {second}  ")), "{plan}");
    assert!(!plan.contains("  fix-login  "), "the pinned one: {plan}");
    app.send_keys("n");
    let state = app.wait_for("the question answered", |state| {
        state["prompts"] == serde_json::json!([])
    });
    assert_eq!(
        super::worktrees::session_archived(&state, &second),
        Some(false)
    );

    tidy(&mut app);
    app.send_keys("y");
    let state = app.wait_for("archived, its terminal closed", |state| {
        super::worktrees::session_archived(state, &second) == Some(true)
            && super::worktrees::terminal(state, &format!("*claude: {second}*")).is_none()
    });
    assert_eq!(
        super::worktrees::session_archived(&state, "fix-login"),
        Some(false)
    );
    assert!(
        echo(&state).starts_with("Archived 1 session"),
        "{}",
        echo(&state)
    );
    flow.exit_with(0);
}

/// The name of a session other than the orchestrator `fix-login`, if one is listed.
fn other(state: &Value) -> Option<String> {
    (state["sessions"]["sessions"].as_array()?.iter())
        .filter_map(|row| row["name"].as_str())
        .find(|name| *name != "fix-login")
        .map(str::to_owned)
}

/// Shows the buffer called `name` in the selected window.
fn show(app: &mut App, name: &str) {
    let state = app.state();
    let id = (state["buffers"].as_array().into_iter().flatten())
        .find(|buffer| buffer["name"] == name)
        .map(|buffer| buffer["id"].clone())
        .unwrap_or_else(|| panic!("no buffer {name}"));
    app.show_buffer(&id);
    app.wait_for(&format!("{name} shown"), |state| {
        state["buffer"]["name"] == name
    });
}
