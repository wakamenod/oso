//! A native session carried over a real `oso-restart` in the middle of a reply, with no card
//! (ADR 0281, step 6): the turn holds no restart that carries it. The new instance draws the
//! transcript the CLI wrote, the reply's first part once, then the rest from the same process,
//! which ends the turn there: no second start, and no note that it stopped.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.
//!
//! The fake and the helpers here serve the other flows of step 6 too.

use std::ffi::OsStr;
use std::fs;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::super::harness::{App, sockets};
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::modes::send;
use super::restart::session_id;
use super::{Flow, in_composer, text, tracked};

/// A `claude -p` whose turn, given a message, says "first half" at once and "second half" with
/// its result once the flow writes `go`: a thread of the script waits, so that the script reads
/// on and answers every request of oso's meanwhile, and no request of oso's waits. It says the
/// message again as taken (`isReplay`), as the CLI does. It writes what it read to `in.N`, its
/// arguments to `run.N` and its process id to `pid.N`. `initialize` is refused.
pub(super) const TURN_FAKE: &str = r#"#!/bin/sh
dir='DIR'
n=$(ls "$dir" | grep -c '^run\.')
n=$((n+1))
for a in "$@"; do printf 'arg %s\n' "$a"; done > "$dir/tmp.$n"
mv "$dir/tmp.$n" "$dir/run.$n"
echo $$ > "$dir/pid.$n"
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$dir/in.$n"
  case "$line" in
    *'"control_request"'*)
      id=$(printf '%s\n' "$line" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')
      printf '{"type":"control_response","response":{"subtype":"error","request_id":"%s","error":"unsupported"}}\n' "$id" ;;
    *'"type":"user"'*)
      said=$(printf '%s\n' "$line" | sed 's/.*"content":"\([^"]*\)".*/\1/')
      printf '%s\n' '{"type":"system","subtype":"init","cwd":"/w","session_id":"s","permissionMode":"default","capabilities":[]}'
      printf '{"type":"user","isReplay":true,"message":{"content":"%s"}}\n' "$said"
      printf '%s\n' '{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"first half"}]}}'
      (
        while [ ! -f "$dir/go" ]; do sleep 0.1; done
        printf '%s\n' '{"type":"assistant","message":{"id":"m2","content":[{"type":"text","text":"second half"}]}}'
        printf '%s\n' '{"type":"result","subtype":"success","duration_ms":900}'
      ) & ;;
  esac
done
wait
"#;

/// A session started with [`TURN_FAKE`] in a new instance, with `set` in its environment, its
/// first turn under way and its first half drawn, the transcript selected. The flow, the app,
/// the process's id and the session's id.
pub(super) fn under_way(test: &str, set: &[(&str, &OsStr)]) -> (Flow, App, u32, String) {
    under_way_with(test, TURN_FAKE, set)
}

/// As [`under_way`], with `fake`, which does what [`TURN_FAKE`] does.
pub(super) fn under_way_with(
    test: &str,
    fake: &str,
    set: &[(&str, &OsStr)],
) -> (Flow, App, u32, String) {
    let flow = Flow::with(test, fake, "").without_hosts();
    let home = flow.scratch.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let mut env = vec![("HOME", home.as_os_str())];
    env.extend_from_slice(set);
    let mut app = App::start_with_config_and_env(&flow.project, &flow.config, &env);
    app.wait_until_ready();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        !state["modeline"]
            .as_str()
            .unwrap_or("")
            .contains("restricted")
    });
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);
    send(&mut app, "one");
    read_with(&flow, r#""one""#);
    let pid: u32 = flow.wait_for_file("pid.1").trim().parse().unwrap();
    let id = session_id(&flow);
    transcript(&flow, &id);
    transcript_shows(&mut app, "first half");
    app.wait_for("the turn under way", |state| tracked(state) == "working");
    (flow, app, pid, id)
}

/// Writes session `id`'s transcript as the CLI writes it, under the flow's home: the person's
/// message, then the reply's first half.
fn transcript(flow: &Flow, id: &str) {
    let project = fs::canonicalize(&flow.project).unwrap();
    let slug: String = (project.to_string_lossy().chars())
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect();
    let dir = flow.scratch.path().join("home/.claude/projects").join(slug);
    fs::create_dir_all(&dir).unwrap();
    // In the CLI's order of keys: its reader takes no line of `json!`'s, whose keys are sorted.
    let cwd = serde_json::to_string(&project).unwrap();
    let user = format!(
        r#"{{"parentUuid":null,"isSidechain":false,"promptSource":"sdk","cwd":{cwd},"sessionId":"{id}","type":"user","message":{{"role":"user","content":"one"}},"uuid":"u1"}}"#
    );
    let reply = format!(
        r#"{{"parentUuid":"u1","isSidechain":false,"cwd":{cwd},"sessionId":"{id}","type":"assistant","message":{{"id":"m1","role":"assistant","content":[{{"type":"text","text":"first half"}}]}},"uuid":"a1"}}"#
    );
    fs::write(
        dir.join(format!("{id}.jsonl")),
        format!("{user}\n{reply}\n"),
    )
    .unwrap();
}

/// Waits until `app`'s transcript, selected, says `row`; else fails with what it said.
pub(super) fn transcript_shows(app: &mut App, row: &str) {
    if in_composer(&app.state()) {
        app.send_keys("C-c C-o");
    }
    let since = Instant::now();
    loop {
        let state = app.state();
        let text = text(&state);
        if state["buffer"]["name"] == "*claude: proj*" && text.contains(row) {
            return;
        }
        assert!(
            since.elapsed() < Duration::from_secs(30),
            "no {row:?} in {}:\n{text}",
            state["buffer"]["name"]
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Waits until the fake's first run has read a line with `what`, and returns it.
pub(super) fn read_with(flow: &Flow, what: &str) -> String {
    let since = Instant::now();
    loop {
        let read = fs::read_to_string(flow.scratch.path().join("in.1")).unwrap_or_default();
        if let Some(line) = read.lines().find(|line| line.contains(what)) {
            return line.to_owned();
        }
        assert!(since.elapsed() < Duration::from_secs(20), "no {what} read");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The rows of `*Messages*`, shown for a moment.
pub(super) fn messages(app: &mut App) -> String {
    app.send_keys(&format!("C-x b {} RET", keys("*Messages*")));
    let rows = app.call("get-text", Some(json!({ "start_row": 0, "rows": 200 })));
    app.send_keys("C-x b RET");
    let rows = rows["rows"].as_array().cloned().unwrap_or_default();
    rows.iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Asserts that process `pid` runs, and that no second run of the fake started.
pub(super) fn same_process(flow: &Flow, pid: u32) {
    let started = oso_platform::process::start_time(pid).unwrap();
    assert!(started.is_some(), "the carried process {pid} runs");
    assert!(
        !flow.scratch.path().join("run.2").exists(),
        "a second process"
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_reply_under_way_goes_on_in_the_new_instance_with_its_own_process() {
    let (flow, mut old, pid, _) = under_way("native-carried-streaming", &[]);

    // The turn does not hold the restart.
    let before = sockets();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart(&before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    new.wait_for("the session shown again", |state| {
        state["buffer"]["name"] == "*claude: proj*" || in_composer(state)
    });
    transcript_shows(&mut new, "Carried over oso-restart.");
    new.wait_for("the turn carried", |state| tracked(state) == "working");
    // Drawn once, before the turn ends and folds to one line (ADR 0200).
    let shown = text(&new.state());
    assert_eq!(shown.matches("first half").count(), 1, "{shown}");

    // The rest comes from the same process, and the turn ends here.
    flow.scratch.write("go", b"");
    transcript_shows(&mut new, "second half");
    new.wait_for("the turn ended", |state| tracked(state) != "working");
    let shown = text(&new.state());
    assert!(
        !shown.contains("Stopped. Its conversation is kept"),
        "a stopped note:\n{shown}"
    );
    same_process(&flow, pid);
    let _ = new.exchange("exit", None);
}
