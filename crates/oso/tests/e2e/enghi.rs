//! enghi's base (ADR 0191, step 4, E1), against the fake enghi, which checks `Host` and
//! `Content-Type` as enghi does: its commands are hidden until `[enghi] url` is read, and shown
//! once it is; `enghi-status` goes through curl to `127.0.0.1` and the port, and says the
//! version, a refusal written out, and a server that is gone. `C-c n c` captures a line at
//! once and a stand-in `claude` tidies it, the change carrying the version the capture
//! returned; a capture typed beside a buffer that may hold secrets is not tidied (E2). No test
//! calls the person's own enghi or a real `claude`, and none opens a page, which would start
//! the browser.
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

/// enghi's commands, hidden until it is set up.
const COMMANDS: [&str; 3] = ["enghi-browse-gtd", "enghi-capture", "enghi-status"];

/// The fake enghi, running until the flow ends.
struct Fake {
    child: Child,
    port: u16,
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
    fn start(scratch: &Scratch, script: &Value) -> Self {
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
    fn requests(&self) -> Vec<Value> {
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
fn hidden(state: &Value, all: bool) -> bool {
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
