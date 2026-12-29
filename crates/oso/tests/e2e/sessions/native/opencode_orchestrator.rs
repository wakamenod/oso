//! A space's orchestrator on opencode (ADR 0341, step 9.5), with the fake ACP agent in its place: `space-new`
//! starts it in the space's directory where `[spaces] orchestrator-driver` says so, by oso's rules though the person's
//! setting is `"own"`, told what it is by two files; and it does not come back while a link is in a file's place.
//!
//! Must not depend on: the app's internals. What opencode does with the configuration was measured.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::spaces::{self, PrivateRoot, space};
use super::super::super::worktrees::keys;
use super::opencode::{read_in, script};
use super::opencode_resume::line;
use super::opencode_started::with_opencode;
use super::{tracked, wakes};

/// The person's own sessions stay on Claude Code, and opencode's own rules count for them.
const SET: &str = "opencode_permissions = \"own\"\n";

const NAME: &str = "*opencode: fix-login*";

/// The configuration of the process started last, taken away for the next one's.
fn configuration(app: &mut App, dir: &Path) -> Value {
    let file = dir.join("config.json");
    app.wait_for("the process's configuration", |_| file.exists());
    let config = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    fs::remove_file(&file).unwrap();
    config
}

/// The two files of what the orchestrator is told.
fn told(config: &Value) -> [PathBuf; 2] {
    let files = config["instructions"].as_array().unwrap();
    assert_eq!(files.len(), 2, "{config}");
    [0, 1].map(|at| PathBuf::from(files[at].as_str().unwrap()))
}

fn runs_by_osos_rules(config: &Value, repository: &Path) {
    let plugins = config["plugins"].as_array().unwrap();
    assert_eq!(plugins[0]["options"]["hook"], true, "{config}");
    assert!(plugins.contains(&json!("-opencode.tools")), "{config}");
    let reads = json!([repository.display().to_string()]);
    assert_eq!(plugins[0]["options"]["reads"], reads, "{config}");
    let policies = config["policies"].to_string();
    assert!(policies.contains("oso_space_status"), "{config}");
    assert!(!policies.contains("oso_session_start"), "{config}");
    // The person started it, so it has no report to file.
    assert!(!policies.contains("\"oso_session_report:*\""), "{config}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_spaces_orchestrator_starts_on_opencode_and_not_without_what_it_is_told() {
    let spaces = PrivateRoot::new("opencode-orchestrator");
    let flow = wakes::flow_of("opencode-orchestrator", &spaces, SET, wakes::FAKE);
    let file = flow.scratch.path().join("config.toml");
    let written = fs::read_to_string(&file).unwrap();
    let driver = "[spaces]\norchestrator-driver = \"opencode\"\n";
    fs::write(&file, written.replace("[spaces]\n", driver)).unwrap();
    let mut script = script();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.push(json!({ "method": "session/resume", "do": [{ "reply": {} }] }));
    with_opencode(&flow, &script);
    let dir = flow.scratch.path().to_path_buf();
    let repository = fs::canonicalize(&flow.repo).unwrap();

    let (mut app, _) = flow.start();
    app.send_keys("C-c a O");
    spaces::answer(&mut app, "Describe the space:", "Fix login");
    app.wait_for("the orchestrator, its composer selected", |state| {
        state["buffer"]["name"] == "*compose: fix-login*"
            && space(state, "fix-login").is_some_and(|s| s["orchestrator"].is_string())
    });
    let config = configuration(&mut app, &dir);
    runs_by_osos_rules(&config, &repository);
    let [text, about] = told(&config);
    let text = fs::read_to_string(text).unwrap();
    assert!(text.contains("You are the orchestrator of an issue space"));
    assert!(text.contains("session_message"), "{text}");
    let said = fs::read_to_string(&about).unwrap();
    assert!(said.contains("# This space: fix-login"), "{said}");
    assert!(said.contains(&repository.display().to_string()), "{said}");
    flow.scratch.write("plug", b"");
    app.wait_for("its session", |_| read_in(&dir, "session/new").len() >= 2);
    let made = &read_in(&dir, "session/new")[1]["params"];
    let directory = fs::canonicalize(spaces.0.join("fix-login")).unwrap();
    assert_eq!(made["cwd"], directory.display().to_string());
    assert_eq!(read_in(&dir, "session/prompt"), Vec::<Value>::new());
    // One never written to has no conversation to come back to.
    wakes::compose_in(&mut app, NAME, "Hello");
    app.wait_for("its reply", |state| {
        line(state).contains("There is one file.")
    });

    // Stopped and resumed, it is told the same, by files that oso looked at again.
    let stop = |app: &mut App| {
        app.send_keys(&format!("C-x b {} RET", keys(NAME)));
        app.wait_for("its buffer", |state| state["buffer"]["name"] == NAME);
        // `session-stop` asks while it works, and its reply shows before the tracker hears that its turn ended.
        app.wait_for("its turn over", |state| tracked(state) != "working");
        app.run_command("session-stop", None).unwrap();
        app.wait_for("the session stopped", |state| {
            (state["modeline"].as_str()).is_some_and(|line| line.contains("stopped"))
        });
    };
    stop(&mut app);
    fs::write(&about, "another text").unwrap();
    app.run_command("session-resume", None).unwrap();
    let again = configuration(&mut app, &dir);
    runs_by_osos_rules(&again, &repository);
    assert_eq!(told(&again), told(&config));
    assert_eq!(fs::read_to_string(&about).unwrap(), said);

    // With a link in a file's place it does not start, and says why.
    stop(&mut app);
    fs::remove_file(&about).unwrap();
    std::os::unix::fs::symlink(flow.repo.join("README.md"), &about).unwrap();
    app.run_command("session-resume", None).unwrap();
    app.wait_for("why it did not start", |state| {
        let why = "what the orchestrator is told is not in place";
        line(state).contains(why)
            || state["echo"]
                .as_str()
                .is_some_and(|echo| echo.contains(why))
    });
    assert!(!dir.join("config.json").exists(), "it started");
    flow.exit_with(0);
}
