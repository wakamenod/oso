//! A native session carried over a real `oso-restart` in the middle of a turn, its call
//! waiting for the person (ADR 0281, step 5b-2): neither the turn nor the card holds the
//! restart. The new instance asks again from the CLI's own line, `y` answers it, and the answer
//! goes to the same process, which streams on and ends the turn there: no second start.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::fs;
use std::time::{Duration, Instant};

use super::super::super::harness::{App, sockets};
use super::super::super::spaces::trust_restricted;
use super::modes::send;
use super::request::{self, Keyboard};
use super::restart::session_id;
use super::{Flow, in_composer, text};

/// A `claude -p` that, given a message, starts a turn whose `Bash` call asks the person, and
/// ends it once the answer to `req-1` comes. It writes what it read to `in.N` and its process id
/// to `pid.N`. `initialize` is refused, so that no request of oso's waits. oso writes its
/// answer's keys sorted, `request_id` before `type`, so the answer is matched in either order.
const FAKE: &str = r#"#!/bin/sh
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
    *'"control_response"'*)
      case "$line" in
        *'"req-1"'*)
          printf '%s\n' '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"built"}]}}'
          printf '%s\n' '{"type":"assistant","message":{"id":"m2","content":[{"type":"text","text":"Built after the restart."}]}}'
          printf '%s\n' '{"type":"result","subtype":"success","duration_ms":900}' ;;
      esac ;;
    *'"type":"user"'*)
      printf '%s\n' '{"type":"system","subtype":"init","cwd":"/w","session_id":"s","permissionMode":"default","capabilities":[]}'
      printf '%s\n' '{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"make"}}]}}'
      printf '%s\n' '{"type":"control_request","request_id":"req-1","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"make"},"tool_use_id":"t1"}}' ;;
  esac
done
"#;

/// Writes session `id`'s transcript as the CLI writes it, under the flow's home: the person's
/// message, then the call that waits for the person.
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
    let call = format!(
        r#"{{"parentUuid":"u1","isSidechain":false,"cwd":{cwd},"sessionId":"{id}","type":"assistant","message":{{"id":"m1","role":"assistant","content":[{{"type":"tool_use","id":"t1","name":"Bash","input":{{"command":"make"}}}}]}},"uuid":"a1"}}"#
    );
    fs::write(dir.join(format!("{id}.jsonl")), format!("{user}\n{call}\n")).unwrap();
}

/// Waits until `app`'s transcript, selected, says `row`; else fails with what it said.
fn transcript_shows(app: &mut App, row: &str) {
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

/// Waits until the fake has read a line with `what`, and returns it.
fn read_with(flow: &Flow, what: &str) -> String {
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

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_turn_whose_call_waits_goes_on_in_the_new_instance_with_its_own_process() {
    let flow = Flow::with("native-carried-mid-turn", FAKE, "").without_hosts();
    let home = flow.scratch.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let mut old =
        App::start_with_config_and_env(&flow.project, &flow.config, &[("HOME", home.as_os_str())]);
    old.wait_until_ready();
    old.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut old, "proj");
    old.wait_for("the project trusted", |state| {
        !state["modeline"]
            .as_str()
            .unwrap_or("")
            .contains("restricted")
    });
    old.run_command("claude", None).unwrap();
    old.wait_for("the composer", in_composer);
    send(&mut old, "one");
    read_with(&flow, r#""one""#);
    let pid: u32 = flow.wait_for_file("pid.1").trim().parse().unwrap();
    let id = session_id(&flow);
    transcript(&flow, &id);
    request::keyboard(&mut old, Keyboard::Japanese);
    request::request(&mut old, "the call's request");

    // Neither the turn nor the card holds the restart.
    let before = sockets();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart(&before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();

    // The request is asked again, and its answer goes to the same process.
    request::keyboard(&mut new, Keyboard::Japanese);
    request::request(&mut new, "the carried request");
    request::go(&mut new);
    request::allow(&mut new);
    let answer: serde_json::Value = serde_json::from_str(&read_with(&flow, "req-1")).unwrap();
    assert_eq!(answer["type"], "control_response", "{answer}");
    assert_eq!(
        answer["response"]["response"]["behavior"], "allow",
        "{answer}"
    );

    // It streams on and ends the turn here, with the process it had; none started again.
    transcript_shows(&mut new, "Built after the restart.");
    // Taken over, it is not said to be stopped.
    let shown = text(&new.state());
    assert!(
        !shown.contains("Stopped. Its conversation is kept"),
        "a stopped note:\n{shown}"
    );
    let started = oso_platform::process::start_time(pid).unwrap();
    assert!(started.is_some(), "the carried process {pid} runs");
    assert!(
        !flow.scratch.path().join("run.2").exists(),
        "a second process"
    );
    let _ = new.exchange("exit", None);
}
