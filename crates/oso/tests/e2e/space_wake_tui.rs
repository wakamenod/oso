//! A worker's turn end wakes a TUI orchestrator, and a TUI worker's end wakes a native one
//! (ADR 0302, step 4), with one fake `claude` and no real one. Run as a TUI, the fake turns
//! bracketed paste on, logs what it reads and prints the screens the flow writes, as
//! `git_agent`'s does; run with `-p`, it is a native worker or orchestrator, as the native
//! wakes' flow has them. A native worker's end is typed into the idle TUI orchestrator as one
//! line, oso's own, only once its input box is empty, then submitted once the box shows the
//! line alone; a TUI worker's end goes to the native orchestrator's standard input. A worker's report wakes its
//! orchestrator once, as its turn ends, also by the default rule, by which an end that went well wakes no one
//! (ADR 0352, step 5).
//!
//! Must not depend on: the app's internals, or what the rules decide, which have their own
//! tests. Driven by the control socket and the fakes alone; no real key event is posted.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::git_agent::{END, echo};
use super::harness::App;
use super::session_tools::{Bridge, Run, answer as agent_answer, print, run_in, turn};
use super::sessions_tree::point_at;
use super::spaces::{PrivateRoot, answer, space};
use super::worktrees::{DEADLINE, Flow, keys, terminal};

/// The fake. With `-p` in a worktree it is a native worker, which runs `bridge.PID` as the orchestrator does: past its brief, once the flow
/// writes `work`, it calls `SendMessage` to `fix-login`, which goes, and ends its turn after
/// 4 s. With `-p` elsewhere it is a native orchestrator, as the native wakes' flow has it: it
/// runs the script the flow writes to `bridge.PID` as its child, its stdin the FIFO `in.PID`,
/// writes each user message oso sends it to `orch.N`, `N` from 1, and ends that turn at once.
/// Else it is a TUI: raw mode with no echo, bracketed paste on, an empty prompt box drawn at its
/// start, what it reads logged to `input.PID`, each `screen.PID` the flow writes printed,
/// cleared first, and `bridge.PID` run as its child over `in.PID`. Each waits for `go` to exit.
const FAKE: &str = r#"#!/bin/sh
dir='DIR'
# A request of oso's is refused at once: a restart waits for its answer.
refuse() {
  printf '{"type":"control_response","response":{"subtype":"error","request_id":"%s","error":"unsupported"}}\n' \
    "$(printf '%s\n' "$1" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')"
}
printf '%s\0' "$(pwd -P)" "$@" > "$dir/tmp.$$"
mkfifo "$dir/in.$$"
mv "$dir/tmp.$$" "$dir/run.$$"
if [ "$1" = "-p" ]; then
  (
    while [ ! -f "$dir/bridge.$$" ]; do
      [ -d "$dir" ] || exit 0
      [ -f "$dir/go" ] && exit 0
      sleep 0.1
    done
    exec sh "$dir/bridge.$$" < "$dir/in.$$" > "$dir/out.$$" 2> "$dir/err.$$"
  ) &
  case "$(pwd -P)" in
  */.claude/worktrees/*)
    while IFS= read -r first; do
      case "$first" in *'"control_request"'*) refuse "$first" ;; *) break ;; esac
    done
    while [ ! -f "$dir/work" ]; do [ -d "$dir" ] || exit 0; sleep 0.1; done
    printf '{"type":"assistant","message":{"id":"w1","content":[{"type":"tool_use","id":"s1","name":"SendMessage","input":{"to":"fix-login","message":"done"}}]}}\n'
    printf '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"s1","content":"sent"}]}}\n'
    printf '{"type":"result","subtype":"success","duration_ms":4000}\n'
    ;;
  *)
    n=0
    while IFS= read -r line; do
      case "$line" in *'"type":"user"'*) ;; *'"control_request"'*) refuse "$line"; continue ;; *) continue ;; esac
      n=$((n+1))
      printf '%s\n' "$line" > "$dir/orch.tmp"
      mv "$dir/orch.tmp" "$dir/orch.$n"
      printf '%s\n' "$line" | sed 's/"type":"user"/"isReplay":true,"type":"user"/'
      printf '{"type":"result","subtype":"success","duration_ms":10}\n'
    done
    ;;
  esac
  while [ ! -f "$dir/go" ]; do [ -d "$dir" ] || exit 0; sleep 0.1; done
  exit 0
fi
stty raw -echo opost onlcr
printf '\033[?2004h'
printf 'fake ready\n'
printf '%s\n' '────────────────────' '❯ ' '────────────────────'
exec 3<&0
cat <&3 > "$dir/input.$$" &
reader=$!
bridged=
while [ ! -f "$dir/go" ]; do
  [ -d "$dir" ] || exit 0
  if [ -z "$bridged" ] && [ -f "$dir/bridge.$$" ]; then
    sh "$dir/bridge.$$" < "$dir/in.$$" > "$dir/out.$$" 2> "$dir/err.$$" &
    bridged=1
  fi
  if [ -f "$dir/screen.$$" ]; then
    printf '\033[2J\033[H'
    cat "$dir/screen.$$"
    rm -f "$dir/screen.$$"
  fi
  sleep 0.1
done
kill "$reader" 2>/dev/null
exit 0
"#;

/// The orchestrator's name, and its terminal or transcript.
const ORCHESTRATOR: &str = "fix-login";
const ORCHESTRATOR_BUFFER: &str = "*claude: fix-login*";
/// The worker's name.
const WORKER: &str = "proj";
/// The start only oso's wake has.
const HEADER: &str = "[oso] Workers of this space changed state";
const PASTE: &str = "\u{1b}[200~";

/// A rule of the input box, 20 columns, the fewest oso reads as a box's.
fn rule() -> String {
    "\u{2500}".repeat(20)
}

/// A screen with Claude Code's input box holding `input`, cut into rows of `width` characters
/// with the box's indent, as the TUI wraps.
fn boxed(input: &str, width: usize) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut rows: Vec<String> = chars
        .chunks(width.max(1))
        .map(|chunk| chunk.iter().collect())
        .collect();
    if rows.is_empty() {
        rows.push(String::new());
    }
    let first = format!("\u{276f}\u{a0}{}", rows[0]);
    let rest: String = rows[1..].iter().map(|row| format!("  {row}\n")).collect();
    format!(
        "talk\n{}\n{first}\n{rest}{}\n  ? for shortcuts\n",
        rule(),
        rule()
    )
}

/// How wide a row of the box may be in the orchestrator's terminal: its columns, less the
/// box's sign and indent, and a margin.
fn row_width(app: &mut App) -> usize {
    let columns = |state: &Value| {
        terminal(state, ORCHESTRATOR_BUFFER)
            .and_then(|terminal| terminal["size"]["columns"].as_u64())
    };
    let state = app.wait_for("its terminal's size", |state| columns(state).is_some());
    let columns = usize::try_from(columns(&state).unwrap_or_default()).unwrap_or(16);
    columns.saturating_sub(6).clamp(16, 60)
}

/// Shows `screen` in TUI `run`'s terminal, and waits until oso has a row `row` of it.
fn show(app: &mut App, flow: &Flow, run: &Run, screen: &str, row: &str) {
    print(app, flow, run, ORCHESTRATOR, screen);
    app.wait_for("the screen", |state| {
        terminal(state, ORCHESTRATOR_BUFFER).is_some_and(|terminal| {
            (terminal["rows"].as_array())
                .is_some_and(|rows| rows.iter().any(|shown| shown.as_str() == Some(row)))
        })
    });
}

/// What TUI `run` has read so far.
fn read(flow: &Flow, run: &Run) -> String {
    fs::read_to_string(flow.scratch.path().join(format!("input.{}", run.pid))).unwrap_or_default()
}

/// What TUI `run` has read, once it holds a whole paste, or one submitted.
fn read_until(flow: &Flow, run: &Run, done: impl Fn(&str) -> bool, what: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let read = read(flow, run);
        if done(&read) {
            return read;
        }
        assert!(Instant::now() < deadline, "no {what}, read {read:?}");
        thread::sleep(Duration::from_millis(50));
    }
}

/// The messages the native orchestrator was sent so far, oldest first, once there are `count`.
fn sent_until(flow: &Flow, count: usize) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let sent: Vec<String> = (1..)
            .map(|n| flow.scratch.path().join(format!("orch.{n}")))
            .map_while(|path| fs::read_to_string(path).ok())
            .collect();
        if sent.len() >= count {
            return sent;
        }
        assert!(Instant::now() < deadline, "only {sent:?} were sent");
        thread::sleep(Duration::from_millis(100));
    }
}

/// Shows TUI session `name`'s terminal in the selected window, once it has the rows to show a
/// screen: one no window shows keeps a single row, which a screen scrolls out of.
fn select(app: &mut App, name: &str) {
    let buffer = format!("*claude: {name}*");
    app.send_keys("C-x b");
    app.send_keys(&keys(&buffer));
    app.send_keys("RET");
    app.wait_for("its terminal, shown", |state| {
        state["buffer"]["name"] == buffer.as_str()
            && terminal(state, &buffer)
                .and_then(|terminal| terminal["size"]["rows"].as_u64())
                .is_some_and(|rows| rows >= 10)
    });
}

/// The worktree the worker runs in, once there is one.
fn worktree(repo: &Path) -> PathBuf {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let found = fs::read_dir(repo.join(".claude/worktrees"))
            .ok()
            .and_then(|dir| dir.filter_map(Result::ok).map(|e| e.path()).next());
        if let Some(path) = found {
            return path;
        }
        assert!(Instant::now() < deadline, "no worktree");
        thread::sleep(Duration::from_millis(100));
    }
}

/// The space `fix-login`, its orchestrator started in its directory: the instance, the
/// orchestrator's run and its bridge.
fn orchestrated(flow: &Flow, spaces: &PrivateRoot) -> (App, Run, Bridge) {
    let (mut app, _) = flow.start();
    app.send_keys("C-c a O");
    answer(&mut app, "Describe the space:", "Fix login");
    app.wait_for("the orchestrator, recorded", |state| {
        space(state, ORCHESTRATOR).is_some_and(|s| s["orchestrator"].is_string())
    });
    let run = run_in(flow, &spaces.0.join(ORCHESTRATOR));
    let bridge = Bridge::start(flow, &run);
    (app, run, bridge)
}

/// The orchestrator starts its worker, run as `mode`, on the person's `y`: the worker's run.
/// Its rule is `end`, as a turn that ended well wakes no one by the default `failure` (ADR
/// 0302, as amended).
fn start_worker(flow: &Flow, app: &mut App, bridge: &mut Bridge, mode: &str) -> Run {
    start_worker_by(flow, app, bridge, (mode, Some("end")))
}

/// As [`start_worker`], with the rule `wake`, or the default one.
fn start_worker_by(
    flow: &Flow,
    app: &mut App,
    bridge: &mut Bridge,
    (mode, wake): (&str, Option<&str>),
) -> Run {
    let mut call = json!({
        "branch": "fix/login", "brief": "Fix the login error.", "repo": "repo", "name": WORKER,
        "mode": mode,
    });
    if let Some(wake) = wake {
        call["wake"] = json!(wake);
    }
    let id = bridge.call("start_worktree_session", call);
    agent_answer(app, bridge, "y");
    let (started, error) = bridge.result(id);
    assert!(!error, "{started}");
    let worker = run_in(flow, &worktree(&flow.repo));
    let native = worker.args.first().map(String::as_str) == Some("-p");
    assert_eq!(native, mode == "native", "{:?}", worker.args);
    worker
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_workers_end_is_typed_into_an_idle_tui_orchestrator_once_its_box_is_empty() {
    let spaces = PrivateRoot::new("space-wake-tui");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake("space-wake-tui", &config, FAKE);
    let (mut app, run, mut bridge) = orchestrated(&flow, &spaces);
    assert_ne!(run.args.first().map(String::as_str), Some("-p"), "a TUI");
    let width = row_width(&mut app);
    start_worker(&flow, &mut app, &mut bridge, "native");

    // Its turn ended with the person's draft in its box: the worker's end types nothing.
    show(
        &mut app,
        &flow,
        &run,
        &boxed("my draft", width),
        "\u{276f}\u{a0}my draft",
    );
    flow.scratch.write("work", b"");
    thread::sleep(Duration::from_secs(6));
    assert!(
        !read(&flow, &run).contains(PASTE),
        "{:?}",
        read(&flow, &run)
    );

    // The box empty: oso's one line, as it is, then, once the box shows it alone, one Enter.
    show(&mut app, &flow, &run, &boxed("", width), "\u{276f}");
    let typed = read_until(&flow, &run, |read| read.contains(END), "paste");
    assert_eq!(typed.matches(PASTE).count(), 1, "{typed:?}");
    let line = (typed.rsplit(PASTE).next())
        .and_then(|paste| paste.strip_suffix(END))
        .unwrap_or_else(|| panic!("{typed:?}"))
        .to_owned();
    assert!(line.starts_with(HEADER), "{line:?}");
    assert!(line.contains("proj: turn ended after 4s"), "{line:?}");
    assert!(!line.contains('\n') && line.len() <= 512, "{line:?}");
    let first = format!(
        "\u{276f}\u{a0}{}",
        line.chars().take(width).collect::<String>()
    );
    show(&mut app, &flow, &run, &boxed(&line, width), &first);
    let sent = read_until(
        &flow,
        &run,
        |read| read.ends_with(&format!("{END}\r")),
        "Enter",
    );
    assert_eq!(sent.matches('\r').count(), 1, "{sent:?}");
    app.wait_for("the send said", |state| {
        echo(state) == "Typed oso's wake into fix-login and sent it"
    });
    thread::sleep(Duration::from_secs(2));
    assert_eq!(read(&flow, &run), sent, "exactly one wake");

    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_tui_workers_turn_end_wakes_a_native_orchestrator() {
    let spaces = PrivateRoot::new("space-wake-tui-worker");
    let config = format!("\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake("space-wake-tui-worker", &config, FAKE);
    // Sessions run natively, unless a start says otherwise.
    let file = flow.scratch.path().join("config.toml");
    let written = fs::read_to_string(&file).unwrap();
    fs::write(&file, written.replace("mode = \"tui\"\n", "")).unwrap();
    let (mut app, run, mut bridge) = orchestrated(&flow, &spaces);
    assert_eq!(run.args.first().map(String::as_str), Some("-p"), "native");
    let worker = start_worker(&flow, &mut app, &mut bridge, "tui");
    select(&mut app, WORKER);

    // The worker's turn runs, then ends: the idle orchestrator is woken, once.
    turn(&mut app, &flow, &worker, WORKER);
    let sent = sent_until(&flow, 1);
    assert!(sent[0].contains(HEADER), "{sent:?}");
    assert!(sent[0].contains("proj: turn ended"), "{sent:?}");
    assert!(
        !sent[0].contains("turn ended after"),
        "a TUI worker has no time: {sent:?}"
    );
    thread::sleep(Duration::from_secs(2));
    assert_eq!(sent_until(&flow, 1).len(), 1, "exactly one wake");

    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// An orchestrator on its own native view, and a worker of its in `mode` with the default rule, which files a report.
fn with_a_report(test: &str, mode: &str) -> (Flow, PrivateRoot, App, Run, (Bridge, Bridge)) {
    let spaces = PrivateRoot::new(test);
    let config = format!("\n[spaces]\nroot = \"{}\"\n", spaces.0.display());
    let flow = Flow::with_fake(test, &config, FAKE);
    // Sessions run natively, unless a start says otherwise.
    let file = flow.scratch.path().join("config.toml");
    let written = fs::read_to_string(&file).unwrap();
    fs::write(&file, written.replace("mode = \"tui\"\n", "")).unwrap();
    let (mut app, _, mut bridge) = orchestrated(&flow, &spaces);
    let worker = start_worker_by(&flow, &mut app, &mut bridge, (mode, None));
    let mut own = Bridge::start(&flow, &worker);
    let report = json!({ "status": "done", "summary": "THE WORKERS WORDS", "commands": [] });
    let (filed, error) = own.tool_when_free("session_report", &report);
    assert!(!error, "{filed}");
    assert_eq!(filed["orchestrator_told"], true, "{filed}");
    (flow, spaces, app, worker, (bridge, own))
}

/// The person looks at the report from its row, which says so no more: their look is not the orchestrator's.
fn looked_at(app: &mut App) {
    let rows = |app: &mut App| {
        let rows = app.call("get-text", Some(json!({ "start_row": 0, "rows": 200 })));
        let rows = rows["rows"].as_array().expect("the rows").iter();
        rows.map(|row| row.as_str().expect("a row").to_owned())
            .collect::<Vec<_>>()
    };
    app.send_keys("C-c a o");
    app.wait_for("the list", |state| state["buffer"]["name"] == "*Spaces*");
    let listed = rows(app);
    let row = listed.iter().position(|row| row.contains("report 1"));
    point_at(
        app,
        row.unwrap_or_else(|| panic!("no word of it: {listed:?}")),
    );
    app.send_keys("v");
    app.wait_for("the report", |state| {
        state["buffer"]["name"] == "*report: proj*"
    });
    app.send_keys("q C-c a o");
    app.wait_for("the list again", |state| {
        state["buffer"]["name"] == "*Spaces*"
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while rows(app).iter().any(|row| row.contains("report 1")) {
        assert!(Instant::now() < deadline, "its row says so still");
        thread::sleep(Duration::from_millis(100));
    }
}

/// The one wake of a report, and the report as the orchestrator then reads it.
fn told_once(flow: &Flow, app: &mut App, orchestrator: &mut Bridge) {
    let sent = sent_until(flow, 1);
    assert!(sent[0].contains("proj: turn ended"), "{sent:?}");
    let left = "it left report 1: read it with session_report_read";
    assert!(sent[0].contains(left), "{sent:?}");
    assert!(!sent[0].contains("THE WORKERS WORDS"), "{sent:?}");
    let (read, error) =
        orchestrator.tool_when_free("session_report_read", &json!({ "session": WORKER }));
    assert!(!error, "{read}");
    assert_eq!(read["worker"]["summary"], "THE WORKERS WORDS", "{read}");
    thread::sleep(Duration::from_secs(2));
    assert_eq!(sent_until(flow, 1).len(), 1, "exactly one wake");

    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_native_workers_report_wakes_its_orchestrator_once_as_its_turn_ends() {
    let (flow, _spaces, mut app, _, (mut bridge, _own)) =
        with_a_report("space-wake-report", "native");
    // Filed, but its turn runs on: nothing is told yet.
    thread::sleep(Duration::from_secs(2));
    assert!(sent_until(&flow, 0).is_empty());
    looked_at(&mut app);
    flow.scratch.write("work", b"");
    told_once(&flow, &mut app, &mut bridge);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_tui_workers_report_wakes_its_orchestrator_once_as_its_turn_ends() {
    let (flow, _spaces, mut app, worker, (mut bridge, _own)) =
        with_a_report("space-wake-report-tui", "tui");
    let brief = worker
        .args
        .iter()
        .find(|arg| arg.contains("session_report,"));
    let brief = brief.expect("the brief asks for a report");
    assert!(
        brief.contains("then end your turn: oso tells fix-login."),
        "{brief}"
    );
    select(&mut app, WORKER);
    turn(&mut app, &flow, &worker, WORKER);
    told_once(&flow, &mut app, &mut bridge);
}
