//! Native sessions (ADR 0165, steps 1 and 2), with a fake `claude -p`: a shell script that
//! `[sessions] claude` names, which writes its arguments and the first message of its input
//! to files, leaving the control layer's requests unanswered (step 2c), prints stream-json
//! lines the flow wrote, and exits with the status the flow gives it.
//! The asking fake also asks the person's permission on its own standard output, a `can_use_tool`
//! request, and keeps oso's answers from its standard input, as `claude` does with
//! `--permission-prompt-tool=stdio` (ADR 0195).
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the stream's
//! lines, rows and rendering, the command line and the tracker have their own tests.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
use serde_json::{Value, json};

use super::super::harness::{App, Scratch};
use super::super::session_hosts::Runtime;
use super::super::spaces::trust_restricted;
use super::super::worktrees::keys;

/// The fake: its arguments, its first message, the stream the flow wrote, then the exit the
/// flow writes to `go`. `DIR` is the flow's scratch directory.
const FAKE: &str = r#"#!/bin/sh
dir='DIR'
# A request of oso's is refused at once: a restart waits for its answer.
refuse() {
  printf '{"type":"control_response","response":{"subtype":"error","request_id":"%s","error":"unsupported"}}\n' \
    "$(printf '%s\n' "$1" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')"
}
for a in "$@"; do printf 'arg %s\n' "$a"; done > "$dir/tmp.$$"
mv "$dir/tmp.$$" "$dir/run.$$"
while IFS= read -r first; do
  case "$first" in *'"control_request"'*) refuse "$first" ;; *) break ;; esac
done
printf '%s\n' "$first" > "$dir/first.$$"
cat "$dir/stream.jsonl"
while [ ! -f "$dir/go" ]; do sleep 0.1; done
exit "$(cat "$dir/go")"
"#;

/// In a fake, `FIRST_MESSAGE`: reads the person's first message into `first`. A request of oso's that comes
/// before it, as `initialize` does, is refused at once. A fake that took that for the message would begin its
/// turn too early, and the message would wait for the turn's end.
const FIRST_MESSAGE: &str = r#"refuse() {
  printf '{"type":"control_response","response":{"subtype":"error","request_id":"%s","error":"unsupported"}}\n' \
    "$(printf '%s\n' "$1" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')"
}
while IFS= read -r first; do
  case "$first" in *'"control_request"'*) refuse "$first" ;; *) break ;; esac
done"#;

/// What the person writes as the first message.
const MESSAGE: &str = "hello there";

/// What a fake runs, where it says `READ_ANSWERS`, to keep each answer oso writes on its standard
/// input, a `control_response` a line, in `answered`, as the CLI reads them (ADR 0195): from a
/// copy of its input, as a job in the background reads `/dev/null` otherwise, and writing to
/// none of the fake's output, which would stay open past its end. `answers` says how many came.
const READ_ANSWERS: &str = r#"exec 3<&0
while IFS= read -r line <&3; do
  case "$line" in *'"control_response"'*) printf '%s\n' "$line" >> "$dir/answered" ;; esac
done > /dev/null 2>&1 &
answers() { if [ -f "$dir/answered" ]; then echo $(( $(wc -l < "$dir/answered") )); else echo 0; fi; }"#;

/// A fake's `can_use_tool` request `n` about `name`'s call `id` with `input`, as the CLI writes
/// it on its standard output; its id is `req-N`.
fn can_use_tool(n: u64, name: &str, id: &str, input: &Value) -> String {
    json!({"type": "control_request", "request_id": format!("req-{n}"), "request": {
        "subtype": "can_use_tool",
        "tool_name": name,
        "input": input,
        "tool_use_id": id,
    }})
    .to_string()
}

/// What oso's answer `line`, a `control_response`, gives the CLI: its permission result.
fn said(line: &str) -> Value {
    let answer: Value = serde_json::from_str(line).unwrap();
    assert_eq!(answer["type"], "control_response", "{answer}");
    assert!(!line.contains("toolUseID"), "{line}");
    answer["response"]["response"].clone()
}

/// A native flow: its scratch, project, configuration and fake, and a runtime directory of its
/// own, which goes last. Its sessions start through their hosts on macOS, as `[sessions] host`
/// is on unless set (ADR 0312, step 7b), and the hosts' sockets are in that directory, never in
/// the person's control directory.
struct Flow {
    scratch: Scratch,
    project: PathBuf,
    config: PathBuf,
    runtime: Runtime,
    /// Whether its sessions start through their hosts: unless [`Flow::without_hosts`].
    hosted: bool,
}

impl Flow {
    fn new(test: &str) -> Flow {
        Self::with(test, FAKE, &stream())
    }

    /// A flow whose fake is `fake` and prints `stream` first.
    fn with(test: &str, fake: &str, stream: &str) -> Flow {
        let runtime = Runtime::new();
        let scratch = Scratch::new(test);
        let project = scratch.path().join("proj");
        fs::create_dir(&project).unwrap();
        git_init(&project);
        fs::write(project.join("notes.md"), "notes\n").unwrap();
        let fake = scratch.write(
            "fake-claude",
            (fake.replace("READ_ANSWERS", READ_ANSWERS))
                .replace("FIRST_MESSAGE", FIRST_MESSAGE)
                .replace("DIR", &scratch.path().display().to_string())
                .as_bytes(),
        );
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
        let config = format!(
            // No `mode`: native is the default in a trusted project (ADR 0165, part 4e).
            // No language server: that the one for `notes.md` is not installed would be said at any
            // moment, in place of what the flow reads in the echo area.
            "[lsp]\nstart = \"manual\"\n\n[terminal]\nshell = \"/bin/sh\"\nlogin = false\n\n[sessions]\nclaude = \"{}\"\n",
            fake.display()
        );
        let config = scratch.write("config.toml", config.as_bytes());
        scratch.write("stream.jsonl", stream.as_bytes());
        Flow {
            scratch,
            project,
            config,
            runtime,
            hosted: true,
        }
    }

    /// The flow with `[sessions] host = false`: its sessions start with no host, for a flow of
    /// what a restart carries of such a session (ADR 0281, ADR 0312 section 6).
    fn without_hosts(self) -> Flow {
        let config = fs::read_to_string(&self.config).unwrap();
        assert!(
            (config.rsplit_once("\n[")).is_some_and(|(_, last)| last.starts_with("sessions]\n")),
            "[sessions] is the configuration's last table: {config}"
        );
        fs::write(&self.config, format!("{config}host = false\n")).unwrap();
        Flow {
            hosted: false,
            ..self
        }
    }

    /// What its instances are started with but their home and runtime directory: for sessions
    /// with no host, no pipes (`OSO_DEV_NO_NATIVE_PIPES`), so that a restart ends them first and
    /// resumes them (ADR 0165, part 4c), and a turn or a card holds it (part 4b). A hosted
    /// session takes a release's way over a restart, detached and attached (ADR 0312, section
    /// 6), which the pipes' hook would turn into that end.
    fn restart_env(&self) -> Vec<(&'static str, &'static OsStr)> {
        if self.hosted {
            Vec::new()
        } else {
            vec![("OSO_DEV_NO_NATIVE_PIPES", OsStr::new("1"))]
        }
    }

    fn start(&self) -> App {
        let home = self.scratch.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let mut set = vec![("HOME", home.as_os_str()), self.runtime.variable()];
        set.extend(self.restart_env());
        let mut app = App::start_with_config_and_env(&self.project, &self.config, &set);
        app.wait_until_ready();
        app
    }

    /// The first file whose name starts with `prefix`, once there.
    fn wait_for_file(&self, prefix: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let found = fs::read_dir(self.scratch.path())
                .unwrap()
                .flatten()
                .find(|entry| entry.file_name().to_string_lossy().starts_with(prefix));
            if let Some(entry) = found {
                let text = fs::read_to_string(entry.path()).unwrap_or_default();
                if !text.is_empty() {
                    return text;
                }
            }
            assert!(Instant::now() < deadline, "no {prefix}");
            thread::sleep(Duration::from_millis(100));
        }
    }
}

/// `git init` in `dir`, so that it is a project oso finds.
fn git_init(dir: &std::path::Path) {
    let git = Executable::from_path("git", None).expect("git is on PATH");
    let args = ["init", "-q", "-b", "main"].map(Into::into);
    let child = spawn(&Spawn {
        executable: &git,
        args: &args,
        cwd: Some(dir),
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[("GIT_CONFIG_GLOBAL", OsStr::new("/dev/null"))],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    assert!(child.wait_with_output().unwrap().status.success());
}

/// What the fake prints: the person's message replayed, a reply, a call and its result, and
/// the turn's end.
fn stream() -> String {
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "text", "text": "Reading it."},
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls"}},
        ]}}),
        json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "notes.md"},
        ]}}),
        json!({"type": "assistant", "message": {"id": "m2", "content": [
            {"type": "text", "text": "There is one file."},
        ]}}),
        json!({"type": "result", "subtype": "success", "duration_ms": 1500, "total_cost_usd": 0.01}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// The text the selected window shows, its view rows one after the other, so that a wrapped
/// line reads whole.
fn joined(state: &Value) -> String {
    (state["text"]["rows"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect()
}

/// `text` with each run of spaces as one, so that a tool's row reads the same in columns and in a
/// window too narrow for them.
fn squeezed(text: &str) -> String {
    let mut chars: Vec<char> = text.chars().collect();
    chars.dedup_by(|after, before| *after == ' ' && *before == ' ');
    chars.into_iter().collect()
}

/// `text` without the time each turn ended, between two ` · `, which a flow cannot know.
fn untimed(text: &str) -> String {
    let time = |part: &&str| {
        let part = part.rsplit(' ').next().unwrap_or_default().as_bytes();
        matches!(part, [h, i, b':', m, n] if [h, i, m, n].iter().all(|c| c.is_ascii_digit()))
    };
    let parts: Vec<&str> = (text.split(" · ")).filter(|part| !time(part)).collect();
    parts.join(" · ")
}

fn text(state: &Value) -> String {
    state["text"]["rows"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/// Whether a line's one `--settings` turns Remote Control off, as each native one's does
/// (ADR 0165).
pub(super) fn remote_control_off<S: AsRef<str>>(args: &[S]) -> bool {
    let settings: Vec<&str> = (args.iter())
        .filter_map(|arg| arg.as_ref().strip_prefix("--settings="))
        .collect();
    match settings[..] {
        [one] => serde_json::from_str::<Value>(one)
            .is_ok_and(|settings| settings["disableRemoteControl"] == true),
        _ => false,
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_native_session_starts_with_its_first_message_and_shows_its_stream() {
    let flow = Flow::new("native-session");
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| !modeline.contains("restricted"))
    });

    // `claude` starts the session at once, with its composer selected; `C-c C-c` sends the
    // first message.
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys(MESSAGE));
    app.send_keys("C-c C-c");
    // Back to the transcript, whose rows the flow reads.
    app.send_keys("C-c C-o");

    let run = flow.wait_for_file("run.");
    let args: Vec<&str> = run.lines().filter_map(|l| l.strip_prefix("arg ")).collect();
    assert_eq!(
        args[..7],
        [
            "-p",
            "--input-format=stream-json",
            "--output-format=stream-json",
            "--verbose",
            "--include-partial-messages",
            "--replay-user-messages",
            "--prompt-suggestions=true"
        ]
    );
    assert!(args.iter().any(|arg| arg.starts_with("--session-id=")));
    assert!(
        args.iter().all(|arg| *arg != "--" && *arg != MESSAGE),
        "{args:?}"
    );
    assert!(remote_control_off(&args), "{args:?}");
    let first: Value = serde_json::from_str(flow.wait_for_file("first.").trim()).unwrap();
    assert_eq!(first["type"], "user");
    assert_eq!(first["message"]["content"], MESSAGE);

    // The stream's rows, in the session's buffer: the turn ended, so its call is one line and its
    // replies stay (ADR 0200, as amended).
    let state = app.wait_for("the session's rows", |state| {
        state["buffer"]["name"] == "*claude: proj*"
            && untimed(&text(state)).contains("▸ Worked 1.5 s · 1 tool (Bash 1)")
    });
    let shown = text(&state);
    assert!(shown.contains(&format!("〉{MESSAGE}")), "{shown}");
    assert!(shown.contains("There is one file."), "{shown}");
    assert!(shown.contains("Reading it."), "{shown}");
    assert!(!squeezed(&shown).contains("Bash ls"), "{shown}");
    // What the turn cost is on the row above the composer alone (ADR 0327).
    assert!(!shown.contains("$0.01"), "{shown}");

    walk_the_keys(&mut app);

    // Its process ends: the session is stopped, and the modeline says so.
    flow.scratch.write("go", b"0");
    app.wait_for("the session stopped", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains("stopped"))
    });
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// A finished turn's keys: `]` goes to the turn's line, `TAB` opens the turn (ADR 0200), `]`
/// goes on to the call's row, `TAB` opens it, `RET` shows its whole result, read-only and
/// withheld, and `p` goes back to the message.
fn walk_the_keys(app: &mut App) {
    app.send_keys("M-<");
    app.send_keys("]");
    app.wait_for("point on the turn's line", |state| {
        state["cursor"]["row"] == 2
    });
    app.send_keys("TAB");
    app.wait_for("the turn open", |state| {
        text(state).contains("▾ Worked 1.5 s")
    });
    assert!(text(&app.state()).contains("\n\n  Reading it.\n"));
    app.send_keys("]");
    app.wait_for("point on the call", |state| state["cursor"]["row"] == 6);
    app.send_keys("TAB");
    app.wait_for("the call open", |state| {
        squeezed(&text(state)).contains("▾ Bash ls\n notes.md")
    });
    app.send_keys("RET");
    let state = app.wait_for("the result", |state| {
        state["buffer"]["name"] == "*result: proj*"
    });
    assert!(text(&state).starts_with("Bash ls\n\nnotes.md"), "{state}");
    app.send_keys("C-x b");
    app.send_keys(&keys("*claude: proj*"));
    app.send_keys("RET");
    conversation(app, "*claude: proj*");
    app.send_keys("p");
    app.wait_for("point on the message", |state| state["cursor"]["row"] == 0);
}

/// The asking fake: as [`FAKE`], then, once the flow writes `ask`, asks on its standard output
/// about three calls, `req-2` to `req-4`, the next once one is answered: the first two the stream
/// has, and one it has not. Once oso answered all three, the answers go to `answers`; then it
/// prints `after.jsonl` and waits for `go`.
const ASKING_FAKE: &str = r#"#!/bin/sh
dir='DIR'
# A request of oso's is refused at once: a restart waits for its answer.
refuse() {
  printf '{"type":"control_response","response":{"subtype":"error","request_id":"%s","error":"unsupported"}}\n' \
    "$(printf '%s\n' "$1" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')"
}
for a in "$@"; do printf 'arg %s\n' "$a"; done > "$dir/tmp.$$"
mv "$dir/tmp.$$" "$dir/run.$$"
while IFS= read -r first; do
  case "$first" in *'"control_request"'*) refuse "$first" ;; *) break ;; esac
done
printf '%s\n' "$first" > "$dir/first.$$"
cat "$dir/stream.jsonl"
READ_ANSWERS
while [ ! -f "$dir/ask" ]; do sleep 0.1; done
ask() {
  printf '{"type":"control_request","request_id":"req-%s","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"%s"},"tool_use_id":"%s"}}\n' "$1" "$2" "$3"
}
ask 2 'rm -rf build' t1
while [ "$(answers)" -lt 1 ]; do sleep 0.1; done
ask 3 'make' t2
while [ "$(answers)" -lt 2 ]; do sleep 0.1; done
ask 4 'make' t9
while [ "$(answers)" -lt 3 ]; do sleep 0.1; done
head -n 3 "$dir/answered" > "$dir/partial"
mv "$dir/partial" "$dir/answers"
cat "$dir/after.jsonl"
while [ ! -f "$dir/go" ]; do sleep 0.1; done
exit "$(cat "$dir/go")"
"#;

/// What the asking fake prints first: the person's message replayed and two calls that wait.
fn asking_stream() -> String {
    let lines = [
        json!({"type": "system", "subtype": "init", "cwd": "/w", "session_id": "s", "model": "m"}),
        json!({"type": "user", "isReplay": true, "message": {"content": MESSAGE}}),
        json!({"type": "assistant", "message": {"id": "m1", "content": [
            {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "rm -rf build"}},
            {"type": "tool_use", "id": "t2", "name": "Bash", "input": {"command": "make"}},
        ]}}),
    ];
    let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
    format!("{}\n", lines.join("\n"))
}

/// `flow`'s app, started in its trusted project, with a native session sent [`MESSAGE`] and
/// its transcript selected.
fn sent(flow: &Flow) -> App {
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| !modeline.contains("restricted"))
    });
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);
    app.send_keys(&keys(MESSAGE));
    app.send_keys("C-c C-c");
    // Back to the transcript, whose rows the flow reads.
    app.send_keys("C-c C-o");
    app
}

/// The plan that waits, once point is on its line: what its first rows say.
fn plan_asked(app: &mut App, what: &str) -> String {
    plan_saying(app, what, "")
}

/// The plan that says `what_it_says` in its first rows, once point is on its line: one that follows
/// another at once has its place. Point goes to no request by itself (ADR 0315): from the transcript or
/// the composer, the person goes to one with `C-c C-j`.
fn plan_saying(app: &mut App, what: &str, what_it_says: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state = app.state();
        let request = &state["request"];
        let says = request["text"].as_str().unwrap_or_default();
        if request["plan"] == true && says.contains(what_it_says) {
            if request::on_line(&state) {
                return says.to_owned();
            }
            if state["buffer"]["name"] == "*claude: proj*" || in_composer(&state) {
                app.send_keys("C-c C-j");
            }
        }
        assert!(
            Instant::now() < deadline,
            "no {what}: buffer {}, request {request}",
            state["buffer"]["name"]
        );
        thread::sleep(Duration::from_millis(200));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
#[expect(
    clippy::disallowed_macros,
    reason = "the flow prints how soon each question opened, for the PR"
)]
fn a_native_sessions_calls_are_asked_of_the_person_with_the_agent_channel_off() {
    let flow = Flow::with("native-asks", ASKING_FAKE, &asking_stream());
    let after = [
        json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "removed"},
            {"type": "tool_result", "tool_use_id": "t2", "is_error": true, "content": "The person denied this call in oso."},
        ]}}),
        json!({"type": "result", "subtype": "success", "duration_ms": 900}),
    ];
    let after: Vec<String> = after.iter().map(Value::to_string).collect();
    flow.scratch
        .write("after.jsonl", format!("{}\n", after.join("\n")).as_bytes());
    let mut app = sent(&flow);

    // The stdio route and the bridge that claims the session early are on the session's line.
    let run = flow.wait_for_file("run.");
    assert!(
        run.lines()
            .any(|line| line == "arg --permission-prompt-tool=stdio"),
        "{run}"
    );
    assert!(run.contains(r#""--claim"]"#), "{run}");
    app.wait_for("the calls", |state| {
        state["buffer"]["name"] == "*claude: proj*" && squeezed(&text(state)).contains(" Bash make")
    });

    // The agent channel goes off; the session still asks.
    app.run_command("agent-channel-stop", None).unwrap();
    app.wait_for("the channel off", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| !modeline.starts_with("Agent  "))
    });
    request::asks(&flow, &mut app, "ask", request::Keyboard::Japanese);

    // Each call the stream has is asked in turn, in the conversation, from what the stream says of
    // it; point stays where it is, as with a Japanese
    // input source.
    request::request(&mut app, "the first block");
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "*claude: proj*", "{state}");
    let shown = text(&state);
    assert!(shown.contains("\n⚠ Bash asks to run"), "{shown}");
    assert!(shown.ends_with("\n$ rm -rf build"), "{shown}");
    request::go(&mut app);
    request::allow(&mut app);
    // Answered, the next call the CLI asks about has its own block.
    request::request(&mut app, "the second block");
    request::go(&mut app);
    request::answer(&mut app, "n");

    // `y` gives the CLI its own input back; `n` and a call the stream lacks deny.
    check_answers(&flow);
    assert!(
        !app.state()["windows"]
            .as_array()
            .is_some_and(|windows| windows.iter().any(|w| w["docked"]["slot"] == "request")),
        "no line is docked once answered"
    );

    flow.scratch.write("go", b"0");
    // Point is in the composer; the transcript's modeline says the session stopped.
    app.send_keys("C-c C-o");
    let state = app.wait_for("the session stopped", |state| {
        state["buffer"]["name"] == "*claude: proj*"
            && state["modeline"]
                .as_str()
                .is_some_and(|modeline| modeline.contains("stopped"))
    });
    assert!(!text(&state).contains("waiting for you"), "{state}");
    // How soon each call showed after its request, for the PR (ADR 0165, step 2e-2).
    let log = app.stop_and_read_log();
    for row in log
        .lines()
        .filter(|row| row.contains("native sessions: shown"))
    {
        println!("{row}");
    }
}

/// What oso told the asking fake, by each request's id: an allow with the call's own input, the
/// person's denial, and a denial of the call the stream lacks.
fn check_answers(flow: &Flow) {
    let answers = flow.wait_for_file("answers");
    let mut by_id: Vec<(String, Value)> = (answers.lines())
        .map(|line| {
            let answer: Value = serde_json::from_str(line).unwrap();
            let id = answer["response"]["request_id"]
                .as_str()
                .unwrap()
                .to_owned();
            (id, said(line))
        })
        .collect();
    by_id.sort_by(|a, b| a.0.cmp(&b.0));
    let ids: Vec<&str> = by_id.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["req-2", "req-3", "req-4"], "each answered once");
    let said: Vec<Value> = by_id.into_iter().map(|(_, said)| said).collect();
    assert_eq!(
        said[0],
        json!({"behavior": "allow", "updatedInput": {"command": "rm -rf build"}})
    );
    assert_eq!(said[1]["behavior"], "deny");
    assert_eq!(said[1]["message"], "The person denied this call in oso.");
    assert_eq!(said[2]["behavior"], "deny");
    assert!(
        said[2]["message"]
            .as_str()
            .unwrap()
            .contains("no such call"),
        "{}",
        said[2]
    );
}

mod adopt;
mod answers;
mod brought_back;
mod card_focus;
mod cards;
mod carried;
mod carried_bridge;
mod carried_ended_in_gap;
mod carried_idle;
mod carried_mid_turn;
mod carried_skew;
mod carried_stays;
mod carried_streaming;
mod compose;
mod composed;
mod doing;
mod follow;
// Hosts run on macOS only for now (ADR 0312, step 8).
mod front;
mod handed_run;
#[cfg(target_os = "macos")]
mod hosted;
#[cfg(target_os = "macos")]
mod hosted_bridge;
#[cfg(target_os = "macos")]
mod hosted_crash_mid_turn;
#[cfg(target_os = "macos")]
mod hosted_crash_sent;
#[cfg(target_os = "macos")]
mod hosted_crash_with_ask;
#[cfg(target_os = "macos")]
mod hosted_host_killed;
#[cfg(target_os = "macos")]
mod hosted_no_host;
#[cfg(target_os = "macos")]
mod hosted_orphan_timeout;
#[cfg(target_os = "macos")]
mod hosted_replaced;
#[cfg(target_os = "macos")]
mod hosted_restart;
#[cfg(target_os = "macos")]
mod hosted_send_while_attaching;
#[cfg(target_os = "macos")]
mod hosted_skew;
#[cfg(target_os = "macos")]
mod hosted_starting;
#[cfg(target_os = "macos")]
mod hosted_told_once;
#[cfg(target_os = "macos")]
mod hosted_two_osos;
mod image;
mod interrupt;
mod jump;
mod links;
#[cfg(target_os = "macos")]
mod links_asked;
mod markdown;
mod model;
mod modes;
mod no_wait;
mod not_started;
// It starts on macOS alone (ADR 0341, step 6).
#[cfg(target_os = "macos")]
mod opencode;
#[cfg(target_os = "macos")]
mod opencode_agent_resume;
#[cfg(target_os = "macos")]
mod opencode_asked;
#[cfg(target_os = "macos")]
mod opencode_earlier;
#[cfg(target_os = "macos")]
mod opencode_hosted;
#[cfg(target_os = "macos")]
mod opencode_images;
#[cfg(target_os = "macos")]
mod opencode_options;
#[cfg(target_os = "macos")]
mod opencode_orchestrator;
#[cfg(target_os = "macos")]
mod opencode_questions;
#[cfg(target_os = "macos")]
mod opencode_requests;
#[cfg(target_os = "macos")]
mod opencode_restart;
#[cfg(target_os = "macos")]
mod opencode_resume;
#[cfg(target_os = "macos")]
mod opencode_space;
#[cfg(target_os = "macos")]
mod opencode_started;
#[cfg(target_os = "macos")]
mod opencode_steer;
#[cfg(target_os = "macos")]
mod opencode_taken;
#[cfg(target_os = "macos")]
mod opencode_turns;
#[cfg(target_os = "macos")]
mod opencode_worktree;
#[cfg(target_os = "macos")]
mod opencode_writes;
mod past;
mod peer;
mod picture_grid;
mod pictures;
mod plan;
mod point;
mod prompt_history;
mod question_point;
mod questions;
mod quit;
mod references;
mod remote;
mod request;
mod request_short;
mod restart;
// Its check that a process has gone is `hosted`'s.
#[cfg(target_os = "macos")]
mod restart_unspoken;
mod restart_wait;
mod resume;
mod sending;
mod sent_files;
mod shell;
mod side;
mod slash;
mod space;
mod split;
mod status;
// Its host's flows are `hosted`'s.
#[cfg(target_os = "macos")]
mod steer;
mod stopped_waiting;
mod suggest;
mod switch;
mod taken_over;
mod todo;
mod told;
mod wakes;
mod walk;
mod windmove;
mod windows;
mod wrap;

/// The selected window, if it is the composer docked under a session.
fn selected_composer(state: &Value) -> Option<&Value> {
    (state["windows"].as_array().into_iter().flatten())
        .find(|window| window["selected"] == true && window["docked"]["slot"] == "composer")
}

/// Whether the selected window is the composer docked under a session.
fn in_composer(state: &serde_json::Value) -> bool {
    selected_composer(state).is_some()
}

/// Goes to the conversation `name` once the keys before came into its session, or selected its buffer: a
/// session is come into at its composer while that shows (ADR 0308), and `C-c C-o` goes on from there.
fn conversation(app: &mut App, name: &str) -> Value {
    let composer = (name.split_once(": ")).map(|(_, session)| format!("*compose: {session}"));
    let state = app.wait_for(name, |state| {
        let shown = state["buffer"]["name"].as_str();
        shown == Some(name) || (shown.is_some() && shown == composer.as_deref())
    });
    if state["buffer"]["name"] != name {
        app.send_keys("C-c C-o");
    }
    app.wait_for(name, |state| state["buffer"]["name"] == name)
}

/// Whether the composer is selected, docked under its session's transcript and laid out, a row
/// or more, inside a window that shows that transcript (ADR 0170): as a session started
/// natively shows it, also after a switch or a restart.
fn composer_docked(state: &Value) -> bool {
    let Some(composer) = selected_composer(state) else {
        return false;
    };
    let windows = state["windows"].as_array().map_or(&[][..], Vec::as_slice);
    let at = |window: &Value, key: &str| window["area"][key].as_u64().unwrap_or(0);
    let (row, rows) = (at(composer, "row"), at(composer, "rows"));
    rows >= 1
        && windows.iter().any(|host| {
            host["docked"].is_null()
                && host["buffer"] == composer["docked"]["host"]
                // Its float a cell in from its host's side, its text a cell further (ADR 0308).
                && at(host, "column") < at(composer, "column")
                && at(composer, "column") < at(host, "column") + at(host, "columns")
                && at(host, "row") <= row
                && row + rows <= at(host, "row") + at(host, "rows")
        })
}

/// The tracker's state of the flow's one hosted session, as the dev state gives it: `working`
/// from the replay of what was sent until the turn's result. oso ends the composer's turn as
/// it reads the result, before it tells the tracker, so past `working` a send goes at once.
fn tracked(state: &Value) -> String {
    state["sessions"]["sessions"]
        .as_array()
        .and_then(|sessions| {
            sessions
                .iter()
                .find(|session| session["key"].get("hosted").is_some())
        })
        .and_then(|session| session["state"].as_str())
        .unwrap_or_default()
        .to_owned()
}

/// Ends the turn the fake holds, by writing `release`: waits until the tracker says the turn
/// works first, as it starts `idle`, so that its end is this turn's, not an earlier state.
fn end_turn(flow: &Flow, app: &mut App, release: &str) {
    app.wait_for("the turn under way", |state| tracked(state) == "working");
    flow.scratch.write(release, b"");
    app.wait_for("the turn's end", |state| {
        let tracked = tracked(state);
        !tracked.is_empty() && tracked != "working"
    });
}
