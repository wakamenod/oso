//! A TUI session carried over `oso-restart` and switched to native (ADR 0165, part 4d-2), whose
//! `claude -p` asks the person's permission on its own stream (ADR 0195): it is the new
//! instance's own child, asked as any native session is, not judged by when the carried TUI
//! started.
//!
//! Must not depend on: the app's internals. Driven by its control socket and the fake alone.

use std::fs;

use serde_json::{Value, json};

use super::super::super::harness::App;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::switch::{IDLE, switch_back, tui_idle};
use super::{Flow, composer_docked, request, text};

/// The fake: run `N` from 1 logs its arguments to `run.N`. With `-p`, it prints `stream.jsonl`
/// and asks on its standard output about call `t1`, writing oso's answer to `answer`, and reads
/// its input to its end. Else it is a TUI that shows `idle.txt` until it is hung up.
const CARRIED_FAKE: &str = r#"#!/bin/sh
dir='DIR'
n=$(ls "$dir" | grep -c '^run\.')
n=$((n+1))
for a in "$@"; do printf 'arg %s\n' "$a"; done > "$dir/tmp.$n"
mv "$dir/tmp.$n" "$dir/run.$n"
if [ "$1" = -p ]; then
  cat "$dir/stream.jsonl"
  printf '%s\n' '{"type":"control_request","request_id":"req-2","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"make"},"tool_use_id":"t1"}}'
  while IFS= read -r line; do
    case "$line" in
    *'"control_response"'*)
      printf '%s\n' "$line" > "$dir/tmp.answer"
      mv "$dir/tmp.answer" "$dir/answer"
      ;;
    esac
  done
  exit 0
fi
h=
trap 'h=1' HUP
printf '\033[2J\033[H'
cat "$dir/idle.txt"
while [ -z "$h" ]; do sleep 0.1; done
exit 0
"#;

/// What the `-p` fake prints: its start, and the call it asks about.
fn stream() -> String {
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "make"}},
        ]}}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_tui_carried_over_a_restart_and_switched_to_native_asks_the_person() {
    let flow = Flow::with("native-carried-asks", CARRIED_FAKE, &stream()).without_hosts();
    flow.scratch.write("idle.txt", IDLE.as_bytes());
    // A TUI session, as one started before native sessions were the default.
    let config = fs::read_to_string(&flow.config).unwrap();
    let tui = config.replacen("[sessions]\n", "[sessions]\nmode = \"tui\"\n", 1);
    assert_ne!(tui, config, "the flow's config has a [sessions] table");
    fs::write(&flow.config, tui).unwrap();
    let mut old = flow.start();
    old.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut old, "proj");
    old.wait_for("the project trusted", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| !modeline.contains("restricted"))
    });
    old.run_command("claude", None).unwrap();
    tui_idle(&mut old);

    // Its `claude` is carried over the restart, as the new instance's child no longer.
    let before = old.instances_beside();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut app = App::started_by_a_restart_of(&old, &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    app.wait_until_ready();
    app.send_keys("C-x b");
    app.send_keys(&keys("*claude: proj*"));
    app.send_keys("RET");
    tui_idle(&mut app);
    // The new instance takes over for a moment after it draws, when no session switches. The
    // channel its sessions want, off since the restart, comes on once that is over.
    app.wait_for("the takeover's end", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.starts_with("Agent  "))
    });

    request::keyboard(&mut app, request::Keyboard::Japanese);
    // Switched to native: `claude -p` is the new instance's own child, and asks on its stream.
    switch_back(&mut app);
    let native = flow.wait_for_file("run.2");
    assert!(native.lines().any(|line| line == "arg -p"), "{native}");
    request::request(&mut app, "the block");
    app.send_keys("C-c C-o");
    let state = app.wait_for("the transcript", |state| {
        state["buffer"]["name"] == "*claude: proj*"
    });
    assert!(text(&state).ends_with("\n$ make"), "{state}");
    request::go(&mut app);
    request::allow(&mut app);
    let answer = flow.wait_for_file("answer");
    assert_eq!(
        super::said(answer.trim_end()),
        json!({"behavior": "allow", "updatedInput": {"command": "make"}})
    );
    // Answered, point goes to the conversation: as any back from the TUI it has its composer hidden (ADR 0308).
    app.wait_for("the conversation", |state| {
        state["buffer"]["name"] == "*claude: proj*" && state["composer"]["hidden"] == true
    });
    app.send_keys("a");
    app.wait_for("the composer docked", composer_docked);
    let _ = app.exchange("exit", None);
}
