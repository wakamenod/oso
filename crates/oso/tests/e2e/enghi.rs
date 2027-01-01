//! enghi's base (ADR 0191, step 4, E1), against the fake enghi, which checks `Host` and
//! `Content-Type` as enghi does: its commands are hidden until `[enghi] url` is read, and shown
//! once it is; `enghi-status` goes through curl to `127.0.0.1` and the port, and says the
//! version, a refusal written out, and a server that is gone. `C-c n c` captures a line at
//! once and a stand-in `claude` tidies it, the change carrying the version the capture
//! returned; a capture typed beside a buffer that may hold secrets is not tidied (E2). The task
//! list (E3) opens in its float, changes a task at the version read and reloads, closes on a key
//! it does not bind, and logs no title. No test calls the person's own enghi or a real `claude`, and none
//! opens a page, which would start the browser: no flow presses `RET` or `o` in the task list.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the address's
//! checks, the calls, what an answer is taken to say and the opener's path have their own
//! tests.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::process::{Child, Executable, Sink, Source, Spawn, spawn};
use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};

/// Some of enghi's commands, hidden until it is set up.
const COMMANDS: [&str; 4] = [
    "enghi-browse-gtd",
    "enghi-capture",
    "enghi-status",
    "enghi-task-list",
];

/// The fake enghi, running until the flow ends.
pub(super) struct Fake {
    child: Child,
    pub(super) port: u16,
    requests: PathBuf,
}

impl Drop for Fake {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Fake {
    /// Starts the fake with `script`, and waits for its port.
    pub(super) fn start(scratch: &Scratch, script: &Value) -> Self {
        let script = scratch.write("enghi/script.json", script.to_string().as_bytes());
        let dir = scratch.path().join("enghi");
        let (port_file, requests) = (dir.join("port"), dir.join("requests.jsonl"));
        let fake =
            Executable::absolute(super::harness::bin(env!("CARGO_BIN_EXE_fake-enghi"))).unwrap();
        let args = [
            script.into_os_string(),
            port_file.clone().into(),
            requests.clone().into(),
        ];
        let child = spawn(&Spawn {
            executable: &fake,
            args: &args,
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let port = loop {
            if let Some(port) = fs::read_to_string(&port_file)
                .ok()
                .and_then(|text| text.parse().ok())
            {
                break port;
            }
            assert!(Instant::now() < deadline, "the fake wrote no port");
            thread::sleep(Duration::from_millis(20));
        };
        Self {
            child,
            port,
            requests,
        }
    }

    /// The requests it was asked, each `{"method", "path", "host", "content_type", "body"}`.
    /// A line not ended yet is still being written, and left out.
    pub(super) fn requests(&self) -> Vec<Value> {
        let text = fs::read_to_string(&self.requests).unwrap_or_default();
        text.split_inclusive('\n')
            .filter(|line| line.ends_with('\n'))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
}

/// Replaces `path` with `text` as most editors do: a new file renamed over it.
fn replace(path: &Path, text: &str) {
    let new = path.with_extension("new");
    fs::write(&new, text).expect("the scratch directory is writable");
    set_mode(&new, 0o644);
    fs::rename(&new, path).expect("the scratch directory is writable");
}

/// Whether every one of enghi's commands is hidden, or none is.
pub(super) fn hidden(state: &Value, all: bool) -> bool {
    let names = state["hidden_commands"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let is_hidden = |name: &&str| names.contains(&json!(name));
    if all {
        COMMANDS.iter().all(is_hidden)
    } else {
        !COMMANDS.iter().any(is_hidden)
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn enghi_is_hidden_until_its_url_is_read_and_says_its_status() {
    let scratch = Scratch::new("enghi-status");
    set_mode(scratch.path(), 0o700);
    let fake = Fake::start(
        &scratch,
        &json!({"routes": {"GET /api/status": [
            {"status": 200, "body": {"ok": true, "version": "0.3.13"}},
            {"status": 500, "body": {"error": "internal", "message": "db \u{202e} locked"}},
        ]}}),
    );
    let config = scratch.write("config.toml", b"");
    set_mode(&config, 0o644);
    let mut app = App::start_with_config(None, scratch.path(), &config);
    app.wait_until_ready();
    app.wait_for("enghi hidden", |state| hidden(state, true));
    let refused = app.run_command("enghi-status", None);
    assert!(refused.is_err(), "hidden until set up: {refused:?}");
    assert!(fake.requests().is_empty(), "nothing called");

    let at = format!("127.0.0.1:{}", fake.port);
    replace(&config, &format!("[enghi]\nurl = \"http://{at}\"\n"));
    app.wait_for("enghi shown", |state| hidden(state, false));
    app.run_command("enghi-status", None)
        .expect("shown once set up");
    let running = format!("enghi 0.3.13 runs at {at}");
    app.wait_for("the version", |state| state["echo"] == running.as_str());
    let requests = fake.requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(requests[0]["method"], "GET");
    assert_eq!(requests[0]["path"], "/api/status");
    // The Host enghi checks: the loopback address and the port, nothing else.
    assert_eq!(requests[0]["host"], at.as_str());

    // What enghi says in a refusal is written out.
    app.run_command("enghi-status", None).unwrap();
    app.wait_for("the refusal", |state| {
        state["echo"] == "enghi refused (500): db \\u{202e} locked"
    });

    // A server that is gone is said, with the address.
    drop(fake);
    app.run_command("enghi-status", None).unwrap();
    let gone = format!("enghi is not running at {at}");
    app.wait_for("enghi gone", |state| state["echo"] == gone.as_str());

    // Taking the url away hides enghi again.
    replace(&config, "");
    app.wait_for("enghi hidden again", |state| hidden(state, true));
    // What enghi said stays out of the log.
    let log = app.stop_and_read_log();
    assert!(!log.contains("locked"), "a refusal reached the log");
    assert!(!log.contains("0.3.13"), "the version reached the log");
}

/// A task as enghi's API gives one.
pub(super) fn task(id: u64, title: &str, state: &str, version: u64) -> Value {
    let created = "2026-11-01 10:00:00";
    json!({"id": id, "title": title, "state": state, "version": version, "created_at": created})
}

/// `{"tasks": [...]}`, as a route's answer.
pub(super) fn tasks(tasks: &[Value]) -> Value {
    json!({"status": 200, "body": {"tasks": tasks}})
}

/// The requests of `method` and `path`, without the query.
pub(super) fn asked<'a>(requests: &'a [Value], method: &str, path: &str) -> Vec<&'a Value> {
    (requests.iter())
        .filter(|request| request["method"] == method)
        .filter(|request| {
            let target = request["path"].as_str().unwrap_or("");
            target.split('?').next() == Some(path)
        })
        .collect()
}

/// The fake enghi of the task list's flow: an Inbox of two tasks, then, after `m` moved the
/// first, an Inbox of one and a Someday of it.
fn task_list_fake(scratch: &Scratch) -> Fake {
    let read = task(1, "Read the secret plan", "inbox", 3);
    let water = task(2, "Water the plants", "inbox", 1);
    let empty = tasks(&[]);
    // Each load asks the six lists in turn; the second comes after `m` moved the first task.
    let mut lists = vec![tasks(&[read.clone(), water.clone()])];
    lists.extend(std::iter::repeat_n(empty.clone(), 5));
    lists.push(tasks(&[water]));
    lists.extend(std::iter::repeat_n(empty.clone(), 4));
    lists.push(tasks(&[task(1, "Read the secret plan", "someday", 4)]));
    Fake::start(
        scratch,
        &json!({"routes": {
            "GET /api/tasks": lists,
            "GET /api/projects": [{"status": 200, "body": {"projects": []}}],
            "GET /api/projects/stalled": [{"status": 200, "body": {"projects": []}}],
            "PATCH /api/tasks/1": [{"status": 200, "body": task(1, "Read the secret plan", "someday", 4)}],
        }}),
    )
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_task_list_shows_in_its_float_changes_a_task_and_reloads() {
    let scratch = Scratch::new("enghi-tasks");
    set_mode(scratch.path(), 0o700);
    let fake = task_list_fake(&scratch);
    let at = format!("127.0.0.1:{}", fake.port);
    let config = scratch.write(
        "config.toml",
        format!("[enghi]\nurl = \"http://{at}\"\n").as_bytes(),
    );
    set_mode(&config, 0o644);
    let mut app = App::start_with_config(None, scratch.path(), &config);
    app.wait_until_ready();
    app.wait_for("enghi shown", |state| hidden(state, false));
    let before = app.screenshot();

    app.send_keys("C-c n p");
    let float = json!({"buffer": "*enghi*", "shown": true});
    let state = app.wait_for("the task list", |state| state["float"] == float);
    // The float's text is the person's data: the state names the float, never its rows.
    assert!(!state.to_string().contains("secret plan"), "{state}");
    let shown = app.screenshot();
    assert!(
        shown.differs_in(&before, 0..shown.height) > 0,
        "the list shows"
    );
    let requests = fake.requests();
    assert_eq!(
        asked(&requests, "GET", "/api/tasks").len(),
        6,
        "{requests:?}"
    );
    let first = asked(&requests, "GET", "/api/tasks")[0]["path"].clone();
    assert_eq!(first, "/api/tasks?state=inbox&limit=1000");
    assert_eq!(asked(&requests, "GET", "/api/projects").len(), 1);
    assert_eq!(asked(&requests, "GET", "/api/projects/stalled").len(), 1);

    // `m` moves the chosen task to Someday at the version it was read at, then the lists come
    // again, the float still shown.
    app.send_keys("m");
    let deadline = Instant::now() + Duration::from_secs(10);
    while asked(&fake.requests(), "GET", "/api/projects/stalled").len() < 2 {
        assert!(
            Instant::now() < deadline,
            "no reload: {:?}",
            fake.requests()
        );
        thread::sleep(Duration::from_millis(20));
    }
    let requests = fake.requests();
    let patch = asked(&requests, "PATCH", "/api/tasks/1");
    assert_eq!(patch.len(), 1, "{requests:?}");
    assert_eq!(patch[0]["content_type"], "application/json");
    let body: Value = serde_json::from_str(patch[0]["body"].as_str().unwrap()).unwrap();
    assert_eq!(body, json!({"state": "someday", "version": 3}));
    assert_eq!(app.state()["float"], float);

    // `j`, `TAB` and `S-TAB` move in it and keep it shown.
    for keys in ["j", "k", "TAB", "S-TAB"] {
        app.send_keys(keys);
        assert_eq!(app.state()["float"], float, "{keys}");
    }

    // A key it does not bind closes it and acts beneath, as any buffer float's (ADR 0193):
    // `M-x` opens its prompt over the window beneath.
    app.send_keys("M-x");
    let state = app.state();
    assert_eq!(state["float"], Value::Null);
    assert_eq!(
        state["prompts"].as_array().map(Vec::len),
        Some(1),
        "{state}"
    );
    app.send_keys("C-g");
    app.send_keys("C-c n p");
    app.wait_for("the task list again", |state| state["float"] == float);

    // `q` closes it, and its buffer goes.
    app.send_keys("q");
    let state = app.state();
    assert_eq!(state["float"], Value::Null);
    let requests = fake.requests().len();
    drop(fake);
    // What enghi answered stays out of the log: no title, no page's address.
    let log = app.stop_and_read_log();
    assert!(!log.contains("secret plan"), "a title reached the log");
    assert!(!log.contains("/gtd/"), "a page's address reached the log");
    assert!(requests >= 17, "{requests}");
}

/// A stand-in `claude -p` for a tidy, in `scratch`'s `claude` directory: it adds its input to
/// `inputs` there, a line a run, and answers `answer`.
fn fake_claude(scratch: &Scratch, answer: &Value) -> PathBuf {
    let dir = scratch.path().join("claude");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("answer.json"), answer.to_string()).unwrap();
    let dir = dir.display();
    let script = format!("#!/bin/sh\ncat >> '{dir}/inputs'\ncat '{dir}/answer.json'\n");
    let claude = scratch.write("claude/claude", script.as_bytes());
    set_mode(&claude, 0o700);
    claude
}

/// What the stand-in `claude` was given, a line a run.
fn claude_inputs(scratch: &Scratch) -> Vec<Value> {
    let text = fs::read_to_string(scratch.path().join("claude/inputs")).unwrap_or_default();
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The JSON body of the request `method path` the fake was asked, if it was.
fn body_of(fake: &Fake, method: &str, path: &str) -> Option<Value> {
    let request = fake
        .requests()
        .into_iter()
        .find(|request| request["method"] == method && request["path"] == path)?;
    serde_json::from_str(request["body"].as_str()?).ok()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_capture_goes_at_once_and_its_tidy_changes_it_at_the_version_it_returned() {
    let scratch = Scratch::new("enghi-capture");
    set_mode(scratch.path(), 0o700);
    let task = |id: u64, version: u64| json!({"status": 201, "body": {"id": id, "title": "buy milk 2l", "state": "inbox", "version": version}});
    let fake = Fake::start(
        &scratch,
        &json!({"routes": {
            "POST /api/tasks": [task(42, 3), task(43, 5), task(44, 1)],
            "PATCH /api/tasks/42": [{"status": 200, "body": {"id": 42, "version": 4}, "version": 3}],
            // Changed meanwhile: at another version than the capture returned.
            "PATCH /api/tasks/43": [{"status": 200, "body": {"id": 43, "version": 7}, "version": 6}],
        }}),
    );
    let tidied = json!({"title": "Buy milk", "note": "2 l", "url": ""});
    let answer = json!({"type": "result", "is_error": false, "structured_output": tidied});
    let claude = fake_claude(&scratch, &answer);
    let text = format!(
        "[lsp]\nstart = \"manual\"\n\n[terminal]\nshell = \"/bin/sh\"\nlogin = false\n\n\
         [sessions]\nclaude = \"{}\"\n\n[enghi]\nurl = \"http://127.0.0.1:{}\"\n",
        claude.display(),
        fake.port
    );
    let config = scratch.write("conf/config.toml", text.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let notes = scratch.write("notes.md", b"x\n");
    let (state, home) = (scratch.path().join("state"), scratch.path().join("home"));
    fs::create_dir_all(&home).unwrap();
    let env: [(&str, &OsStr); 2] = [
        ("OSO_STATE_DIR", state.as_os_str()),
        ("HOME", home.as_os_str()),
    ];
    let mut app = App::start_with_file_config_and_env(&notes, scratch.path(), &config, &env);
    app.wait_until_ready();
    app.wait_for("enghi shown", |state| hidden(state, false));

    app.send_keys("C-c n c b u y SPC m i l k SPC 2 l RET");
    app.wait_for("the tidy's change", |_| {
        body_of(&fake, "PATCH", "/api/tasks/42").is_some()
    });
    assert_eq!(
        body_of(&fake, "POST", "/api/tasks"),
        Some(json!({"title": "buy milk 2l"})),
        "the line alone, at once"
    );
    assert_eq!(
        body_of(&fake, "PATCH", "/api/tasks/42"),
        Some(json!({"title": "Buy milk", "note": "2 l\n\nCaptured as: buy milk 2l", "version": 3}))
    );
    assert_eq!(
        claude_inputs(&scratch),
        [json!({"captured": "buy milk 2l"})]
    );
    // The tidy's words are in the echo area alone: the socket reads none of them.
    let state = app.state();
    assert!(!state.to_string().contains("Buy milk"), "{state}");

    // An item changed meanwhile is left alone.
    app.send_keys("C-c n c b u y SPC m i l k SPC 2 l RET");
    app.wait_for("the conflict", |state| {
        state["echo"] == "The capture was changed meanwhile, so its tidy was left out"
    });
    assert_eq!(claude_inputs(&scratch).len(), 2);

    // Typed beside a buffer that may hold secrets: captured, never tidied.
    let secret = scratch.write(".env", b"KEY=\n");
    app.open_file(&secret);
    app.send_keys("C-c n c b u y SPC m i l k SPC 2 l RET");
    app.wait_for("the third capture", |_| {
        fake.requests()
            .iter()
            .filter(|request| request["method"] == "POST")
            .count()
            == 3
    });
    // Long enough for a tidy to have started and run.
    thread::sleep(Duration::from_secs(3));
    assert_eq!(claude_inputs(&scratch).len(), 2, "nothing went to claude");
    assert_eq!(body_of(&fake, "PATCH", "/api/tasks/44"), None);
}

/// The fake enghi of the asking actions' flow: an Inbox of two tasks, an active project, and
/// contexts on. The lists come three times: as the list opens, after `w` moved the first task
/// to Waiting, and after `n` moved the second to Next, into a project it made.
fn asking_fake(scratch: &Scratch) -> Fake {
    let read = task(1, "Read the secret plan", "inbox", 3);
    let water = task(2, "Water the plants", "inbox", 1);
    let empty = tasks(&[]);
    let mut lists = vec![tasks(&[read, water.clone()])];
    lists.extend(std::iter::repeat_n(empty.clone(), 5));
    // After `w`: the Inbox holds the second, and Waiting the first.
    lists.extend([tasks(&[water]), empty.clone()]);
    lists.push(tasks(&[task(1, "Read the secret plan", "waiting", 4)]));
    lists.extend(std::iter::repeat_n(empty.clone(), 3));
    // After `n`: Next holds the second, as a next action.
    lists.extend([
        empty.clone(),
        tasks(&[task(2, "Water the plants", "next", 2)]),
    ]);
    lists.extend(std::iter::repeat_n(empty, 4));
    let house = json!({"id": 8, "title": "House", "status": "active", "version": 2});
    Fake::start(
        scratch,
        &json!({"routes": {
            "GET /api/tasks": lists,
            "GET /api/projects": [{"status": 200, "body": {"projects": [house]}}],
            "GET /api/projects/stalled": [{"status": 200, "body": {"projects": []}}],
            "GET /api/settings": [{"status": 200, "body": {"contexts": true}}],
            "GET /api/contexts": [{"status": 200, "body": {"contexts": [{"id": 1, "name": "@home"}]}}],
            "PATCH /api/tasks/1": [{"status": 200, "body": task(1, "Read the secret plan", "waiting", 4)}],
            "PATCH /api/tasks/2": [{"status": 200, "body": task(2, "Water the plants", "next", 2)}],
            "POST /api/projects": [{"status": 201, "body": {"id": 30, "title": "Garden", "version": 1}}],
            "POST /api/tasks/2/logs": [{"status": 201, "body": {"created": true, "paused": []}}],
        }}),
    )
}

/// The innermost prompt's label, once one is open.
pub(super) fn prompt_label(state: &Value) -> Option<String> {
    let prompts = state["prompts"].as_array()?;
    prompts.last()?["prompt"].as_str().map(str::to_owned)
}

/// Waits for a prompt that says `label`, the float hidden beneath it.
pub(super) fn wait_for_prompt(app: &mut App, label: &str) {
    let state = app.wait_for(label, |state| {
        prompt_label(state).is_some_and(|said| said.starts_with(label))
    });
    assert_eq!(state["float"]["shown"], false, "{label}: the list hides");
}

/// Waits until `count` loads of the lists came and oso has them: the fake was asked for the last part of each,
/// and then oso says that none is under way. Until then oso refuses an action, as its rows may be old.
pub(super) fn wait_for_loads(app: &mut App, fake: &Fake, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while asked(&fake.requests(), "GET", "/api/projects/stalled").len() < count {
        assert!(
            Instant::now() < deadline,
            "no load {count}: {:?}",
            fake.requests()
        );
        thread::sleep(Duration::from_millis(20));
    }
    app.wait_for("the lists in oso", |state| {
        state["enghi"]["loading"] == false
    });
}

/// The JSON body of a request, as the fake recorded it.
pub(super) fn json_body(request: &Value) -> Value {
    serde_json::from_str(request["body"].as_str().unwrap()).unwrap()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_task_list_s_actions_ask_in_prompts_and_change_once_every_answer_is_in() {
    let scratch = Scratch::new("enghi-asking");
    set_mode(scratch.path(), 0o700);
    let fake = asking_fake(&scratch);
    let at = format!("127.0.0.1:{}", fake.port);
    let config = scratch.write(
        "config.toml",
        format!("[enghi]\nurl = \"http://{at}\"\n").as_bytes(),
    );
    set_mode(&config, 0o644);
    let mut app = App::start_with_config(None, scratch.path(), &config);
    app.wait_until_ready();
    app.wait_for("enghi shown", |state| hidden(state, false));
    app.send_keys("C-c n p");
    let float = json!({"buffer": "*enghi*", "shown": true});
    app.wait_for("the task list", |state| state["float"] == float);

    // `w` asks whom the task waits for, the list hidden, and moves it at the version read.
    app.send_keys("w");
    wait_for_prompt(&mut app, "Waiting for: ");
    app.send_keys("a n n RET");
    wait_for_loads(&mut app, &fake, 2);
    let requests = fake.requests();
    let patch = asked(&requests, "PATCH", "/api/tasks/1");
    assert_eq!(patch.len(), 1, "{requests:?}");
    let moved = json!({"state": "waiting", "waiting_for": "ann", "version": 3});
    assert_eq!(json_body(patch[0]), moved);
    app.wait_for("the list back", |state| state["float"] == float);

    // `x` asks first, and `n` to it drops nothing; `C-g` in `t`'s prompt renames nothing. The
    // list comes back each time, on the same row.
    let before = fake.requests().len();
    app.send_keys("x");
    wait_for_prompt(&mut app, "Drop \"Water the plants\"?");
    app.send_keys("n");
    app.wait_for("back after n", |state| state["float"] == float);
    app.send_keys("t");
    wait_for_prompt(&mut app, "Title: ");
    app.send_keys("C-g");
    app.wait_for("back after C-g", |state| state["float"] == float);
    assert_eq!(fake.requests().len(), before, "nothing sent");

    // `n` asks enghi's contexts, then the project: a new name asks to make it and its outcome,
    // then the context. The project is made, then the task moves into it at its version.
    app.send_keys("n");
    wait_for_prompt(&mut app, "Project: ");
    app.send_keys("g a r d e n RET");
    wait_for_prompt(&mut app, "Create project \"garden\"?");
    app.send_keys("y");
    wait_for_prompt(&mut app, "Outcome (optional): ");
    app.send_keys("RET");
    wait_for_prompt(&mut app, "Context: ");
    app.send_keys("h o m e RET");
    wait_for_loads(&mut app, &fake, 3);
    let requests = fake.requests();
    assert_eq!(asked(&requests, "GET", "/api/settings").len(), 1);
    assert_eq!(asked(&requests, "GET", "/api/contexts").len(), 1);
    let made = asked(&requests, "POST", "/api/projects");
    assert_eq!(made.len(), 1, "{requests:?}");
    let project = json!({"title": "garden", "outcome": "", "status": "active"});
    assert_eq!(json_body(made[0]), project);
    let patch = asked(&requests, "PATCH", "/api/tasks/2");
    let moved = json!({"state": "next", "project_id": 30, "context_id": 1, "version": 1});
    assert_eq!(json_body(patch[0]), moved);
    app.wait_for("the list back", |state| state["float"] == float);

    // `.` on a next action asks nothing, and starts it.
    app.send_keys("TAB .");
    wait_for_loads(&mut app, &fake, 4);
    let requests = fake.requests();
    let started = asked(&requests, "POST", "/api/tasks/2/logs");
    assert_eq!(started.len(), 1, "{requests:?}");
    assert_eq!(json_body(started[0]), json!({"kind": "start", "body": ""}));

    app.send_keys("q");
    assert_eq!(app.state()["float"], Value::Null);
    drop(fake);
    // What enghi answered and what was typed stay out of the log.
    let log = app.stop_and_read_log();
    for word in [
        "secret plan",
        "Water the plants",
        "garden",
        "@home",
        "House",
    ] {
        assert!(!log.contains(word), "{word} reached the log");
    }
}
