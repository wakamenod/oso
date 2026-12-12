//! A space's issue (ADR 0275, section 8, step 7a). `space-new` asks for one after the
//! description: an issue's address names the space, its slug starting with the number and its
//! name ending with `#12`, and is kept canonical; `y` on its row of `*Spaces*` copies its
//! address, which oso builds and never fetches. `space-set-issue` shows the issue now, and a
//! tracker's key replaces it: the name loses its `#12`, the row names the key, and `o` says it
//! has no address.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the issue's forms,
//! the names and what a rename keeps have their own tests.

use serde_json::Value;

use super::sessions_tree::point_at;
use super::spaces::{PrivateRoot, answer_issue, echo, line_starting, space, space_menu};
use super::worktrees::{Flow, asks, keys};

/// The row of the space the person sees called `name`, folded or not.
fn row(state: &Value, name: &str) -> Option<usize> {
    ["\u{25be}", "\u{25b8}"]
        .iter()
        .find_map(|fold| line_starting(state, &format!(" {fold} {name}")))
}

/// Sends `key` on the row of `*Spaces*` of the space called `name`.
fn on_row(app: &mut crate::harness::App, name: &str, key: &str) {
    // `C-c a s` in `*Spaces*` leaves it.
    if app.state()["buffer"]["name"] != "*Spaces*" {
        app.send_keys("C-c a s");
    }
    let state = app.wait_for(name, |state| {
        state["buffer"]["name"] == "*Spaces*" && row(state, name).is_some()
    });
    point_at(app, row(&state, name).unwrap());
    app.send_keys(key);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_space_s_issue_names_it_and_its_row_gives_its_address() {
    let root = PrivateRoot::new("space-issue-root");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", root.0.display());
    let flow = Flow::new("space-issue", &config);
    let (mut app, _) = flow.start();

    app.send_keys("C-c a O");
    app.wait_for("the description's question", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("Describe the space:"))
    });
    app.send_keys(&format!("{} RET", keys("Fix login")));
    answer_issue(&mut app, "https://github.com/acme/web/issues/12");
    let state = app.wait_for("the space, named after its issue", |state| {
        space(state, "12-fix-login").is_some()
    });
    let made = space(&state, "12-fix-login").unwrap();
    assert_eq!(made["display"], "Fix login #12");
    assert_eq!(made["issue"], "github.com/acme/web#12");

    on_row(&mut app, "Fix login #12", "y");
    app.wait_for("the address copied", |state| {
        echo(state) == "Copied https://github.com/acme/web/issues/12"
    });

    // `space-set-issue` shows the issue now; a tracker's key replaces it.
    space_menu(&mut app, "I");
    let state = app.wait_for("the issue question", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("Issue (RET for none):"))
    });
    assert_eq!(state["prompts"][0]["text"], "github.com/acme/web#12");
    answer_issue(&mut app, "PROJ-7");
    let state = app.wait_for("the key kept", |state| {
        echo(state) == "Space Fix login's issue is PROJ-7"
    });
    let made = space(&state, "12-fix-login").unwrap();
    assert_eq!(made["issue"], "PROJ-7");
    assert_eq!(
        made["display"], "Fix login",
        "its name loses its #12; its slug stays"
    );

    on_row(&mut app, "Fix login  PROJ-7", "o");
    app.wait_for("no address", |state| {
        echo(state).starts_with("No address for PROJ-7: ")
    });
    flow.exit_with(0);
}
