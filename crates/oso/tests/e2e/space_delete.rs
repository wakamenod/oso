//! Deleting a closed space (ADR 0275, section 7, step 8a). `D` on an open space's row says it
//! deletes only a closed one. On a closed space's row it shows `*delete: spaces*`: the space,
//! how long it has been closed and where its directory goes. `y` there asks once, and `y` to
//! the question moves the directory into `.deleted` beside it and forgets the space and its
//! archived session. A new space of the same name does not take the deleted one's slug.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the plan's words,
//! the refusals and the move have their own tests.

use serde_json::Value;

use super::git_agent::FAKE;
use super::harness::App;
use super::sessions_tree::point_at;
use super::spaces::{
    PrivateRoot, answer, answer_listed, echo, line_starting, show_readme, space, space_menu,
};
use super::worktrees::{Flow, asks, keys, session_archived, terminal};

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

/// The selected buffer's text.
fn text(app: &mut App) -> String {
    let text = app.call(
        "get-text",
        Some(serde_json::json!({ "start_row": 0, "rows": 40 })),
    );
    (text["rows"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Closes `Login`, then `D` on its row: the plan of its deletion.
fn close_and_show_plan(app: &mut App) {
    // Closed, its orchestrator archived and its terminal closed.
    space_menu(app, "c");
    answer_listed(app, "Close space:", "Login");
    app.wait_for("the space closed, its session archived", |state| {
        space(state, "login").is_some_and(|s| s["archived"] == true)
            && session_archived(state, "login") == Some(true)
            && terminal(state, "*claude: login*").is_none()
    });

    // `D` on its row shows the plan. `C-c a C-u s` in `*Spaces*` leaves it.
    if app.state()["buffer"]["name"] != "*Spaces*" {
        app.send_keys("C-c a C-u s");
    }
    let state = app.wait_for("the closed spaces", |state| {
        state["buffer"]["name"] == "*Spaces*"
            && line_starting(state, " ▸ Archived spaces ").is_some()
    });
    point_at(app, line_starting(&state, " ▸ Archived spaces ").unwrap());
    app.send_keys("TAB");
    let state = app.wait_for("its row", |state| {
        line_starting(state, "   ■  Login").is_some()
    });
    point_at(app, line_starting(&state, "   ■  Login").unwrap());
    app.send_keys("D");
    app.wait_for("the plan", |state| {
        state["buffer"]["name"] == "*delete: spaces*"
    });
    // The path is cut to the window's width.
    let aside = "    its directory moves to ";
    let mut plan = String::new();
    for _ in 0..200 {
        plan = text(app);
        if plan.contains(aside) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        plan.starts_with("Delete closed spaces\n\n  Login\n"),
        "{plan}"
    );
    assert!(
        plan.contains("    closed today \u{b7} no handoff.md\n"),
        "{plan}"
    );
    assert!(plan.contains(aside), "{plan}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_closed_space_is_deleted_and_its_directory_moved_aside() {
    let root = PrivateRoot::new("space-delete-root");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", root.0.display());
    let flow = Flow::with_fake("space-delete", &config, FAKE);
    let (mut app, _) = flow.start();
    new_space(&mut app, "Login", "login");
    new_space(&mut app, "Other", "other");
    let directory = root.0.join("login");
    assert!(directory.is_dir());

    // `D` on an open space's row deletes nothing.
    app.send_keys("C-c a C-u s");
    let login = |state: &Value| {
        ["\u{25be}", "\u{25b8}"]
            .iter()
            .find_map(|fold| line_starting(state, &format!(" {fold} Login ")))
    };
    let state = app.wait_for("the list selected", |state| {
        state["buffer"]["name"] == "*Spaces*" && login(state).is_some()
    });
    point_at(&mut app, login(&state).unwrap());
    app.send_keys("D");
    app.wait_for("the refusal", |state| {
        echo(state) == "D deletes a space: on a closed space's row"
    });

    close_and_show_plan(&mut app);
    assert!(directory.is_dir(), "the plan moves nothing");

    // `y` asks once; `y` deletes.
    app.send_keys("y");
    app.wait_for("the question", |state| {
        asks(state).is_some_and(|prompt| {
            prompt.starts_with("Delete space \"Login\"? Its directory moves to .deleted beside it")
        })
    });
    app.send_keys("y");
    let state = app.wait_for("the space deleted", |state| {
        echo(state) == "1 space deleted: its directory is in .deleted"
            && space(state, "login").is_none()
    });
    assert_eq!(
        session_archived(&state, "login"),
        None,
        "its session forgotten"
    );
    assert!(!directory.exists());
    let moved: Vec<String> = std::fs::read_dir(root.0.join(".deleted"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert!(moved[0].starts_with("login-"), "{moved:?}");
    let plan = text(&mut app);
    assert!(plan.contains("deleted: its directory is at "), "{plan}");

    // A new space of the same name takes another slug.
    new_space(&mut app, "Login", "login-2");
    flow.exit_with(0);
}

/// `C-u 0 M-x spaces-delete-closed` (step 8b): every closed space but the permanent one is in
/// the plan, and `y` deletes them both at once.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_closed_spaces_are_deleted_at_once_but_a_permanent_one() {
    let root = PrivateRoot::new("space-delete-all-root");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", root.0.display());
    let flow = Flow::with_fake("space-delete-all", &config, FAKE);
    let (mut app, _) = flow.start();
    new_space(&mut app, "Keep", "keep");
    space_menu(&mut app, "P");
    app.wait_for("marked permanent", |state| {
        echo(state) == "Space Keep is now permanent: no agent closes it"
    });
    new_space(&mut app, "One", "one");
    new_space(&mut app, "Two", "two");
    new_space(&mut app, "Front", "front");
    for (name, slug) in [("One", "one"), ("Two", "two"), ("Keep", "keep")] {
        space_menu(&mut app, "c");
        answer_listed(&mut app, "Close space:", name);
        if slug == "keep" {
            app.wait_for("the permanent one's question", |state| {
                asks(state).is_some_and(|q| q.starts_with("Space Keep is permanent"))
            });
            app.send_keys("y");
        }
        app.wait_for("closed, its terminal gone", |state| {
            space(state, slug).is_some_and(|s| s["archived"] == true)
                && terminal(state, &format!("*claude: {slug}*")).is_none()
        });
    }

    show_readme(&mut app);
    app.send_keys(&format!("C-u 0 M-x {} RET", keys("spaces-delete-closed")));
    app.wait_for("the plan", |state| {
        state["buffer"]["name"] == "*delete: spaces*"
    });
    let mut plan = String::new();
    for _ in 0..200 {
        plan = text(&mut app);
        if plan.matches("    its directory moves to ").count() == 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        plan.contains("\n  One\n") && plan.contains("\n  Two\n"),
        "{plan}"
    );
    assert!(
        !plan.contains("Keep"),
        "a permanent space is never in it: {plan}"
    );
    app.send_keys("y");
    app.wait_for("the question", |state| {
        asks(state).is_some_and(|q| {
            q.starts_with("Delete 2 closed spaces? Their directories move to .deleted beside them")
        })
    });
    app.send_keys("y");
    let state = app.wait_for("both deleted", |state| {
        echo(state) == "2 spaces deleted: their directories are in .deleted"
    });
    assert!(space(&state, "one").is_none() && space(&state, "two").is_none());
    assert!(space(&state, "keep").is_some());
    assert!(root.0.join("keep").is_dir());
    flow.exit_with(0);
}
