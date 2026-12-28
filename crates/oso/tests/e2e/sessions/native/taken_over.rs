//! A native session's running `claude -p` taken over by the new instance (ADR 0281, step 5a),
//! driven as `oso dev`'s supervisor drives two instances. The instance going does not hand its
//! own process over until step 5b, so the flow starts the session's process itself, a fake that
//! keeps what it reads in `adopted.in`, prints `adopted.say` once there, and ends once `adopted.go`
//! is: the state carries it, with an open ask, in place of the session's resume, and the flow
//! passes its pipes. The transcript the flow writes has the call the ask is about, in the turn
//! under way. The new instance says it takes sessions over; the ask comes back as a request
//! whose answer goes to the same process, as do the stream and the next message, and its end is
//! no failure. With no pipes, the process is ended and the session resumed.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::fs;
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::time::SystemTime;

use oso_platform::process::{Child, Executable, Sink, Source, Spawn, spawn};
use serde_json::{Value, json};

use super::super::super::harness::App;
use super::modes::{footer_says, send};
use super::request::{self, Keyboard};
use super::restart::{idle_with_no_host, session_id, show_transcript, transcript_says};
use super::{Flow, can_use_tool, in_composer, joined, tracked};

/// The session's process the state carries. `DIR` is the flow's scratch directory.
const CARRIED_FAKE: &str = r#"#!/bin/sh
dir='DIR'
exec 3<&0
while IFS= read -r line <&3; do printf '%s\n' "$line" >> "$dir/adopted.in"; done > /dev/null 2>&1 &
while [ ! -f "$dir/adopted.say" ]; do sleep 0.1; done
cat "$dir/adopted.say"
while [ ! -f "$dir/adopted.go" ]; do sleep 0.1; done
"#;

/// The open ask's request id.
const ASK: &str = "req-7";

/// What the call it is about would do: change a file through a link that leads out of the project.
const EDIT: &str = r#"{"file_path":"plan.md","old_string":"old","new_string":"new"}"#;

/// `SIGTERM`'s number, the same on every Unix oso runs on.
const SIGTERM: i32 = 15;

/// Starts the carried fake with its three pipes. Returns it and the pipes' other ends,
/// standard input, output and error, as `import-pipes` takes them.
fn carried_process(flow: &Flow) -> (Child, Vec<OwnedFd>) {
    let dir = flow.scratch.path().display().to_string();
    let fake = (flow.scratch).write(
        "adopted-claude",
        CARRIED_FAKE.replace("DIR", &dir).as_bytes(),
    );
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    let mut child = spawn(&Spawn {
        executable: &Executable::absolute(&fake).unwrap(),
        args: &[],
        cwd: Some(&flow.project),
        project: None,
        inherit: &[],
        stdin: Source::Piped,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    let fds = vec![
        OwnedFd::from(child.stdin.take().unwrap()),
        OwnedFd::from(child.stdout.take().unwrap()),
        OwnedFd::from(child.stderr.take().unwrap()),
    ];
    (child, fds)
}

/// When `pid` started, in microseconds since the epoch, as the state says it.
fn started(pid: u32) -> u64 {
    let at = oso_platform::process::start_time(pid).unwrap().unwrap();
    let since = at.duration_since(SystemTime::UNIX_EPOCH).unwrap();
    u64::try_from(since.as_micros()).unwrap()
}

/// Session `id`'s resume in `state` made a carried session's entry: `pid` its process, a turn
/// under way with one open ask in item `ask`.
fn carry(state: &mut Value, id: &str, pid: u32, ask: usize) {
    let resumes = state["native_resumes"].as_array_mut().expect("resumes");
    let at = resumes
        .iter()
        .position(|resume| resume["id"] == id)
        .expect("its resume");
    let mut entry = resumes.remove(at);
    let fields = json!({
        "process": { "pid": pid, "started": started(pid) },
        "bridge": null,
        "turn": { "running": true, "ran_ms": 3000, "compacting": false },
        "init": null,
        "control": null,
        "todo": null,
        "next_request": 5,
        "asks": [{ "request_id": ASK, "item": ask }],
        "sent": [],
        "background": 0,
        "rest": null,
    });
    entry
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    state["native_carried"] = json!([entry]);
}

/// Moves `old`'s state to `new` as `oso dev` does, with session `id` carried running in
/// `child`, its pipes passed if `fds`, and waits for `old` to go.
fn hand_over(old: &mut App, new: &mut App, id: &str, child: &Child, fds: Option<Vec<OwnedFd>>) {
    assert_eq!(new.call("version", None)["native_pipes"], 1);
    old.call("check-handover", Some(json!({ "terminals": true })));
    let library = new.call("version", None)["terminal_library"].clone();
    let params = json!({ "terminals": { "library": library } });
    let mut state = old.call("export-state", Some(params));
    let items = state["items"].as_array().expect("items").clone();
    for (item, len) in items.iter().enumerate() {
        let len = len.as_u64().expect("a length");
        let mut offset = 0;
        while offset < len {
            let at = json!({ "export": state["export"], "item": item, "offset": offset });
            let piece = old.call("export-text", Some(at.clone()));
            let mut params = at;
            params["text"] = piece["text"].clone();
            new.call("import-text", Some(params));
            offset = piece["end"].as_u64().expect("an end");
        }
    }
    // The ask's line, as the CLI wrote it, is one more item.
    let ask = can_use_tool(7, "Edit", "t9", &serde_json::from_str(EDIT).unwrap());
    let item = items.len();
    let piece = json!({ "export": state["export"], "item": item, "offset": 0, "text": ask });
    new.call("import-text", Some(piece));
    state["items"]
        .as_array_mut()
        .unwrap()
        .push(ask.len().into());
    carry(&mut state, id, child.id(), item);
    new.call("import-state", Some(json!({ "state": state })));
    if let Some(fds) = fds {
        let (held, _) = new
            .call_passing(
                "import-pipes",
                Some(json!({ "first": 0, "count": 1 })),
                &fds,
            )
            .expect("the pipes held");
        assert_eq!(held["holding"], 1);
    }
    let generation = state["generation"].clone();
    let params = Some(json!({ "generation": generation }));
    old.call_passing("hand-over-terminals", params, &[])
        .expect("no masters");
    old.call("exit", Some(json!({ "generation": generation })));
    assert!(old.wait_for_exit().success(), "the instance going exits");
    (new.call_passing("import-terminals", Some(json!({ "count": 0 })), &[]))
        .expect("the instance before gone");
}

/// A flow whose session idles in `acceptEdits` in an instance, a new instance beside it, and the
/// carried fake.
fn two_instances(test: &str) -> (Flow, App, App, String, Child, Vec<OwnedFd>) {
    // With no host: what ADR 0281 carries is a session's own process (ADR 0312, section 6).
    let (flow, old) = idle_with_no_host(test, None);
    let id = session_id(&flow);
    transcript(&flow, &id);
    let out = flow.scratch.write("out.md", b"old\n");
    std::os::unix::fs::symlink(out, flow.project.join("plan.md")).unwrap();
    let (child, fds) = carried_process(&flow);
    let home = flow.scratch.path().join("home");
    let set = [("HOME", home.as_os_str()), flow.runtime.variable()];
    let mut new = App::start_with_config_and_env(&flow.project, &flow.config, &set);
    new.wait_until_ready();
    (flow, old, new, id, child, fds)
}

/// Writes session `id`'s transcript as the CLI writes it, under the flow's home: the person's
/// message, then the call the open ask is about, which the turn under way waits on.
fn transcript(flow: &Flow, id: &str) {
    let project = fs::canonicalize(&flow.project).unwrap();
    let slug: String = (project.to_string_lossy().chars())
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect();
    let dir = flow.scratch.path().join("home/.claude/projects").join(slug);
    fs::create_dir_all(&dir).unwrap();
    // As the CLI writes them: its reader takes the lines of `json!`, whose keys are sorted, for
    // no message.
    let cwd = serde_json::to_string(&project).unwrap();
    let user = format!(
        r#"{{"parentUuid":null,"isSidechain":false,"promptSource":"sdk","cwd":{cwd},"sessionId":"{id}","type":"user","message":{{"role":"user","content":"one"}},"uuid":"u1"}}"#
    );
    let call = format!(
        r#"{{"parentUuid":"u1","isSidechain":false,"cwd":{cwd},"sessionId":"{id}","type":"assistant","message":{{"id":"m8","role":"assistant","content":[{{"type":"tool_use","id":"t9","name":"Edit","input":{EDIT}}}]}},"uuid":"a1"}}"#
    );
    fs::write(dir.join(format!("{id}.jsonl")), format!("{user}\n{call}\n")).unwrap();
}

/// Waits until the transcript, selected, says `row`, wrapped or not: from the composer by `C-c C-o`, which from
/// the transcript would go to the composer, and from elsewhere by its name.
fn transcript_shows(app: &mut App, row: &str) {
    let state = app.state();
    if state["buffer"]["name"] != "*claude: proj*" {
        if in_composer(&state) {
            app.send_keys("C-c C-o");
        } else {
            show_transcript(app);
        }
    }
    app.wait_for(row, |state| {
        state["buffer"]["name"] == "*claude: proj*" && joined(state).contains(row)
    });
}

/// Writes `lines` for the carried fake to print, whole at once.
fn say(flow: &Flow, lines: &[Value]) {
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    flow.scratch
        .write("adopted.tmp", format!("{}\n", lines.join("\n")).as_bytes());
    let dir = flow.scratch.path();
    fs::rename(dir.join("adopted.tmp"), dir.join("adopted.say")).unwrap();
}

/// The lines the carried fake read that contain `what`.
fn read_with(flow: &Flow, what: &str) -> Vec<String> {
    let read = fs::read_to_string(flow.scratch.path().join("adopted.in")).unwrap_or_default();
    read.lines()
        .filter(|line| line.contains(what))
        .map(str::to_owned)
        .collect()
}

/// Waits until the carried fake has read a line with `what`, and returns it.
fn wait_read(flow: &Flow, what: &str) -> String {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        if let Some(line) = read_with(flow, what).pop() {
            return line;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the process read no {what}"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_running_session_goes_on_in_the_new_instance_with_its_own_process() {
    let (flow, mut old, mut new, id, mut child, fds) = two_instances("native-taken-over");
    hand_over(&mut old, &mut new, &id, &child, Some(fds));
    transcript_says(&mut new, "Carried over oso-restart.");

    // The open ask is asked again, and its answer goes to the same process.
    request::keyboard(&mut new, Keyboard::Japanese);
    request::request(&mut new, "the carried ask");
    // Made as a live one is: with where its path leads (ADR 0182).
    let shown = |state: &Value| joined(state).matches("out.md, outside the project").count();
    new.wait_for("the ask, once", |state| shown(state) == 1);
    request::go(&mut new);
    request::allow(&mut new);
    let answer: Value = serde_json::from_str(&wait_read(&flow, ASK)).unwrap();
    assert_eq!(answer["type"], "control_response", "{answer}");
    assert_eq!(
        answer["response"]["response"]["behavior"], "allow",
        "{answer}"
    );
    new.wait_for("no request", |state| state["request"].is_null());
    assert_eq!(read_with(&flow, ASK).len(), 1, "answered once");
    // Its row had the mode's place while it waited.
    footer_says(&mut new, "▶▶ accept edits on");

    // Its stream goes on where the instance before stopped, and the turn ends.
    say(
        &flow,
        &[
            json!({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t9", "content": "built"},
            ]}}),
            json!({"type": "assistant", "message": {"id": "m9", "content": [
                {"type": "text", "text": "Still here."},
            ]}}),
            json!({"type": "result", "subtype": "success", "duration_ms": 900}),
        ],
    );
    transcript_shows(&mut new, "Still here.");

    // The next message goes to it too, and nothing was resumed.
    new.send_keys("i");
    new.wait_for("the composer", in_composer);
    send(&mut new, "two");
    let sent = wait_read(&flow, "\"two\"");
    assert!(sent.contains(r#""type":"user""#), "{sent}");
    assert!(
        !flow.scratch.path().join("run.2").exists(),
        "a second writer"
    );

    // It ends with no status here: no failure.
    flow.scratch.write("adopted.go", b"");
    assert!(child.wait().unwrap().success());
    transcript_shows(
        &mut new,
        "claude ended: it came over oso-restart, so how is not known.",
    );
    let _ = new.exchange("exit", None);
}

/// The process ends while the new instance takes it over, or right after: its open ask went with it.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_open_ask_goes_with_a_process_that_ends_as_it_is_taken_over() {
    let (flow, mut old, mut new, id, mut child, fds) = two_instances("native-taken-over-ends");
    hand_over(&mut old, &mut new, &id, &child, Some(fds));
    flow.scratch.write("adopted.go", b"");
    flow.scratch.write("adopted.say", b"");
    child.wait().unwrap();
    new.wait_for("it ended", |state| tracked(state) == "stopped");
    for _ in 0..10 {
        let state = new.state();
        assert!(state["request"].is_null(), "asked for nobody: {state}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(read_with(&flow, ASK).is_empty(), "answered by nobody");
    let _ = new.exchange("exit", None);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_carried_session_whose_pipes_never_came_is_ended_and_resumed() {
    let (flow, mut old, mut new, id, mut child, fds) = two_instances("native-taken-over-no-pipes");
    hand_over(&mut old, &mut new, &id, &child, None);
    // The flow's ends of the pipes go only now: until then, the process runs on as carried.
    drop(fds);
    let ended = child.wait().unwrap();
    assert_eq!(ended.signal(), Some(SIGTERM), "{ended:?}");
    let run = flow.wait_for_file("run.2");
    assert!(run.contains(&format!("arg --resume={id}")), "{run}");
    assert!(run.contains("arg --permission-mode=acceptEdits"), "{run}");
    transcript_says(&mut new, "Resumed after oso-restart.");
    let _ = new.exchange("exit", None);
}
