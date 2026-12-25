//! A space's issue (ADR 0275, section 8, step 7a). `space-new` asks for one after the
//! description: an issue's address names the space, its slug starting with the number and its
//! name ending with `#12`, and is kept canonical; `y` on its row of `*Spaces*` copies its
//! address, which oso builds and never fetches. `space-set-issue` shows the issue now, and a
//! tracker's key replaces it: the name loses its `#12`, the row names the key, and `o` says it
//! has no address. A second `space-new` for the same issue asks first (step 7b): `n` enters
//! the space there, `y` makes another, and each one's row says the other has the issue too.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the issue's forms,
//! the names and what a rename keeps have their own tests.

use serde_json::Value;

use super::sessions_tree::point_at;
use super::spaces::{
    PrivateRoot, answer_issue, channel_on, echo, keep_repository, line_starting, show_readme,
    space, space_menu,
};
use super::worktrees::{Flow, asks, keys};

/// The row of the space the person sees called `name`, folded or not.
fn row(state: &Value, name: &str) -> Option<usize> {
    ["\u{25be}", "\u{25b8}"]
        .iter()
        .find_map(|fold| line_starting(state, &format!(" {fold} {name}")))
}

/// Sends `key` on the row of `*Spaces*` of the space called `name`.
fn on_row(app: &mut crate::harness::App, name: &str, key: &str) {
    // `C-c a C-u s` in `*Spaces*` leaves it.
    if app.state()["buffer"]["name"] != "*Spaces*" {
        app.send_keys("C-c a C-u s");
    }
    let state = app.wait_for(name, |state| {
        state["buffer"]["name"] == "*Spaces*" && row(state, name).is_some()
    });
    point_at(app, row(&state, name).unwrap());
    app.send_keys(key);
}

/// `space-new` from the README, for `description` and `issue`.
fn new_space(app: &mut crate::harness::App, description: &str, issue: &str) {
    show_readme(app);
    app.send_keys("C-c a O");
    app.wait_for("the description's question", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("Describe the space:"))
    });
    app.send_keys(&format!("{} RET", keys(description)));
    answer_issue(app, issue);
    keep_repository(app);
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
    keep_repository(&mut app);
    let state = app.wait_for("the space, named after its issue", |state| {
        space(state, "12-fix-login").is_some()
    });
    let made = space(&state, "12-fix-login").unwrap();
    assert_eq!(made["display"], "Fix login #12");
    assert_eq!(made["issue"], "github.com/acme/web#12");
    channel_on(&mut app);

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

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_second_space_for_an_issue_asks_first() {
    let root = PrivateRoot::new("space-issue-twice-root");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", root.0.display());
    let flow = Flow::new("space-issue-twice", &config);
    let (mut app, _) = flow.start();
    let issue = "https://github.com/acme/web/issues/12";
    new_space(&mut app, "Login", issue);
    app.wait_for("the first space", |state| {
        space(state, "12-login").is_some()
    });

    // `n` enters the space that has it.
    let question =
        "Space \"Login #12\" already has this issue (open): y makes another, n enters it";
    let asked = |app: &mut crate::harness::App| {
        app.wait_for("the duplicate's question", |state| {
            asks(state).is_some_and(|prompt| prompt.starts_with(question))
        });
    };
    new_space(&mut app, "Again", issue);
    asked(&mut app);
    app.send_keys("n");
    let state = app.wait_for("the first space entered", |state| {
        state["sessions"]["space"] == "12-login"
    });
    assert!(space(&state, "12-again").is_none(), "no second space");

    // `y` makes another; each row names the other.
    new_space(&mut app, "Again", issue);
    asked(&mut app);
    app.send_keys("y");
    app.wait_for("the second space", |state| {
        space(state, "12-again").is_some()
    });
    app.send_keys("C-c a C-u s");
    app.wait_for("both marked", |state| {
        row(state, "Login #12  \u{29c9} Again #12").is_some()
            && row(state, "Again #12  \u{29c9} Login #12").is_some()
    });
    flow.exit_with(0);
}
