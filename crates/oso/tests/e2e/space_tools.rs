//! The session tools from an issue space's orchestrator (ADR 0136, step 4): its fake `claude`
//! runs the `oso mcp` its `--mcp-config` names, as in `session_tools`. `space_status` gives the
//! space and its repositories with their trust; `session_list` holds the space's sessions
//! only; `start_worktree_session` needs `repo`, refuses a repository oso does not trust, and
//! with a trusted one asks the person and starts a worker in a worktree of it, told its space,
//! which then belongs to the space. `session_start` and `worktree_list` name the repository too.
//! `with_dirs` gives the worker another trusted repository of the space to read, and refuses a
//! directory in none (ADR 0136, step 4b). A renamed space's orchestrator keeps its role.
//! `session_resume` resumes a stopped worker of the space in its own buffer without asking, as
//! the configuration allows, the resumed one counted toward the limit; past it, it asks and `n`
//! refuses it for a minute; a conversation that runs in another process is refused, not forked,
//! and the caller, an unknown name and a running session are refused (ADR 0153).
//! `session_rename` renames a worker of the space in oso's record and its buffer, never the
//! orchestrator, and takes no name another session or the space has; its next resume passes
//! the new name; the person's `C-c a R` opens holding the name and renames it again, and is
//! refused on the orchestrator (ADR 0155). `space_add_repo` is the orchestrator's only: a
//! path through a link, a worktree and a member are refused; one oso does not trust asks even
//! as the configuration allows starts, `n` refusing it for a minute and `y` adding it
//! restricted; a trusted one is added without asking and the person offered the `/add-dir`
//! paste (ADR 0161). Reviewers the orchestrator starts with `session_start` in the
//! implementer's worktree get no shared-directory question: one starts without asking, and
//! past the limit the one question says another session runs there (ADR 0162).
//! `session_archive` archives a stopped worker's row with no question, its worktree kept, and
//! never the caller or an archived row; a worker that runs is stopped first only once its turn
//! ended and its registry entry says idle, not while a background shell runs: without asking
//! as the configuration allows, and after `agent-starts-ask` on the person's `y`, `n` refusing
//! it for a minute (ADR 0179). `space_close` of an unknown space, and of one whose worker's
//! turn has not ended, holds a draft or runs a background shell, is refused, naming it, and so is one the person
//! marked permanent (ADR 0275); an archived session's terminal closes once it ended and the
//! person left it, unless its input box holds a draft (ADR 0275); the orchestrator's
//! close of its own space is answered at once and closes the space, stopping both sessions and
//! keeping the worktree, only once the orchestrator's turn ends, with no question (ADR 0219).
//! `worktree_remove` of a worktree that holds the person's session of the repository's space is
//! refused while that session works, and once its turn ended asks the person, naming it; a
//! draft in its input box is quoted in the question, the agent hearing only how many, while the
//! suggestion Claude Code shows faint in an empty box is none; `y` stops and archives it, and
//! that space forgets the worktree and stays open (ADR 0221, ADR 0248). An orchestrator's
//! removal of its own worker's worktree asks too while the worker's box holds a draft, and `n`
//! keeps it, the agent told no word of the draft. A worker's removal of a worktree that holds a
//! session outside its own space asks the same way. An orchestrator the person replaced,
//! resumed, is told by `space_status` it is a former one and why, and a call that needs a
//! project says it runs in none instead of calling its project untrusted (ADR 0223).
//! The orchestrator's `open` while another space is in front leaves the front's windows as
//! they were, says so in the echo area, and shows the file beside the orchestrator in its own
//! space; its `change` then acts on that file there, its `state` reads its own space, and a
//! command that needs its space in front and `screenshot` are refused, the front still as it
//! was; once its space is in front the file shows as the agent left it (ADR 0292).
//! With spaces off, its `open` leaves the frame's windows as they were too, and the file waits
//! beside it in its space until spaces are on; a file an agent outside oso opens shows in the
//! frame. After a start with spaces off, the space adopted as they come on shows the file its
//! session opened meanwhile (ADR 0292, as amended).
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: which repository
//! `repo` names and the scope have their own tests.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::session_tools::{
    Bridge, DONE, FAKE, IDLE, Run, SUGGESTED, answer, ended_archived, print, registered, run_in,
    runs, turn, turn_ends_empty,
};
use super::sessions::live_elsewhere;
use super::spaces::{
    PrivateRoot, answer as reply_with, answer_listed, echo, remember_one_session, show_readme,
    space, space_menu, trust_restricted,
};
use super::worktrees::{DEADLINE, Flow, asks, keys, session_archived, terminal};

/// A space of the flow's repository and an untrusted `other` one, made with `C-c a O`, which
/// starts its orchestrator: the instance, the orchestrator's bridge and `other`.
pub(super) fn orchestrated(
    flow: &Flow,
    spaces: &PrivateRoot,
) -> (crate::harness::App, Bridge, PathBuf) {
    orchestrated_after(flow, spaces, |_| {})
}

/// As [`orchestrated`], once `before` has run in the instance, in the repository's space.
fn orchestrated_after(
    flow: &Flow,
    spaces: &PrivateRoot,
    before: impl FnOnce(&mut crate::harness::App),
) -> (crate::harness::App, Bridge, PathBuf) {
    let other = flow.scratch.path().join("other");
    fs::create_dir(&other).unwrap();
    flow.git(&other, &["init", "-q", "-b", "main"]);
    let (mut app, _) = flow.start();
    before(&mut app);
    app.send_keys("C-c a O");
    reply_with(&mut app, "Describe the space:", "Fix login");
    // `space-new` starts its orchestrator (ADR 0159) once its directory is made.
    app.wait_for("the space's directory", |state| {
        space(state, "fix-login").is_some_and(|s| s["directory"].is_string())
    });
    let run = run_in(flow, &spaces.0.join("fix-login"));
    app.send_keys("C-c a S");
    app.send_keys("a");
    reply_with(&mut app, "Add repository:", other.to_str().unwrap());
    app.wait_for("its second repository, not trusted", |state| {
        space(state, "fix-login")
            .is_some_and(|s| s["members"].as_array().is_some_and(|m| m.len() == 2))
    });
    let bridge = Bridge::start(flow, &run);
    (app, bridge, other)
}

/// `space_status` names the space and its repositories with their trust, and `session_list`
/// holds the orchestrator alone.
fn assert_its_space(bridge: &mut Bridge) {
    let (status, error) = bridge.tool("space_status", json!({}));
    assert!(!error, "{status}");
    assert_eq!(status["space"], "fix-login");
    assert_eq!(status["you_orchestrate"], true);
    let repositories: Vec<(&str, bool)> = status["repositories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["name"].as_str().unwrap(), r["trusted"] == true))
        .collect();
    assert_eq!(repositories, [("repo", true), ("other", false)]);
    let (listed, _) = bridge.tool("session_list", json!({}));
    let sessions = listed["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1, "{listed}");
    assert_eq!(sessions[0]["you"], true);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_works_through_the_repositories_of_its_space() {
    // The space's directory needs a private way; the scratch may be in a shared /tmp.
    let spaces = PrivateRoot::new("space-tools");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    // The person's own driver is no orchestrator's, and no agent's.
    let config = format!("driver = \"opencode\"\n{config}");
    let flow = Flow::with_fake("space-tools", &config, FAKE);
    let (mut app, mut bridge, other) = orchestrated(&flow, &spaces);
    assert_its_space(&mut bridge);

    // A start names a repository of the space, which oso must trust.
    let start = |repo: Option<&str>| {
        let mut call = json!({ "branch": "fix/login", "brief": "Fix the login error." });
        if let Some(repo) = repo {
            call["repo"] = Value::from(repo);
        }
        call
    };
    let (said, error) = bridge.tool("start_worktree_session", start(None));
    assert!(error && said.to_string().contains("\\\"repo\\\""), "{said}");
    let (said, error) = bridge.tool("start_worktree_session", start(Some("other")));
    assert!(error && said.to_string().contains("not trusted"), "{said}");
    // A session at a repository's main checkout is asked about after git looked at it; `n`.
    let id = bridge.call("session_start", json!({ "repo": "repo" }));
    let question = answer(&mut app, &bridge, "n");
    assert!(question.contains("repo"), "{question}");
    let (said, error) = bridge.result(id);
    assert!(error, "{said}");
    let (listed, error) = bridge.tool("worktree_list", json!({ "repo": "repo" }));
    assert!(!error, "{listed}");

    // A directory to read must be in a repository of the space.
    let mut outside = start(Some("repo"));
    outside["with_dirs"] = json!([flow.scratch.path().display().to_string()]);
    let (said, error) = bridge.tool("start_worktree_session", outside);
    assert!(
        error
            && said
                .to_string()
                .contains("neither a repository of your space"),
        "{said}"
    );

    // The other repository trusted now; its `/add-dir` waits for a terminal that takes a paste,
    // which the fake's never does, as it turns no bracketed paste on; nothing is asked (ADR 0185).
    app.open_file(&other.join("notes.md"));
    trust_restricted(&mut app, "other");
    app.wait_for("other trusted", |state| {
        (state["modeline"].as_str()).is_some_and(|line| !line.contains("  other  restricted  "))
    });
    assert_eq!(app.state()["prompts"], json!([]), "nothing is asked");

    // A trusted one: the person is asked, and a worker starts in a worktree of it, also
    // reading the other repository.
    let other_real = fs::canonicalize(&other).unwrap();
    let mut call = start(Some("repo"));
    call["with_dirs"] = json!([other_real.display().to_string()]);
    let id = bridge.call("start_worktree_session", call);
    let question = answer(&mut app, &bridge, "y");
    assert!(question.contains("fix/login"), "{question}");
    assert!(question.contains("It also reads"), "{question}");
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    let worktrees = flow.repo.join(".claude/worktrees");
    let worktree = fs::read_dir(&worktrees)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .next()
        .expect("the worker's worktree");
    let worker = run_in(&flow, &worktree);
    let brief = worker.args.last().expect("the worker's brief");
    assert!(brief.contains(", in space fix-login."), "{brief}");
    assert!(brief.contains("You can also read: "), "{brief}");
    let add = format!("--add-dir={}", other_real.display());
    assert!(worker.args.contains(&add), "{:?}", worker.args);
    assert!(brief.contains("SendMessage (to: fix-login)"), "{brief}");
    let (status, _) = bridge.tool("space_status", json!({}));
    let sessions = status["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2, "the worker is the space's: {status}");

    // Renamed, the space keeps its slug and its directory, and the orchestrator there its
    // role; agents see the new display name (ADR 0159).
    super::spaces::rename_space(&mut app, "Fix login", "Login fix");
    app.wait_for("the new name", |state| {
        space(state, "fix-login").is_some_and(|s| s["display"] == "Login fix")
    });
    let (status, error) = bridge.tool("space_status", json!({}));
    assert!(!error, "{status}");
    assert_eq!(status["space"], "fix-login");
    assert_eq!(status["display_name"], "Login fix");
    assert_eq!(status["description"], "Fix login");
    assert_eq!(status["orchestrator"], "fix-login");
    assert_eq!(status["you_orchestrate"], true, "{status}");
}

/// The tree's windows the dev state lists, the side window left out: each one's buffer and
/// primary cursor, and whether it is selected.
pub(super) fn tree_windows(state: &Value) -> Vec<(u64, u64, bool)> {
    let side = state["sessions"]["side"].as_u64();
    (state["windows"].as_array().into_iter().flatten())
        .filter(|window| window["id"].as_u64() != side)
        .map(|window| {
            (
                window["buffer"].as_u64().unwrap_or_default(),
                window["selections"][0]["cursor"]
                    .as_u64()
                    .unwrap_or_default(),
                window["selected"] == true,
            )
        })
        .collect()
}

/// The name of the buffer `id`, as the dev state lists it.
pub(super) fn buffer_name(state: &Value, id: u64) -> String {
    (state["buffers"].as_array().into_iter().flatten())
        .find(|buffer| buffer["id"].as_u64() == Some(id))
        .and_then(|buffer| buffer["name"].as_str())
        .unwrap_or_default()
        .to_owned()
}

/// `text` of the region and `diagnostics` with no buffer named, from a session whose space is away:
/// its own space's selected window's, which shows `buffer` with the cursor before "two".
fn reads_what_its_own_space_selects(bridge: &mut Bridge, buffer: &Value) {
    for name in ["set-mark-command", "move-end-of-line"] {
        let (said, error) = bridge.tool_when_free("look", &json!({ "name": name }));
        assert!(!error, "{said}");
    }
    let (region, error) = bridge.tool_when_free("text", &json!({ "region": true }));
    assert!(!error, "{region}");
    assert_eq!(region["region"], "two", "{region}");
    let (said, error) = bridge.tool_when_free("diagnostics", &json!({}));
    assert!(!error, "{said}");
    assert_eq!(said["buffer"], *buffer, "{said}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrators_open_goes_to_its_own_space_while_another_is_in_front() {
    let spaces = PrivateRoot::new("space-open");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake("space-open", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);
    let notes = fs::canonicalize(&flow.repo).unwrap().join("notes.md");
    fs::write(&notes, "one\ntwo\nthree\n").unwrap();

    // Another space in front: `space-new` offers the selected buffer's repository first.
    show_readme(&mut app);
    app.send_keys("C-c a O");
    reply_with(&mut app, "Describe the space:", "Second");
    // Its orchestrator's terminal shows in the front once it started.
    let state = app.wait_for("the second space's orchestrator in front", |state| {
        state["sessions"]["space"] == "second"
            && (tree_windows(state).iter())
                .any(|&(buffer, _, _)| buffer_name(state, buffer) == "*claude: second*")
    });
    let before = tree_windows(&state);

    // The orchestrator of the space away opens a file: the front stays as it was.
    let (opened, error) = bridge.tool_when_free(
        "open",
        &json!({ "path": notes.display().to_string(), "line": 2 }),
    );
    assert!(!error, "{opened}");
    assert_eq!(opened["shown"], false, "{opened}");
    assert_eq!(opened["name"], "notes.md", "{opened}");
    let state = app.wait_for("the note", |state| {
        echo(state).starts_with("Opened notes.md in space ")
    });
    assert_eq!(state["sessions"]["space"], "second");
    assert_eq!(
        tree_windows(&state),
        before,
        "no window, buffer or cursor moved"
    );

    // Its next command acts on the file, in its own space; `state` reads that space.
    let (changed, error) =
        bridge.tool_when_free("change", &json!({ "name": "insert", "arg": "X" }));
    assert!(!error, "{changed}");
    assert_eq!(changed["in_front"], false, "{changed}");
    let (own, error) = bridge.tool_when_free("state", &json!({}));
    assert!(!error, "{own}");
    assert_eq!(own["in_front"], false, "{own}");
    let selected = (own["windows"].as_array().into_iter().flatten())
        .find(|window| window["selected"] == true)
        .map(|window| window["buffer"].clone());
    assert_eq!(selected, Some(opened["buffer"].clone()), "{own}");
    assert!(own["text"].to_string().contains("Xtwo"), "{own}");
    reads_what_its_own_space_selects(&mut bridge, &opened["buffer"]);
    // What needs its space in front is refused, naming that.
    let (said, error) = bridge.tool_when_free("look", &json!({ "name": "describe-mode" }));
    assert!(
        error && said.to_string().contains("runs only while space"),
        "{said}"
    );
    let (said, error) = bridge.tool_when_free("screenshot", &json!({}));
    assert!(error && said.to_string().contains("not in front"), "{said}");
    let state = app.state();
    assert_eq!(state["sessions"]["space"], "second");
    assert_eq!(tree_windows(&state), before, "the front still as it was");

    // Its space in front again shows it beside the orchestrator, as the agent left it, the
    // switch selecting the orchestrator (ADR 0254). The space prompt lists it by its display
    // name.
    app.send_keys("C-c a j");
    answer_listed(&mut app, "Space:", "Fix login");
    app.wait_for("its space in front", |state| {
        state["sessions"]["space"] == "fix-login"
    });
    let state = app.wait_for("the file beside the orchestrator", |state| {
        tree_windows(state).len() == 2
    });
    let shown: Vec<(String, u64, bool)> = (tree_windows(&state).into_iter())
        .map(|(buffer, cursor, selected)| (buffer_name(&state, buffer), cursor, selected))
        .collect();
    assert_eq!(shown.len(), 2, "{state}");
    assert_eq!(
        (shown[0].0.as_str(), shown[0].2),
        ("*claude: fix-login*", true)
    );
    // At line 2's end, after "one\n", the "X" put in and "two".
    assert_eq!(shown[1], ("notes.md".to_owned(), 8, false), "{state}");
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrators_open_goes_to_its_own_space_while_spaces_are_off() {
    let spaces = PrivateRoot::new("space-off");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake("space-off", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);
    let repo = fs::canonicalize(&flow.repo).unwrap();
    let (notes, theirs) = (repo.join("notes.md"), repo.join("theirs.md"));
    fs::write(&notes, "one\ntwo\nthree\n").unwrap();
    fs::write(&theirs, "theirs\n").unwrap();

    // From a file: a terminal takes the keys itself.
    show_readme(&mut app);
    app.send_keys("C-c t s");
    app.wait_for("spaces off", |state| {
        state["sessions"]["spaces_on"] == false && state["buffer"]["name"] == "*scratch*"
    });
    app.send_keys("C-x 2");
    let state = app.wait_for("two plain windows", |state| tree_windows(state).len() == 2);
    let before = tree_windows(&state);

    // The space it left is the orchestrator's own: the file goes there all the same.
    let (opened, error) = bridge.tool_when_free(
        "open",
        &json!({ "path": notes.display().to_string(), "line": 2 }),
    );
    assert!(!error, "{opened}");
    assert_eq!(opened["shown"], false, "{opened}");
    let state = app.wait_for("the note", |state| {
        let said = echo(state);
        said.starts_with("Opened notes.md in space ") && said.ends_with("; C-c t s turns spaces on")
    });
    assert_eq!(state["sessions"]["spaces_on"], false);
    assert_eq!(tree_windows(&state), before, "nothing in the frame moved");

    // An agent of no session: its file shows in the frame, as before.
    let mut outside = super::agent::let_in(&mut app);
    let shown = outside
        .call("open", Some(json!({ "path": theirs })))
        .expect("the file opens");
    assert_eq!(shown["shown"], Value::Null, "{shown}");
    app.wait_for("the other file in the frame", |state| {
        state["buffer"]["name"] == "theirs.md"
    });

    app.send_keys("C-c t s");
    let state = app.wait_for("the file in its space", |state| {
        state["sessions"]["spaces_on"] == true && state["buffer"]["name"] == "notes.md"
    });
    let names: Vec<String> = (tree_windows(&state).iter())
        .map(|&(buffer, _, _)| buffer_name(&state, buffer))
        .collect();
    assert!(
        names.iter().any(|name| name == "*claude: fix-login*"),
        "beside its session: {names:?}"
    );
    assert!(
        names.iter().all(|name| name != "theirs.md"),
        "the frame's own file stays with it: {names:?}"
    );
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_file_opened_after_a_start_with_spaces_off_shows_as_they_come_on() {
    let flow = Flow::with_fake("space-start-off", "\n[spaces]\nenabled = false\n", FAKE);
    // A session of the space from before: one started while spaces are off is in none.
    let repo = fs::canonicalize(&flow.repo).unwrap();
    remember_one_session(&flow, &repo);
    let mut app = flow.start_again();
    app.wait_for("spaces off from the start", |state| {
        state["sessions"]["spaces_on"] == false && terminal(state, "*claude: repo*").is_some()
    });
    show(&mut app, "*claude: repo*");
    app.run_command("session-resume", None).unwrap();
    let mut bridge = Bridge::start(&flow, &run_in(&flow, &flow.repo));
    app.wait_for("its space, which is not in front", |state| {
        space(state, "repo").is_some() && state["sessions"]["space"].is_null()
    });
    let notes = fs::canonicalize(&flow.repo).unwrap().join("notes.md");
    fs::write(&notes, "one\n").unwrap();
    let before = tree_windows(&app.state());
    let (opened, error) =
        bridge.tool_when_free("open", &json!({ "path": notes.display().to_string() }));
    assert!(!error, "{opened}");
    assert_eq!(opened["shown"], false, "{opened}");
    assert_eq!(tree_windows(&app.state()), before, "the frame stays");

    // No space was in front as spaces went off: the one adopted shows its own windows.
    app.run_command("spaces-mode", None).unwrap();
    let state = app.wait_for("the file in its space", |state| {
        state["sessions"]["space"] == "repo" && state["buffer"]["name"] == "notes.md"
    });
    assert_eq!(tree_windows(&state).len(), 2, "beside its session: {state}");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
    flow.exit_with(0);
}

/// `space_add_repo` of `path` from `bridge`'s session, with no question.
fn add_repo(bridge: &mut Bridge, path: &Path) -> (Value, bool) {
    bridge.tool(
        "space_add_repo",
        json!({ "path": path.display().to_string() }),
    )
}

/// What `space_add_repo` refuses before anyone is asked: a worker's call, a path through a
/// link, a worktree and a repository of the space.
fn refused_before_asking(flow: &Flow, bridge: &mut Bridge, scratch: &Path, web: &Path) {
    // A worker adds nothing.
    let (_, run) = worker(flow, bridge, "wa", None);
    let mut from_worker = Bridge::start(flow, &run);
    let (said, error) = add_repo(&mut from_worker, web);
    assert!(
        error && said.to_string().contains("only a space's orchestrator"),
        "{said}"
    );

    // A path through a link, a worktree and a member.
    let link = scratch.join("web-link");
    std::os::unix::fs::symlink(web, &link).unwrap();
    let (said, error) = add_repo(bridge, &link);
    assert!(
        error && said.to_string().contains("goes through the link"),
        "{said}"
    );
    let worktree = fs::canonicalize(flow.repo.join(".claude/worktrees/wa")).unwrap();
    let (said, error) = add_repo(bridge, &worktree);
    assert!(
        error && said.to_string().contains("is a worktree"),
        "{said}"
    );
    let (said, error) = add_repo(bridge, &fs::canonicalize(&flow.repo).unwrap());
    assert!(error && said.to_string().contains("already"), "{said}");
}

/// A trusted repository is added without asking, as the configuration allows, and its
/// `/add-dir` queued, asking no one (ADR 0185); the space holds it, trusted.
fn added_without_asking(app: &mut crate::harness::App, bridge: &mut Bridge, lib: &Path) {
    fs::write(lib.join("notes.md"), "lib\n").unwrap();
    app.open_file(&lib.join("notes.md"));
    trust_restricted(app, "lib");
    app.wait_for("lib trusted", |state| {
        (state["modeline"].as_str()).is_some_and(|line| !line.contains("  lib  restricted  "))
    });
    let (added, error) = add_repo(bridge, lib);
    assert!(!error, "{added}");
    assert_eq!(added["asked"], false, "{added}");
    assert_eq!(added["add_dir"], "queued", "{added}");
    assert!(
        added["note"].to_string().contains("oso types /add-dir"),
        "{added}"
    );
    app.wait_for("the add said", |state| {
        echo(state).contains("; oso types /add-dir into it once its turn ends")
    });
    assert_eq!(app.state()["prompts"], json!([]), "nothing is asked");
    let (status, _) = bridge.tool("space_status", json!({}));
    let repositories: Vec<(&str, bool)> = (status["repositories"].as_array().unwrap().iter())
        .map(|r| (r["name"].as_str().unwrap(), r["trusted"] == true))
        .collect();
    assert_eq!(
        repositories,
        [
            ("repo", true),
            ("other", false),
            ("docs", false),
            ("lib", true)
        ]
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_adds_a_repository_to_its_space() {
    let spaces = PrivateRoot::new("space-add");
    let config = format!(
        "agents_start_without_asking = true\n\n[spaces]\nroot = \"{}\"\n",
        spaces.0.display()
    );
    let flow = Flow::with_fake("space-add", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);
    let scratch = fs::canonicalize(flow.scratch.path()).unwrap();
    let repository = |name: &str| {
        let dir = scratch.join(name);
        fs::create_dir(&dir).unwrap();
        flow.git(&dir, &["init", "-q", "-b", "main"]);
        dir
    };
    let (web, docs, lib) = (repository("web"), repository("docs"), repository("lib"));

    refused_before_asking(&flow, &mut bridge, &scratch, &web);

    // One oso does not trust asks, though the configuration allows starts: `n` refuses it,
    // then for a minute without asking.
    let id = bridge.call(
        "space_add_repo",
        json!({ "path": web.display().to_string() }),
    );
    let question = answer(&mut app, &bridge, "n");
    assert!(question.contains("add repository"), "{question}");
    assert!(question.contains("joins restricted"), "{question}");
    let (said, error) = bridge.result(id);
    assert!(error && said.to_string().contains("refused"), "{said}");
    let (said, error) = add_repo(&mut bridge, &web);
    assert!(error && said.to_string().contains("a moment ago"), "{said}");

    // `y`: it joins restricted, and waits for the person's trust.
    let id = bridge.call(
        "space_add_repo",
        json!({ "path": docs.display().to_string() }),
    );
    answer(&mut app, &bridge, "y");
    let (added, error) = bridge.result(id);
    assert!(!error, "{added}");
    assert_eq!(added["asked"], true, "{added}");
    assert_eq!(added["add_dir"], "waits for trust", "{added}");
    assert_eq!(added["repository"]["name"], "docs", "{added}");
    assert_eq!(added["repository"]["trusted"], false, "{added}");
    let (said, error) = add_repo(&mut bridge, &docs);
    assert!(error && said.to_string().contains("already"), "{said}");

    added_without_asking(&mut app, &mut bridge, &lib);
    flow.exit_with(0);
}

/// The state `session_list` gives session `name`, as `bridge` sees it.
fn state_of(bridge: &mut Bridge, name: &str) -> String {
    let (state, error) = bridge.tool("session_state", json!({ "session": name }));
    assert!(!error, "{state}");
    state["state"].as_str().unwrap_or_default().to_owned()
}

/// The fake's run `run` exits with status 0, and session `name` is stopped then.
fn stop(flow: &Flow, bridge: &mut Bridge, run: &Run, name: &str) {
    flow.scratch.write(&format!("go.{}", run.pid), b"0");
    let deadline = Instant::now() + DEADLINE;
    while state_of(bridge, name) != "stopped" {
        assert!(Instant::now() < deadline, "{name} did not stop");
        thread::sleep(Duration::from_millis(100));
    }
}

/// The fake's run that resumed conversation `id`, once it is there.
fn resumed_run(flow: &Flow, id: &str) -> Run {
    let resume = format!("--resume={id}");
    let deadline = Instant::now() + DEADLINE;
    loop {
        if let Some(run) = runs(flow)
            .into_iter()
            .find(|run| run.args.contains(&resume))
        {
            return run;
        }
        assert!(Instant::now() < deadline, "nothing resumed {id}");
        thread::sleep(Duration::from_millis(100));
    }
}

/// How many runs of the fake resumed conversation `id`.
fn resumes_of(flow: &Flow, id: &str) -> usize {
    let resume = format!("--resume={id}");
    runs(flow)
        .iter()
        .filter(|run| run.args.contains(&resume))
        .count()
}

/// A worker named `name` in a new worktree on `branch` of the space's repository, started as
/// the call says; its id and its run.
fn worker(
    flow: &Flow,
    bridge: &mut Bridge,
    name: &str,
    asked: Option<&mut crate::harness::App>,
) -> (String, Run) {
    let call = json!({ "branch": name, "brief": "Work.", "name": name, "repo": "repo" });
    let started = match asked {
        None => {
            let (started, error) = bridge.tool("start_worktree_session", call);
            assert!(!error, "{started}");
            assert_eq!(started["asked"], false, "{started}");
            started
        }
        Some(app) => {
            let id = bridge.call("start_worktree_session", call);
            answer(app, bridge, "y");
            let (started, error) = bridge.result(id);
            assert!(!error, "{started}");
            assert_eq!(started["asked"], true, "{started}");
            started
        }
    };
    let id = started["session"]["id"].as_str().unwrap().to_owned();
    let run = run_in(flow, &flow.repo.join(".claude/worktrees").join(name));
    (id, run)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_resumes_the_stopped_sessions_of_its_space() {
    let spaces = PrivateRoot::new("space-resume");
    let config = format!(
        "agents_start_without_asking = true\nagents_start_limit = 1\n\n[spaces]\nroot = \"{}\"\n",
        spaces.0.display()
    );
    let flow = Flow::with_fake("space-resume", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);

    // One worker starts without asking, the limit's one; the next asks, and the person allows it.
    let (a, run_a) = worker(&flow, &mut bridge, "wa", None);
    let (b, run_b) = worker(&flow, &mut bridge, "wb", Some(&mut app));
    stop(&flow, &mut bridge, &run_a, "wa");
    stop(&flow, &mut bridge, &run_b, "wb");

    // What no resume takes: the caller, a name none has, a session that runs.
    let (said, error) = bridge.tool("session_resume", json!({ "session": "fix-login" }));
    assert!(
        error && said.to_string().contains("your own session"),
        "{said}"
    );
    let (said, error) = bridge.tool("session_resume", json!({ "session": "nobody" }));
    assert!(error && said.to_string().contains("no session"), "{said}");

    // Nothing runs that the caller started without asking: wb resumes without asking, in its
    // own buffer, in its worktree, and is no new session.
    let (resumed, error) = bridge.tool("session_resume", json!({ "session": "wb" }));
    assert!(!error, "{resumed}");
    assert_eq!(resumed["asked"], false, "{resumed}");
    assert_eq!(resumed["session"]["id"], b.as_str());
    let run = resumed_run(&flow, &b);
    assert_eq!(
        run.cwd,
        fs::canonicalize(flow.repo.join(".claude/worktrees/wb")).unwrap()
    );
    assert_eq!(app.state()["prompts"], json!([]), "nobody was asked");
    let state = app.wait_for("wb running in its buffer", |state| {
        terminal(state, "*claude: wb*").is_some()
    });
    assert!(
        terminal(&state, "*claude: wb<2>*").is_none(),
        "no second buffer"
    );
    let (listed, _) = bridge.tool("session_list", json!({}));
    assert_eq!(listed["sessions"].as_array().unwrap().len(), 3, "{listed}");

    // wb counts toward the limit of 1 while it runs: wa's resume asks, and `n` refuses it,
    // then for a minute without asking.
    let id = bridge.call("session_resume", json!({ "session": a }));
    let question = answer(&mut app, &bridge, "n");
    assert!(question.contains("resume session \"wa\""), "{question}");
    let (said, error) = bridge.result(id);
    assert!(error && said.to_string().contains("refused"), "{said}");
    let (said, error) = bridge.tool("session_resume", json!({ "session": "wa" }));
    assert!(error && said.to_string().contains("a moment ago"), "{said}");
    assert_eq!(resumes_of(&flow, &a), 0);
    let (said, error) = bridge.tool("session_resume", json!({ "session": "wb" }));
    assert!(error && said.to_string().contains("runs already"), "{said}");

    // wb stopped, its conversation run by another process: refused, with no fork offered.
    stop(&flow, &mut bridge, &run, "wb");
    let mut other = live_elsewhere(&flow.home, &b, "wb");
    let (said, error) = bridge.tool("session_resume", json!({ "session": "wb" }));
    let pid = other.id().to_string();
    assert!(error && said.to_string().contains(&pid), "{said}");
    assert!(said.to_string().contains("stop it there first"), "{said}");
    assert_eq!(app.state()["prompts"], json!([]), "no fork is offered");
    assert_eq!(resumes_of(&flow, &b), 1, "nothing ran");
    assert_eq!(state_of(&mut bridge, "wb"), "stopped");
    let _ = other.kill();
    let _ = other.wait();
    flow.exit_with(0);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_starts_reviewers_where_its_implementer_runs_with_no_shared_question() {
    let spaces = PrivateRoot::new("space-review");
    let config = format!(
        "agents_start_without_asking = true\nagents_start_limit = 2\n\n[spaces]\nroot = \"{}\"\n",
        spaces.0.display()
    );
    let flow = Flow::with_fake("space-review", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);
    let (_, implementer) = worker(&flow, &mut bridge, "impl", None);
    let worktree = implementer.cwd.display().to_string();
    let review = |name: &str| json!({ "repo": "repo", "directory": worktree, "name": name, "brief": "Review." });

    // Below the limit, a reviewer starts in the implementer's worktree with no question at all:
    // an agent's start never asks "Start here anyway?" (ADR 0162).
    let (started, error) = bridge.tool("session_start", review("review-a"));
    assert!(!error, "{started}");
    assert_eq!(started["asked"], false, "{started}");
    assert_eq!(app.state()["prompts"], json!([]), "nobody was asked");

    // At the limit, the one question says another session runs there, and `y` starts it with no
    // second question.
    let id = bridge.call("session_start", review("review-b"));
    let question = answer(&mut app, &bridge, "y");
    assert!(
        question.ends_with("? Another session runs there. (y or n)"),
        "{question}"
    );
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    assert_eq!(started["asked"], true, "{started}");
    // The fake writes its run once it runs, which may be after the start's reply.
    let deadline = Instant::now() + DEADLINE;
    let in_worktree = || {
        runs(&flow)
            .iter()
            .filter(|run| run.cwd == implementer.cwd)
            .count()
    };
    while in_worktree() < 3 {
        assert!(
            Instant::now() < deadline,
            "the implementer and both reviewers"
        );
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(in_worktree(), 3, "the implementer and both reviewers");
    assert_eq!(app.state()["prompts"], json!([]), "no second question");
    let (status, _) = bridge.tool("space_status", json!({}));
    let sessions = status["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 4, "the reviewers are the space's: {status}");
    flow.exit_with(0);
}

/// The name of the session whose id is `id`, and the one Claude Code knows it by, as
/// `session_state` gives them.
fn names_of(bridge: &mut Bridge, id: &str) -> (String, String) {
    let (state, error) = bridge.tool("session_state", json!({ "session": id }));
    assert!(!error, "{state}");
    let text = |field: &str| state[field].as_str().unwrap_or_default().to_owned();
    (text("name"), text("messaging_name"))
}

fn name_of(bridge: &mut Bridge, id: &str) -> String {
    names_of(bridge, id).0
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_and_the_person_rename_the_sessions_of_a_space() {
    let spaces = PrivateRoot::new("space-rename");
    let config = format!(
        "agents_start_without_asking = true\nagents_start_limit = 2\n\n[spaces]\nroot = \"{}\"\n",
        spaces.0.display()
    );
    let flow = Flow::with_fake("space-rename", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);
    let (id, run) = worker(&flow, &mut bridge, "wa", None);
    // As an agent does, it tries again while the person has just typed (ADR 0085).
    let rename = |bridge: &mut Bridge, session: &str, name: &str| {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let call = json!({ "session": session, "name": name });
            let (said, error) = bridge.tool("session_rename", call);
            if !(error && said.to_string().contains("try again in a moment"))
                || Instant::now() > deadline
            {
                return (said, error);
            }
            thread::sleep(Duration::from_millis(200));
        }
    };

    // Never the orchestrator, whose name is the space's; no name the space or another session
    // has, case aside; only a name as it is kept.
    let (said, error) = rename(&mut bridge, "fix-login", "lead");
    assert!(error && said.to_string().contains("orchestrator"), "{said}");
    // The orchestrator holds the space's name too, so either refusal says it.
    let (said, error) = rename(&mut bridge, "wa", "Fix-Login");
    assert!(
        error && said.to_string().contains("has that name"),
        "{said}"
    );
    let (said, error) = rename(&mut bridge, "wa", "fix-login-was-1");
    assert!(error && said.to_string().contains("earlier"), "{said}");
    let (said, error) = rename(&mut bridge, "wa", "api v2");
    assert!(
        error && said.to_string().contains("\\\"api-v2\\\""),
        "{said}"
    );
    assert_eq!(name_of(&mut bridge, &id), "wa");

    // Renamed: the record and the buffer at once, nobody asked; its claude keeps its name until
    // it is resumed, which the reply and the echo area say.
    let (renamed, error) = rename(&mut bridge, "wa", "api-v2");
    assert!(!error, "{renamed}");
    assert_eq!(renamed["was"], "wa");
    assert_eq!(renamed["messaging_name"], "wa", "{renamed}");
    let note = renamed["note"].as_str().unwrap_or_default();
    assert!(note.contains("/rename api-v2"), "{renamed}");
    let state = app.wait_for("its buffer renamed", |state| {
        terminal(state, "*claude: api-v2*").is_some()
    });
    assert!(terminal(&state, "*claude: wa*").is_none());
    assert_eq!(state["prompts"], json!([]), "nobody was asked");
    assert!(
        (state["echo"].as_str().unwrap_or_default()).contains("renamed session \"wa\""),
        "{}",
        state["echo"]
    );
    // Its claude still answers to the name it was started with, which no other session takes.
    assert_eq!(names_of(&mut bridge, &id), ("api-v2".into(), "wa".into()));
    let _ = worker(&flow, &mut bridge, "wb", None);
    let (said, error) = rename(&mut bridge, "wb", "WA");
    assert!(
        error && said.to_string().contains("another session"),
        "{said}"
    );
    let (said, error) = rename(&mut bridge, &id, "api-v2");
    assert!(error && said.to_string().contains("already"), "{said}");

    // Its next resume passes the new name.
    stop(&flow, &mut bridge, &run, "api-v2");
    let (resumed, error) = bridge.tool("session_resume", json!({ "session": "api-v2" }));
    assert!(!error, "{resumed}");
    let run = resumed_run(&flow, &id);
    assert!(
        run.args.contains(&"--name=api-v2".to_owned()),
        "{:?}",
        run.args
    );
    assert_eq!(
        names_of(&mut bridge, &id),
        ("api-v2".into(), "api-v2".into())
    );

    the_person_renames(&mut app, &mut bridge, &id);
    flow.exit_with(0);
}

/// The person's `C-c a R` in session `id`'s buffer, `*claude: api-v2*`, opens holding its name
/// and renames it again; on the orchestrator it is refused, with no prompt.
fn the_person_renames(app: &mut crate::harness::App, bridge: &mut Bridge, id: &str) {
    // The person's `C-c a R` in its buffer opens holding its name, and renames it again.
    app.send_keys(&format!("C-x b {} RET", keys("*claude: api-v2*")));
    app.send_keys("C-c a R");
    let state = app.wait_for("the rename's prompt", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("Rename session to:"))
    });
    assert_eq!(
        state["prompts"][0]["text"], "api-v2",
        "{}",
        state["prompts"]
    );
    app.send_keys(&format!("C-a C-k {} RET", keys("api v3")));
    app.wait_for("its buffer renamed by the person", |state| {
        terminal(state, "*claude: api-v3*").is_some()
    });
    assert_eq!(name_of(bridge, id), "api-v3");

    // On the orchestrator, the person's rename is refused, with no prompt.
    app.send_keys(&format!("C-x b {} RET", keys("*claude: fix-login*")));
    app.send_keys("C-c a R");
    let state = app.wait_for("the refusal", |state| {
        (state["echo"].as_str().unwrap_or_default()).contains("orchestrator")
    });
    assert_eq!(state["prompts"], json!([]));
}

/// Whether session `name` is archived, as `bridge` sees it.
fn archived(bridge: &mut Bridge, name: &str) -> bool {
    let (state, error) = bridge.tool("session_state", json!({ "session": name }));
    assert!(!error, "{state}");
    state["archived"] == true
}

/// Archives session `name` through `bridge`, which must go: its reply's `stopped` and `asked`.
/// A stopped session's archive asks nobody, so it waits for the person's typing to be over
/// (ADR 0085), which the flow's own keys to set the space up may be within.
fn archive_of(bridge: &mut Bridge, name: &str) -> (Value, Value) {
    let (done, error) = bridge.tool_when_free("session_archive", &json!({ "session": name }));
    assert!(!error, "{done}");
    (done["stopped"].clone(), done["asked"].clone())
}

/// The refusal of archiving session `name`, which must say `why`.
fn refused_archive(bridge: &mut Bridge, name: &str, why: &str) {
    let (said, error) = bridge.tool("session_archive", json!({ "session": name }));
    assert!(error && said.to_string().contains(why), "{said}");
}

/// Waits for session `name`'s terminal to have stopped as `k` stops it, and its row archived.
fn stopped_and_archived(app: &mut crate::harness::App, bridge: &mut Bridge, name: &str) {
    let buffer = format!("*claude: {name}*");
    app.wait_for("the session stopped, as k stops it", |state| {
        terminal(state, &buffer)
            .is_some_and(|terminal| terminal["ended"] == "stopped: session-resume to continue")
    });
    assert!(archived(bridge, name));
}

/// Has the worker of `run`, in worktree `name`, end its turn, its registry entry saying idle.
fn settled_idle(app: &mut crate::harness::App, flow: &Flow, run: &Run, name: &str) {
    turn(app, flow, run, name);
    registered(
        flow,
        run,
        &flow.repo.join(".claude/worktrees").join(name),
        "idle",
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_archives_the_sessions_of_its_space() {
    let spaces = PrivateRoot::new("space-archive");
    let config = format!(
        "agents_start_without_asking = true\nagents_start_limit = 4\n\n[spaces]\nroot = \"{}\"\n",
        spaces.0.display()
    );
    let flow = Flow::with_fake("space-archive", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);
    let (a, run_a) = worker(&flow, &mut bridge, "wa", None);
    let (_, run_b) = worker(&flow, &mut bridge, "wb", None);
    refused_archive(&mut bridge, "fix-login", "your own");

    // A stopped worker: its row alone, with no question, its worktree kept; then refused.
    stop(&flow, &mut bridge, &run_a, "wa");
    assert_eq!(archive_of(&mut bridge, &a), (json!(false), json!(false)));
    assert_eq!(app.state()["prompts"], json!([]), "nobody was asked");
    assert!(archived(&mut bridge, "wa"));
    assert!(
        flow.repo.join(".claude/worktrees/wa").is_dir(),
        "its worktree is kept"
    );
    refused_archive(&mut bridge, "wa", "archived already");

    // A turn not ended may still work; a background shell that runs keeps it, as it says.
    refused_archive(&mut bridge, "wb", "may still work");
    let place_b = flow.repo.join(".claude/worktrees/wb");
    turn(&mut app, &flow, &run_b, "wb");
    registered(&flow, &run_b, &place_b, "shell");
    refused_archive(&mut bridge, "wb", "background shell");
    assert!(!archived(&mut bridge, "wb"));

    // Idle in the registry: stopped and archived without asking, as the configuration allows.
    registered(&flow, &run_b, &place_b, "idle");
    assert_eq!(archive_of(&mut bridge, "wb"), (json!(true), json!(false)));
    assert_eq!(app.state()["prompts"], json!([]), "nobody was asked");
    stopped_and_archived(&mut app, &mut bridge, "wb");
    assert!(place_b.is_dir(), "its worktree is kept");

    archives_asked_after_agent_starts_ask(&mut app, &flow, &mut bridge);
    flow.exit_with(0);
}

/// After `agent-starts-ask`, a stop asks: `n` refuses it, then for a minute without asking; `y`
/// stops and archives the session.
fn archives_asked_after_agent_starts_ask(
    app: &mut crate::harness::App,
    flow: &Flow,
    bridge: &mut Bridge,
) {
    let (_, run_c) = worker(flow, bridge, "wc", None);
    let (_, run_d) = worker(flow, bridge, "wd", None);
    settled_idle(app, flow, &run_d, "wd");
    app.run_command("agent-starts-ask", None).unwrap();
    let id = bridge.call("session_archive", json!({ "session": "wd" }));
    answer(app, bridge, "n");
    let (said, error) = bridge.result(id);
    assert!(error && said.to_string().contains("refused"), "{said}");
    refused_archive(bridge, "wd", "a moment ago");
    assert!(!archived(bridge, "wd"));

    settled_idle(app, flow, &run_c, "wc");
    let id = bridge.call("session_archive", json!({ "session": "wc" }));
    let question = answer(app, bridge, "y");
    assert!(
        question.contains("stop idle session \"wc\" in "),
        "{question}"
    );
    let (done, error) = bridge.result(id);
    assert!(!error, "{done}");
    assert_eq!(
        (done["stopped"].clone(), done["asked"].clone()),
        (json!(true), json!(true))
    );
    stopped_and_archived(app, bridge, "wc");
}

/// The refusal of closing `space`, which must say `why`.
fn refused_close(bridge: &mut Bridge, space: &str, why: &str) {
    let (said, error) = bridge.tool_when_free("space_close", &json!({ "space": space }));
    assert!(error && said.to_string().contains(why), "{said}");
}

/// Whether session `name`'s terminal stopped as `k` stops it.
fn hung_up(state: &Value, name: &str) -> bool {
    terminal(state, &format!("*claude: {name}*"))
        .is_some_and(|terminal| terminal["ended"] == "stopped: session-resume to continue")
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrator_closes_its_own_space_once_its_turn_ends() {
    let spaces = PrivateRoot::new("space-close-tool");
    let config = format!(
        "agents_start_without_asking = true\nagents_start_limit = 4\n\n[spaces]\nroot = \"{}\"\n",
        spaces.0.display()
    );
    let flow = Flow::with_fake("space-close-tool", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);
    let own_place = spaces.0.join("fix-login");
    let own = run_in(&flow, &own_place);
    let (_, run_w) = worker(&flow, &mut bridge, "wa", None);
    refused_close(&mut bridge, "no-such-space", "no open space");

    // A worker whose turn has not ended keeps the space open; so does its background shell.
    refused_close(&mut bridge, "fix-login", "session \\\"wa\\\" of space");
    let place_w = flow.repo.join(".claude/worktrees/wa");
    turn(&mut app, &flow, &run_w, "wa");
    // `done.txt` holds a draft at the prompt, which a stop would lose.
    refused_close(&mut bridge, "fix-login", "has text in its input box");
    turn_ends_empty(&mut app, &flow, &run_w, "wa");
    registered(&flow, &run_w, &place_w, "shell");
    refused_close(&mut bridge, "fix-login", "background shell");
    registered(&flow, &run_w, &place_w, "idle");

    // A space the person marked permanent is refused, by name; unmarked, it may be closed
    // again (ADR 0275).
    space_menu(&mut app, "P");
    app.wait_for("the space marked", |state| {
        echo(state) == "Space Fix login is now permanent: no agent closes it"
    });
    refused_close(
        &mut bridge,
        "fix-login",
        "space \\\"Fix login\\\" is permanent: only the person closes it",
    );
    space_menu(&mut app, "P");
    app.wait_for("the mark taken off", |state| {
        echo(state) == "Space Fix login is no longer permanent"
    });

    // Removing its own worker's worktree while the worker's box holds a draft asks the
    // person, showing it; `n` keeps it, and the agent hears no word of it (ADR 0248). Before,
    // the removal stopped the worker with no word, and the draft was lost.
    let buffer_w = "*claude: wa*";
    print(&mut app, &flow, &run_w, "wa", DONE);
    app.wait_for("the worker's draft on screen", |state| {
        terminal(state, buffer_w).is_some_and(|t| t["rows"].to_string().contains("cat now.txt"))
    });
    let own_call = json!({ "path": place_w.display().to_string() });
    let id = bridge.call_when_free(&mut app, "worktree_remove", &own_call);
    let question = answer(&mut app, &bridge, "n");
    assert!(question.contains("input box"), "{question}");
    let (said, error) = bridge.result(id);
    assert!(error && said.to_string().contains("refused"), "{said}");
    assert!(!said.to_string().contains("now.txt"), "{said}");
    assert!(place_w.is_dir(), "its worktree is kept");
    print(&mut app, &flow, &run_w, "wa", IDLE);
    app.wait_for("the worker's box empty again", |state| {
        terminal(state, buffer_w)
            .is_some_and(|t| t["rows"].to_string().contains("write a test for"))
    });

    // Its own space: answered at once, with no question, and still open while its turn goes on.
    let (said, error) = bridge.tool_when_free("space_close", &json!({ "space": "fix-login" }));
    assert!(!error, "{said}");
    assert_eq!(
        (said["closed"].clone(), said["closes"].clone()),
        (json!(false), json!("after this turn"))
    );
    let state = app.state();
    assert_eq!(state["prompts"], json!([]), "nobody was asked");
    assert!(
        echo(&state).contains("once its turn ends"),
        "{}",
        echo(&state)
    );
    assert!(space(&state, "fix-login").is_some_and(|s| s["archived"] != true));

    // Its turn ends, idle in the registry: the space closes, both sessions stopped.
    registered(&flow, &own, &own_place, "idle");
    turn_ends_empty(&mut app, &flow, &own, "fix-login");
    let state = app.wait_for("the space closed", |state| {
        space(state, "fix-login").is_some_and(|s| s["archived"] == true)
    });
    assert!(echo(&state).contains("after its turn"), "{}", echo(&state));
    app.wait_for("its sessions stopped and archived", |state| {
        ended_archived(state, "wa") && ended_archived(state, "fix-login")
    });
    assert!(place_w.is_dir(), "its worktree is kept");
    flow.exit_with(0);
}

/// An archive closes a session's terminal once it ended (ADR 0275): `session-archive` in a
/// running worker's own buffer leaves it running and its terminal open, and stopped, its
/// terminal stays while the person is at it. Once they left, it closes, but not while its input
/// box holds the person's draft.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_archived_sessions_terminal_closes_once_it_ended_unless_it_holds_a_draft() {
    let spaces = PrivateRoot::new("archive-closes");
    let config = format!(
        "agents_start_without_asking = true\nagents_start_limit = 4\n\n[spaces]\nroot = \"{}\"\n",
        spaces.0.display()
    );
    let flow = Flow::with_fake("archive-closes", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);
    let (_, run_a) = worker(&flow, &mut bridge, "wa", None);
    let (_, run_b) = worker(&flow, &mut bridge, "wb", None);
    // `done.txt` leaves a draft at wa's prompt; wb's box ends empty.
    turn(&mut app, &flow, &run_a, "wa");
    turn_ends_empty(&mut app, &flow, &run_b, "wb");
    archive_and_stop(&mut app, "wa");
    archive_and_stop(&mut app, "wb");
    show(&mut app, "*claude: fix-login*");
    app.wait_for("wb's terminal closed", |state| {
        terminal(state, "*claude: wb*").is_none()
    });
    let state = app.state();
    assert!(
        terminal(&state, "*claude: wa*").is_some(),
        "the draft is kept"
    );
    assert_eq!(session_archived(&state, "wa"), Some(true));
    assert_eq!(session_archived(&state, "wb"), Some(true));
    flow.exit_with(0);
}

/// Shows the buffer called `name` in the selected window.
fn show(app: &mut crate::harness::App, name: &str) {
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

/// Archives session `name` from its own buffer while it runs, then stops it there, saying yes
/// if asked: its terminal stays open while shown.
fn archive_and_stop(app: &mut crate::harness::App, name: &str) {
    let buffer = format!("*claude: {name}*");
    show(app, &buffer);
    app.run_command("session-archive", None).unwrap();
    app.wait_for("archived, running still", |state| {
        session_archived(state, name) == Some(true) && !hung_up(state, name)
    });
    app.run_command("session-stop", None).unwrap();
    let state = app.wait_for("stopped, or asked", |state| {
        hung_up(state, name) || asks(state).is_some()
    });
    if asks(&state).is_some() {
        app.send_keys("y");
        app.wait_for("stopped", |state| hung_up(state, name));
    }
    // A moment for a sweep after the end: shown, it stays open.
    thread::sleep(Duration::from_millis(300));
    let state = app.state();
    assert!(terminal(&state, &buffer).is_some(), "{name} shown, kept");
    assert_eq!(state["buffer"]["name"], buffer.as_str());
}

/// The person's `C-c a w` on `branch`, in the space in front: the worktree's place.
pub(super) fn persons_worktree(
    app: &mut crate::harness::App,
    flow: &Flow,
    branch: &str,
) -> PathBuf {
    app.send_keys("C-c a w");
    app.wait_for("the branch prompt", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("Worktree branch"))
    });
    app.send_keys(&format!("{} RET", keys(branch)));
    app.wait_for("*Brief*", |state| state["buffer"]["name"] == "*Brief*");
    app.send_keys(&keys("Work."));
    app.send_keys("C-c C-c");
    let buffer = format!("*claude: {branch}*");
    app.wait_for("the session's terminal", |state| {
        terminal(state, &buffer).is_some()
    });
    flow.repo.join(".claude/worktrees").join(branch)
}

/// An orchestrator's `worktree_remove` of a worktree that holds a session of another space asks
/// the person instead of refusing (ADR 0221): a draft in that session's input box refuses,
/// naming it and its space; settled, the question names it, its space and what `y` does to it,
/// with the branch's commits; `y` stops and archives it and removes the worktree, which that
/// space forgets, and the space stays open.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_orchestrators_removal_of_another_spaces_session_asks_the_person() {
    let spaces = PrivateRoot::new("space-remove-other");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake("space-remove-other", &config, FAKE);
    let mut place = PathBuf::new();
    let (mut app, mut bridge, _) = orchestrated_after(&flow, &spaces, |app| {
        place = persons_worktree(app, &flow, "e2e-other");
    });
    let run = run_in(&flow, &place);
    let held = |state: &Value| {
        space(state, "repo")
            .and_then(|s| s["worktrees"].as_array().cloned())
            .is_some_and(|w| w.contains(&json!(place.display().to_string())))
    };
    assert!(held(&app.state()), "the repository's space holds it");
    let call = json!({ "path": place.display().to_string() });

    // Its turn ends with Claude Code's suggestion faint in its empty box: no draft. The
    // orchestrator's listing counts the session, and says the removal asks for it alone.
    turn(&mut app, &flow, &run, "e2e-other");
    print(&mut app, &flow, &run, "e2e-other", SUGGESTED);
    let buffer = "*claude: e2e-other*";
    app.wait_for("the suggestion on screen", |state| {
        terminal(state, buffer).is_some_and(|t| t["rows"].to_string().contains("un the tests"))
    });
    registered(&flow, &run, &place, "idle");
    let row = listed_row(&mut bridge, "e2e-other");
    assert_eq!(
        (row["removable"].clone(), row["asks_person"].clone()),
        (json!(false), json!(true)),
        "{row}"
    );
    assert_eq!(row["sessions"], json!(["1 outside your space"]), "{row}");
    let kept = row["kept_because"].to_string();
    assert!(
        !kept.contains("input box"),
        "a suggestion is no draft: {row}"
    );

    // `done.txt` leaves a draft at its prompt, which a stop would lose: the listing counts it
    // and never quotes it, and the question quotes it (ADR 0248).
    print(&mut app, &flow, &run, "e2e-other", DONE);
    app.wait_for("the draft on screen", |state| {
        terminal(state, buffer).is_some_and(|t| t["rows"].to_string().contains("cat now.txt"))
    });
    let row = listed_row(&mut bridge, "e2e-other");
    let kept = row["kept_because"].to_string();
    assert!(kept.contains("has text in its input box"), "{row}");
    assert!(!row.to_string().contains("now.txt"), "{row}");

    let id = bridge.call_when_free(&mut app, "worktree_remove", &call);
    let question = answer(&mut app, &bridge, "y");
    // Whole, or in the short form a frame too narrow for it asks: both say what goes, the
    // short one that `?` shows the draft.
    for said in [
        "\"e2e-other\" of space \"repo\"",
        "stopped",
        "archived",
        "has no commits of its own",
        "input box, which the removal loses",
    ] {
        assert!(question.contains(said), "{said}: {question}");
    }
    assert!(
        question.contains("\"cat now.txt\"") || question.contains("? shows it"),
        "{question}"
    );
    let (removed, error) = bridge.result(id);
    assert!(!error, "{removed}");
    assert_eq!(removed["asked"], true, "{removed}");
    assert_eq!(removed["drafts"], 1, "{removed}");
    assert!(!removed.to_string().contains("now.txt"), "{removed}");
    assert_eq!(removed["archived"], 1, "{removed}");
    assert!(!place.exists(), "the worktree is still there");
    let listed = flow.git(&flow.repo, &["branch", "--list", "e2e-other"]);
    assert!(listed.contains("e2e-other"), "the branch went");
    let state = app.wait_for("the other space forgot it", |state| !held(state));
    let archived = super::worktrees::session_archived(&state, "e2e-other");
    assert_eq!(archived, Some(true), "{state}");
    assert!(
        space(&state, "repo").is_some_and(|s| s["archived"] != true),
        "the other space was closed"
    );
    flow.exit_with(0);
}

/// The orchestrator's `worktree_list` row of `branch` in the repository `repo`.
fn listed_row(bridge: &mut Bridge, branch: &str) -> Value {
    let (listed, error) = bridge.tool("worktree_list", json!({ "repo": "repo" }));
    assert!(!error, "{listed}");
    (listed["worktrees"].as_array().into_iter().flatten())
        .find(|row| row["branch"] == branch)
        .cloned()
        .unwrap_or_else(|| panic!("{listed}"))
}

/// A worker's `worktree_remove` of a worktree that holds a session outside the worker's own
/// space asks the person too (ADR 0221): its listing says so, and `y` stops and archives that
/// session and removes the worktree.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_workers_removal_of_another_spaces_session_asks_the_person() {
    let spaces = PrivateRoot::new("space-remove-worker");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake("space-remove-worker", &config, FAKE);
    let mut place = PathBuf::new();
    let (mut app, mut bridge, _) = orchestrated_after(&flow, &spaces, |app| {
        place = persons_worktree(app, &flow, "e2e-other");
    });
    let run = run_in(&flow, &place);
    let (_, run_w) = worker(&flow, &mut bridge, "wa", Some(&mut app));
    let mut worker = Bridge::start(&flow, &run_w);
    turn_ends_empty(&mut app, &flow, &run, "e2e-other");
    registered(&flow, &run, &place, "idle");

    let (listed, error) = worker.tool_when_free("worktree_list", &json!({}));
    assert!(!error, "{listed}");
    let row = (listed["worktrees"].as_array().into_iter().flatten())
        .find(|row| row["branch"] == "e2e-other")
        .unwrap_or_else(|| panic!("{listed}"));
    assert_eq!(row["asks_person"], json!(true), "{row}");

    let call = json!({ "path": place.display().to_string() });
    let id = worker.call_when_free(&mut app, "worktree_remove", &call);
    let question = answer(&mut app, &worker, "y");
    assert!(
        question.contains("\"e2e-other\" of space \"repo\""),
        "{question}"
    );
    let (removed, error) = worker.result(id);
    assert!(!error, "{removed}");
    assert_eq!(removed["asked"], true, "{removed}");
    assert_eq!(removed["archived"], 1, "{removed}");
    assert!(!place.exists(), "the worktree is still there");
    let state = app.state();
    let archived = super::worktrees::session_archived(&state, "e2e-other");
    assert_eq!(archived, Some(true), "{state}");
    flow.exit_with(0);
}

/// An orchestrator the person replaced, resumed, is told it is a former one and why, by
/// `space_status`, and a call that needs a project says it runs in none, with what it may
/// still name, instead of calling its project untrusted (ADR 0223).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_former_orchestrator_is_told_its_part_and_why_it_has_no_project() {
    let spaces = PrivateRoot::new("space-former");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake("space-former", &config, FAKE);
    let (mut app, mut bridge, _) = orchestrated(&flow, &spaces);
    let (status, _) = bridge.tool("space_status", json!({}));
    assert_eq!(status["your_role"], "orchestrator", "{status}");
    let old = status["sessions"][0]["id"].as_str().unwrap().to_owned();
    let dir = spaces.0.join("fix-login");
    fs::write(dir.join("handoff.md"), "Where things are.\n").unwrap();
    let old_run = run_in(&flow, &dir);
    app.run_command("space-orchestrator-replace", None).unwrap();
    flow.scratch.write(&format!("go.{}", old_run.pid), b"0");
    app.wait_for("the successor", |state| {
        space(state, "fix-login")
            .is_some_and(|s| s["orchestrator"].as_str().is_some_and(|id| id != old))
    });
    // The old one keeps its buffer's name; the successor's is the second.
    app.wait_for("the old one stopped", |state| {
        super::worktrees::terminal(state, "*claude: fix-login*")
            .is_some_and(|terminal| terminal["ended"].is_string())
    });
    app.send_keys(&format!(
        "C-x b {} RET",
        super::worktrees::keys("*claude: fix-login*")
    ));
    app.wait_for("its buffer", |state| {
        state["buffer"]["name"] == "*claude: fix-login*"
    });
    app.run_command("session-resume", None).unwrap();
    let mut former = Bridge::start(&flow, &resumed_run(&flow, &old));

    let (status, error) = former.tool("space_status", json!({}));
    assert!(!error, "{status}");
    assert_eq!(status["your_role"], "former orchestrator", "{status}");
    let because = status["former_because"].as_str().unwrap_or_default();
    assert!(because.contains("replaced"), "{status}");
    for call in [json!({}), json!({ "repo": "repo" })] {
        let (said, error) = former.tool("worktree_list", call);
        let said = said.to_string();
        assert!(error, "{said}");
        assert!(
            said.contains("no longer its space's orchestrator"),
            "{said}"
        );
        assert!(said.contains("replaced"), "{said}");
        assert!(!said.contains("not trusted"), "{said}");
    }
    flow.exit_with(0);
}

pub(crate) mod brought_back;
