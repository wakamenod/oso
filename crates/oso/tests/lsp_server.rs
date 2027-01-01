//! A language server's life against the fake server (ADR 0138, step 3): `oso-lsp`'s session
//! thread starts it in its own group, initializes it, answers its requests, reads its
//! messages and standard error, keeps to the bounds by stopping it as a crash, starts it again
//! after one, stops it for the session after three, and shuts it down or ends it at a quit.
//! The fake server is a binary of this crate's dev builds, so these tests are here.
//!
//! Must not depend on: the app, the editor or the configuration; these drive the client's
//! `Server` directly.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use std::{env, fs};

use oso_lsp::protocol::{ClassText, Severity};
use oso_lsp::server::{FirstImport, Found, Gate, Import, Report, Server, Start, State, Waits};
use oso_platform::process::Executable;
use serde_json::{Value, json};

/// What a test has seen of a server.
struct Seen {
    server: Server,
    woken: Receiver<()>,
    states: Vec<State>,
    log: Vec<String>,
    shown: Vec<(Severity, String)>,
    documents: Vec<(u64, Option<oso_lsp::server::Closed>)>,
    diagnosed: Vec<oso_lsp::server::Diagnosed>,
    answers: Vec<oso_lsp::server::Answer>,
    completing: Option<oso_lsp::protocol::Completing>,
    apply_edits: Vec<oso_lsp::server::ApplyEdit>,
    /// How many reports said that a build file changed.
    builds_changed: usize,
    /// How many reports said that the inlay hints are old.
    hints_changed: usize,
    dir: PathBuf,
}

/// A fresh directory for one test, its root.
fn scratch(name: &str) -> PathBuf {
    let dir = fs::canonicalize(env::temp_dir())
        .unwrap()
        .join(format!("oso-lsp-server-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir(&dir).unwrap();
    dir
}

fn start_of(dir: &std::path::Path, script: &Value) -> Start {
    let path = dir.join("script.json");
    fs::write(&path, script.to_string()).unwrap();
    Start {
        name: "fake".into(),
        number: 1,
        root: dir.to_owned(),
        inherit: Vec::new(),
        section: Some("fake".into()),
        options: Some(json!({"answer": 42, "inner": {"x": "y"}})),
        settings_by_section: false,
        snippets: false,
        trigger_file: None,
        shows_classes: None,
        root_alone: false,
        finds_no_programs: false,
        imports_by: None,
        needs: None,
        leaves_out: Vec::new(),
    }
}

/// A script whose `initialize` is answered, with `rules` after it and `start` first.
fn script(start: Value, rules: Value) -> Value {
    let mut all = vec![json!({"method": "initialize", "do": [
        {"reply": {"capabilities": {"positionEncoding": "utf-8"}, "serverInfo": {"name": "fake"}}}
    ]})];
    all.extend(rules.as_array().cloned().unwrap_or_default());
    json!({"start": start, "rules": all, "log_answers": true})
}

/// The waits of a test that checks one: about a tenth of `limits.rs`'s, so that it ends sooner.
/// The exit wait is a quarter: it must outlast the time the session takes to see a process that
/// `SIGTERM` ended, on a busy machine. The other tests keep `limits.rs`'s, so that none of them
/// reaches a wait it does not check.
const SHORT: Waits = Waits {
    definition: Duration::from_secs(1),
    completion: Duration::from_millis(300),
    rename: Duration::from_secs(3),
    format: Duration::from_secs(3),
    shutdown: Duration::from_millis(200),
    exit: Duration::from_millis(500),
    restart_delays: [
        Duration::from_millis(100),
        Duration::from_millis(500),
        Duration::from_secs(3),
    ],
};

fn started(name: &str, script: &Value, gate: Gate) -> Seen {
    started_with(name, script, gate, Waits::default())
}

/// [`started`], with the start as `change` leaves it.
fn started_as(name: &str, script: &Value, gate: Gate, change: impl Fn(&mut Start)) -> Seen {
    started_by(name, script, gate, (Waits::default(), &change))
}

fn started_with(name: &str, script: &Value, gate: Gate, waits: Waits) -> Seen {
    started_by(name, script, gate, (waits, &|_| {}))
}

fn started_by(
    name: &str,
    script: &Value,
    gate: Gate,
    (waits, change): (Waits, &dyn Fn(&mut Start)),
) -> Seen {
    let dir = scratch(name);
    let (wake, woken) = mpsc::channel();
    let mut start = start_of(&dir, script);
    change(&mut start);
    let server = Server::start(
        start,
        gate,
        Box::new(move || {
            let _ = wake.send(());
        }),
        waits,
    )
    .unwrap();
    Seen {
        server,
        woken,
        states: Vec::new(),
        log: Vec::new(),
        shown: Vec::new(),
        documents: Vec::new(),
        diagnosed: Vec::new(),
        answers: Vec::new(),
        completing: None,
        apply_edits: Vec::new(),
        builds_changed: 0,
        hints_changed: 0,
        dir,
    }
}

fn open() -> Gate {
    // The script is the one `start_of` wrote last into the directory the server runs in.
    Box::new(|| {
        Ok(Found {
            lock: None,
            executable: fake(),
            args: vec!["script.json".into()],
            set: Vec::new(),
            notes: Vec::new(),
            options: None,
            said: Vec::new(),
            first_import: None,
            lacks: None,
        })
    })
}

/// The fake server's program.
fn fake() -> Executable {
    Executable::absolute(env!("CARGO_BIN_EXE_fake-lsp-server")).unwrap()
}

impl Seen {
    fn take(&mut self, report: Report) {
        if self.states.last() != Some(&report.state) {
            self.states.push(report.state);
        }
        self.log.extend(report.log);
        self.shown
            .extend(report.shown.into_iter().map(|s| (s.severity, s.text)));
        self.documents.extend(report.documents);
        self.diagnosed.extend(report.diagnostics);
        self.answers.extend(report.answers);
        self.apply_edits.extend(report.apply_edits);
        self.builds_changed += usize::from(report.build_changed);
        self.hints_changed += usize::from(report.hints_changed);
        if report.completing.is_some() {
            self.completing = report.completing;
        }
    }

    /// Waits up to `limit` for `done`, taking each report.
    fn until(&mut self, limit: Duration, done: impl Fn(&Seen) -> bool) {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(report) = self.server.take_report() {
                self.take(report);
            }
            if done(self) {
                return;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "timed out; states {:?}\nlog:\n{}\nshown: {:?}",
                self.states,
                self.log.join("\n"),
                self.shown
            );
            let _ = self
                .woken
                .recv_timeout(left.min(Duration::from_millis(100)));
        }
    }

    fn state(&self) -> Option<State> {
        self.states.last().copied()
    }

    fn logged(&self, part: &str) -> bool {
        self.log.iter().any(|line| line.contains(part))
    }

    /// The process number the log gave as it started.
    #[cfg(unix)]
    fn pid(&self) -> u32 {
        let line = self
            .log
            .iter()
            .find(|line| line.starts_with("started "))
            .expect("a start in the log");
        let after = line.split("(process ").nth(1).unwrap();
        after.split(')').next().unwrap().parse().unwrap()
    }
}

impl Drop for Seen {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

const LIMIT: Duration = Duration::from_secs(20);

/// ADR 0356: the run's lock is the server's too, as its descriptor 3, and oso lets it go only
/// once the server has ended.
#[cfg(unix)]
#[test]
fn a_run_s_lock_is_given_to_the_server_and_let_go_at_its_end() {
    let gate: Gate = Box::new(|| {
        // The gate runs in the test's own directory, the server in its root.
        let lock = fs::File::create(lock_path()).unwrap();
        lock.try_lock().map_err(|e| e.to_string())?;
        let write = "echo held >&3; exec \"$0\" \"$1\"";
        Ok(Found {
            lock: Some(lock),
            executable: Executable::absolute("/bin/sh").unwrap(),
            args: vec![
                "-c".into(),
                write.into(),
                env!("CARGO_BIN_EXE_fake-lsp-server").into(),
                "script.json".into(),
            ],
            set: Vec::new(),
            notes: Vec::new(),
            options: None,
            said: Vec::new(),
            first_import: None,
            lacks: None,
        })
    });
    let free = || fs::File::open(lock_path()).unwrap().try_lock().is_ok();
    let mut seen = started("lock", &script(json!([]), json!([])), gate);
    seen.until(LIMIT, |seen| seen.state() == Some(State::Ready));
    let through = fs::read_to_string(lock_path()).unwrap();
    assert_eq!(through, "held\n", "written through descriptor 3");
    assert!(!free());
    seen.server.shut_down();
    seen.until(LIMIT, |seen| seen.state() == Some(State::Ended));
    // Its thread may let go a moment after its last report.
    let until = Instant::now() + LIMIT;
    while !free() {
        assert!(Instant::now() < until, "still locked");
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = fs::remove_file(lock_path());
}

/// The lock file of the test above.
#[cfg(unix)]
fn lock_path() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("oso-lsp-lock-{}", std::process::id()))
}

/// ADR 0138, Bounds: a question of the server's is answered with none of its choices and its text is
/// shown, cut and logged as a message's, also before the server's first answer.
#[test]
fn a_servers_question_is_shown_and_answered_with_nothing() {
    let ask = |message: &str| {
        let params = json!({"type": 1, "message": message, "actions": [{"title": "again"}]});
        json!({"request": {"method": "window/showMessageRequest", "params": params}})
    };
    let first =
        json!({"capabilities": {"positionEncoding": "utf-8"}, "serverInfo": {"name": "fake"}});
    let script = json!({"start": [], "log_answers": true, "rules": [
        {"method": "initialize", "do": [
            ask("no build fits"), ask(&"x".repeat(3000)), {"reply": first},
        ]},
    ]});
    let mut seen = started("question", &script, open());
    let answered = |seen: &Seen| {
        let answers = seen.log.iter();
        answers
            .filter_map(|line| line.strip_prefix("stderr: answer: "))
            .map(|answer| serde_json::from_str::<Value>(answer).unwrap())
            .collect::<Vec<_>>()
    };
    seen.until(LIMIT, |seen| {
        seen.state() == Some(State::Ready) && answered(seen).len() == 2
    });
    assert_eq!(seen.shown[0], (Severity::Error, "no build fits".to_owned()));
    let at = |part: &str| {
        seen.log
            .iter()
            .position(|line| line.contains(part))
            .unwrap()
    };
    assert!(at("message: no build fits") < at("initialized as fake"));
    let cut = format!("message: {}", "x".repeat(oso_lsp::limits::SHOWN_BYTES_MAX));
    assert!(seen.log.contains(&cut), "{:?}", seen.log);
    for answer in answered(&seen) {
        assert_eq!(answer.get("result"), Some(&Value::Null), "{answer}");
    }
}

#[test]
fn a_server_starts_answers_and_shuts_down() {
    let mut seen = started(
        "life",
        &script(
            json!([]),
            json!([{"method": "initialized", "do": [
                {"request": {"method": "workspace/configuration", "params": {"items": [
                    {"section": "fake.inner"}, {"section": "other"}
                ]}}},
                {"request": {"method": "workspace/applyEdit", "params": {}}},
                {"request": {"method": "window/unknown", "params": {}}},
                {"notify": {"method": "window/logMessage", "params": {"type": 3, "message": "hello"}}},
                {"notify": {"method": "window/showMessage", "params": {"type": 2, "message": "careful"}}},
                {"stderr": {"text": "a line\nanother\n"}},
            ]}]),
        ),
        open(),
    );
    // The messages and the standard error are read apart: either may come first.
    seen.until(LIMIT, |seen| {
        seen.state() == Some(State::Ready)
            && seen.logged("log: hello")
            && !seen.shown.is_empty()
            && seen.logged("stderr: another")
    });
    assert!(seen.logged("initialized as fake in"), "{:?}", seen.log);
    assert!(seen.logged("positions in UTF-8"));
    assert!(seen.logged("stderr: a line"));
    seen.until(LIMIT, |seen| seen.logged(r#""error""#));
    let answers: Vec<Value> = seen
        .log
        .iter()
        .filter_map(|line| line.strip_prefix("stderr: answer: "))
        .map(|answer| serde_json::from_str(answer).unwrap())
        .collect();
    assert_eq!(answers[0]["result"], json!([{"x": "y"}, null]));
    // No command of its waits: its edit is refused, and says why (step 13b).
    assert_eq!(answers[1]["result"]["applied"], json!(false));
    assert!(answers[1]["result"]["failureReason"].is_string());
    assert_eq!(answers[2]["error"]["code"], json!(-32601));
    assert_eq!(seen.shown, [(Severity::Warning, "careful".to_owned())]);
    seen.server.shut_down();
    seen.until(LIMIT, |seen| seen.state() == Some(State::Ended));
    // How the system writes a clean end: `exit status: 0`, or `exit code: 0` on Windows.
    let clean = if cfg!(windows) {
        "ended: exit code: 0"
    } else {
        "ended: exit status: 0"
    };
    assert!(seen.logged(clean), "{:?}", seen.log);
}

#[test]
fn a_crash_starts_it_again_and_three_stop_it() {
    let mut seen = started_with(
        "crashes",
        &script(
            json!([]),
            json!([{"method": "initialized", "do": [{"exit": 3}]}]),
        ),
        open(),
        SHORT,
    );
    seen.until(Duration::from_secs(30), |seen| {
        seen.state() == Some(State::Stopped)
    });
    assert_eq!(
        seen.log
            .iter()
            .filter(|line| line.starts_with("crashed: "))
            .count(),
        3
    );
    assert!(seen.states.contains(&State::Waiting));
    // `SHORT`'s first and second delays.
    assert!(seen.logged("starting again in 100 ms"), "{:?}", seen.log);
    assert!(seen.logged("starting again in 500 ms"), "{:?}", seen.log);
    let (severity, text) = seen.shown.last().unwrap();
    assert_eq!(*severity, Severity::Error);
    assert!(text.starts_with("stopped after crashing 3 times"), "{text}");
    // lsp-restart starts it again, its crashes forgotten.
    let restart = start_of(&seen.dir, &script(json!([]), json!([])));
    seen.server.restart(restart, open());
    seen.until(LIMIT, |seen| seen.state() == Some(State::Ready));
}

/// What a program says as it ends at once is in `*LSP*` for each of its starts, a last line with
/// no newline too.
#[cfg(unix)]
#[test]
fn the_last_words_of_a_server_that_ends_at_once_are_logged() {
    let gate: Gate = Box::new(|| {
        Ok(Found {
            lock: None,
            executable: Executable::absolute("/bin/sh").unwrap(),
            args: vec!["-c".into(), "printf 'first\\nlast' >&2; exit 1".into()],
            set: Vec::new(),
            notes: Vec::new(),
            options: None,
            said: Vec::new(),
            first_import: None,
            lacks: None,
        })
    });
    let mut seen = started_with("last-words", &script(json!([]), json!([])), gate, SHORT);
    seen.until(LIMIT, |seen| seen.state() == Some(State::Stopped));
    for said in ["stderr: first", "stderr: last"] {
        let times = seen.log.iter().filter(|line| *line == said).count();
        assert_eq!(times, 3, "{said}: {:?}", seen.log);
    }
}

/// A server that misbehaves as `start` and `rules` say crashes, and `*LSP*` says `why`.
fn crashes_for(name: &str, start: Value, rules: Value, why: &str) {
    let mut seen = started(name, &script(start, rules), open());
    seen.until(LIMIT, |seen| seen.logged("crashed: "));
    let line = seen
        .log
        .iter()
        .find(|line| line.starts_with("crashed: "))
        .unwrap();
    assert!(line.contains(why), "{line}; log:\n{}", seen.log.join("\n"));
    seen.server.shut_down();
    seen.until(LIMIT, |seen| seen.state() == Some(State::Ended));
}

#[test]
fn a_broken_header_is_a_crash() {
    crashes_for(
        "header",
        json!([{"raw": "Content-Length: x\r\n\r\n"}]),
        json!([]),
        "sent a broken header",
    );
}

#[test]
fn a_message_that_is_not_json_rpc_is_a_crash() {
    crashes_for(
        "rpc",
        json!([{"raw": "Content-Length: 3\r\n\r\n[1]"}]),
        json!([]),
        "not JSON-RPC",
    );
    crashes_for(
        "json",
        json!([{"raw": "Content-Length: 3\r\n\r\n{{{"}]),
        json!([]),
        "not JSON",
    );
}

#[test]
fn an_encoding_oso_did_not_offer_is_a_crash() {
    let rules = json!([{"method": "initialize", "do": [
        {"reply": {"capabilities": {"positionEncoding": "utf-32"}}}
    ]}]);
    let mut seen = started("encoding", &json!({"rules": rules}), open());
    seen.until(LIMIT, |seen| seen.logged("crashed: "));
    assert!(seen.logged("chose a position encoding oso did not offer"));
    seen.server.shut_down();
    seen.until(LIMIT, |seen| seen.state() == Some(State::Ended));
}

#[test]
fn a_refused_initialize_is_a_crash() {
    let rules = json!([{"method": "initialize", "do": [
        {"error": {"code": -32603, "message": "no workspace"}}
    ]}]);
    let mut seen = started("refused", &json!({"rules": rules}), open());
    seen.until(LIMIT, |seen| seen.logged("crashed: "));
    assert!(seen.logged("refused initialize: no workspace (-32603)"));
}

#[test]
fn a_flood_is_a_crash() {
    crashes_for(
        "flood",
        json!([]),
        json!([{"method": "initialized", "do": [{"flood": {"count": 10_001}}]}]),
        "sent more than 10000 messages",
    );
}

#[test]
fn an_oversized_message_is_dropped_and_the_server_goes_on() {
    let mut seen = started(
        "oversized",
        &script(
            json!([]),
            json!([{"method": "initialized", "do": [
                {"oversized": 16 * 1024 * 1024 + 1},
                {"notify": {"method": "window/logMessage", "params": {"type": 3, "message": "after"}}},
            ]}]),
        ),
        open(),
    );
    seen.until(LIMIT, |seen| seen.logged("log: after"));
    assert!(seen.logged("dropped a message of 16777217 bytes"));
    assert!(!seen.logged("crashed: "));
    assert_eq!(seen.state(), Some(State::Ready));
}

#[test]
fn progress_is_reported() {
    let begin = json!({"method": "$/progress", "params": {"token": "t", "value": {"kind": "begin", "title": "Indexing"}}});
    let report = json!({"method": "$/progress", "params": {"token": "t", "value": {"kind": "report", "percentage": 34}}});
    let mut seen = started(
        "progress",
        &script(
            json!([]),
            json!([
                {"method": "initialized", "do": [{"notify": begin}, {"notify": report}]},
                {"method": "shutdown", "do": [{"reply": null}]},
            ]),
        ),
        open(),
    );
    seen.until(LIMIT, |seen| seen.state() == Some(State::Working(Some(34))));
    seen.server.shut_down();
    seen.until(LIMIT, |seen| seen.state() == Some(State::Ended));
}

/// ADR 0192, step 3: the settings a gate found are the run's, in place of the start's, both
/// in `initialize` and in answer to `workspace/configuration`; what it says reaches `*LSP*` and
/// the person, as oso's own words.
#[test]
fn a_gate_s_settings_are_the_run_s_and_what_it_says_is_shown() {
    let mut seen = started(
        "found-settings",
        &script(
            json!([]),
            json!([{"method": "initialized", "do": [
                {"request": {"method": "workspace/configuration", "params": {"items": [
                    {"section": "fake.inner"}, {"section": "fake.answer"}
                ]}}},
            ]}]),
        ),
        Box::new(|| {
            Ok(Found {
                lock: None,
                executable: fake(),
                args: vec!["script.json".into()],
                set: Vec::new(),
                notes: vec!["a note".into()],
                options: Some(json!({"answer": 7, "inner": {"x": "found"}})),
                said: vec!["shellcheck is not installed: no lint".into()],
                first_import: None,
                lacks: None,
            })
        }),
    );
    seen.until(LIMIT, |seen| seen.logged("stderr: answer: "));
    let answer: Value = seen
        .log
        .iter()
        .find_map(|line| line.strip_prefix("stderr: answer: "))
        .map(|answer| serde_json::from_str(answer).unwrap())
        .unwrap();
    assert_eq!(answer["result"], json!([{"x": "found"}, 7]));
    assert!(seen.logged("a note"), "{:?}", seen.log);
    assert!(
        seen.logged("shellcheck is not installed: no lint"),
        "{:?}",
        seen.log
    );
    assert_eq!(
        seen.shown,
        [(
            Severity::Info,
            "shellcheck is not installed: no lint".to_owned()
        )]
    );
    seen.server.shut_down();
    seen.until(LIMIT, |seen| seen.state() == Some(State::Ended));
}

#[test]
fn a_closed_gate_starts_nothing() {
    let mut seen = started(
        "gate",
        &script(json!([]), json!([])),
        Box::new(|| Err("the project is no longer trusted".into())),
    );
    seen.until(LIMIT, |seen| seen.state() == Some(State::NotStarted));
    assert_eq!(
        seen.shown,
        [(
            Severity::Error,
            "not started: the project is no longer trusted".to_owned()
        )]
    );
    assert!(!seen.logged("started "));
}

#[test]
fn a_server_that_ignores_shutdown_is_ended_by_signals() {
    let mut seen = started_with(
        "stubborn",
        &script(
            json!([]),
            json!([
                {"method": "shutdown", "do": [{"hang": true}]},
                // It neither ends on `exit` nor reads that its input closed.
                {"method": "exit", "do": [{"sleep_ms": 60_000}]},
            ]),
        ),
        open(),
        SHORT,
    );
    seen.until(LIMIT, |seen| seen.state() == Some(State::Ready));
    let asked = Instant::now();
    seen.server.shut_down();
    seen.until(LIMIT, |seen| seen.state() == Some(State::Ended));
    // shutdown's wait, then exit's, then SIGTERM, which a fake server does not ignore.
    assert!(
        asked.elapsed() >= SHORT.shutdown + SHORT.exit,
        "{:?}",
        asked.elapsed()
    );
    #[cfg(unix)]
    assert!(seen.logged("ended: signal: 15"), "{:?}", seen.log);
}

#[cfg(unix)]
#[test]
fn a_quit_ends_the_server_at_once() {
    let mut seen = started("quit", &script(json!([]), json!([])), open());
    seen.until(LIMIT, |seen| seen.state() == Some(State::Ready));
    let pid = seen.pid();
    seen.server.quit();
    let deadline = Instant::now() + LIMIT;
    // The process ends; no one reaps it but this test's process, as oso would by exiting.
    while Instant::now() < deadline {
        if !runs(pid) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the server still runs after a quit");
}

/// Whether process `pid` runs, as `ps` says: one gone, or a zombie, does not.
#[cfg(unix)]
fn runs(pid: u32) -> bool {
    use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
    let ps = spawn(&Spawn {
        executable: &Executable::from_path("ps", None).unwrap(),
        args: &[
            "-o".into(),
            "stat=".into(),
            "-p".into(),
            pid.to_string().into(),
        ],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    let out = ps.wait_with_output().unwrap();
    let stat = String::from_utf8_lossy(&out.stdout);
    !stat.trim().is_empty() && !stat.trim().starts_with('Z')
}

/// A server whose group holds a process that ignores `SIGTERM`: a crash still ends it, as the
/// group gets `SIGKILL` before the server is reaped.
#[cfg(unix)]
#[test]
fn a_crash_ends_what_the_server_left_in_its_group() {
    let rules = json!([{"method": "initialized", "do": [{"exit": 3}]}]);
    let dir = scratch("survivor");
    let start = start_of(&dir, &script(json!([]), rules));
    let shell = format!(
        "(trap '' TERM; exec sleep 60) & echo \"left $!\" >&2; exec '{}' script.json",
        env!("CARGO_BIN_EXE_fake-lsp-server"),
    );
    let (wake, woken) = mpsc::channel();
    let server = Server::start(
        start,
        Box::new(move || {
            Ok(Found {
                lock: None,
                executable: Executable::absolute("/bin/sh").unwrap(),
                args: vec!["-c".into(), shell.clone().into()],
                set: Vec::new(),
                notes: Vec::new(),
                options: None,
                said: Vec::new(),
                first_import: None,
                lacks: None,
            })
        }),
        Box::new(move || {
            let _ = wake.send(());
        }),
        Waits::default(),
    )
    .unwrap();
    let mut seen = Seen {
        server,
        woken,
        states: Vec::new(),
        log: Vec::new(),
        shown: Vec::new(),
        documents: Vec::new(),
        diagnosed: Vec::new(),
        answers: Vec::new(),
        completing: None,
        apply_edits: Vec::new(),
        builds_changed: 0,
        hints_changed: 0,
        dir,
    };
    // What it said last may be read after its end is logged.
    seen.until(LIMIT, |seen| {
        seen.logged("crashed: ") && seen.logged("ended: ") && seen.logged("stderr: left ")
    });
    let left: u32 = seen
        .log
        .iter()
        .find_map(|line| line.strip_prefix("stderr: left "))
        .expect("the shell said what it left")
        .trim()
        .parse()
        .unwrap();
    let deadline = Instant::now() + LIMIT;
    while runs(left) {
        assert!(
            Instant::now() < deadline,
            "{left} still runs after the crash"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    seen.server.shut_down();
}

/// The variables the gate gives a run stand over those of oso's environment (ADR 0347).
#[cfg(unix)]
#[test]
fn a_run_has_the_variables_its_gate_gives() {
    let shell = format!(
        "echo \"given $VIRTUAL_ENV $HOME\" >&2; exec '{}' script.json",
        env!("CARGO_BIN_EXE_fake-lsp-server"),
    );
    let mut seen = started(
        "variables",
        &script(json!([]), json!([])),
        Box::new(move || {
            Ok(Found {
                lock: None,
                executable: Executable::absolute("/bin/sh").unwrap(),
                args: vec!["-c".into(), shell.clone().into()],
                set: vec![
                    ("VIRTUAL_ENV".into(), "/made/up/.venv".into()),
                    ("HOME".into(), "/made/up".into()),
                ],
                notes: Vec::new(),
                options: None,
                said: Vec::new(),
                first_import: None,
                lacks: None,
            })
        }),
    );
    seen.until(LIMIT, |seen| {
        seen.logged("stderr: given /made/up/.venv /made/up")
    });
    seen.server.shut_down();
}

/// A server that `Start` keeps from programs finds none by its name, and any other does (ADR 0387).
#[cfg(unix)]
#[test]
fn a_run_that_finds_no_programs_runs_none_by_its_name() {
    for finds_none in [false, true] {
        let shell = format!(
            "env >/dev/null 2>&1 && found=yes; echo \"found ${{found:-no}} $KEPT\" >&2; exec '{}' script.json",
            env!("CARGO_BIN_EXE_fake-lsp-server"),
        );
        let gate: Gate = Box::new(move || {
            Ok(Found {
                lock: None,
                executable: Executable::absolute("/bin/sh").unwrap(),
                args: vec!["-c".into(), shell.clone().into()],
                set: vec![("KEPT".into(), "kept".into())],
                notes: Vec::new(),
                options: None,
                said: Vec::new(),
                first_import: None,
                lacks: None,
            })
        });
        let name = format!("no-programs-{finds_none}");
        let script = script(json!([]), json!([]));
        let mut seen = started_as(&name, &script, gate, |start| {
            start.finds_no_programs = finds_none;
        });
        let wanted = if finds_none { "no" } else { "yes" };
        seen.until(LIMIT, |seen| {
            seen.logged(&format!("stderr: found {wanted} kept"))
        });
        seen.server.shut_down();
    }
}

/// FNV-1a, 64 bits, as the fake server hashes its copy.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// A script that answers `initialize` with `encoding` and incremental sync, and keeps and logs
/// documents in that encoding.
fn syncing(encoding: &str) -> Value {
    json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {
                "positionEncoding": encoding,
                "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            }}}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "log_documents": true,
        "encoding": encoding,
    })
}

/// The files changed on disk that the fake server was told of, as it wrote them.
fn files_told(seen: &Seen) -> Vec<&str> {
    (seen.log.iter())
        .filter_map(|line| line.strip_prefix("stderr: file "))
        .collect()
}

/// ADR 0356: a command oso names runs with no arguments, only if the server declared it; and a
/// build file's change is told once, until oso runs a command.
#[test]
fn a_named_command_runs_if_declared_and_a_changed_build_is_told_once_until_then() {
    let offer = |command: &str| {
        json!({"notify": {"method": "language/actionableNotification", "params": {
            "severity": 3, "message": "Ignore me", "commands": [{"title": "Yes", "command": command}],
        }}})
    };
    let changed = || offer("java.projectConfiguration.status");
    let script = json!({"log_answers": true, "rules": [
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "executeCommandProvider": {"commands": ["fake.import"]},
        }}}]},
        {"method": "initialized", "do": [offer("fake.other"), changed(), changed()]},
        {"method": "workspace/executeCommand", "nth": 1, "do": [
            {"reply": null}, changed(), changed(), {"stderr": {"text": "said\n", "repeat": 1}},
        ]},
        {"method": "workspace/executeCommand", "do": [{"error": {"code": -1, "message": "no\u{202e}"}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]});
    let importing = |name: &str, command| {
        started_as(name, &script, open(), |start| {
            start.imports_by = Some(Import::Command(command));
        })
    };
    let mut seen = importing("undeclared-command", "fake.undeclared");
    seen.until(LIMIT, |seen| seen.states.last() == Some(&State::Ready));
    seen.server.import_again();
    seen.until(LIMIT, |seen| !seen.shown.is_empty());
    assert_eq!(
        seen.shown[0].1,
        "this version has no command fake.undeclared"
    );
    assert!(!seen.logged("executeCommand: "), "nothing was sent");
    seen.server.shut_down();

    let mut seen = importing("named-command", "fake.import");
    let told = |seen: &Seen| {
        let part = "told language/actionableNotification";
        seen.log.iter().filter(|line| line.contains(part)).count()
    };
    seen.until(LIMIT, |seen| told(seen) == 3);
    assert_eq!(seen.builds_changed, 1);
    assert!(seen.shown.is_empty(), "{:?}", seen.shown);

    seen.server.import_again();
    seen.until(LIMIT, |seen| told(seen) == 5 && seen.logged("stderr: said"));
    assert!(seen.logged(r#"executeCommand: {"arguments":[],"command":"fake.import"}"#));
    assert_eq!((seen.builds_changed, seen.shown.len()), (2, 0));

    seen.server.import_again();
    seen.until(LIMIT, |seen| !seen.shown.is_empty());
    assert_eq!(seen.shown[0].1, "fake.import failed: no\\u{202e} (-1)");
    seen.server.shut_down();
}

/// [`open`], for a project never imported: `marked` is given at the mark, and is its outcome.
fn never_imported(marked: impl Fn() -> Result<(), String> + Send + Clone + 'static) -> Gate {
    let gate = open();
    Box::new(move || {
        let mut found = gate()?;
        found.first_import = Some(FirstImport(Box::new(marked.clone())));
        Ok(found)
    })
}

/// A script of kotlin-lsp's import: each `intellij/reloadWorkspace` does as `reloads` says, in
/// turn, then answers.
fn reloading(reloads: &[Value]) -> Value {
    let mut rules: Vec<Value> = (reloads.iter().enumerate())
        .map(|(at, does)| json!({"method": "intellij/reloadWorkspace", "nth": at + 1, "do": does}))
        .collect();
    rules.push(json!({"method": "intellij/reloadWorkspace", "do": [{"reply": null}]}));
    let mut script = script(json!([]), Value::Array(rules));
    script["log_documents"] = json!(true);
    script
}

/// The imports the fake server was asked for: whether each had the import on.
fn reloads(seen: &Seen) -> Vec<bool> {
    (seen.log.iter())
        .filter(|line| line.contains("intellij/reloadWorkspace: "))
        .map(|line| !line.contains("buildTools"))
        .collect()
}

fn by_reload(start: &mut Start) {
    start.imports_by = Some(Import::Reload);
}

/// ADR 0359: a project never imported is marked, imported once, and the import turned off again;
/// a saved build file is said and imports nothing; the person's command imports again.
#[test]
fn a_project_is_imported_once_by_itself_then_only_when_asked() {
    use oso_lsp::server::{FileChange, FileChangeKind};
    let (mark, marked) = mpsc::channel();
    let gate = never_imported(move || mark.send(()).map_err(|e| e.to_string()));
    let log = |kind: u8, message: &str| json!({"notify": {"method": "intellij/importLog", "params": {"type": kind, "message": message}}});
    let first = json!([log(3, "Importing"), log(3, ""), {"reply": null}]);
    let mut seen = started_as("reload", &reloading(&[first]), gate, by_reload);
    seen.until(LIMIT, |seen| reloads(seen).len() == 2);
    assert_eq!(reloads(&seen), [true, false]);
    assert_eq!(marked.try_iter().count(), 1);
    let options = (seen.log.iter()).find(|line| line.contains("initialize: "));
    let root = oso_lsp::uri::from_path(&seen.dir).unwrap();
    let off = format!(r#""buildTools":{{"{root}":"","{root}/":""}}"#);
    let options = options.unwrap();
    assert!(
        options.contains(&off) && options.contains(r#""answer":42"#),
        "{options}"
    );
    assert!(seen.logged("import: Importing"));

    let change = |name: &str| FileChange {
        path: seen.dir.join(name),
        kind: FileChangeKind::Changed,
    };
    let (source, build) = (change("Main.kt"), change("build.gradle.kts"));
    seen.server.files_changed(vec![source]);
    seen.server.files_changed(vec![build.clone()]);
    seen.server.files_changed(vec![build]);
    seen.until(LIMIT, |seen| files_told(seen).len() == 3);
    assert_eq!((seen.builds_changed, reloads(&seen).len()), (1, 2));

    seen.server.import_again();
    seen.until(LIMIT, |seen| reloads(seen).len() == 4);
    assert_eq!(reloads(&seen), [true, false, true, false]);
    assert!(seen.shown.is_empty(), "{:?}", seen.shown);
    seen.server.shut_down();
}

/// ADR 0359: with no mark nothing is imported by itself, and one that cannot be made says so.
#[test]
fn a_project_imported_before_or_that_cannot_be_marked_is_not_imported() {
    let mut seen = started_as("reload-marked", &reloading(&[]), open(), by_reload);
    seen.until(LIMIT, |seen| seen.logged("initialized"));
    seen.server.import_again();
    seen.until(LIMIT, |seen| reloads(seen).len() == 2);
    assert_eq!(reloads(&seen), [true, false], "only what was asked");
    seen.server.shut_down();

    let gate = never_imported(|| Err("no room".into()));
    let mut seen = started_as("reload-no-mark", &reloading(&[]), gate, by_reload);
    seen.until(LIMIT, |seen| !seen.shown.is_empty());
    assert_eq!(
        seen.shown[0].1,
        "the project was not imported: no room; M-x kotlin-reload-project imports the project again"
    );
    assert!(reloads(&seen).is_empty());
    seen.server.shut_down();
}

/// ADR 0359: a server stopped before it was ready does not count as one that imported.
#[test]
fn a_server_stopped_before_it_is_ready_marks_no_import() {
    let (mark, marked) = mpsc::channel();
    let gate = never_imported(move || mark.send(()).map_err(|e| e.to_string()));
    let mut script = reloading(&[]);
    let slow = json!([{"sleep_ms": 500}, {"reply": {"capabilities": {}}}]);
    let rules = script["rules"].as_array_mut().unwrap();
    rules.insert(0, json!({"method": "initialize", "do": slow}));
    let mut seen = started_as("reload-stopped", &script, gate, by_reload);
    seen.until(LIMIT, |seen| seen.logged("started "));
    seen.server.shut_down();
    seen.until(LIMIT, |seen| seen.states.last() == Some(&State::Ended));
    assert!(
        seen.logged("initialized"),
        "its answer came: {:?}",
        seen.log
    );
    assert_eq!(marked.try_iter().count(), 0);
    assert!(!seen.logged("asked to import"), "{:?}", seen.log);
}

/// ADR 0359: an import that fails is said, by the server's answer or by what it told before, and
/// the import is off after it; a second ask while one runs asks nothing.
#[test]
fn a_failed_import_is_said_and_one_that_runs_is_not_doubled() {
    let state = json!({"notify": {"method": "intellij/workspaceImportState", "params": {
        "phase": "FINISHED", "folders": [
            {"folderUri": "file:///a/", "status": "SUCCESS"},
            {"folderUri": "file:///b/", "status": "FAILED", "message": "Gradle sync failed"},
        ],
    }}});
    let off = json!([{"reply": null}]);
    let failed = json!([{"sleep_ms": 300}, state, {"reply": null}]);
    let refused = json!([{"error": {"code": -1, "message": "no\u{202e}"}}]);
    let script = reloading(&[failed, off, refused]);
    let mut seen = started_as("reload-fails", &script, open(), by_reload);
    seen.until(LIMIT, |seen| seen.logged("initialized"));
    seen.server.import_again();
    seen.server.import_again();
    seen.until(LIMIT, |seen| reloads(seen).len() == 2);
    seen.server.import_again();
    seen.until(LIMIT, |seen| reloads(seen).len() == 4);
    let said: Vec<_> = seen.shown.iter().map(|(_, text)| text.as_str()).collect();
    let again = "; M-x kotlin-reload-project imports the project again";
    assert_eq!(
        said,
        [
            "the project is being imported already".to_owned(),
            format!("the import failed: Gradle sync failed{again}"),
            format!("the import failed: no\\u{{202e}} (-1){again}"),
        ]
    );
    assert_eq!(reloads(&seen), [true, false, true, false]);
    seen.server.shut_down();
}

/// ADR 0359: a server that crashes as it imports starts again and does not import by itself, so
/// that no build runs in a loop; the person is told.
#[test]
fn a_crash_while_importing_is_said_and_not_repeated() {
    let marks = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let inner = open();
    let gate: Gate = Box::new(move || {
        let mut found = inner()?;
        let marks = std::sync::Arc::clone(&marks);
        if !marks.load(std::sync::atomic::Ordering::SeqCst) {
            found.first_import = Some(FirstImport(Box::new(move || {
                marks.store(true, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            })));
        }
        Ok(found)
    });
    let script = reloading(&[json!([{"exit": 3}])]);
    let mut seen = started_as("reload-crash", &script, gate, by_reload);
    // The first server's standard error may be read after its end.
    seen.until(LIMIT, |seen| {
        let starts = seen.log.iter().filter(|line| line.contains("initialized"));
        starts.count() == 2 && !reloads(seen).is_empty()
    });
    assert!(
        (seen.shown.iter()).any(|(_, said)| said.starts_with("the import did not end; ")),
        "{:?}",
        seen.shown
    );
    assert_eq!(reloads(&seen), [true]);
    seen.server.shut_down();
}

/// ADR 0346: files changed while the server initializes are told once it is ready, and later
/// ones at once; one outside the root, or whose name may hold secrets, never is; and past the
/// bound the rest are let go, which `*LSP*` says without their names.
#[test]
fn files_changed_on_disk_are_told_inside_the_root_and_the_bound() {
    use oso_lsp::limits::FILE_CHANGES_MAX;
    use oso_lsp::server::{FileChange, FileChangeKind as Kind};
    let mut slow = syncing("utf-8");
    let answer = slow["rules"][0]["do"][0].clone();
    slow["rules"][0]["do"] = json!([{"sleep_ms": 300}, answer]);
    let mut seen = started("files", &slow, open());
    let dir = seen.dir.clone();
    let uri = |name: &str| oso_lsp::uri::from_path(&dir.join(name)).unwrap();
    let change = |name: &str, kind| FileChange {
        path: dir.join(name),
        kind,
    };
    seen.until(LIMIT, |seen| seen.logged("started "));
    seen.server.files_changed(vec![
        change("a.swift", Kind::Changed),
        change(".env", Kind::Changed),
        FileChange {
            path: dir.parent().unwrap().join("outside.swift"),
            kind: Kind::Changed,
        },
    ]);
    seen.until(LIMIT, |seen| !files_told(seen).is_empty());
    assert!(seen.logged("initialized"));
    seen.server.files_changed(vec![
        change("new é.swift", Kind::Created),
        change("gone.swift", Kind::Deleted),
    ]);
    seen.until(LIMIT, |seen| files_told(seen).len() >= 3);
    assert_eq!(
        files_told(&seen),
        [
            format!("2 {}", uri("a.swift")),
            format!("1 {}", uri("new é.swift")),
            format!("3 {}", uri("gone.swift")),
        ]
    );

    let many = (0..=FILE_CHANGES_MAX).map(|n| change(&format!("{n}.swift"), Kind::Changed));
    seen.server.files_changed(many.collect());
    seen.until(LIMIT, |seen| files_told(seen).len() >= 3 + FILE_CHANGES_MAX);
    assert!(seen.logged("1 changed files not told, past 256 at once"));
    assert_eq!(files_told(&seen).len(), 3 + FILE_CHANGES_MAX);
    seen.server.shut_down();
}

/// A small generator of its own, so that a failure can be run again from its seed.
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}

/// A random batch for `text`: ascending, apart splices on character starts, and the text after.
/// Its pieces hold multibyte characters, surrogate pairs and `\r\n`, never a lone `\r`.
fn random_batch(rng: &mut Lcg, text: &str) -> (Vec<oso_core::syntax::Splice>, String) {
    const PIECES: [&str; 8] = [
        "a",
        "é",
        "日",
        "\u{1F600}",
        "\n",
        "\r\n",
        " ",
        "fn x() {}\n",
    ];
    let mut splices = Vec::new();
    let mut after = String::new();
    let mut at = 0;
    for _ in 0..rng.below(4) + 1 {
        let mut start = text.floor_char_boundary((at + rng.below(40)).min(text.len()));
        // Never between a \r and its \n, which would leave a lone \r.
        if start > 0 && text.as_bytes()[start - 1] == b'\r' {
            start -= 1;
        }
        start = start.max(at);
        let mut end = text.floor_char_boundary((start + rng.below(12)).min(text.len()));
        if end > 0 && end < text.len() && text.as_bytes()[end - 1] == b'\r' {
            end += 1;
        }
        let insert: String = (0..rng.below(5))
            .map(|_| PIECES[rng.below(PIECES.len())])
            .collect();
        after.push_str(&text[at..start]);
        after.push_str(&insert);
        splices.push(oso_core::syntax::Splice {
            start,
            old_len: end - start,
            new_len: insert.len(),
        });
        at = end;
        if at >= text.len() {
            break;
        }
    }
    after.push_str(&text[at..]);
    (splices, after)
}

/// Random batches keep the fake server's copy equal to the text, in `encoding`.
fn the_server_s_copy_follows_random_batches(encoding: &str, seed: u64) {
    use oso_core::rope::Rope;
    use oso_lsp::server::{Change, Document};
    let mut seen = started(&format!("sync-{encoding}"), &syncing(encoding), open());
    let mut text = String::from("fn main() {\r\n    let é = \"日\u{1F600}\";\n}\n");
    seen.server.open(Document {
        id: 7,
        uri: "file:///w/p/main.rs".into(),
        language_id: "rust".into(),
        mode: oso_core::buffer::Mode::Rust,
        text: Rope::from(text.as_str()),
        revision: 0,
    });
    let mut expected = vec![(1, fnv(text.as_bytes()))];
    // Batches before the server is ready only change what it is opened with: one version.
    seen.until(LIMIT, |seen| seen.logged(" v1 "));
    let mut rng = Lcg(seed);
    for version in 2..=150 {
        let (splices, after) = random_batch(&mut rng, &text);
        seen.server.change(Change {
            id: 7,
            before: Rope::from(text.as_str()),
            after: Rope::from(after.as_str()),
            splices: Some(splices),
            revision: 0,
        });
        text = after;
        expected.push((version, fnv(text.as_bytes())));
    }
    seen.until(LIMIT, |seen| seen.logged(" v150 "));
    for (version, hash) in expected {
        let line = format!(" v{version} len=");
        let logged = seen
            .log
            .iter()
            .find(|row| row.contains(&line))
            .unwrap_or_else(|| panic!("no version {version} in the log"));
        assert!(
            logged.ends_with(&format!("hash={hash:016x}")),
            "version {version} (seed {seed}): {logged}"
        );
    }
    seen.server.shut_down();
}

#[test]
fn the_server_s_copy_follows_random_batches_in_utf_8() {
    the_server_s_copy_follows_random_batches("utf-8", 1);
}

#[test]
fn the_server_s_copy_follows_random_batches_in_utf_16() {
    the_server_s_copy_follows_random_batches("utf-16", 2);
}

#[test]
fn a_lone_carriage_return_closes_the_document() {
    use oso_core::rope::Rope;
    use oso_lsp::server::{Change, Closed, Document};
    let mut seen = started("lone-cr", &syncing("utf-16"), open());
    seen.server.open(Document {
        id: 3,
        uri: "file:///w/p/a.rs".into(),
        language_id: "rust".into(),
        mode: oso_core::buffer::Mode::Rust,
        text: Rope::from("a\r\nb"),
        revision: 0,
    });
    seen.until(LIMIT, |seen| seen.logged(" v1 "));
    // The \n of the \r\n deleted.
    seen.server.change(Change {
        id: 3,
        before: Rope::from("a\r\nb"),
        after: Rope::from("a\rb"),
        splices: Some(vec![oso_core::syntax::Splice {
            start: 2,
            old_len: 1,
            new_len: 0,
        }]),
        revision: 0,
    });
    seen.until(LIMIT, |seen| {
        seen.logged("stderr: closed file:///w/p/a.rs") && seen.documents.len() == 2
    });
    assert_eq!(
        seen.documents,
        [(3, None), (3, Some(Closed::LoneCarriageReturn))],
        "opened, then kept from the server"
    );
    assert!(seen.logged("a document is not sent: it holds a carriage return that ends no line"));
    seen.server.shut_down();
}

/// A fake that names itself `name`, `version`, a gate that says it `lacks` something, and an open of
/// one document in `vue` and one in `typescript` (ADR 0367).
fn with_a_component(test: &str, info: Value, lacks: Option<&'static str>) -> Seen {
    use oso_core::rope::Rope;
    use oso_lsp::server::{Document, Needs};
    let mut script = syncing("utf-8");
    script["rules"][0]["do"][0]["reply"]["serverInfo"] = info;
    let gate: Gate = Box::new(move || {
        let mut found = open()()?;
        found.lacks = lacks.map(str::to_owned);
        Ok(found)
    });
    let mut seen = started_as(test, &script, gate, |start| {
        start.needs = Some(Needs {
            language: "vue",
            server: "typescript",
            from: (7, 1),
            says: "it needs 7.1",
            formats: false,
        });
    });
    for (id, language) in [(1, "vue"), (2, "typescript")] {
        seen.server.open(Document {
            id,
            uri: format!("file:///w/p/{language}"),
            language_id: language.into(),
            mode: oso_core::buffer::Mode::Rust,
            text: Rope::from("a"),
            revision: 0,
        });
    }
    seen.until(LIMIT, |seen| {
        seen.logged("language typescript file:///w/p/typescript")
    });
    seen
}

#[test]
fn a_component_goes_only_to_a_server_that_reads_it() {
    use oso_lsp::server::Closed;
    let left = |seen: &Seen| {
        seen.documents
            .iter()
            .rev()
            .find(|(id, _)| *id == 1)
            .unwrap()
            .1
    };
    let typescript = |version: &str| json!({"name": "typescript", "version": version});
    let mut seen = with_a_component("vue-read", typescript("7.1.2"), None);
    seen.until(LIMIT, |seen| seen.logged("language vue file:///w/p/vue"));
    assert_eq!(left(&seen), None);
    assert!(seen.shown.is_empty(), "{:?}", seen.shown);
    seen.server.shut_down();
    for (test, info, lacks, says) in [
        ("vue-old", typescript("7.0.2"), None, "it needs 7.1"),
        (
            "vue-other",
            json!({"name": "another", "version": "9.0"}),
            None,
            "it needs 7.1",
        ),
        ("vue-unnamed", json!({}), None, "it needs 7.1"),
        ("vue-lacks", typescript("7.1.2"), Some("no node"), "no node"),
    ] {
        let mut seen = with_a_component(test, info, lacks);
        seen.until(LIMIT, |seen| !seen.shown.is_empty());
        assert_eq!(left(&seen), Some(Closed::Language), "{test}");
        assert!(
            !seen.logged("language vue file:///w/p/vue"),
            "{test}: {:?}",
            seen.log
        );
        // A save asks for nothing and says nothing again.
        seen.server.save(1);
        seen.server.shut_down();
        seen.until(LIMIT, |seen| seen.state() == Some(State::Ended));
        assert_eq!(seen.shown, [(Severity::Info, says.to_owned())], "{test}");
    }
}

#[test]
fn batches_before_the_server_is_ready_go_with_its_open() {
    use oso_core::rope::Rope;
    use oso_lsp::server::{Change, Document};
    let mut seen = started("early", &syncing("utf-8"), open());
    seen.server.open(Document {
        id: 1,
        uri: "file:///w/p/b.rs".into(),
        language_id: "rust".into(),
        mode: oso_core::buffer::Mode::Rust,
        text: Rope::from("a"),
        revision: 0,
    });
    seen.server.change(Change {
        id: 1,
        before: Rope::from("a"),
        after: Rope::from("ab"),
        splices: None,
        revision: 0,
    });
    seen.until(LIMIT, |seen| seen.logged(" v1 "));
    let hash = format!("len=2 hash={:016x}", fnv(b"ab"));
    assert!(seen.logged(&hash), "{:?}", seen.log);
    seen.server.shut_down();
}

/// Random edits at several places at once, and undos, made by the editor on a buffer a server
/// follows: each batch the buffer's log gives keeps the fake server's copy equal to the text.
fn a_followed_buffers_batches_keep_the_copy(encoding: &str, seed: u64) {
    use oso_core::buffer::{Buffer, Replacement};
    use oso_core::editor::Editor;
    use oso_lsp::server::{Change, Document};
    let mut seen = started(&format!("buffer-{encoding}"), &syncing(encoding), open());
    let mut editor = Editor::with_buffer(Buffer::from_text(
        "t.rs",
        "fn main() {\r\n    let é = \"日\u{1F600}\";\n}\n",
    ));
    let id = editor.window().buffer();
    editor.buffer_mut(id).unwrap().set_followed(true);
    let text = |editor: &Editor| editor.buffer(id).unwrap().text().clone();
    seen.server.open(Document {
        id: 9,
        uri: "file:///w/p/t.rs".into(),
        language_id: "rust".into(),
        mode: oso_core::buffer::Mode::Rust,
        text: text(&editor),
        revision: 0,
    });
    seen.until(LIMIT, |seen| seen.logged(" v1 "));
    let mut sent = text(&editor);
    let mut revision = editor.buffer(id).unwrap().revision();
    let mut version = 1;
    let mut rng = Lcg(seed);
    let mut last_hash = 0;
    for _ in 0..120 {
        if rng.below(5) == 0 {
            let _ = editor.undo();
        } else {
            let now = sent.to_string();
            let (splices, _) = random_batch(&mut rng, &now);
            let inserts: Vec<String> = splices
                .iter()
                .map(|splice| {
                    ["x", "é", "\u{1F600}", "\n", "\r\n", ""][splice.new_len % 6].to_owned()
                })
                .collect();
            let edits: Vec<Replacement<'_>> = splices
                .iter()
                .zip(&inserts)
                .map(|(splice, insert)| Replacement {
                    range: splice.start..splice.start + splice.old_len,
                    text: insert,
                })
                .collect();
            editor.apply_edits(id, &edits).unwrap();
        }
        let buffer = editor.buffer(id).unwrap();
        if buffer.revision() == revision {
            continue;
        }
        let after = buffer.text().clone();
        seen.server.change(Change {
            id: 9,
            before: sent,
            after: after.clone(),
            splices: buffer.edits_since(revision),
            revision: buffer.revision(),
        });
        revision = buffer.revision();
        last_hash = fnv(after.to_string().as_bytes());
        sent = after;
        version += 1;
    }
    let line = format!(" v{version} len=");
    seen.until(LIMIT, |seen| seen.logged(&line));
    let logged = seen.log.iter().find(|row| row.contains(&line)).unwrap();
    assert!(
        logged.ends_with(&format!("hash={last_hash:016x}")),
        "seed {seed}: {logged}"
    );
    assert!(!seen.logged("closed"), "no lone carriage return was made");
    seen.server.shut_down();
}

#[test]
fn a_followed_buffers_batches_keep_the_copy_in_utf_8() {
    a_followed_buffers_batches_keep_the_copy("utf-8", 3);
}

#[test]
fn a_followed_buffers_batches_keep_the_copy_in_utf_16() {
    a_followed_buffers_batches_keep_the_copy("utf-16", 4);
}

/// Documents past the writer queue's bound in all open one at a time, as room comes, and the
/// server is not stopped as one that did not read.
#[test]
fn many_large_documents_open_as_room_comes() {
    use oso_core::rope::Rope;
    use oso_lsp::server::Document;
    // It reads nothing for a while after the first open, so that what is sent waits in the
    // writer's queue.
    let mut script = syncing("utf-8");
    script["rules"]
        .as_array_mut()
        .unwrap()
        .push(json!({"method": "textDocument/didOpen", "nth": 1, "do": [{"sleep_ms": 1500}]}));
    let mut seen = started("large", &script, open());
    let text = Rope::from("x".repeat(7 << 20).as_str());
    for id in 0..12u64 {
        seen.server.open(Document {
            id,
            uri: format!("file:///w/p/large{id}.rs"),
            language_id: "rust".into(),
            mode: oso_core::buffer::Mode::Rust,
            text: text.clone(),
            revision: 0,
        });
    }
    seen.until(Duration::from_secs(60), |seen| {
        (0..12).all(|id| seen.logged(&format!("/large{id}.rs v1 ")))
    });
    assert!(!seen.logged("crashed: "), "{:?}", seen.log);
    seen.server.shut_down();
}

/// ADR 0348, step 5: documents closed and opened again under another language while the writer's
/// queue has no room for a whole text. One the server has closes before it opens again, with the
/// text it has by then; one whose first open still waited opens once, in its new language.
#[test]
fn a_document_opened_again_with_a_full_queue_closes_first_and_opens_in_its_new_language() {
    use oso_core::rope::Rope;
    use oso_lsp::server::{AskKind, Change, Document};
    let mut script = syncing("utf-8");
    script["rules"]
        .as_array_mut()
        .unwrap()
        .push(json!({"method": "textDocument/didOpen", "nth": 1, "do": [{"wait_for": "go"}]}));
    let mut seen = started("again", &script, open());
    let text = Rope::from("x".repeat(7 << 20).as_str());
    let document = |id: u64, language: &str| Document {
        id,
        uri: format!("file:///w/p/a{id}.sql"),
        language_id: language.into(),
        mode: oso_core::buffer::Mode::Rust,
        text: text.clone(),
        revision: 0,
    };
    for id in 0..12 {
        seen.server.open(document(id, "postgres"));
    }
    // The server reads its first and then nothing until the file `go`, so those after fill the queue.
    seen.until(LIMIT, |seen| seen.logged("/a0.sql v1 "));
    for id in [0, 11] {
        seen.server.close(id);
        seen.server.open(document(id, "mysql"));
    }
    let longer = Rope::from("x".repeat((7 << 20) + 1).as_str());
    seen.server.change(Change {
        id: 0,
        before: text.clone(),
        after: longer,
        splices: None,
        revision: 1,
    });
    // The session takes what it is told in order, and refuses this ask itself: once it has, the
    // closes, the opens and the change came while the queue was full.
    ask(&seen, AskKind::Implementation, 0);
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert!(!seen.logged("/a10.sql v1 "), "the server reads nothing yet");
    fs::write(seen.dir.join("go"), "").unwrap();
    let opened =
        |id: u64, language: &str| format!("stderr: language {language} file:///w/p/a{id}.sql");
    seen.until(Duration::from_secs(60), |seen| {
        (1..11).all(|id| seen.logged(&opened(id, "postgres")))
            && [0, 11].iter().all(|&id| seen.logged(&opened(id, "mysql")))
    });
    let places = |part: &str| -> Vec<usize> {
        (seen.log.iter().enumerate())
            .filter(|(_, line)| line.contains(part))
            .map(|(place, _)| place)
            .collect()
    };
    let closed = places("stderr: closed file:///w/p/a0.sql");
    let (before, after) = (places(&opened(0, "postgres")), places(&opened(0, "mysql")));
    assert_eq!([before.len(), closed.len(), after.len()], [1, 1, 1]);
    assert!(
        before[0] < closed[0] && closed[0] < after[0],
        "{:?}",
        seen.log
    );
    // There was no room as it closed: an open asked before that went after.
    assert!(
        places(&opened(10, "postgres"))[0] > closed[0],
        "{:?}",
        seen.log
    );
    // The change came while the new open waited, and went with it.
    assert_eq!(
        places(&format!("/a0.sql v1 len={} ", (7 << 20) + 1)).len(),
        1
    );
    assert!(places(&opened(11, "postgres")).is_empty(), "{:?}", seen.log);
    assert!(places("stderr: closed file:///w/p/a11.sql").is_empty());
    assert!(!seen.logged("crashed: "), "{:?}", seen.log);
    seen.server.shut_down();
}

/// Random edits before a word, made by the editor, then a report for the version the document
/// opened as, which the server sends on the save after them: placed against that text on the
/// session thread, mapped forward through each batch, and taken by the buffer, it covers the
/// word where it is now (ADR 0138, step 6).
fn a_report_for_the_first_version_lands_on_the_word_after_random_batches(
    encoding: &str,
    seed: u64,
) {
    use oso_core::buffer::{Buffer, Replacement};
    use oso_core::editor::Editor;
    use oso_lsp::server::{Change, Diagnosed, Document};
    let first = "fn main() {\r\n    let é = \"日\u{1F600}\";\n}\n// marker\n";
    let name = format!("diagnosed-{encoding}-{seed}");
    // A file of the project `started` makes, as a report for one outside it is dropped.
    let uri = oso_lsp::uri::from_path(&scratch(&name).join("t.rs")).unwrap();
    let script = word_reported_on_save(encoding, &uri, first);
    let mut seen = started(&name, &script, open());
    let mut editor = Editor::with_buffer(Buffer::from_text("t.rs", first));
    let id = editor.window().buffer();
    editor.buffer_mut(id).unwrap().set_followed(true);
    let mut revision = editor.buffer(id).unwrap().revision();
    let mut sent = editor.buffer(id).unwrap().text().clone();
    seen.server.open(Document {
        id: 9,
        uri,
        language_id: "rust".into(),
        mode: oso_core::buffer::Mode::Rust,
        text: sent.clone(),
        revision,
    });
    seen.until(LIMIT, |seen| seen.logged(" v1 "));
    let mut rng = Lcg(seed);
    // Fewer batches than the 16 texts kept, so that version 1 is still there.
    for _ in 0..12 {
        if rng.below(5) == 0 {
            let _ = editor.undo();
        } else {
            let edits = edits_before_the_word(&mut rng, &sent.to_string());
            editor.apply_edits(id, &edits).unwrap();
        }
        let buffer = editor.buffer(id).unwrap();
        if buffer.revision() == revision {
            continue;
        }
        let after = buffer.text().clone();
        seen.server.change(Change {
            id: 9,
            before: sent,
            after: after.clone(),
            splices: buffer.edits_since(revision),
            revision: buffer.revision(),
        });
        revision = buffer.revision();
        sent = after;
    }
    seen.server.save(9);
    seen.until(LIMIT, |seen| !seen.diagnosed.is_empty());
    let Some(Diagnosed::Open {
        id: document,
        revision: reported,
        diagnostics,
    }) = seen.diagnosed.pop()
    else {
        panic!("an open document's set");
    };
    assert_eq!(document, 9);
    // A batch more before the buffer takes it, which the buffer maps it through.
    editor
        .apply_edits(
            id,
            &[Replacement {
                range: 0..0,
                text: "// new\n",
            }],
        )
        .unwrap();
    let buffer = editor.buffer_mut(id).unwrap();
    assert!(
        buffer.take_diagnostics(reported, diagnostics),
        "seed {seed}"
    );
    let text = buffer.text().to_string();
    let set = buffer.diagnostics().unwrap();
    assert_eq!(set.len(), 1);
    let range = set.get(0).unwrap().range();
    assert_eq!(&text[range], "marker", "seed {seed}");
    assert_eq!(set.get(0).unwrap().server(), "fake");
    seen.server.shut_down();
}

/// The fake server's script for the test above: on a save, a report for version 1 of `first`
/// over the word `marker`, in `encoding`.
fn word_reported_on_save(encoding: &str, uri: &str, first: &str) -> Value {
    use oso_lsp::position::{self, Encoding};
    let rope = oso_core::rope::Rope::from(first);
    let units = if encoding == "utf-8" {
        Encoding::Utf8
    } else {
        Encoding::Utf16
    };
    let at = first.find("marker").unwrap();
    let place = |offset| {
        let p = position::from_offset(&rope, offset, units);
        json!({"line": p.line, "character": p.character})
    };
    let mut script = syncing(encoding);
    script["rules"].as_array_mut().unwrap().push(json!({
        "method": "textDocument/didSave",
        "do": [{"notify": {"method": "textDocument/publishDiagnostics", "params": {
            "uri": uri,
            "version": 1,
            "diagnostics": [{
                "range": {"start": place(at), "end": place(at + "marker".len())},
                "severity": 1,
                "message": "a word",
            }],
        }}}],
    }));
    script
}

/// A random batch of edits of `text` before its `// marker` line.
fn edits_before_the_word(rng: &mut Lcg, text: &str) -> Vec<oso_core::buffer::Replacement<'static>> {
    let before_word = text.find("// marker").unwrap();
    let (splices, _) = random_batch(rng, &text[..before_word]);
    let inserts = ["x", "é", "\u{1F600}", "\n", "\r\n", ""];
    splices
        .iter()
        .filter(|splice| splice.start + splice.old_len < before_word)
        .map(|splice| oso_core::buffer::Replacement {
            range: splice.start..splice.start + splice.old_len,
            text: inserts[splice.new_len % 6],
        })
        .collect()
}

#[test]
fn a_report_for_the_first_version_lands_on_the_word_in_utf_8() {
    for seed in [5, 6, 7] {
        a_report_for_the_first_version_lands_on_the_word_after_random_batches("utf-8", seed);
    }
}

#[test]
fn a_report_for_the_first_version_lands_on_the_word_in_utf_16() {
    for seed in [8, 9, 10] {
        a_report_for_the_first_version_lands_on_the_word_after_random_batches("utf-16", seed);
    }
}

/// A report for a file outside the project, in a sibling whose name the root's is the start of,
/// through `..`, or whose name may hold secrets, is dropped and counted in `*LSP*`; one for a
/// file not open is kept, goes to the UI as a file's, as its set once it opens, when the UI
/// forgets the file's, and as a file's again once it closes, and the run's end forgets it.
#[test]
fn reports_outside_the_project_or_for_secrets_are_dropped_and_a_kept_one_follows_an_open() {
    use oso_lsp::server::{Diagnosed, Document};
    let report = |uri: &str| {
        json!({"notify": {"method": "textDocument/publishDiagnostics", "params": {
            "uri": uri,
            "diagnostics": [{
                "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}},
                "message": "m",
            }],
        }}})
    };
    // The directory `started` makes for this test, so that the URIs can name files in it.
    let dir = scratch("diagnosed-dropped");
    let inside = |name: &str| oso_lsp::uri::from_path(&dir.join(name)).unwrap();
    let mut sibling = dir.clone().into_os_string();
    sibling.push("x");
    let sibling = oso_lsp::uri::from_path(&PathBuf::from(sibling).join("a.rs")).unwrap();
    let through = format!("{}/../a.rs", inside("src"));
    let mut script = syncing("utf-8");
    script["rules"].as_array_mut().unwrap().insert(
        0,
        json!({"method": "initialized", "do": [
            report("file:///elsewhere/a.rs"),
            report(&sibling),
            report(&through),
            report(&inside(".env")),
            report(&inside("prod.tfvars")),
            report(&inside("later.rs")),
        ]}),
    );
    let mut seen = started("diagnosed-dropped", &script, open());
    seen.until(LIMIT, |seen| {
        seen.logged("dropped 5 diagnostics reports") && !seen.diagnosed.is_empty()
    });
    let later = oso_lsp::uri::to_path(&inside("later.rs")).unwrap();
    let file = |seen: &mut Seen| match seen.diagnosed.pop() {
        Some(Diagnosed::File { path, report, .. }) => (path, report.diagnostics.len()),
        other => panic!("a file's report, not {other:?}"),
    };
    assert_eq!(file(&mut seen), (later.clone(), 1));
    assert!(seen.diagnosed.is_empty(), "only the one kept");
    seen.server.open(Document {
        id: 4,
        uri: inside("later.rs"),
        language_id: "rust".into(),
        mode: oso_core::buffer::Mode::Rust,
        text: oso_core::rope::Rope::from("abc"),
        revision: 3,
    });
    // Its set, and the file's report forgotten: the document holds it now.
    seen.until(LIMIT, |seen| seen.diagnosed.len() >= 2);
    let opened = std::mem::take(&mut seen.diagnosed);
    assert!(
        opened.iter().any(|diagnosed| matches!(diagnosed,
            Diagnosed::Open { id: 4, revision: 3, diagnostics } if diagnostics.len() == 1)),
        "{opened:?}"
    );
    assert!(
        opened.iter().any(|diagnosed| matches!(diagnosed,
            Diagnosed::File { path, report, .. } if *path == later && report.diagnostics.is_empty())),
        "{opened:?}"
    );
    seen.server.close(4);
    seen.until(LIMIT, |seen| !seen.diagnosed.is_empty());
    assert_eq!(file(&mut seen), (later, 1), "a file's again once closed");
    assert!(
        !(seen.log.iter()).any(|line| line.contains(".env") || line.contains("tfvars")),
        "never named"
    );
    seen.server.shut_down();
    seen.until(LIMIT, |seen| {
        matches!(seen.diagnosed.last(), Some(Diagnosed::Forgotten))
    });
}

/// A script that syncs in UTF-16, logs the positions asked about, and does `definition` for
/// `textDocument/definition`.
fn asking(definition: Value) -> Value {
    let mut script = syncing("utf-16");
    script["log_positions"] = json!(true);
    script["rules"]
        .as_array_mut()
        .unwrap()
        .extend(definition.as_array().cloned().unwrap_or_default());
    script
}

/// Opens the document `id` at `uri` holding `text`, of revision 7, and waits for it to go.
fn opened(seen: &mut Seen, id: u64, uri: &str, text: &str) {
    seen.server.open(oso_lsp::server::Document {
        id,
        uri: uri.into(),
        language_id: "rust".into(),
        mode: oso_core::buffer::Mode::Rust,
        text: oso_core::rope::Rope::from(text),
        revision: 7,
    });
    seen.until(LIMIT, |seen| seen.logged(" v1 "));
}

fn ask(seen: &Seen, kind: oso_lsp::server::AskKind, offset: usize) {
    seen.server.ask(oso_lsp::server::Ask {
        serial: offset as u64,
        document: 1,
        kind,
        revision: 7,
        offset,
        context: match kind {
            oso_lsp::server::AskKind::Completion => {
                oso_lsp::server::AskContext::Completion(oso_lsp::protocol::Invoked::Invoked)
            }
            _ => oso_lsp::server::AskContext::None,
        },
    });
}

#[test]
fn a_definition_is_asked_at_its_position_and_placed_in_the_open_text() {
    use oso_lsp::position::{Encoding, Position};
    use oso_lsp::server::{AskKind, Target};
    let dir = scratch("definition");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let there = oso_lsp::uri::from_path(&dir.join("b.rs")).unwrap();
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    let script = asking(
        json!([{"method": "textDocument/definition", "do": [{"reply": [
            {"uri": here, "range": range(0, 3, 4)},
            {"targetUri": there, "targetRange": range(4, 0, 9), "targetSelectionRange": range(5, 2, 6)},
            {"uri": "https://example.com/x.rs", "range": range(0, 0, 1)},
        ]}]}]),
    );
    let mut seen = started("definition", &script, open());
    // `é` is one UTF-16 unit and two bytes: the position counts it once.
    opened(&mut seen, 1, &here, "fn a() {}\nlet é = a();\n");
    let offset = "fn a() {}\nlet é = ".len();
    ask(&seen, AskKind::Definition, offset);
    seen.until(LIMIT, |seen| {
        !seen.answers.is_empty() && seen.logged("stderr: asked textDocument/definition")
    });
    assert!(
        seen.logged("asked textDocument/definition 1:8"),
        "{:?}",
        seen.log
    );
    let answer = seen.answers.pop().unwrap();
    assert_eq!(
        (answer.document, answer.kind, answer.revision),
        (1, AskKind::Definition, 7)
    );
    let oso_lsp::server::Answered::Places(places) = answer.outcome.unwrap() else {
        panic!("places")
    };
    assert_eq!(places.len(), 2, "the URI that is not a file's is left out");
    // As a URI reads back: on Windows, with no `\\?\` prefix, which `canonicalize` gives.
    let read_back =
        |name: &str| oso_lsp::uri::to_path(&oso_lsp::uri::from_path(&dir.join(name)).unwrap());
    assert_eq!(Some(places[0].path.clone()), read_back("a.rs"));
    assert_eq!(
        places[0].target,
        Target::Open {
            document: 1,
            revision: 7,
            range: 3..4,
            start: Position::new(0, 3),
            encoding: Encoding::Utf16,
        }
    );
    assert_eq!(Some(places[1].path.clone()), read_back("b.rs"));
    assert_eq!(
        places[1].target,
        Target::Lines {
            start: Position::new(5, 2),
            end: Position::new(5, 6),
            encoding: Encoding::Utf16
        }
    );
    assert!(seen.logged("answered with 2 places"), "{:?}", seen.log);
    assert!(seen.logged("1 more left out"));
    assert!(
        !seen.log.iter().any(|line| line.contains("b.rs")),
        "no path is logged"
    );
    seen.server.shut_down();
}

/// The URI of a class, with a path in it, and its text.
const CLASS: (&str, &str) = (
    "jdt://contents/m.jar/p/A.java?=/secret%5C/path",
    "// é\nclass  A {}\n",
);

/// Its place, or another URI's.
fn class_place(uri: &str) -> Value {
    json!({"uri": uri, "range": {
        "start": {"line": 1, "character": 8}, "end": {"line": 1, "character": 9},
    }})
}

/// A server that shows classes and does `rules`, with the document 1 open.
fn showing_classes(name: &str, rules: Value) -> Seen {
    let here = oso_lsp::uri::from_path(&scratch(name).join("a.rs")).unwrap();
    let here_rule = json!({"method": "textDocument/references", "do": [
        {"reply": [class_place(CLASS.0), class_place(&here)]},
    ]});
    let mut rules = rules.as_array().cloned().unwrap();
    rules.push(here_rule);
    let mut script = asking(Value::Array(rules));
    script["log_answers"] = json!(true);
    let mut seen = started_as(name, &script, open(), |start| {
        start.shows_classes = Some(ClassText::Contents);
    });
    opened(&mut seen, 1, &here, "fn a() {}\n");
    seen
}

/// Asks as buffer 77, of which the server has no document, about the class `class`.
fn ask_inside(seen: &Seen, kind: oso_lsp::server::AskKind, class: u64) {
    let ask = oso_lsp::server::Ask {
        serial: 9,
        document: 77,
        kind,
        revision: 1,
        offset: "// é\ncl".len(),
        context: oso_lsp::server::AskContext::None,
    };
    let text = oso_core::rope::Rope::from(CLASS.1);
    seen.server.ask_class(ask, class, text);
}

fn next_answer(seen: &mut Seen) -> oso_lsp::server::Answer {
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    seen.answers.pop().unwrap()
}

/// Why the next answer is none.
fn next_failure(seen: &mut Seen) -> String {
    match next_answer(seen).outcome {
        Err(oso_lsp::server::AskFailure::Other(why)) => why,
        other => panic!("{other:?}"),
    }
}

/// The class's URI is all that was asked for, and no line of oso's own has it.
fn only_the_class_was_asked_for(seen: &mut Seen) {
    // The server's standard error comes in its own time, after the answers too.
    seen.until(LIMIT, |seen| seen.logged("classFileContents: "));
    let asked: Vec<_> = (seen.log.iter())
        .filter(|line| line.contains("classFileContents: "))
        .collect();
    let class = format!(r#"{{"uri":"{}"}}"#, CLASS.0);
    assert!(asked.iter().all(|line| line.ends_with(&class)), "{asked:?}");
    let own = |line: &&String| !line.starts_with("stderr: ") && line.contains("secret");
    assert_eq!(seen.log.iter().find(own), None, "no URI is logged");
}

/// ADR 0356, step 7: a definition in no file but in a library's class is answered with that
/// class's text, and the class is asked about by its number.
#[test]
fn a_definition_in_a_class_is_answered_with_its_text_and_the_class_is_asked_about() {
    use oso_lsp::server::{Answered, AskKind};
    let (class, text) = CLASS;
    let rules = json!([
        {"method": "textDocument/definition", "do": [
            {"reply": [class_place("jdt://other/x"), class_place(class)]},
        ]},
        {"method": "java/classFileContents", "do": [{"reply": text.replace('\n', "\r\n")}]},
    ]);
    let mut seen = showing_classes("classes", rules);
    ask(&seen, AskKind::Definition, 3);
    let first = next_answer(&mut seen);
    assert_eq!(
        (first.document, first.kind, first.serial),
        (1, AskKind::Definition, 3)
    );
    let Ok(Answered::Class(first)) = first.outcome else {
        panic!("a class")
    };
    assert_eq!(first.name, "A.java (m.jar)");
    assert_eq!(first.text, text, "its line ends as a file's");
    assert_eq!(&first.text[first.offset..], " {}\n");

    ask_inside(&seen, AskKind::Definition, first.number);
    seen.until(LIMIT, |seen| {
        seen.logged("asked textDocument/definition 1:2")
    });
    let again = next_answer(&mut seen);
    assert_eq!((again.document, again.serial), (77, 9));
    assert_eq!(
        again.outcome,
        Ok(Answered::Class(first.clone())),
        "the same number"
    );
    ask_inside(&seen, AskKind::Definition, first.number + 1);
    assert_eq!(
        next_failure(&mut seen),
        "it no longer knows this class: go to it again"
    );
    ask_inside(&seen, AskKind::Format, first.number);
    assert_eq!(next_failure(&mut seen), "a library's class is only read");
    only_the_class_was_asked_for(&mut seen);
    seen.server.shut_down();
}

/// A place in a file is gone to before a class, references leave classes out, no other URI is
/// asked for, and a class with no text, or too much, is refused.
#[test]
fn only_a_class_that_can_be_shown_answers_a_definition() {
    use oso_lsp::server::{Answered, AskKind};
    let class = CLASS.0;
    let here = oso_lsp::uri::from_path(&scratch("no-classes").join("a.rs")).unwrap();
    let rules = json!([
        {"method": "textDocument/definition", "nth": 1, "do": [
            {"reply": [class_place(class), class_place(&here)]},
        ]},
        {"method": "textDocument/definition", "nth": 2, "do": [
            {"reply": class_place("http://a.example/x")},
        ]},
        {"method": "textDocument/definition", "do": [{"reply": class_place(class)}]},
        {"method": "java/classFileContents", "nth": 1, "do": [{"reply": ""}]},
        {"method": "java/classFileContents", "do": [
            {"reply": "x".repeat(oso_lsp::limits::CLASS_BYTES_MAX + 1)},
        ]},
    ]);
    let mut seen = showing_classes("no-classes", rules);
    for (kind, count) in [
        (AskKind::Definition, 1),
        (AskKind::References, 1),
        (AskKind::Definition, 0),
    ] {
        ask(&seen, kind, 3);
        let Ok(Answered::Places(places)) = next_answer(&mut seen).outcome else {
            panic!("places")
        };
        assert_eq!(places.len(), count, "{kind:?}");
    }
    for why in [
        "it has no text of that class",
        "that class's text is 1025 KB, and oso shows at most 1024 KB",
    ] {
        ask(&seen, AskKind::Definition, 3);
        assert_eq!(next_failure(&mut seen), why);
    }
    only_the_class_was_asked_for(&mut seen);
    seen.server.shut_down();
}

/// A class in a jar and one of a Java's own, as kotlin-lsp names them (ADR 0359, step 6).
const IN_JAR: &str = "jar:///secret/m.jar!/p/A.class";
const IN_JAVA: &str = "jrt:///secret/jdk!/java.base/p/B.class";

/// A server that gives the text of classes by its command `decompile`, if it declares it, and
/// answers `rules`, with the document 1 open.
fn decompiling(name: &str, declares: bool, rules: Value) -> Seen {
    let here = oso_lsp::uri::from_path(&scratch(name).join("a.rs")).unwrap();
    let mut script = asking(rules);
    if declares {
        script["rules"][0]["do"][0]["reply"]["capabilities"]["executeCommandProvider"] =
            json!({"commands": ["decompile"]});
    }
    script["log_answers"] = json!(true);
    script["log_documents"] = json!(true);
    let mut seen = started_as(name, &script, open(), |start| {
        start.shows_classes = Some(ClassText::Decompile);
    });
    opened(&mut seen, 1, &here, "fn a() {}\n");
    seen
}

fn class_of(answer: oso_lsp::server::Answer) -> oso_lsp::server::Class {
    match answer.outcome {
        Ok(oso_lsp::server::Answered::Class(class)) => class,
        other => panic!("{other:?}"),
    }
}

/// ADR 0359, step 6: kotlin-lsp's classes, in Kotlin and in Java, by its command; one is open to
/// the server only while an ask about it waits, as it answers about no other.
#[test]
fn a_class_is_asked_for_by_command_and_open_while_an_ask_about_it_waits() {
    use oso_lsp::server::{Answered, AskKind};
    let rules = json!([
        {"method": "textDocument/definition", "nth": 1, "do": [
            {"reply": [class_place(CLASS.0), class_place(IN_JAR)]},
        ]},
        {"method": "textDocument/definition", "do": [{"reply": [class_place(IN_JAVA)]}]},
        {"method": "workspace/executeCommand", "nth": 1, "do": [
            {"reply": {"code": CLASS.1, "language": "kotlin"}},
        ]},
        {"method": "workspace/executeCommand", "do": [
            {"reply": {"code": CLASS.1, "language": "java"}},
        ]},
        {"method": "textDocument/hover", "do": [{"reply": {"contents": "A."}}]},
        {"method": "textDocument/references", "do": []},
    ]);
    let mut seen = decompiling("decompiled", true, rules);
    ask(&seen, AskKind::Definition, 3);
    let first = class_of(next_answer(&mut seen));
    assert_eq!(
        (first.name.as_str(), first.language.as_str()),
        ("A.class (m.jar)", "kotlin")
    );
    assert_eq!(&first.text[first.offset..], " {}\n");
    let asked = format!(r#"executeCommand: {{"arguments":["{IN_JAR}"],"command":"decompile"}}"#);
    seen.until(LIMIT, |seen| seen.logged(&asked));
    let count = |seen: &Seen, what: &str, uri: &str| {
        let has = |line: &&String| line.contains(what) && line.contains(uri);
        seen.log.iter().filter(has).count()
    };
    assert_eq!(
        count(&seen, "language kotlin ", IN_JAR),
        0,
        "a jump alone opens none"
    );

    ask_inside(&seen, AskKind::Hover, first.number);
    let hover = next_answer(&mut seen);
    assert!(matches!(hover.outcome, Ok(Answered::Hover(_))), "{hover:?}");
    seen.until(LIMIT, |seen| count(seen, "closed ", IN_JAR) == 1);
    assert_eq!(count(&seen, "language kotlin ", IN_JAR), 1);

    // An ask that waits keeps it open, for the others too; a class it leads to is not opened.
    ask_inside(&seen, AskKind::References, first.number);
    ask_inside(&seen, AskKind::Definition, first.number);
    let second = class_of(next_answer(&mut seen));
    assert_eq!(
        (second.name.as_str(), second.language.as_str()),
        ("B.class (java.base)", "java")
    );
    assert_ne!(second.number, first.number);
    seen.until(LIMIT, |seen| {
        count(seen, "executeCommand: ", IN_JAVA) == 1
            && count(seen, "language kotlin ", IN_JAR) == 2
    });
    assert_eq!(count(&seen, "closed ", IN_JAR), 1);
    assert_eq!(count(&seen, "language ", IN_JAVA), 0);
    let own = |line: &&String| !line.starts_with("stderr: ") && line.contains("secret");
    assert_eq!(seen.log.iter().find(own), None, "no URI is logged");
    seen.server.shut_down();
}

#[test]
fn a_class_with_no_text_or_no_command_for_it_answers_why() {
    use oso_lsp::server::AskKind;
    let definition =
        json!({"method": "textDocument/definition", "do": [{"reply": class_place(IN_JAR)}]});
    let rules =
        json!([definition, {"method": "workspace/executeCommand", "do": [{"reply": null}]}]);
    let mut seen = decompiling("no-text", true, rules);
    ask(&seen, AskKind::Definition, 3);
    assert_eq!(next_failure(&mut seen), "it has no text of that class");
    seen.server.shut_down();

    let mut seen = decompiling("no-command", false, json!([definition]));
    ask(&seen, AskKind::Definition, 3);
    assert_eq!(
        next_failure(&mut seen),
        "this version gives no text of a class"
    );
    assert!(!seen.logged("executeCommand: "));
    seen.server.shut_down();
}

/// `asking`'s script, whose server finds implementations if `offers`, with `implementation` for
/// `textDocument/implementation` (ADR 0316).
fn implementing(offers: bool, implementation: Value) -> Value {
    let mut script = asking(implementation);
    if offers {
        let initialize = &mut script["rules"][0];
        assert_eq!(initialize["method"], "initialize");
        initialize["do"][0]["reply"]["capabilities"]["implementationProvider"] = json!(true);
    }
    script
}

#[test]
fn implementations_are_asked_of_a_server_that_finds_them_and_placed_as_definitions_are() {
    use oso_lsp::position::{Encoding, Position};
    use oso_lsp::server::{AskFailure, AskKind, Target};
    let dir = scratch("implementation");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    let rules = json!([{"method": "textDocument/implementation", "do": [{"reply": [
        {"uri": here, "range": range(2, 11, 12)},
        {"targetUri": here, "targetRange": range(3, 0, 15), "targetSelectionRange": range(3, 11, 12)},
    ]}]}]);
    let text = "trait T {}\nstruct S;\nimpl T for S {}\nimpl T for U {}\n";
    let mut seen = started("implementation", &implementing(true, rules.clone()), open());
    opened(&mut seen, 1, &here, text);
    ask(&seen, AskKind::Implementation, "trait ".len());
    seen.until(LIMIT, |seen| {
        !seen.answers.is_empty() && seen.logged("stderr: asked textDocument/implementation")
    });
    assert!(
        seen.logged("asked textDocument/implementation 0:6"),
        "{:?}",
        seen.log
    );
    let answer = seen.answers.pop().unwrap();
    assert_eq!((answer.kind, answer.revision), (AskKind::Implementation, 7));
    let oso_lsp::server::Answered::Places(places) = answer.outcome.unwrap() else {
        panic!("places")
    };
    let line = |n: usize| {
        text.split_inclusive('\n')
            .take(n)
            .map(str::len)
            .sum::<usize>()
    };
    let at = |row: u32, start: usize| Target::Open {
        document: 1,
        revision: 7,
        range: start..start + 1,
        start: Position::new(row, 11),
        encoding: Encoding::Utf16,
    };
    assert_eq!(
        places.iter().map(|place| &place.target).collect::<Vec<_>>(),
        [&at(2, line(2) + 11), &at(3, line(3) + 11)],
        "in the server's order, a link by its target's selection"
    );
    seen.server.shut_down();

    // A server that does not say it finds them is not asked: the ask fails at once.
    let mut seen = started("no-implementation", &implementing(false, rules), open());
    opened(&mut seen, 1, &here, text);
    ask(&seen, AskKind::Implementation, "trait ".len());
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let answer = seen.answers.pop().unwrap();
    assert_eq!(answer.kind, AskKind::Implementation);
    assert_eq!(
        answer.outcome,
        Err(AskFailure::Other("it does not find implementations".into()))
    );
    // A definition asked after it reaches the server, and no implementation went before it.
    ask(&seen, AskKind::Definition, "trait ".len());
    seen.until(LIMIT, |seen| {
        !seen.answers.is_empty() && seen.logged("stderr: asked textDocument/definition")
    });
    assert!(
        !seen.logged("asked textDocument/implementation"),
        "{:?}",
        seen.log
    );
    seen.server.shut_down();
}

#[test]
fn completions_are_asked_at_their_position_and_their_ranges_placed_in_the_open_text() {
    use oso_lsp::server::{Answered, AskKind};
    let dir = scratch("completion");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    let script = asking(
        json!([{"method": "textDocument/completion", "do": [{"reply": {
            "isIncomplete": false,
            "items": [
                {"label": "émoji", "sortText": "2", "kind": 3, "textEdit": {"range": range(1, 4, 6), "newText": "émoji()"}},
                {"label": "élan", "sortText": "1", "insertText": "élan(${1:x})", "insertTextFormat": 2},
            ],
        }}]}]),
    );
    let mut seen = started("completion", &script, open());
    // `é` is one UTF-16 unit and two bytes.
    opened(&mut seen, 1, &here, "fn a() {}\nlet ém\n");
    let offset = "fn a() {}\nlet ém".len();
    ask(&seen, AskKind::Completion, offset);
    seen.until(LIMIT, |seen| {
        !seen.answers.is_empty() && seen.logged("stderr: asked textDocument/completion")
    });
    assert!(
        seen.logged("asked textDocument/completion 1:6"),
        "{:?}",
        seen.log
    );
    let answer = seen.answers.pop().unwrap();
    let Answered::Completion(completions) = answer.outcome.unwrap() else {
        panic!("completions")
    };
    assert_eq!(completions.revision, 7);
    assert!(!completions.incomplete);
    let first = &completions.items[0];
    assert_eq!(
        (first.label.as_str(), first.text.as_str()),
        ("élan", "élan(x)")
    );
    assert_eq!(first.range, None);
    let second = &completions.items[1];
    let start = "fn a() {}\nlet ".len();
    assert_eq!(
        second.range,
        Some(start..offset),
        "in bytes of the open text"
    );
    assert_eq!(second.kind, Some(3));
    assert!(seen.logged("answered with 2 completions"), "{:?}", seen.log);
    assert!(
        !seen.log.iter().any(|line| line.contains("émoji")),
        "no item is logged"
    );
    seen.server.shut_down();
}

#[test]
fn an_item_is_resolved_as_the_server_gave_it_and_its_edits_placed_in_the_open_text() {
    use oso_lsp::server::{Answered, AskContext, AskKind};
    let dir = scratch("resolve");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let at = |line: u32, character: u32| json!({"line": line, "character": character});
    let script = json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": {"openClose": true, "change": 2, "save": true},
                "completionProvider": {"triggerCharacters": ["."], "resolveProvider": true},
            }}}]},
            {"method": "textDocument/completion", "do": [{"reply": [
                {"label": "fmt", "data": {"id": 41}},
            ]}]},
            {"method": "completionItem/resolve", "do": [{"reply": {
                "label": "fmt",
                "additionalTextEdits": [{"range": {"start": at(0, 0), "end": at(0, 0)}, "newText": "use std::fmt;\n"}],
            }}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "log_documents": true,
        "log_answers": false,
        "encoding": "utf-16",
    });
    let mut seen = started("resolve", &script, open());
    opened(&mut seen, 1, &here, "fn a() {}\nlet x = f\n");
    seen.until(LIMIT, |seen| seen.completing.is_some());
    let completing = seen.completing.clone().unwrap();
    assert_eq!(completing.triggers, ['.']);
    assert!(completing.resolves);
    let offset = "fn a() {}\nlet x = f".len();
    ask(&seen, AskKind::Completion, offset);
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let answer = seen.answers.pop().unwrap();
    assert!(matches!(answer.outcome, Ok(Answered::Completion(_))));
    // Its resolve names the answer by its ask's serial, and the item by its place.
    seen.server.ask(oso_lsp::server::Ask {
        serial: 99,
        document: 1,
        kind: AskKind::Resolve,
        revision: 7,
        offset,
        context: AskContext::Item {
            answer: answer.serial,
            index: 0,
        },
    });
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let Ok(Answered::Resolved(resolved)) = seen.answers.pop().unwrap().outcome else {
        panic!("resolved")
    };
    assert_eq!(
        (resolved.answer, resolved.index, resolved.revision),
        (answer.serial, 0, 7)
    );
    assert_eq!(resolved.extra, [(0..0, "use std::fmt;\n".to_owned())]);
    // An item of an answer that is not the last is no one's to resolve.
    seen.server.ask(oso_lsp::server::Ask {
        serial: 100,
        document: 1,
        kind: AskKind::Resolve,
        revision: 7,
        offset,
        context: AskContext::Item {
            answer: answer.serial + 1,
            index: 0,
        },
    });
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert!(seen.answers.pop().unwrap().outcome.is_err());
    seen.server.shut_down();
}

/// More is typed before the answer than texts are kept of a document (ADR 0379).
#[test]
fn a_late_resolve_is_placed_in_the_text_it_was_asked_in() {
    use oso_core::rope::Rope;
    use oso_lsp::server::{Answered, AskContext, AskKind, Change};
    let at = |line: u32, character: u32| json!({"line": line, "character": character});
    let script = json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": {"openClose": true, "change": 2, "save": true},
                "completionProvider": {"resolveProvider": true},
            }}}]},
            {"method": "textDocument/completion", "do": [{"reply": [{"label": "fmt"}]}]},
            {"method": "completionItem/resolve", "do": [{"wait_for": "typed"}, {"reply": {
                "label": "fmt",
                "additionalTextEdits": [{"range": {"start": at(1, 0), "end": at(1, 0)}, "newText": "use a;\n"}],
            }}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "log_documents": true,
        "log_answers": false,
        "encoding": "utf-16",
    });
    let mut seen = started("resolve-late", &script, open());
    opened(&mut seen, 1, "file:///w/p/a.rs", "é\nf");
    ask(&seen, AskKind::Completion, 4);
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let answer = seen.answers.pop().unwrap().serial;
    seen.server.ask(oso_lsp::server::Ask {
        serial: 99,
        document: 1,
        kind: AskKind::Resolve,
        revision: 7,
        offset: 4,
        context: AskContext::Item { answer, index: 0 },
    });
    let text = |typed: usize| Rope::from(format!("é{}\nf", "x".repeat(typed)).as_str());
    let typed = oso_lsp::limits::KEPT_VERSIONS_MAX + 4;
    for one in 0..typed {
        seen.server.change(Change {
            id: 1,
            before: text(one),
            after: text(one + 1),
            splices: Some(vec![oso_core::syntax::Splice {
                start: 2,
                old_len: 0,
                new_len: 1,
            }]),
            revision: 8 + one as u64,
        });
    }
    // The session takes what it is told in order: once it refused this, it has the changes.
    ask(&seen, AskKind::Implementation, 0);
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert!(seen.answers.pop().unwrap().outcome.is_err());
    fs::write(seen.dir.join("typed"), "").unwrap();
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let Ok(Answered::Resolved(resolved)) = seen.answers.pop().unwrap().outcome else {
        panic!("resolved")
    };
    assert_eq!(resolved.revision, 7);
    assert_eq!(resolved.extra, [(3..3, "use a;\n".to_owned())]);
    seen.server.shut_down();
}

#[test]
fn a_newer_ask_cancels_the_older_and_only_it_is_answered() {
    use oso_lsp::server::AskKind;
    let script = asking(json!([
        {"method": "textDocument/definition", "nth": 1, "do": [{"hang": true}]},
        {"method": "textDocument/definition", "nth": 2, "do": [{"reply": null}]},
    ]));
    let mut seen = started("cancel", &script, open());
    opened(&mut seen, 1, "file:///w/p/a.rs", "abc\n");
    ask(&seen, AskKind::Definition, 0);
    ask(&seen, AskKind::Definition, 1);
    seen.until(LIMIT, |seen| {
        !seen.answers.is_empty() && seen.logged("stderr: cancel")
    });
    std::thread::sleep(Duration::from_millis(200));
    if let Some(report) = seen.server.take_report() {
        seen.take(report);
    }
    assert_eq!(seen.answers.len(), 1, "{:?}", seen.answers);
    assert_eq!(
        seen.answers[0].outcome,
        Ok(oso_lsp::server::Answered::Places(Vec::new()))
    );
    assert_eq!(seen.answers[0].serial, 1, "the newer ask's");
    seen.until(LIMIT, |seen| {
        seen.logged("asked textDocument/definition 0:1")
    });
    seen.server.shut_down();
}

#[test]
fn an_ask_fails_on_an_old_text_an_error_a_crash_and_a_long_wait() {
    use oso_lsp::server::{AskFailure, AskKind};
    let script = asking(json!([
        {"method": "textDocument/references", "nth": 1, "do": [
            {"error": {"code": -32603, "message": "no index yet"}}
        ]},
        {"method": "textDocument/references", "nth": 2, "do": [{"hang": true}]},
        {"method": "textDocument/definition", "do": [{"exit": 3}]},
    ]));
    let mut seen = started_with("fails", &script, open(), SHORT);
    opened(&mut seen, 1, "file:///w/p/a.rs", "abc\n");
    seen.server.ask(oso_lsp::server::Ask {
        serial: 9,
        document: 1,
        kind: AskKind::Definition,
        revision: 6,
        offset: 0,
        context: oso_lsp::server::AskContext::None,
    });
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert_eq!(
        seen.answers.pop().unwrap().outcome,
        Err(AskFailure::Other(
            "the server does not have this text yet".into()
        ))
    );
    ask(&seen, AskKind::References, 0);
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert_eq!(
        seen.answers.pop().unwrap().outcome,
        Err(AskFailure::Other("no index yet".into()))
    );
    assert!(seen.logged("failed with error -32603"));
    assert!(
        !seen.logged("no index yet"),
        "the server's text is not logged"
    );
    // The wait ends: the request is cancelled.
    let asked = Instant::now();
    ask(&seen, AskKind::References, 0);
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert!(asked.elapsed() >= SHORT.definition);
    assert!(
        seen.logged("not answered within 1 s, cancelled"),
        "{:?}",
        seen.log
    );
    assert_eq!(
        seen.answers.pop().unwrap().outcome,
        Err(AskFailure::Overdue)
    );
    seen.until(LIMIT, |seen| seen.logged("stderr: cancel"));
    // A crash fails what waits.
    ask(&seen, AskKind::Definition, 0);
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert_eq!(
        seen.answers.pop().unwrap().outcome,
        Err(AskFailure::Other("it stopped before it answered".into()))
    );
    seen.server.shut_down();
}

#[test]
fn an_ask_with_no_server_running_is_answered_at_once() {
    use oso_lsp::server::{AskFailure, AskKind};
    let mut seen = started(
        "no-run",
        &script(json!([]), json!([])),
        Box::new(|| Err("not installed".into())),
    );
    seen.until(LIMIT, |seen| seen.state() == Some(State::NotStarted));
    ask(&seen, AskKind::Definition, 0);
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert_eq!(
        seen.answers[0].outcome,
        Err(AskFailure::Other("it does not run".into()))
    );
}

/// A description is asked at its position and comes back as the text it held, never logged;
/// one that waits past its wait, 3 s but here shorter, is cancelled and says so.
#[test]
fn a_description_is_asked_at_its_position_and_its_text_is_never_logged() {
    use oso_lsp::server::{Answered, AskFailure, AskKind};
    let script = asking(json!([
        {"method": "textDocument/hover", "nth": 1, "do": [{"reply": {"contents": {
            "kind": "markdown", "value": "```rust\nfn secret_name()\n```",
        }}}]},
        {"method": "textDocument/hover", "nth": 2, "do": [{"reply": null}]},
        {"method": "textDocument/hover", "nth": 3, "do": [{"hang": true}]},
    ]));
    // A short completion wait, and the definition wait kept: the wait that ends is the first.
    let waits = Waits {
        definition: oso_lsp::limits::DEFINITION_WAIT,
        ..SHORT
    };
    let mut seen = started_with("hover", &script, open(), waits);
    opened(
        &mut seen,
        1,
        "file:///w/p/a.rs",
        "fn a() {}\nlet é = a();\n",
    );
    let offset = "fn a() {}\nlet é = ".len();
    ask(&seen, AskKind::Hover, offset);
    // The server's line of where it was asked may come after the answer.
    seen.until(LIMIT, |seen| {
        !seen.answers.is_empty() && seen.logged("stderr: asked textDocument/hover")
    });
    assert!(
        seen.logged("asked textDocument/hover 1:8"),
        "{:?}",
        seen.log
    );
    let answer = seen.answers.pop().unwrap();
    assert_eq!(answer.kind, AskKind::Hover);
    let Ok(Answered::Hover(Some(hover))) = answer.outcome else {
        panic!("a description");
    };
    assert_eq!(hover.text, "```rust\nfn secret_name()\n```");
    assert!(hover.markdown);
    assert!(seen.logged("bytes of description"));
    assert!(
        !seen.log.iter().any(|line| line.contains("secret_name")),
        "the text is not logged"
    );
    ask(&seen, AskKind::Hover, 0);
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert_eq!(
        seen.answers.pop().unwrap().outcome,
        Ok(Answered::Hover(None))
    );
    let asked = Instant::now();
    ask(&seen, AskKind::Hover, 0);
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert!(asked.elapsed() >= waits.completion);
    assert!(asked.elapsed() < waits.definition);
    assert_eq!(
        seen.answers.pop().unwrap().outcome,
        Err(AskFailure::Overdue)
    );
    seen.server.shut_down();
}

/// The fake server's script for code actions over the document at `here`: a report with a
/// diagnostic of a numeric code and `data`, an answer of each kind of action, and a resolve.
fn code_action_script(here: &str) -> Value {
    // A file no document open with the server holds, as a URI of this system names one: on
    // Windows a `file:` URI has a drive.
    let elsewhere =
        oso_lsp::uri::from_path(&std::env::temp_dir().join("oso-elsewhere").join("b.rs"))
            .expect("an absolute path");
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": {"openClose": true, "change": 2, "save": true},
                "codeActionProvider": {"resolveProvider": true},
            }}}]},
            {"method": "textDocument/didOpen", "nth": 1, "do": [
                {"notify": {"method": "textDocument/publishDiagnostics", "params": {
                    "uri": here,
                    "version": 1,
                    "diagnostics": [
                        {"range": range(1, 4, 5), "severity": 1, "code": 2304, "message": "Cannot find", "data": {"fix": 7}},
                        {"range": range(0, 0, 2), "severity": 2, "message": "elsewhere"},
                    ],
                }}}
            ]},
            {"method": "textDocument/codeAction", "do": [{"reply": [
                {"title": "Import `x`", "kind": "quickfix", "isPreferred": true, "edit": {"documentChanges": [
                    {"textDocument": {"uri": here, "version": 1}, "edits": [{"range": range(0, 0, 0), "newText": "use x;\n"}]},
                ]}},
                {"title": "Rename to y", "kind": "refactor", "data": {"id": 1}},
                {"title": "Run it", "command": "fake.run"},
                {"title": "Elsewhere", "edit": {"changes": {elsewhere: [{"range": range(0, 0, 0), "newText": "x"}]}}},
                {"title": "Old", "edit": {"documentChanges": [
                    {"textDocument": {"uri": here, "version": 0}, "edits": [{"range": range(0, 0, 0), "newText": "x"}]},
                ]}},
            ]}]},
            {"method": "codeAction/resolve", "do": [{"reply": {
                "title": "Rename to y",
                "edit": {"changes": {here: [{"range": range(1, 4, 5), "newText": "y"}]}},
            }}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "log_documents": true,
        "log_positions": true,
        "encoding": "utf-16",
    })
}

#[test]
fn code_actions_are_asked_over_a_range_with_its_diagnostics_and_their_edits_placed() {
    use oso_lsp::server::{Answered, AskContext, AskKind};
    let dir = scratch("code-actions");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let script = code_action_script(&here);
    let mut seen = started("code-actions", &script, open());
    opened(&mut seen, 1, &here, "fn a() {}\nlet x = 1;\n");
    seen.until(LIMIT, |seen| !seen.diagnosed.is_empty());
    let offset = "fn a() {}\nlet ".len();
    seen.server.ask(oso_lsp::server::Ask {
        serial: 5,
        document: 1,
        kind: AskKind::CodeAction,
        revision: 7,
        offset,
        context: AskContext::Range {
            start: offset,
            end: offset + 1,
        },
    });
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    // The range, and only the diagnostic there, as the server gave it. Its standard error comes
    // in its own time, after the answer on some systems: waited for.
    seen.until(LIMIT, |seen| {
        seen.logged(r#"asked textDocument/codeAction 1:4-1:5 1 diagnostics=[{"code":2304,"data":{"fix":7},"message":"Cannot find","range":{"end":{"character":5,"line":1},"start":{"character":4,"line":1}},"severity":1}]"#)
    });
    let Ok(Answered::CodeActions(actions)) = seen.answers.pop().unwrap().outcome else {
        panic!("code actions")
    };
    let [import, rename, run, elsewhere, old] = &actions.actions[..] else {
        panic!("{actions:?}")
    };
    assert!(import.preferred);
    let edit = import.edit.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(edit.open.len(), 1);
    assert_eq!((edit.open[0].document, edit.open[0].revision), (1, 7));
    assert_eq!(edit.open[0].edits, [(0..0, "use x;\n".to_owned())]);
    assert!(rename.edit.is_none() && rename.resolves);
    assert!(
        run.command.is_some() && !run.resolves,
        "a bare command is never resolved"
    );
    let elsewhere = elsewhere.edit.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(
        (elsewhere.open.len(), elsewhere.unsent.len()),
        (0, 1),
        "a file not open"
    );
    assert!(
        old.edit.as_ref().unwrap().is_err(),
        "made for an older text"
    );
    // The picked one resolves, by the answer's serial and its place.
    seen.server.ask(oso_lsp::server::Ask {
        serial: 6,
        document: 1,
        kind: AskKind::ResolveAction,
        revision: 7,
        offset,
        context: AskContext::Item {
            answer: 5,
            index: 1,
        },
    });
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let Ok(Answered::ActionResolved(resolved)) = seen.answers.pop().unwrap().outcome else {
        panic!("resolved")
    };
    assert_eq!((resolved.answer, resolved.index), (5, 1));
    let edit = resolved.edit.unwrap().unwrap();
    assert_eq!(edit.open[0].edits, [(offset..offset + 1, "y".to_owned())]);
    seen.server.shut_down();
}

#[test]
fn an_edit_of_a_buffer_changed_while_the_server_answered_is_refused_and_64_diagnostics_go() {
    use oso_lsp::limits::ACTION_DIAGNOSTICS_MAX;
    use oso_lsp::server::{Answered, AskContext, AskKind, Change};
    let dir = scratch("code-actions-late");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    let many: Vec<Value> = (0..ACTION_DIAGNOSTICS_MAX + 6)
        .map(|n| json!({"range": range(0, 0, 3), "message": format!("d{n}")}))
        .collect();
    let script = json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": {"openClose": true, "change": 2, "save": true},
                "codeActionProvider": true,
            }}}]},
            {"method": "textDocument/didOpen", "nth": 1, "do": [
                {"notify": {"method": "textDocument/publishDiagnostics", "params": {
                    "uri": &here, "version": 1, "diagnostics": many,
                }}}
            ]},
            {"method": "textDocument/codeAction", "do": [
                // Long enough for the change below to go first on a slow runner.
                {"sleep_ms": 2000},
                {"reply": [{"title": "Late", "edit": {"changes": {here.clone(): [{"range": range(0, 0, 0), "newText": "x"}]}}}]},
            ]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "log_documents": true,
        "log_positions": true,
        "encoding": "utf-16",
    });
    let mut seen = started("code-actions-late", &script, open());
    opened(&mut seen, 1, &here, "let x = 1;\n");
    seen.until(LIMIT, |seen| !seen.diagnosed.is_empty());
    seen.server.ask(oso_lsp::server::Ask {
        serial: 5,
        document: 1,
        kind: AskKind::CodeAction,
        revision: 7,
        offset: 1,
        context: AskContext::Range { start: 1, end: 1 },
    });
    // The fake server's own line, which comes in its own time: oso's log says
    // `asked textDocument/codeAction (request …)` as it asks, which is not it.
    let at_most =
        format!("asked textDocument/codeAction 0:1-0:1 {ACTION_DIAGNOSTICS_MAX} diagnostics=");
    seen.until(LIMIT, |seen| seen.logged(&at_most));
    // The buffer changes while the server answers.
    seen.server.change(Change {
        id: 1,
        before: oso_core::rope::Rope::from("let x = 1;\n"),
        after: oso_core::rope::Rope::from("let y = 1;\n"),
        splices: None,
        revision: 8,
    });
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let Ok(Answered::CodeActions(actions)) = seen.answers.pop().unwrap().outcome else {
        panic!("code actions")
    };
    assert_eq!(
        actions.actions[0].edit,
        Some(Err(
            "a buffer it edits changed while the server answered".to_owned()
        ))
    );
    seen.server.shut_down();
}

#[test]
fn a_declared_command_runs_and_its_edit_waits_for_the_answer_an_undeclared_one_is_refused() {
    use oso_lsp::server::{Answered, AskContext, AskKind};
    let dir = scratch("code-action-command");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    let script = json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": {"openClose": true, "change": 2, "save": true},
                "codeActionProvider": true,
                "executeCommandProvider": {"commands": ["fake.fix"]},
            }}}]},
            {"method": "textDocument/codeAction", "do": [{"reply": [
                {"title": "Fix it", "command": {"title": "Fix it", "command": "fake.fix", "arguments": [3]}},
                {"title": "Run tests", "command": "fake.run"},
            ]}]},
            {"method": "workspace/executeCommand", "do": [
                {"request": {"method": "workspace/applyEdit", "params": {"label": "Fixed", "edit": {
                    "changes": {&here: [{"range": range(0, 4, 5), "newText": "y"}]},
                }}}},
                // A second while the first waits is refused.
                {"request": {"method": "workspace/applyEdit", "params": {"edit": {"changes": {}}}}},
                {"sleep_ms": 400},
                {"reply": null},
            ]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "log_documents": true,
        "log_answers": true,
        "encoding": "utf-16",
    });
    let mut seen = started("code-action-command", &script, open());
    opened(&mut seen, 1, &here, "let x = 1;\n");
    seen.server.ask(oso_lsp::server::Ask {
        serial: 5,
        document: 1,
        kind: AskKind::CodeAction,
        revision: 7,
        offset: 4,
        context: AskContext::Range { start: 4, end: 4 },
    });
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let Ok(Answered::CodeActions(actions)) = seen.answers.pop().unwrap().outcome else {
        panic!("code actions")
    };
    assert_eq!(actions.actions[0].command.as_deref(), Some("fake.fix"));
    let execute = |seen: &Seen, serial: u64, index: usize| {
        seen.server.ask(oso_lsp::server::Ask {
            serial,
            document: 1,
            kind: AskKind::ExecuteCommand,
            revision: 7,
            offset: 4,
            context: AskContext::Item { answer: 5, index },
        });
    };
    // One the server did not declare never reaches it.
    execute(&seen, 6, 1);
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let refused = seen.answers.pop().unwrap().outcome;
    assert!(
        matches!(&refused, Err(oso_lsp::server::AskFailure::Other(why)) if why.contains("did not declare")),
        "{refused:?}"
    );
    // A declared one runs, with its arguments; its edit waits for the UI's answer.
    execute(&seen, 7, 0);
    seen.until(LIMIT, |seen| !seen.apply_edits.is_empty());
    let asked = seen.apply_edits.pop().unwrap();
    assert_eq!(asked.label.as_deref(), Some("Fixed"));
    let edit = asked.edit.unwrap();
    assert_eq!(edit.open[0].edits, [(4..5, "y".to_owned())]);
    assert!(seen.apply_edits.is_empty(), "only the first waits");
    seen.until(LIMIT, |seen| seen.logged(r#""applied":false"#));
    // An answer of another token is let go; the edit's own is answered.
    seen.server.answer_apply_edit(asked.token + 100, Ok(()));
    seen.server.answer_apply_edit(asked.token, Ok(()));
    seen.until(LIMIT, |seen| seen.logged(r#""applied":true"#));
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert!(matches!(
        seen.answers.pop().unwrap().outcome,
        Ok(Answered::Executed)
    ));
    seen.server.shut_down();
}

/// ADR 0349: the command that runs a recipe never goes to a server that declared it, a person's
/// own entry too, whoever asks; the app is told which recipe it names.
#[test]
fn the_command_that_runs_a_recipe_is_never_sent() {
    use oso_lsp::server::{Answered, AskContext, AskFailure, AskKind};
    let uri = oso_lsp::uri::from_path(&scratch("recipe").join("justfile")).unwrap();
    // As a URI reads back: on Windows, with no `\\?\` prefix, which `canonicalize` gives.
    let file = oso_lsp::uri::to_path(&uri).unwrap();
    let run = json!({"title": "build", "command": "just-lsp.run_recipe", "arguments": ["build", uri, false]});
    let script = json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {
                "positionEncoding": "utf-16",
                "textDocumentSync": {"openClose": true, "change": 2, "save": true},
                "codeActionProvider": true,
                "executeCommandProvider": {"commands": ["just-lsp.run_recipe"]},
            }}}]},
            {"method": "textDocument/codeAction", "do": [{"reply": [
                {"title": "build", "kind": "source", "command": run},
                run,
            ]}]},
            // It would run it, if it came.
            {"method": "workspace/executeCommand", "do": [{"reply": null}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "log_documents": true,
        "encoding": "utf-16",
    });
    let mut seen = started("recipe", &script, open());
    opened(&mut seen, 1, &uri, "build:\n");
    let ask = |seen: &Seen, serial: u64, kind: AskKind, context: AskContext| {
        seen.server.ask(oso_lsp::server::Ask {
            serial,
            document: 1,
            kind,
            revision: 7,
            offset: 0,
            context,
        });
    };
    let at = AskContext::Range { start: 0, end: 0 };
    ask(&seen, 5, AskKind::CodeAction, at);
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let Ok(Answered::CodeActions(actions)) = seen.answers.pop().unwrap().outcome else {
        panic!("code actions")
    };
    let recipe = oso_lsp::protocol::Recipe {
        name: "build".to_owned(),
        file,
        needs_arguments: false,
    };
    // As a `CodeAction` and as a bare `Command`.
    for (index, action) in actions.actions.iter().enumerate() {
        assert_eq!(action.recipe, Some(Ok(recipe.clone())), "{index}");
        let context = AskContext::Item { answer: 5, index };
        ask(&seen, 6, AskKind::ExecuteCommand, context);
        seen.until(LIMIT, |seen| !seen.answers.is_empty());
        let refused = seen.answers.pop().unwrap().outcome;
        assert!(
            matches!(&refused, Err(AskFailure::Other(why)) if why.contains("never has a server run a recipe")),
            "{index}: {refused:?}"
        );
    }
    assert_eq!(actions.actions.len(), 2);
    assert!(!seen.logged("workspace/executeCommand"));
    seen.server.shut_down();
}

/// A script whose server renames, checking a place first if `prepares`, its rename's edit given
/// by `renamed`, in UTF-16.
fn rename_script(renamed: Value, prepare: Option<Value>) -> Value {
    let provider = match &prepare {
        Some(_) => json!({"prepareProvider": true}),
        None => json!(true),
    };
    let mut rules = vec![
        json!({"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-16",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "renameProvider": provider,
        }}}]}),
        json!({"method": "textDocument/rename", "do": [renamed]}),
        json!({"method": "shutdown", "do": [{"reply": null}]}),
    ];
    if let Some(prepare) = prepare {
        rules.insert(
            1,
            json!({"method": "textDocument/prepareRename", "do": [{"reply": prepare}]}),
        );
    }
    json!({"rules": rules, "log_documents": true, "log_positions": true, "encoding": "utf-16"})
}

fn rename_ask(kind: oso_lsp::server::AskKind, serial: u64, offset: usize) -> oso_lsp::server::Ask {
    oso_lsp::server::Ask {
        serial,
        document: 1,
        kind,
        revision: 7,
        offset,
        context: oso_lsp::server::AskContext::None,
    }
}

#[test]
fn a_rename_checks_its_place_asks_with_its_name_and_places_its_edit() {
    use oso_lsp::server::{Answered, AskKind, Prepared};
    let dir = scratch("rename");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let there = oso_lsp::uri::from_path(&dir.join("b.rs")).unwrap();
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    let renamed = json!({"reply": {"changes": {
        here.clone(): [{"range": range(1, 4, 5), "newText": "count"}, {"range": range(1, 8, 9), "newText": "count"}],
        there: [{"range": range(3, 0, 1), "newText": "count"}],
    }}});
    let prepare = json!({"range": range(1, 4, 5), "placeholder": "x\u{202e}"});
    let script = rename_script(renamed, Some(prepare));
    let mut seen = started("rename", &script, open());
    opened(&mut seen, 1, &here, "fn a() {}\nlet x = x;\n");
    let offset = "fn a() {}\nlet ".len();
    seen.server
        .ask(rename_ask(AskKind::PrepareRename, 1, offset));
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    seen.until(LIMIT, |seen| {
        seen.logged("asked textDocument/prepareRename 1:4")
    });
    let Ok(Answered::Prepared(prepared)) = seen.answers.pop().unwrap().outcome else {
        panic!("prepared")
    };
    assert_eq!(
        prepared,
        Prepared::At {
            start: offset,
            end: offset + 1,
            placeholder: Some("x\\u{202e}".into()),
        }
    );
    seen.server
        .rename(rename_ask(AskKind::Rename, 2, offset), "count".into());
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    seen.until(LIMIT, |seen| seen.logged("asked textDocument/rename 1:4"));
    let answer = seen.answers.pop().unwrap();
    assert_eq!((answer.serial, answer.kind), (2, AskKind::Rename));
    let Ok(Answered::Renamed(edit)) = answer.outcome else {
        panic!("renamed")
    };
    assert_eq!(edit.open.len(), 1);
    assert_eq!((edit.open[0].document, edit.open[0].revision), (1, 7));
    let at = "fn a() {}\nlet x = ".len();
    assert_eq!(
        edit.open[0].edits,
        [
            (offset..offset + 1, "count".to_owned()),
            (at..at + 1, "count".to_owned())
        ]
    );
    assert_eq!(edit.unsent.len(), 1, "a file not open");
    assert!(
        seen.logged("renamed with 3 edits in 2 files"),
        "{:?}",
        seen.log
    );
    assert!(
        !(seen.log.iter()).any(|line| !line.starts_with("started ") && line.contains("count")),
        "no new name or edit's text is logged, apart from a path that has it: {:?}",
        seen.log
    );
    seen.server.shut_down();
}

#[test]
fn a_server_that_checks_no_place_is_not_asked_and_a_rename_needs_a_name_that_fits() {
    use oso_lsp::server::{Answered, AskFailure, AskKind, Prepared};
    let dir = scratch("rename-unasked");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let script = rename_script(json!({"reply": null}), None);
    let mut seen = started("rename-unasked", &script, open());
    opened(&mut seen, 1, &here, "let x = 1;\n");
    seen.server.ask(rename_ask(AskKind::PrepareRename, 1, 4));
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let Ok(Answered::Prepared(prepared)) = seen.answers.pop().unwrap().outcome else {
        panic!("prepared")
    };
    assert_eq!(prepared, Prepared::Unasked);
    assert!(!seen.logged("textDocument/prepareRename"), "{:?}", seen.log);
    let failed = |seen: &mut Seen| match seen.answers.pop().unwrap().outcome {
        Err(AskFailure::Other(why)) => why,
        other => panic!("{other:?}"),
    };
    // Through `ask`, with no name; with a control; and one the server renames nothing with.
    seen.server.ask(rename_ask(AskKind::Rename, 2, 4));
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert!(failed(&mut seen).contains("new name"));
    seen.server
        .rename(rename_ask(AskKind::Rename, 3, 4), "a\nb".into());
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert!(failed(&mut seen).contains("new name"));
    seen.server
        .rename(rename_ask(AskKind::Rename, 4, 4), "y".into());
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert!(failed(&mut seen).contains("renamed nothing"));
    seen.server.shut_down();
}

#[test]
fn a_rename_that_renames_a_file_is_refused_and_one_cancelled_is_not_answered() {
    use oso_lsp::server::{AskFailure, AskKind};
    let dir = scratch("rename-refused");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let renames_file = json!({"reply": {"documentChanges": [
        {"kind": "rename", "oldUri": here.clone(), "newUri": format!("{here}.old")},
    ]}});
    let script = rename_script(renames_file, None);
    let mut seen = started("rename-refused", &script, open());
    opened(&mut seen, 1, &here, "let x = 1;\n");
    seen.server
        .rename(rename_ask(AskKind::Rename, 1, 4), "y".into());
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    assert!(matches!(
        seen.answers.pop().unwrap().outcome,
        Err(AskFailure::Other(_))
    ));
    seen.server.shut_down();

    // One that waits: cancelled, the server told, and no answer comes.
    let script = rename_script(json!({"hang": true}), None);
    let mut seen = started("rename-cancelled", &script, open());
    opened(&mut seen, 1, &here, "let x = 1;\n");
    seen.server
        .rename(rename_ask(AskKind::Rename, 1, 4), "y".into());
    seen.until(LIMIT, |seen| seen.logged("asked textDocument/rename"));
    seen.server.cancel(1, AskKind::Rename);
    // The server's standard error says it heard, in its own time.
    seen.until(LIMIT, |seen| seen.logged("stderr: cancel "));
    assert!(seen.logged("cancelled request"), "{:?}", seen.log);
    assert!(seen.answers.is_empty(), "{:?}", seen.answers);
    seen.server.shut_down();
}

/// A script whose server formats or not, its answer to `textDocument/formatting` given by
/// `formatted`, in UTF-16.
fn format_script(offers: bool, formatted: Vec<Value>) -> Value {
    let mut capabilities = json!({
        "positionEncoding": "utf-16",
        "textDocumentSync": {"openClose": true, "change": 2, "save": true},
    });
    if offers {
        capabilities["documentFormattingProvider"] = json!(true);
    }
    json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": capabilities}}]},
            {"method": "textDocument/formatting", "do": formatted},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "log_documents": true,
        "log_positions": true,
        "encoding": "utf-16",
    })
}

fn format_ask(serial: u64, context: oso_lsp::server::AskContext) -> oso_lsp::server::Ask {
    oso_lsp::server::Ask {
        serial,
        document: 1,
        kind: oso_lsp::server::AskKind::Format,
        revision: 7,
        offset: 0,
        context,
    }
}

fn format_failure(seen: &mut Seen) -> String {
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let answer = seen.answers.pop().unwrap();
    assert_eq!(answer.kind, oso_lsp::server::AskKind::Format);
    match answer.outcome {
        Err(oso_lsp::server::AskFailure::Other(why)) => why,
        other => panic!("{other:?}"),
    }
}

#[test]
fn formatting_sends_the_buffers_indentation_and_places_its_edits() {
    use oso_lsp::server::{Answered, AskContext};
    let dir = scratch("format");
    let here = oso_lsp::uri::from_path(&dir.join("a.sh")).unwrap();
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    // In UTF-16: `é` is one unit and two bytes.
    let edits = json!([
        {"range": range(1, 0, 4), "newText": "  "},
        {"range": range(0, 3, 3), "newText": " # kept"},
    ]);
    let script = format_script(true, vec![json!({"reply": edits})]);
    let mut seen = started("format", &script, open());
    opened(&mut seen, 1, &here, "é=1\n    b=2\n");
    seen.server.ask(format_ask(
        3,
        AskContext::Format {
            tab_size: 2,
            spaces: true,
        },
    ));
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    seen.until(LIMIT, |seen| {
        seen.logged("asked textDocument/formatting tabSize=2 insertSpaces=true")
    });
    let answer = seen.answers.pop().unwrap();
    assert_eq!((answer.serial, answer.revision), (3, 7));
    let Ok(Answered::Formatted(edit)) = answer.outcome else {
        panic!("formatted: {:?}", answer.outcome)
    };
    assert_eq!((edit.document, edit.revision), (1, 7));
    let line = "é=1\n".len();
    assert_eq!(
        edit.edits,
        [
            (line..line + 4, "  ".to_owned()),
            (4..4, " # kept".to_owned()),
        ],
        "in the server's order, in bytes"
    );
    assert!(seen.logged("formatted with 2 edits"), "{:?}", seen.log);
    assert!(
        !(seen.log.iter()).any(|line| line.contains("# kept")),
        "no edit's text is logged: {:?}",
        seen.log
    );
    // Tabs, from another ask.
    seen.server.ask(format_ask(
        4,
        AskContext::Format {
            tab_size: 8,
            spaces: false,
        },
    ));
    seen.until(LIMIT, |seen| {
        seen.logged("asked textDocument/formatting tabSize=8 insertSpaces=false")
    });
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    seen.server.shut_down();
}

#[test]
fn a_server_that_does_not_format_is_not_asked_and_a_format_takes_its_options() {
    use oso_lsp::server::AskContext;
    let dir = scratch("format-unoffered");
    let here = oso_lsp::uri::from_path(&dir.join("a.c")).unwrap();
    let script = format_script(false, vec![json!({"reply": []})]);
    let mut seen = started("format-unoffered", &script, open());
    opened(&mut seen, 1, &here, "int x;\n");
    let options = AskContext::Format {
        tab_size: 4,
        spaces: true,
    };
    seen.server.ask(format_ask(1, options));
    assert_eq!(format_failure(&mut seen), "it does not format");
    assert!(!seen.logged("textDocument/formatting"), "{:?}", seen.log);
    seen.server.shut_down();

    let script = format_script(true, vec![json!({"reply": []})]);
    let mut seen = started("format-no-options", &script, open());
    opened(&mut seen, 1, &here, "int x;\n");
    seen.server.ask(format_ask(1, AskContext::None));
    assert!(format_failure(&mut seen).contains("context"));
    assert!(!seen.logged("textDocument/formatting"), "{:?}", seen.log);
    seen.server.shut_down();
}

/// Where the format tests below ask: a file of their own directory, and the options.
fn format_place(name: &str) -> (String, oso_lsp::server::AskContext) {
    let dir = scratch(name);
    let here = oso_lsp::uri::from_path(&dir.join("a.rb")).unwrap();
    let options = oso_lsp::server::AskContext::Format {
        tab_size: 2,
        spaces: true,
    };
    (here, options)
}

/// An empty range at the start, for a format's edits.
fn format_range() -> Value {
    json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}})
}

#[test]
fn a_format_that_inserts_a_control_character_is_refused() {
    let (here, options) = format_place("format-control");
    let control = json!({"reply": [{"range": format_range(), "newText": "\u{1b}[2J"}]});
    let script = format_script(true, vec![control]);
    let mut seen = started("format-control", &script, open());
    opened(&mut seen, 1, &here, "x = 1\n");
    seen.server.ask(format_ask(1, options));
    assert!(format_failure(&mut seen).contains("control"));
    seen.server.shut_down();
}

#[test]
fn a_format_of_one_edit_past_the_most_is_refused() {
    let (here, options) = format_place("format-many");
    let many = json!({"reply": vec![json!({"range": format_range(), "newText": ""}); 65_537]});
    let script = format_script(true, vec![many]);
    let mut seen = started("format-many", &script, open());
    opened(&mut seen, 1, &here, "x = 1\n");
    seen.server.ask(format_ask(1, options));
    assert!(format_failure(&mut seen).contains("too many"));
    seen.server.shut_down();
}

#[test]
fn a_format_after_the_buffer_changed_while_the_server_answered_is_refused() {
    use oso_lsp::server::Change;
    let (here, options) = format_place("format-late");
    let late = vec![
        json!({"sleep_ms": 1500}),
        json!({"reply": [{"range": format_range(), "newText": "# a\n"}]}),
    ];
    let script = format_script(true, late);
    let mut seen = started("format-late", &script, open());
    opened(&mut seen, 1, &here, "x = 1\n");
    seen.server.ask(format_ask(1, options));
    seen.until(LIMIT, |seen| seen.logged("asked textDocument/formatting"));
    seen.server.change(Change {
        id: 1,
        before: oso_core::rope::Rope::from("x = 1\n"),
        after: oso_core::rope::Rope::from("x = 2\n"),
        splices: None,
        revision: 8,
    });
    assert!(format_failure(&mut seen).contains("changed while formatting"));
    seen.server.shut_down();
}

/// One that waits: cancelled, the server told, and no answer comes.
#[test]
fn a_format_cancelled_is_not_answered() {
    use oso_lsp::server::AskKind;
    let (here, options) = format_place("format-cancelled");
    let script = format_script(true, vec![json!({"hang": true})]);
    let mut seen = started("format-cancelled", &script, open());
    opened(&mut seen, 1, &here, "x = 1\n");
    seen.server.ask(format_ask(1, options));
    seen.until(LIMIT, |seen| seen.logged("asked textDocument/formatting"));
    seen.server.cancel(1, AskKind::Format);
    seen.until(LIMIT, |seen| seen.logged("stderr: cancel "));
    assert!(seen.logged("cancelled request"), "{:?}", seen.log);
    assert!(seen.answers.is_empty(), "{:?}", seen.answers);
    seen.server.shut_down();
}

/// A script whose server gives inlay hints or not (ADR 0369), its answer to
/// `textDocument/inlayHint` given by `hinted`, in UTF-16.
fn hint_script(offers: bool, hinted: Value) -> Value {
    let mut capabilities = json!({
        "positionEncoding": "utf-16",
        "textDocumentSync": {"openClose": true, "change": 2, "save": true},
    });
    if offers {
        capabilities["inlayHintProvider"] = json!({});
    }
    json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": capabilities}}]},
            {"method": "textDocument/inlayHint", "do": hinted},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "log_documents": true,
        "log_answers": true,
        "encoding": "utf-16",
    })
}

/// Asks about the bytes `range` of document 1's revision 7, and gives the ask's serial back.
fn ask_hints(seen: &mut Seen, serial: u64, range: std::ops::Range<usize>) {
    seen.server.ask(oso_lsp::server::Ask {
        serial,
        document: 1,
        kind: oso_lsp::server::AskKind::Hints,
        revision: 7,
        offset: 0,
        context: oso_lsp::server::AskContext::Range {
            start: range.start,
            end: range.end,
        },
    });
}

/// The next answer, its hints as offsets and texts.
fn hints_answered(
    seen: &mut Seen,
) -> (
    u64,
    Result<Vec<(usize, String)>, oso_lsp::server::AskFailure>,
) {
    seen.until(LIMIT, |seen| !seen.answers.is_empty());
    let answer = seen.answers.remove(0);
    assert_eq!(answer.kind, oso_lsp::server::AskKind::Hints);
    let hints = answer.outcome.map(|answered| match answered {
        oso_lsp::server::Answered::Hints(hints) => (hints.into_iter())
            .map(|hint| (hint.offset, hint.text))
            .collect(),
        other => panic!("{other:?}"),
    });
    (answer.serial, hints)
}

fn type_hint(line: u32, character: u32, label: &str) -> Value {
    json!({"position": {"line": line, "character": character}, "label": label, "kind": 1})
}

#[test]
fn hints_are_placed_in_the_text_in_order_and_only_in_the_lines_asked_about() {
    let dir = scratch("hints");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    // In UTF-16: `é` is one unit and two bytes. Not in order, two at one place, one past its
    // line's end, one past the text, and one in a line not asked about.
    let hints = json!([
        type_hint(1, 99, "end"),
        type_hint(1, 1, "first"),
        type_hint(0, 1, "above"),
        type_hint(1, 1, "second"),
        type_hint(1, 0, "start"),
        type_hint(99, 0, "past"),
    ]);
    let mut seen = started(
        "hints",
        &hint_script(true, json!([{"reply": hints}])),
        open(),
    );
    opened(&mut seen, 1, &here, "ab\né = 1\nc\n");
    ask_hints(&mut seen, 4, 3..10);
    let (serial, hints) = hints_answered(&mut seen);
    let want = [(3, "start"), (5, "first"), (5, "second"), (9, "end")];
    assert_eq!(serial, 4);
    assert_eq!(
        hints.unwrap(),
        want.map(|(offset, text)| (offset, text.to_owned()))
    );
    assert!(seen.logged("answered with 4 inlay hints"), "{:?}", seen.log);
    assert!(!seen.logged("second"), "no label is logged: {:?}", seen.log);
    seen.server.shut_down();
}

#[test]
fn a_server_that_gives_no_hints_is_not_asked_nor_about_a_language_of_some_versions() {
    use oso_lsp::server::{AskFailure, Needs};
    let refused = |name: &str, script: &Value, change: &dyn Fn(&mut Start)| {
        let dir = scratch(name);
        let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
        let mut seen = started_by(name, script, open(), (Waits::default(), change));
        opened(&mut seen, 1, &here, "a\n");
        ask_hints(&mut seen, 1, 0..2);
        let Err(AskFailure::Other(why)) = hints_answered(&mut seen).1 else {
            panic!("refused")
        };
        assert!(
            !seen.logged("asked textDocument/inlayHint"),
            "{:?}",
            seen.log
        );
        seen.server.shut_down();
        why
    };
    let script = hint_script(false, json!([{"reply": []}]));
    assert_eq!(
        refused("hints-unoffered", &script, &|_| {}),
        "it gives no inlay hints"
    );
    let mut script = hint_script(true, json!([{"reply": []}]));
    script["rules"][0]["do"][0]["reply"]["serverInfo"] = json!({"name": "s", "version": "7.1.2"});
    let needs = |start: &mut Start| {
        start.needs = Some(Needs {
            language: "rust",
            server: "s",
            from: (7, 1),
            says: "it needs 7.1",
            formats: true,
        });
    };
    assert_eq!(
        refused("hints-needs", &script, &needs),
        "it gives no inlay hints for this language"
    );
}

/// A newer ask cancels the older one, which gets no answer.
#[test]
fn a_newer_ask_for_hints_cancels_the_older_one() {
    let dir = scratch("hints-newer");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let mut script = hint_script(true, json!([{"reply": [type_hint(0, 1, "a")]}]));
    let first = json!({"method": "textDocument/inlayHint", "nth": 1, "do": [{"hang": true}]});
    script["rules"].as_array_mut().unwrap().insert(1, first);
    let mut seen = started("hints-newer", &script, open());
    opened(&mut seen, 1, &here, "ab\n");
    ask_hints(&mut seen, 1, 0..3);
    seen.until(LIMIT, |seen| seen.logged("asked textDocument/inlayHint"));
    ask_hints(&mut seen, 2, 0..3);
    assert_eq!(
        hints_answered(&mut seen),
        (2, Ok(vec![(1, "a".to_owned())]))
    );
    assert!(seen.logged("cancelled request"), "{:?}", seen.log);
    assert!(seen.answers.is_empty(), "{:?}", seen.answers);
    seen.server.shut_down();
}

/// An answer to an ask about a text that an edit changed since is not placed in the text now, and
/// one that never comes is not waited for.
#[test]
fn late_hints_are_not_placed() {
    use oso_lsp::server::{AskFailure, Change};
    let dir = scratch("hints-late");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let late = json!([{"sleep_ms": 1500}, {"reply": [type_hint(0, 1, "a")]}]);
    let mut seen = started("hints-late", &hint_script(true, late), open());
    opened(&mut seen, 1, &here, "ab\n");
    ask_hints(&mut seen, 1, 0..3);
    seen.until(LIMIT, |seen| seen.logged("asked textDocument/inlayHint"));
    seen.server.change(Change {
        id: 1,
        before: oso_core::rope::Rope::from("ab\n"),
        after: oso_core::rope::Rope::from("xab\n"),
        splices: None,
        revision: 8,
    });
    let Err(AskFailure::Other(why)) = hints_answered(&mut seen).1 else {
        panic!("refused")
    };
    assert!(why.contains("changed"), "{why}");
    seen.server.shut_down();

    let script = hint_script(true, json!([{"hang": true}]));
    let mut seen = started_with("hints-never", &script, open(), SHORT);
    opened(&mut seen, 1, &here, "ab\n");
    ask_hints(&mut seen, 1, 0..3);
    assert_eq!(hints_answered(&mut seen).1, Err(AskFailure::Overdue));
    seen.server.shut_down();
}

/// `workspace/inlayHint/refresh` is answered, and the UI is told that its hints are old.
#[test]
fn a_refresh_of_hints_is_answered_and_told() {
    let dir = scratch("hints-refresh");
    let here = oso_lsp::uri::from_path(&dir.join("a.rs")).unwrap();
    let refresh = json!([{"request": {"method": "workspace/inlayHint/refresh", "params": null}}, {"reply": []}]);
    let mut seen = started("hints-refresh", &hint_script(true, refresh), open());
    opened(&mut seen, 1, &here, "ab\n");
    assert_eq!(seen.hints_changed, 0);
    ask_hints(&mut seen, 1, 0..3);
    assert_eq!(hints_answered(&mut seen).1, Ok(Vec::new()));
    seen.until(LIMIT, |seen| {
        seen.hints_changed == 1 && seen.logged("stderr: answer: ")
    });
    seen.server.shut_down();
}

/// A script for a server that answers pulls of diagnostics (ADR 0192, step 4), with
/// `provider` its `diagnosticProvider` and `rules` after `initialize`; it logs the pulls, the
/// cancels, its copy of each document and the answers oso gives its requests.
fn pulling(provider: Value, rules: Value) -> Value {
    let mut all = vec![
        json!({"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "diagnosticProvider": provider,
        }}}]}),
    ];
    all.extend(rules.as_array().cloned().unwrap_or_default());
    all.push(json!({"method": "shutdown", "do": [{"reply": null}]}));
    json!({
        "rules": all,
        "log_documents": true,
        "log_positions": true,
        "log_answers": true,
        "encoding": "utf-8",
    })
}

/// A diagnostic on line 0 from `start` to `end`, of `severity`.
fn on_line_0(start: u32, end: u32, severity: u32) -> Value {
    json!({
        "range": {"start": {"line": 0, "character": start}, "end": {"line": 0, "character": end}},
        "severity": severity,
        "message": "m",
    })
}

/// A set's diagnostics, as their ranges and severities.
type Placed = Vec<(std::ops::Range<usize>, oso_core::diagnostic::Severity)>;

/// The revision and diagnostics of the last set handed for open document `id`, if one was.
fn last_set(seen: &Seen, id: u64) -> Option<(u64, Placed)> {
    seen.diagnosed
        .iter()
        .rev()
        .find_map(|diagnosed| match diagnosed {
            oso_lsp::server::Diagnosed::Open {
                id: open,
                revision,
                diagnostics,
            } if *open == id => Some((
                *revision,
                diagnostics
                    .iter()
                    .map(|d| (d.range(), d.severity()))
                    .collect(),
            )),
            _ => None,
        })
}

fn pulls_logged(seen: &Seen) -> Vec<&str> {
    (seen.log.iter())
        .filter_map(|line| line.strip_prefix("stderr: asked textDocument/diagnostic "))
        .collect()
}

/// A server that only answers pulls is asked as a document opens, once its edits rest, giving
/// back the last result's id, and after a save: `unchanged` keeps the report, now of the text
/// asked about, and `full` replaces it.
#[test]
fn diagnostics_are_pulled_after_an_open_a_rest_and_a_save_with_the_last_result_s_id() {
    use oso_core::diagnostic::Severity;
    let dir = scratch("pull");
    let uri = oso_lsp::uri::from_path(&dir.join("a.rb")).unwrap();
    let script = pulling(
        json!({"interFileDependencies": false, "workspaceDiagnostics": false}),
        json!([
            {"method": "textDocument/diagnostic", "nth": 1, "do": [{"reply":
                {"kind": "full", "resultId": "r1", "items": [on_line_0(0, 1, 1)]}}]},
            {"method": "textDocument/diagnostic", "nth": 2, "do": [{"reply":
                {"kind": "unchanged", "resultId": "r2"}}]},
            {"method": "textDocument/diagnostic", "nth": 3, "do": [{"reply":
                {"kind": "full", "items": []}}]},
        ]),
    );
    let mut seen = started("pull", &script, open());
    opened(&mut seen, 1, &uri, "abc\n");
    // The pulls are logged from the server's standard error, which may come after the report.
    seen.until(LIMIT, |seen| {
        last_set(seen, 1).is_some() && !pulls_logged(seen).is_empty()
    });
    assert_eq!(last_set(&seen, 1), Some((7, vec![(0..1, Severity::Error)])));
    assert_eq!(pulls_logged(&seen), ["a.rb id=2 previous=null"]);

    // An edit: asked once it rests, with the last result's id; unchanged, the report is of
    // the new text, at the same place, not moved by the edit.
    seen.server.change(oso_lsp::server::Change {
        id: 1,
        before: oso_core::rope::Rope::from("abc\n"),
        after: oso_core::rope::Rope::from("xabc\n"),
        splices: Some(vec![oso_core::syntax::Splice {
            start: 0,
            old_len: 0,
            new_len: 1,
        }]),
        revision: 8,
    });
    seen.until(LIMIT, |seen| {
        last_set(seen, 1).is_some_and(|(revision, _)| revision == 8)
            && pulls_logged(seen).len() >= 2
    });
    assert_eq!(last_set(&seen, 1), Some((8, vec![(0..1, Severity::Error)])));
    assert_eq!(pulls_logged(&seen)[1..], ["a.rb id=3 previous=\"r1\""]);

    // A save asks again: an empty full report empties the set.
    seen.server.save(1);
    seen.until(LIMIT, |seen| {
        last_set(seen, 1).is_some_and(|(_, set)| set.is_empty()) && pulls_logged(seen).len() >= 3
    });
    assert_eq!(pulls_logged(&seen)[2..], ["a.rb id=4 previous=\"r2\""]);
    seen.server.shut_down();
}

/// `workspace/diagnostic/refresh` is answered and asks about every document again, at most eight
/// in flight: each one in flight is cancelled and asked again, the rest wait for room.
#[test]
fn a_refresh_asks_about_every_document_again_at_most_eight_at_once() {
    let dir = scratch("pull-refresh");
    let script = pulling(
        json!({}),
        json!([
            {"method": "textDocument/diagnostic", "nth": 8, "do": [
                {"request": {"method": "workspace/diagnostic/refresh", "params": null}}
            ]},
            {"method": "textDocument/diagnostic", "do": [{"hang": true}]},
        ]),
    );
    let mut seen = started("pull-refresh", &script, open());
    for id in 1..=10u64 {
        seen.server.open(oso_lsp::server::Document {
            id,
            uri: oso_lsp::uri::from_path(&dir.join(format!("{id}.rb"))).unwrap(),
            language_id: "ruby".into(),
            mode: oso_core::buffer::Mode::Ruby,
            text: oso_core::rope::Rope::from("a\n"),
            revision: 1,
        });
    }
    seen.until(LIMIT, |seen| {
        seen.log
            .iter()
            .filter(|line| line.contains("stderr: cancel "))
            .count()
            >= 8
            && pulls_logged(seen).len() >= 16
    });
    assert!(
        seen.log
            .iter()
            .any(|line| line.starts_with("stderr: answer: ") && line.contains(r#""result":null"#)),
        "the refresh answered: {:?}",
        seen.log
    );
    std::thread::sleep(Duration::from_millis(500));
    if let Some(report) = seen.server.take_report() {
        seen.take(report);
    }
    let pulls = pulls_logged(&seen);
    assert_eq!(
        pulls.len(),
        16,
        "eight, then the same eight again: {pulls:?}"
    );
    let first: std::collections::HashSet<&str> = pulls[..8]
        .iter()
        .map(|line| line.split(' ').next().unwrap())
        .collect();
    let again: std::collections::HashSet<&str> = pulls[8..]
        .iter()
        .map(|line| line.split(' ').next().unwrap())
        .collect();
    assert_eq!((first.len(), first), (8, again), "no ninth: no room");
    seen.server.shut_down();
}

/// A server that publishes and answers pulls keeps the two apart: the set shows both, and an
/// empty published report takes only the published ones away.
#[test]
fn a_server_that_publishes_and_answers_pulls_shows_both() {
    use oso_core::diagnostic::Severity;
    let dir = scratch("pull-both");
    let uri = oso_lsp::uri::from_path(&dir.join("a.rb")).unwrap();
    let published = |diagnostics: Value| {
        json!({"notify": {"method": "textDocument/publishDiagnostics", "params": {
            "uri": uri, "version": 1, "diagnostics": diagnostics,
        }}})
    };
    let script = pulling(
        json!({}),
        json!([
            {"method": "textDocument/didOpen", "do": [published(json!([on_line_0(0, 1, 1)]))]},
            {"method": "textDocument/didSave", "do": [published(json!([]))]},
            {"method": "textDocument/diagnostic", "do": [{"reply":
                {"kind": "full", "items": [on_line_0(2, 3, 2)]}}]},
        ]),
    );
    let mut seen = started("pull-both", &script, open());
    opened(&mut seen, 1, &uri, "abc\n");
    let both = vec![(0..1, Severity::Error), (2..3, Severity::Warning)];
    seen.until(LIMIT, |seen| {
        last_set(seen, 1).is_some_and(|(_, set)| set == both)
    });
    seen.server.save(1);
    seen.until(LIMIT, |seen| {
        pulls_logged(seen).len() == 2
            && last_set(seen, 1).is_some_and(|(_, set)| set == [(2..3, Severity::Warning)])
    });
    seen.server.shut_down();
}

/// A pull the server cancels and asks for again is asked once the edits rest; one it cancels
/// with no retry is not.
#[test]
fn a_pull_the_server_cancels_is_asked_again_only_if_it_asks() {
    let dir = scratch("pull-cancelled");
    let uri = oso_lsp::uri::from_path(&dir.join("a.rb")).unwrap();
    let cancelled = |retry: bool| json!({"error": {"code": -32802, "message": "busy", "data": {"retriggerRequest": retry}}});
    let script = pulling(
        json!({}),
        json!([
            {"method": "textDocument/diagnostic", "nth": 1, "do": [cancelled(true)]},
            {"method": "textDocument/diagnostic", "nth": 2, "do": [cancelled(false)]},
        ]),
    );
    let mut seen = started("pull-cancelled", &script, open());
    opened(&mut seen, 1, &uri, "abc\n");
    seen.until(LIMIT, |seen| pulls_logged(seen).len() == 2);
    assert!(seen.logged("failed with error -32802"), "{:?}", seen.log);
    assert!(seen.logged(", asked again"), "{:?}", seen.log);
    std::thread::sleep(Duration::from_millis(600));
    if let Some(report) = seen.server.take_report() {
        seen.take(report);
    }
    assert_eq!(pulls_logged(&seen).len(), 2, "no retry asked: none");
    seen.server.shut_down();
}

/// A pulled report keeps to a document's bound, the most severe first; one for a file whose name
/// may hold secrets is dropped and counted, as a published one is.
#[test]
fn a_pulled_report_keeps_to_the_bounds_and_the_secret_rule() {
    let dir = scratch("pull-bounds");
    let max = oso_lsp::limits::DIAGNOSTICS_MAX;
    let mut items: Vec<Value> = (0..max).map(|_| on_line_0(0, 1, 3)).collect();
    items.push(on_line_0(1, 2, 1));
    let script = pulling(
        json!({}),
        json!([{"method": "textDocument/diagnostic", "do": [{"reply":
            {"kind": "full", "items": items}}]}]),
    );
    let mut seen = started("pull-bounds", &script, open());
    let uri = oso_lsp::uri::from_path(&dir.join("a.rb")).unwrap();
    opened(&mut seen, 1, &uri, "abc\n");
    seen.until(LIMIT, |seen| last_set(seen, 1).is_some());
    let (_, set) = last_set(&seen, 1).unwrap();
    assert_eq!(set.len(), max);
    assert!(set.contains(&(1..2, oso_core::diagnostic::Severity::Error)));
    seen.server.open(oso_lsp::server::Document {
        id: 2,
        uri: oso_lsp::uri::from_path(&dir.join(".env")).unwrap(),
        language_id: "ruby".into(),
        mode: oso_core::buffer::Mode::Ruby,
        text: oso_core::rope::Rope::from("A=1\n"),
        revision: 1,
    });
    seen.until(LIMIT, |seen| seen.logged("dropped 1 diagnostics reports"));
    assert!(last_set(&seen, 2).is_none());
    // A document outside the project: dropped and counted too.
    let outside = scratch("pull-bounds-outside");
    seen.server.open(oso_lsp::server::Document {
        id: 3,
        uri: oso_lsp::uri::from_path(&outside.join("b.rb")).unwrap(),
        language_id: "ruby".into(),
        mode: oso_core::buffer::Mode::Ruby,
        text: oso_core::rope::Rope::from("b\n"),
        revision: 1,
    });
    seen.until(LIMIT, |seen| {
        seen.log
            .iter()
            .filter(|line| line.starts_with("dropped 1 diagnostics reports"))
            .count()
            == 2
    });
    assert!(last_set(&seen, 3).is_none());
    seen.server.shut_down();
    let _ = fs::remove_dir_all(outside);
}

/// A pulled report reaches an ask for code actions over its range while it is of the text asked
/// about; an `unchanged` answer to a pull that gave no last result's id is not read.
#[test]
fn pulled_diagnostics_go_with_code_actions_and_an_unasked_unchanged_is_not_read() {
    use oso_lsp::server::{AskContext, AskKind};
    let dir = scratch("pull-actions");
    let uri = oso_lsp::uri::from_path(&dir.join("a.rb")).unwrap();
    let mut script = pulling(
        json!({}),
        json!([
            {"method": "textDocument/diagnostic", "nth": 1, "do": [{"reply":
                {"kind": "full", "items": [on_line_0(0, 1, 1)]}}]},
            {"method": "textDocument/diagnostic", "do": [{"reply":
                {"kind": "unchanged", "resultId": "r9"}}]},
            {"method": "textDocument/codeAction", "do": [{"reply": []}]},
        ]),
    );
    script["rules"][0]["do"][0]["reply"]["capabilities"]["codeActionProvider"] = json!(true);
    let mut seen = started("pull-actions", &script, open());
    opened(&mut seen, 1, &uri, "abc\n");
    seen.until(LIMIT, |seen| last_set(seen, 1).is_some());
    let code_actions = |seen: &Seen, serial: u64, revision: u64| {
        seen.server.ask(oso_lsp::server::Ask {
            serial,
            document: 1,
            kind: AskKind::CodeAction,
            revision,
            offset: 0,
            context: AskContext::Range { start: 0, end: 1 },
        });
    };
    code_actions(&seen, 1, 7);
    seen.until(LIMIT, |seen| {
        seen.logged("asked textDocument/codeAction 0:0-0:1 1 diagnostics=")
    });
    // The server gave no id, so its `unchanged` names no report: not read, the set kept as it
    // was, and the next ask for code actions, of a newer text, gets none.
    seen.server.change(oso_lsp::server::Change {
        id: 1,
        before: oso_core::rope::Rope::from("abc\n"),
        after: oso_core::rope::Rope::from("abcd\n"),
        splices: Some(vec![oso_core::syntax::Splice {
            start: 3,
            old_len: 0,
            new_len: 1,
        }]),
        revision: 8,
    });
    seen.until(LIMIT, |seen| {
        seen.logged("answered with diagnostics that do not read") && pulls_logged(seen).len() >= 2
    });
    assert_eq!(pulls_logged(&seen)[1], "a.rb id=4 previous=null");
    code_actions(&seen, 2, 8);
    seen.until(LIMIT, |seen| {
        seen.logged("asked textDocument/codeAction 0:0-0:1 0 diagnostics=")
    });
    seen.server.shut_down();
}

/// ADR 0372: a code left out in Blade goes from the reports of a template, published and pulled,
/// open or not, while a PHP file in the same session keeps it; `*LSP*` says so, and an empty list
/// leaves nothing out.
#[test]
fn a_code_left_out_in_a_mode_goes_from_both_kinds_of_report_of_its_files_alone() {
    use oso_core::buffer::Mode;
    use oso_lsp::server::Diagnosed;
    let coded = |start: u32, code: &str| {
        let mut item = on_line_0(start, start + 1, 1);
        item["code"] = json!(code);
        item
    };
    for (name, codes) in [
        ("left-out", vec!["unknown".to_owned()]),
        ("left-in", Vec::new()),
    ] {
        let dir = scratch(name);
        let uri = |file: &str| oso_lsp::uri::from_path(&dir.join(file)).unwrap();
        let published = |file: &str| {
            json!({"notify": {"method": "textDocument/publishDiagnostics", "params": {
                "uri": uri(file), "diagnostics": [coded(0, "unknown"), coded(1, "other")],
            }}})
        };
        let files = ["a.php", "b.blade.php", "c.blade.php", "d.php"];
        let script = pulling(
            json!({}),
            json!([
                {"method": "initialized", "do": files.map(published)},
                {"method": "textDocument/diagnostic", "do": [{"reply":
                    {"kind": "full", "items": [coded(2, "unknown"), coded(3, "other")]}}]},
            ]),
        );
        let leaves_out = vec![(Mode::Blade, codes.clone())];
        let mut seen = started_as(name, &script, open(), |start| {
            start.leaves_out.clone_from(&leaves_out);
        });
        for (id, file, mode) in [(1, files[0], Mode::Php), (2, files[1], Mode::Blade)] {
            seen.server.open(oso_lsp::server::Document {
                id,
                uri: uri(file),
                language_id: "php".into(),
                mode,
                text: oso_core::rope::Rope::from("abcd\n"),
                revision: 7,
            });
        }
        let starts = |seen: &Seen, id: u64| -> Vec<usize> {
            let set = last_set(seen, id).map(|(_, set)| set).unwrap_or_default();
            set.iter().map(|(range, _)| range.start).collect()
        };
        let template = if codes.is_empty() {
            vec![0, 1, 2, 3]
        } else {
            vec![1, 3]
        };
        seen.until(LIMIT, |seen| {
            starts(seen, 1) == [0, 1, 2, 3] && starts(seen, 2) == template
        });
        let closed = |seen: &Seen, file: &str| {
            // As a URI reads back: on Windows, with no `\\?\` prefix, which `canonicalize` gives.
            let at = oso_lsp::uri::to_path(&uri(file)).unwrap();
            seen.diagnosed
                .iter()
                .rev()
                .find_map(|diagnosed| match diagnosed {
                    Diagnosed::File { path, report, .. } if *path == at => {
                        Some(report.diagnostics.len())
                    }
                    _ => None,
                })
        };
        assert_eq!(closed(&seen, "c.blade.php"), Some(template.len() / 2));
        assert_eq!(closed(&seen, "d.php"), Some(2));
        assert_eq!(
            seen.logged("leaves out in Blade: unknown"),
            !codes.is_empty(),
            "{:?}",
            seen.log
        );
        seen.server.shut_down();
    }
}
