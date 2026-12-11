//! An agent's `space_new` (ADR 0265), from an issue space's orchestrator whose fake `claude`
//! runs the `oso mcp` its `--mcp-config` names, as in `space_tools`. A blank description, a line
//! break in it, and an orchestrator's call that names no repository are refused before anyone
//! is asked. A repository oso does not trust asks even as the configuration allows starts: `n`
//! refuses it, then for a minute; `y` makes the space behind the person, the space in front
//! unchanged, marked as the caller's, the repository restricted, and its orchestrator started
//! in the space's directory, the reply naming it. A trusted repository oso knows goes without
//! asking, and a third space within the hour is refused.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the limits, the
//! words and the record's field have their own tests.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::session_tools::{Bridge, FAKE, answer, run_in};
use super::space_tools::orchestrated;
use super::spaces::{PrivateRoot, space};
use super::worktrees::Flow;

/// `space_new` for `description` over `repo`, called `name` if given, as `bridge`'s call.
fn make(bridge: &mut Bridge, description: &str, repo: &Path, name: Option<&str>) -> u64 {
    let mut arguments = json!({
        "description": description,
        "repo": repo.display().to_string(),
    });
    if let Some(name) = name {
        arguments["name"] = json!(name);
    }
    bridge.call("space_new", arguments)
}

/// The directories `args` gives with `--add-dir`, as `--add-dir=PATH` or `--add-dir PATH`,
/// each by its real path where it has one, so that `/tmp` and `/private/tmp` are one. Other
/// arguments may name a repository too: the system prompt lists the space's repositories.
fn added_dirs(args: &[String]) -> Vec<PathBuf> {
    let real = |path: &str| fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
    let mut dirs = Vec::new();
    let mut next_is_dir = false;
    for arg in args {
        if next_is_dir {
            dirs.push(real(arg));
            next_is_dir = false;
        } else if let Some(dir) = arg.strip_prefix("--add-dir=") {
            dirs.push(real(dir));
        } else {
            next_is_dir = arg == "--add-dir";
        }
    }
    dirs
}

/// Whether `said` is an error that says `words`.
fn refused(said: &(Value, bool), words: &str) -> bool {
    said.1 && said.0.to_string().contains(words)
}

/// What `space_new` refuses before anyone is asked: an orchestrator's call that names no
/// repository, as it runs in none, and a blank description or one with a line break.
fn refused_before_asking(bridge: &mut Bridge, other: &Path) {
    let said = bridge.tool("space_new", json!({ "description": "Reports" }));
    assert!(refused(&said, "name the repository"), "{said:?}");
    let blank = json!({ "description": "  ", "repo": other.display().to_string() });
    assert!(refused(&bridge.tool("space_new", blank), "blank"));
    let broken = json!({ "description": "a\nb", "repo": other.display().to_string() });
    assert!(refused(&bridge.tool("space_new", broken), "line break"));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_makes_a_space_behind_the_person() {
    let spaces = PrivateRoot::new("space-new");
    let config = format!(
        "agents_start_without_asking = true\n\n[spaces]\nroot = \"{}\"\n",
        spaces.0.display()
    );
    let flow = Flow::with_fake("space-new", &config, FAKE);
    let (mut app, mut bridge, other) = orchestrated(&flow, &spaces);
    let scratch = fs::canonicalize(flow.scratch.path()).unwrap();

    refused_before_asking(&mut bridge, &other);

    // One oso does not trust asks, though the configuration allows starts: `n` refuses it,
    // then for a minute without asking.
    let id = make(&mut bridge, "Other work", &other, None);
    let question = answer(&mut app, &bridge, "n");
    assert!(question.contains("make space"), "{question}");
    assert!(question.contains("joins restricted"), "{question}");
    assert!(refused(&bridge.result(id), "refused"));
    let id = make(&mut bridge, "Other work", &other, None);
    assert!(refused(&bridge.result(id), "a moment ago"));

    // `y`: the space is made behind the person, restricted, marked as the caller's, and its
    // orchestrator starts in its own directory; the reply names it.
    let reports = scratch.join("reports");
    fs::create_dir(&reports).unwrap();
    flow.git(&reports, &["init", "-q", "-b", "main"]);
    let description = "Monthly reports for the team";
    let id = make(&mut bridge, description, &reports, Some("Reports"));
    let question = answer(&mut app, &bridge, "y");
    assert!(question.contains("make space \"Reports\""), "{question}");
    let (made, error) = bridge.result(id);
    assert!(!error, "{made}");
    assert_eq!(made["asked"], true, "{made}");
    assert_eq!(made["space"], "reports", "{made}");
    assert_eq!(made["display_name"], "Reports", "{made}");
    assert_eq!(made["orchestrator"], "reports", "{made}");
    assert_eq!(made["repository"]["trusted"], false, "{made}");
    let note = made["note"].to_string();
    assert!(note.contains("SendMessage to reports"), "{note}");
    assert!(note.contains("trust-project"), "{note}");
    let state = app.state();
    assert_eq!(state["sessions"]["space"], "fix-login", "made behind");
    let kept = space(&state, "reports").expect("the space").clone();
    assert_eq!(kept["made_by"], "fix-login", "{kept}");
    assert_eq!(kept["description"], description, "{kept}");
    let run = run_in(&flow, &spaces.0.join("reports"));
    let reports = fs::canonicalize(&reports).unwrap();
    assert!(
        !added_dirs(&run.args).contains(&reports),
        "a restricted repository is given no --add-dir: {:?}",
        run.args
    );

    // A trusted repository oso knows goes without asking.
    let repo = fs::canonicalize(&flow.repo).unwrap();
    let id = make(&mut bridge, "Second look at login", &repo, None);
    let (made, error) = bridge.result(id);
    assert!(!error, "{made}");
    assert_eq!(made["asked"], false, "{made}");
    assert_eq!(app.state()["prompts"], json!([]), "nothing is asked");
    let slug = made["space"].as_str().unwrap().to_owned();
    let run = run_in(&flow, &spaces.0.join(&slug));
    assert!(
        added_dirs(&run.args).contains(&repo),
        "a trusted repository is given with --add-dir: {:?}",
        run.args
    );

    // A third space within the hour is refused.
    let id = make(&mut bridge, "Third", &repo, None);
    assert!(refused(&bridge.result(id), "2 spaces in the last hour"));
    flow.exit_with(0);
}
