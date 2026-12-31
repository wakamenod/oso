//! Sessions in no space (ADR 0194, "Sessions started while spaces are off, as amended"): one the
//! person starts while spaces are off, and its worktree, are in none; `*Spaces*` lists them under
//! `No space`; showing one while spaces are on puts the windows of spaces off in the frame, and
//! a space's row its own back; a quit, a start and a restart keep them there. Its agent acts on
//! the frame while those windows are in it, and on those windows, out of the frame, while a space
//! is in front: the space's stay as they were (ADR 0292). An agent in no
//! space that removes a worktree with another such session asks the person (ADR 0221). And a
//! start archives no session gone from below the home directory, though that is a repository of
//! a space (ADR 0136).
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the rule, the rows
//! and the windows have their own tests.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use serde_json::{Value, json};

use super::session_tools::{Bridge, FAKE, answer, registered, run_in, turn_ends_empty};
use super::sessions_tree::point_at;
use super::space_tools::persons_worktree;
use super::spaces::{
    list, session, session_line, space, state_dir, tree_windows, wait_for_sessions,
};
use super::terminal::restart::hand_over;
use super::worktrees::{Flow, keys, session_archived, terminal};

/// Writes `lines` as the sessions an earlier oso remembered.
fn remember(flow: &Flow, lines: &[String]) {
    let state = state_dir(&flow.repo);
    fs::create_dir_all(&state).unwrap();
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).unwrap();
    let record = state.join("sessions");
    fs::write(&record, lines.join("\n") + "\n").unwrap();
    fs::set_permissions(&record, fs::Permissions::from_mode(0o600)).unwrap();
}

/// The space of the session named `name`, as the lists say it.
fn space_of(state: &Value, name: &str) -> Option<String> {
    session(state, name)?["space"].as_str().map(str::to_owned)
}

/// Whether no space is in front though spaces are on, with `name`'s terminal selected.
fn in_none(state: &Value, name: &str) -> bool {
    state["sessions"]["spaces_on"] == true
        && state["sessions"]["space"].is_null()
        && state["buffer"]["name"] == format!("*claude: {name}*")
}

/// Turns spaces on or off, from a session's terminal too, which has no key for it.
pub(super) fn spaces_go(app: &mut crate::harness::App, on: bool) {
    app.run_command("spaces-mode", None).unwrap();
    app.wait_for("the switch of spaces", |state| {
        state["sessions"]["spaces_on"] == on
    });
}

/// Starts a session in the folder `notes`, which is no repository, while spaces are off.
fn start_in_notes(flow: &Flow, app: &mut crate::harness::App) {
    let note = flow.scratch.write("notes/today.md", b"# today\n");
    app.open_file(&note);
    app.wait_for("the note", |state| state["buffer"]["name"] == "today.md");
    app.send_keys("C-c a c");
    app.wait_for("the session of the notes", |state| {
        state["buffer"]["name"] == "*claude: notes*"
            && space_of(state, "notes").as_deref() == Some("no space")
    });
}

/// Shows session `name` with `session-switch`.
fn switch_to(app: &mut crate::harness::App, name: &str) {
    app.send_keys(&format!("M-x {} RET", keys("session-switch")));
    app.wait_for("the switch's prompt", |state| {
        super::worktrees::asks(state).is_some()
    });
    app.send_keys(&format!("{} RET", keys(name)));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_started_while_spaces_are_off_is_in_no_space_and_shows_in_its_own_windows() {
    let flow = Flow::new("no-space", "");
    let (mut app, _) = flow.start();
    app.send_keys("C-c a c");
    app.wait_for("a session in its repository's space", |state| {
        state["buffer"]["name"] == "*claude: repo*" && state["sessions"]["space"] == "repo"
    });
    let spaced = tree_windows(&app.state());

    // Off, in a folder that is no repository, and in the repository that the space has.
    spaces_go(&mut app, false);
    start_in_notes(&flow, &mut app);
    app.open_file(&flow.repo.join("README.md"));
    app.wait_for("the README", |state| state["buffer"]["name"] == "README.md");
    persons_worktree(&mut app, &flow, "e2e-free");
    let free = app.wait_for("the worktree's session in no space", |state| {
        space_of(state, "e2e-free").as_deref() == Some("no space")
    });
    let held = space(&free, "repo").unwrap()["worktrees"].to_string();
    assert!(!held.contains("e2e-free"), "no space holds it: {held}");
    assert_eq!(free["sessions"]["spaces"].as_array().map(Vec::len), Some(1));

    // On: the space's windows, and the part below it.
    spaces_go(&mut app, true);
    let on = app.wait_for("spaces on, with the part", |state| {
        state["sessions"]["space"] == "repo"
            && (state["sessions"]["list"].as_str()).is_some_and(|list| list.contains("No space"))
    });
    assert_eq!(tree_windows(&on), spaced, "the space's windows as left");
    switch_to(&mut app, "notes");
    let shown = app.wait_for("it in the windows of spaces off", |state| {
        in_none(state, "notes")
    });
    let list = shown["sessions"]["list"].as_str().unwrap_or_default();
    let part = list.split("No space").nth(1).unwrap_or_default();
    assert!(part.contains("e2e-free"), "the part is open: {list}");
    app.send_keys(&format!("C-c a j {} RET", keys("repo")));
    let back = app.wait_for("the space", |state| state["sessions"]["space"] == "repo");
    assert_eq!(tree_windows(&back), spaced, "and its windows again");

    // The record says so, and the next start reads it.
    wait_for_sessions(&flow, "the mark for no space", |sessions| {
        let marked =
            |name: &str| (sessions.iter()).any(|s| s["name"] == name && s["no_space"] == true);
        marked("notes") && marked("e2e-free") && !marked("repo")
    });
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
    let mut again = flow.start_again();
    let kept = again.wait_for("the recalled sessions", |state| {
        space_of(state, "notes").is_some() && space(state, "repo").is_some()
    });
    assert_eq!(space_of(&kept, "notes").as_deref(), Some("no space"));
    assert_eq!(space_of(&kept, "e2e-free").as_deref(), Some("no space"));
    assert_eq!(space_of(&kept, "repo").as_deref(), Some("repo"));
    assert_eq!(kept["sessions"]["spaces"].as_array().map(Vec::len), Some(1));
    let _ = again.exchange("exit", None);
    again.wait_for_exit();
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_that_shows_a_session_in_no_space_puts_no_space_in_front() {
    let flow = Flow::new("no-space-restart", "");
    let repo = fs::canonicalize(&flow.repo).unwrap();
    remember(&flow, &[session_line(1, "earlier", &repo)]);
    let (mut old, _) = flow.start();
    old.wait_for("the space in front", |state| {
        state["sessions"]["space"] == "repo"
    });
    spaces_go(&mut old, false);
    start_in_notes(&flow, &mut old);
    spaces_go(&mut old, true);
    old.wait_for("the space again", |state| {
        state["sessions"]["space"] == "repo"
    });
    switch_to(&mut old, "notes");
    old.wait_for("no space in front", |state| in_none(state, "notes"));

    let mut new = flow.start_for_restart();
    hand_over(&mut old, &mut new);
    new.wait_for("the same after the restart", |state| {
        in_none(state, "notes") && space_of(state, "notes").as_deref() == Some("no space")
    });
    // A change of the sessions gives the frame to no space.
    new.run_command("session-pin", None).unwrap();
    let pinned = new.wait_for("the pin", |state| {
        session(state, "notes").is_some_and(|s| s["pinned"] == true)
    });
    assert!(in_none(&pinned, "notes"), "{}", pinned["sessions"]["space"]);
    let _ = new.exchange("exit", None);
    new.wait_for_exit();
    flow.exit_with(0);
}

/// Shows session `name`, presses `M` on its row in `*Spaces*`, and answers its prompt with `to`.
fn move_to(app: &mut crate::harness::App, name: &str, to: &str) {
    switch_to(app, name);
    app.wait_for("the session shown", |state| {
        state["buffer"]["name"] == format!("*claude: {name}*")
    });
    // Where it shows, its part of the pane is open; a folded worktree still holds its row.
    app.send_keys("C-c a o");
    let row = |state: &Value, text: &str| list(state).lines().position(|row| row.contains(text));
    let state = app.wait_for("the pane", |state| {
        state["buffer"]["name"] == "*Spaces*"
            && (row(state, name).is_some() || row(state, "primary").is_some())
    });
    if row(&state, name).is_none() {
        point_at(app, row(&state, "primary").unwrap());
        app.send_keys("TAB");
    }
    let state = app.wait_for("the session's row", |state| row(state, name).is_some());
    point_at(app, row(&state, name).unwrap());
    app.send_keys("M");
    app.wait_for("where to", |state| {
        super::worktrees::asks(state).is_some_and(|asked| asked.starts_with("Move session"))
    });
    // The usual answer is there already.
    app.send_keys(&format!("C-a C-k {} RET", keys(to)));
}

/// The buffer names in the windows `state` lists, the pane left out.
fn names(state: &Value) -> Vec<String> {
    let name = |id: &Value| {
        (state["buffers"].as_array().into_iter().flatten())
            .find(|buffer| buffer["id"] == *id)
            .and_then(|buffer| buffer["name"].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    (state["windows"].as_array().into_iter().flatten())
        .map(|window| name(&window["buffer"]))
        .filter(|name| name != "*Spaces*")
        .collect()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn m_moves_a_session_into_a_space_and_out_again() {
    let flow = Flow::new("no-space-move", "");
    let repo = fs::canonicalize(&flow.repo).unwrap();
    let marked = session_line(2, "free", &repo)
        .replace(r#""pinned":false"#, r#""pinned":false,"no_space":true"#);
    remember(&flow, &[session_line(1, "earlier", &repo), marked]);
    let mut app = flow.start_again();
    app.wait_for("the space and the session in none", |state| {
        state["sessions"]["space"] == "repo"
            && space_of(state, "free").as_deref() == Some("no space")
    });
    move_to(&mut app, "free", "repo");
    app.wait_for("it in the space", |state| {
        space_of(state, "free").as_deref() == Some("repo")
    });
    wait_for_sessions(&flow, "the space's name for it", |sessions| {
        (sessions.iter()).any(|s| s["name"] == "free" && s["no_space"].is_null())
    });
    move_to(&mut app, "free", "no space");
    app.wait_for("it in no space again", |state| {
        space_of(state, "free").as_deref() == Some("no space")
    });
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// While a space is in front, the agent of a session in no space reads its own windows, which show
/// `home.md`, opens `file` there and types in it; what needs its windows in front is refused.
fn works_in_its_own_windows(app: &mut crate::harness::App, bridge: &mut Bridge, file: &Path) {
    let (own, error) = bridge.tool_when_free("state", &json!({}));
    assert!(!error, "{own}");
    assert_eq!(own["in_front"], false, "{own}");
    assert!(own["space"].is_null(), "{own}");
    assert!(own["text"].to_string().contains("at home"), "{own}");
    assert!(!own["text"].to_string().contains("# e2e"), "{own}");
    let (screen, error) = bridge.tool_when_free("screen", &json!({}));
    let screen = screen.to_string();
    assert!(!error, "{screen}");
    assert!(screen.contains("no space, not in front"), "{screen}");
    assert!(!screen.contains("README.md"), "{screen}");
    let (opened, error) =
        bridge.tool_when_free("open", &json!({ "path": file.display().to_string() }));
    assert!(!error, "{opened}");
    assert_eq!(opened["shown"], false, "{opened}");
    app.wait_for("the note", |state| {
        state["echo"] == "Opened away.md in no space"
    });
    let insert = json!({ "name": "insert", "arg": "X" });
    let (changed, error) = bridge.tool_when_free("change", &insert);
    assert!(!error, "{changed}");
    assert_eq!(changed["in_front"], false, "{changed}");
    let (said, error) = bridge.tool_when_free("look", &json!({ "name": "describe-mode" }));
    let said = said.to_string();
    assert!(
        error && said.contains("only while its windows are in front"),
        "{said}"
    );
    let (said, error) = bridge.tool_when_free("screenshot", &json!({}));
    let said = said.to_string();
    assert!(
        error && said.contains("your session is in no space"),
        "{said}"
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_in_no_space_acts_on_its_own_windows_and_never_on_a_spaces() {
    let flow = Flow::with_fake("no-space-agent", "", FAKE);
    let repo = fs::canonicalize(&flow.repo).unwrap();
    let [home, away] = ["home.md", "away.md"].map(|name| repo.join(name));
    fs::write(&home, "at home\n").unwrap();
    fs::write(&away, "one\ntwo\n").unwrap();
    remember(&flow, &[session_line(1, "earlier", &repo)]);
    let (mut app, _) = flow.start();
    app.wait_for("the space in front", |state| {
        state["sessions"]["space"] == "repo"
    });
    spaces_go(&mut app, false);
    app.open_file(&flow.repo.join("README.md"));
    app.wait_for("the README", |state| state["buffer"]["name"] == "README.md");
    // The folder has a session already, so the prompt lists it below a new one.
    app.send_keys("C-c a c");
    app.wait_for("the sessions there", |state| {
        super::worktrees::asks(state).is_some_and(|asked| asked.starts_with("Sessions in repo"))
    });
    app.send_keys("RET");
    app.wait_for("the session's terminal", |state| {
        terminal(state, "*claude: repo*").is_some()
    });
    let mut bridge = Bridge::start(&flow, &run_in(&flow, &flow.repo));
    app.wait_for("the session in no space", |state| {
        space_of(state, "repo").as_deref() == Some("no space")
    });

    // At home: the frame's windows are its own.
    let path = |path: &Path| json!({ "path": path.display().to_string() });
    let (opened, error) = bridge.tool_when_free("open", &path(&home));
    assert!(!error, "{opened}");
    assert!(opened["shown"].is_null(), "{opened}");
    app.wait_for("the file in the frame", |state| {
        state["buffer"]["name"] == "home.md"
    });
    let (own, error) = bridge.tool_when_free("state", &json!({}));
    assert!(!error, "{own}");
    assert!(own["in_front"].is_null(), "{own}");
    assert!(own["text"].to_string().contains("at home"), "{own}");

    // Away: the space's windows are in front, and nothing it does reaches them.
    spaces_go(&mut app, true);
    app.open_file(&flow.repo.join("README.md"));
    let state = app.wait_for("the space's file in front", |state| {
        state["sessions"]["space"] == "repo" && state["buffer"]["name"] == "README.md"
    });
    let before = tree_windows(&state);
    works_in_its_own_windows(&mut app, &mut bridge, &away);
    let state = app.state();
    assert_eq!(state["sessions"]["space"], "repo");
    assert_eq!(
        tree_windows(&state),
        before,
        "the space's windows as they were"
    );
    assert!(state["text"].to_string().contains("# e2e"), "and its text");

    // Showing the session shows what it did there.
    switch_to(&mut app, "repo");
    let shown = app.wait_for("its windows in front", |state| {
        state["sessions"]["space"].is_null() && names(state).iter().any(|name| name == "away.md")
    });
    assert!(shown["sessions"]["spaces_on"] == true, "{shown}");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
    flow.exit_with(0);
}

/// Neither is of a space, and the person is asked all the same, by name; `y` stops and archives
/// the other.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_removal_by_an_agent_in_no_space_asks_about_another_session_in_none() {
    let flow = Flow::with_fake("no-space-remove", "", FAKE);
    let (mut app, _) = flow.start();
    spaces_go(&mut app, false);
    app.open_file(&flow.repo.join("README.md"));
    app.wait_for("the README", |state| state["buffer"]["name"] == "README.md");
    app.send_keys("C-c a c");
    let own = run_in(&flow, &flow.repo);
    app.wait_for("the asking session", |state| {
        terminal(state, "*claude: repo*").is_some()
            && space_of(state, "repo").as_deref() == Some("no space")
    });
    let mut bridge = Bridge::start(&flow, &own);
    app.open_file(&flow.repo.join("README.md"));
    app.wait_for("the README again", |state| {
        state["buffer"]["name"] == "README.md"
    });
    let place = persons_worktree(&mut app, &flow, "e2e-other");
    let run = run_in(&flow, &place);
    turn_ends_empty(&mut app, &flow, &run, "e2e-other");
    registered(&flow, &run, &place, "idle");

    let (listed, error) = bridge.tool("worktree_list", json!({}));
    assert!(!error, "{listed}");
    let row = (listed["worktrees"].as_array().into_iter().flatten())
        .find(|row| row["branch"] == "e2e-other")
        .unwrap_or_else(|| panic!("{listed}"));
    assert_eq!(row["asks_person"], true, "{row}");
    let kept = row["kept_because"].as_str().unwrap_or_default();
    assert!(kept.contains("1 other session is in it"), "{row}");

    let call = json!({ "path": place.display().to_string() });
    let id = bridge.call_when_free(&mut app, "worktree_remove", &call);
    let question = answer(&mut app, &bridge, "y");
    assert!(question.contains("\"e2e-other\""), "{question}");
    let (removed, error) = bridge.result(id);
    assert!(!error, "{removed}");
    assert_eq!(removed["asked"], true, "{removed}");
    assert_eq!(removed["archived"], 1, "{removed}");
    assert!(!place.exists(), "the worktree is still there");
    app.wait_for("the other session archived", |state| {
        session_archived(state, "e2e-other") == Some(true)
    });
    assert_eq!(session_archived(&app.state(), "repo"), Some(false));
    flow.exit_with(0);
}

/// The home directory may be a repository of its own, as for a person's dotfiles.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_start_archives_no_session_gone_from_below_a_home_directory_that_is_a_repository() {
    let flow = Flow::new("no-space-home", "");
    let repo = fs::canonicalize(&flow.repo).unwrap();
    let home = fs::canonicalize(&flow.home).unwrap();
    flow.git(&home, &["init", "-q", "-b", "main"]);
    let gone = |root: &Path| root.join("gone");
    let of = |n: u8, name: &str, place: &Path, root: &Path| {
        session_line(n, name, place).replace(
            &format!(r#""root":"{}""#, place.display()),
            &format!(r#""root":"{}""#, root.display()),
        )
    };
    remember(
        &flow,
        &[
            session_line(1, "repo", &repo),
            of(2, "stranded", &gone(&repo), &repo),
            session_line(3, "home", &home),
            session_line(4, "elsewhere", &gone(&home)),
        ],
    );
    let mut app = flow.start_again();
    let found = app.wait_for("the repository's stranded session archived", |state| {
        session_archived(state, "stranded") == Some(true)
    });
    assert!(space(&found, "home").is_some(), "{}", found["sessions"]);
    assert_eq!(session_archived(&found, "elsewhere"), Some(false));
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
