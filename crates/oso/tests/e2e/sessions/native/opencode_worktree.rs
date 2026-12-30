//! A worktree the person makes by a key, whose session runs on opencode (ADR 0341, step 6.9), with the
//! fake ACP agent in its place.
//!
//! Must not depend on: the app's internals. What an agent makes has its own flows.

use std::fs;

use super::super::super::worktrees::{Flow, asks, keys};
use super::opencode::{FAKE, read_in, script};
use super::text;

/// Opens `*Brief*` for a worktree on `branch`, and gives what oso says of it.
fn brief(app: &mut super::super::super::harness::App, branch: &str) -> String {
    app.send_keys("C-c a w");
    app.wait_for("the branch prompt", |state| {
        asks(state).is_some_and(|prompt| prompt.starts_with("Worktree branch"))
    });
    app.send_keys(&format!("{} RET", keys(branch)));
    let state = app.wait_for("*Brief*", |state| {
        state["buffer"]["name"] == "*Brief*"
            && state["echo"].to_string().contains("Write the brief")
    });
    state["echo"].as_str().unwrap_or_default().to_owned()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_persons_worktree_runs_on_opencode_and_so_does_one_made_from_a_session() {
    let agent = env!("CARGO_BIN_EXE_fake-acp-agent");
    let fake = FAKE.replace("AGENT", agent);
    let flow = Flow::with_fake("opencode-worktree", "driver = \"opencode\"\n", &fake);
    let dir = flow.scratch.path().to_path_buf();
    let config = fs::read_to_string(dir.join("config.toml")).unwrap();
    let ours = format!("opencode = \"{}\"\n", dir.join("fake-claude").display());
    // Natively, which opencode's sessions are alone.
    flow.scratch.write(
        "config.toml",
        config.replace("mode = \"tui\"\n", &ours).as_bytes(),
    );
    (flow.scratch).write("script.json", script().to_string().as_bytes());
    let (mut app, _) = flow.start();

    let said = brief(&mut app, "e2e-work");
    assert!(said.contains("starts its session on opencode"), "{said}");
    app.send_keys(&keys("Fix the parser"));
    app.send_keys("C-c C-c");
    // A new session of the person's shows its composer, ready to type (ADR 0308).
    app.wait_for("its composer", |state| {
        state["buffer"]["name"] == "*compose: e2e-work*"
    });
    app.send_keys("C-c C-o");
    app.wait_for("the worktree's session", |state| {
        state["buffer"]["name"] == "*opencode: e2e-work*"
    });
    flow.scratch.write("plug", b"");
    app.wait_for("the reply", |state| {
        text(state).contains("There is one file.")
    });
    let args = fs::read_to_string(dir.join("args")).unwrap();
    assert_eq!(args.trim(), "acp");
    let place = fs::canonicalize(flow.repo.join(".claude/worktrees/e2e-work")).unwrap();
    let new = read_in(&dir, "session/new");
    assert_eq!(new[0]["params"]["cwd"], place.display().to_string());
    // Its brief is its first message, and says nothing of a tool that opencode has not.
    let prompts = read_in(&dir, "session/prompt");
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    let first = prompts[0]["params"]["prompt"][0]["text"].as_str().unwrap();
    assert!(first.starts_with("You are in a git worktree of"), "{first}");
    assert!(first.ends_with("Fix the parser"), "{first}");
    assert!(!first.contains("SendMessage"), "{first}");

    // One made from that session does too, and is told whose work it takes over: no agent started it, so it files no report.
    let said = brief(&mut app, "e2e-next");
    assert!(said.contains("starts its session on opencode"), "{said}");
    app.send_keys(&keys("Fix the lexer"));
    app.send_keys("C-c C-c");
    app.wait_for("the next worktree's session", |state| {
        state["buffer"]["name"] == "*compose: e2e-next*"
    });
    // Each process starts the file of what it read anew.
    app.wait_for("its brief", |_| {
        read_in(&dir, "session/prompt").iter().any(|prompt| {
            let text = prompt["params"]["prompt"][0]["text"].as_str();
            text.is_some_and(|text| {
                text.contains("This work was handed to you by session \"e2e-work\".")
                    && !text.contains("session_report")
                    && text.ends_with("Fix the lexer")
            })
        })
    });
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
