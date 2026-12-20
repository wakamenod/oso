//! What the hosted flows share (ADR 0312, steps 7a and 7b): a native session through its host,
//! as `[sessions] host` is on unless set, in the native flow's runtime directory, and a fake
//! `claude -p`
//! whose first turn prints its first half and waits for the flow's word before the rest; a
//! flow may give a fake of its own.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.
//! Only the harness's own instances are killed, and only hosts proven in the flow's own
//! runtime directory are signalled (`session_hosts`).

use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::super::super::harness::App;
use super::super::super::session_hosts::Host;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::modes::send;
use super::restart::session_id;
use super::{Flow, in_composer, text};

/// The fake: its arguments in `run.N`, its process ID in `pid.N`, what it read in `in.N`. Its
/// lines carry the uuids its transcript has, as the CLI's do, by which a replay is matched, and
/// it echoes each message it takes, as `--replay-user-messages` has the CLI do. Its first turn
/// prints its first half, waits for `go`, then prints the rest and ends; a later turn answers at
/// once. `initialize` is refused, so that no request of oso's waits.
pub(super) const FAKE: &str = r#"#!/bin/sh
dir='DIR'
n=$(ls "$dir" | grep -c '^run\.')
n=$((n+1))
for a in "$@"; do printf 'arg %s\n' "$a"; done > "$dir/tmp.$n"
mv "$dir/tmp.$n" "$dir/run.$n"
echo $$ > "$dir/pid.$n"
turns=0
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$dir/in.$n"
  case "$line" in
    *'"control_request"'*)
      id=$(printf '%s\n' "$line" | sed 's/.*"request_id":"\([^"]*\)".*/\1/')
      printf '{"type":"control_response","response":{"subtype":"error","request_id":"%s","error":"unsupported"}}\n' "$id" ;;
    *'"type":"user"'*)
      turns=$((turns+1))
      if [ "$turns" = 1 ]; then
        printf '%s\n' '{"type":"system","subtype":"init","cwd":"/w","session_id":"s","permissionMode":"default","capabilities":[]}'
        printf '%s\n' "$line" | sed "s/^{/{\"uuid\":\"u$turns\",\"isReplay\":true,/"
        printf '%s\n' '{"type":"assistant","uuid":"a1","message":{"id":"m1","content":[{"type":"text","text":"First half."}]}}'
        while [ ! -f "$dir/go" ]; do sleep 0.1; done
        printf '%s\n' '{"type":"assistant","uuid":"a2","message":{"id":"m2","content":[{"type":"text","text":"Second half."}]}}'
        printf '%s\n' '{"type":"result","subtype":"success","duration_ms":900}'
      else
        printf '%s\n' "$line" | sed "s/^{/{\"uuid\":\"u$turns\",\"isReplay\":true,/"
        printf '{"type":"assistant","uuid":"a%s","message":{"id":"m%s","content":[{"type":"text","text":"Answered turn %s."}]}}\n' "$((turns+1))" "$((turns+1))" "$turns"
        printf '%s\n' '{"type":"result","subtype":"success","duration_ms":100}'
      fi ;;
  esac
done
"#;

/// The session's buffer.
pub(super) const SESSION: &str = "*claude: proj*";

/// A hosted flow: the native flow's scratch, project, fake and runtime directory, its sessions
/// through their hosts.
pub(super) struct Hosted {
    pub(super) flow: Flow,
}

/// The hosted fake, whose first turn, once it printed its second half, waits for `end` before
/// its result: until then the turn is under way and not folded, so all it drew shows.
pub(super) fn held_to_its_end() -> String {
    let result =
        r#"        printf '%s\n' '{"type":"result","subtype":"success","duration_ms":900}'"#;
    let held = format!("        while [ ! -f \"$dir/end\" ]; do sleep 0.1; done\n{result}");
    let fake = FAKE.replacen(result, &held, 1);
    assert_ne!(fake, FAKE, "the first turn's end waits");
    fake
}

/// What the fake's first turn prints first, as its transcript has it.
pub(super) const HALF: &str = r#"[{"type":"text","text":"First half."}]"#;

impl Hosted {
    pub(super) fn new(test: &str) -> Self {
        Self::with(test, FAKE)
    }

    /// As [`Hosted::new`], with the fake `fake`.
    pub(super) fn with(test: &str, fake: &str) -> Self {
        let flow = Flow::with(test, fake, "");
        fs::create_dir_all(flow.scratch.path().join("home")).unwrap();
        Self { flow }
    }

    /// An instance on the flow's state directory, with `more` set, once ready.
    pub(super) fn start(&self, more: &[(&str, &OsStr)]) -> App {
        let home = self.flow.scratch.path().join("home");
        let mut set = vec![("HOME", home.as_os_str()), self.flow.runtime.variable()];
        set.extend_from_slice(more);
        let mut app = App::start_with_config_and_env(&self.flow.project, &self.flow.config, &set);
        app.wait_until_ready();
        app
    }

    /// Starts a session in `app` and its first turn, which prints its first half and waits:
    /// its process ID, once its host has it.
    pub(super) fn start_turn(&self, app: &mut App) -> u32 {
        let pid = self.start_session(app);
        shows(app, "First half.");
        let id = session_id(&self.flow);
        self.transcript(&id, Some(HALF));
        self.owned_by(app);
        pid
    }

    /// Starts a session in `app` and sends `one`: the fake's process ID.
    pub(super) fn start_session(&self, app: &mut App) -> u32 {
        self.start_session_with(app, "one")
    }

    /// Starts a session in `app` and sends `message`: the fake's process ID.
    pub(super) fn start_session_with(&self, app: &mut App, message: &str) -> u32 {
        app.open_file(&self.flow.project.join("notes.md"));
        trust_restricted(app, "proj");
        app.wait_for("the project trusted", |state| {
            !state["modeline"]
                .as_str()
                .unwrap_or("")
                .contains("restricted")
        });
        app.run_command("claude", None).unwrap();
        app.wait_for("the composer", in_composer);
        send(app, message);
        self.flow.wait_for_file("pid.1").trim().parse().unwrap()
    }

    /// Waits until the flow's one host is `app`'s, its `claude` running.
    pub(super) fn owned_by(&self, app: &App) {
        self.flow.runtime.wait_for_hosts(
            "the session's host, owned",
            |hosts| matches!(hosts, [host] if host.owner == Some(app.pid()) && host.about.ends_with("claude running")),
        );
    }

    /// The flow's one host, proven.
    pub(super) fn host(&self) -> Host {
        let hosts = (self.flow.runtime).wait_for_hosts("one host", |hosts| hosts.len() == 1);
        hosts[0].clone()
    }

    /// Lets the fake's first turn go on.
    pub(super) fn go(&self) {
        self.flow.scratch.write("go", b"");
    }

    /// Lets the turn of a fake from [`held_to_its_end`] end.
    pub(super) fn end(&self) {
        self.flow.scratch.write("end", b"");
    }

    /// Writes session `id`'s transcript as the CLI writes it, under the flow's home: the
    /// person's message, then the reply the fake printed, `m1` with `content`, if it printed
    /// one yet.
    pub(super) fn transcript(&self, id: &str, content: Option<&str>) {
        self.transcript_of(id, "one", content);
    }

    /// As [`Hosted::transcript`], the person's message `message`.
    pub(super) fn transcript_of(&self, id: &str, message: &str, content: Option<&str>) {
        self.transcript_in(&self.flow.project, id, message, content);
    }

    /// As [`Hosted::transcript_of`], of a session in `project`.
    pub(super) fn transcript_in(
        &self,
        project: &Path,
        id: &str,
        message: &str,
        content: Option<&str>,
    ) {
        let project = fs::canonicalize(project).unwrap();
        let slug: String = (project.to_string_lossy().chars())
            .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
            .collect();
        let dir = (self.flow.scratch.path())
            .join("home/.claude/projects")
            .join(slug);
        fs::create_dir_all(&dir).unwrap();
        // In the CLI's order of keys: its reader takes no line of `json!`'s, whose keys are sorted.
        let cwd = serde_json::to_string(&project).unwrap();
        let message = serde_json::to_string(message).unwrap();
        let user = format!(
            r#"{{"parentUuid":null,"isSidechain":false,"promptSource":"sdk","cwd":{cwd},"sessionId":"{id}","type":"user","message":{{"role":"user","content":{message}}},"uuid":"u1"}}"#
        );
        let mut lines = format!("{user}\n");
        if let Some(content) = content {
            lines.push_str(&format!(
                r#"{{"parentUuid":"u1","isSidechain":false,"cwd":{cwd},"sessionId":"{id}","type":"assistant","message":{{"id":"m1","role":"assistant","content":{content}}},"uuid":"a1"}}"#
            ));
            lines.push('\n');
        }
        fs::write(dir.join(format!("{id}.jsonl")), lines).unwrap();
    }

    /// Waits until the fake's first run has read a line with `what`, and returns it.
    pub(super) fn read_with(&self, what: &str) -> String {
        let since = Instant::now();
        loop {
            let read =
                (fs::read_to_string(self.flow.scratch.path().join("in.1"))).unwrap_or_default();
            if let Some(line) = read.lines().find(|line| line.contains(what)) {
                return line.to_owned();
            }
            assert!(since.elapsed() < Duration::from_secs(20), "no {what} read");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Whether the fake was started more than once.
    pub(super) fn started_again(&self) -> bool {
        self.flow.scratch.path().join("run.2").exists()
    }
}

/// Shows the session's transcript in `app`'s selected window.
pub(super) fn show_session(app: &mut App) {
    app.send_keys("C-x b");
    app.send_keys(&keys(SESSION));
    app.send_keys("RET");
    app.wait_for("the session's buffer", |state| {
        state["buffer"]["name"] == SESSION
    });
}

/// Waits until `app`'s transcript, selected, says `row`; else fails with what it said.
pub(super) fn shows(app: &mut App, row: &str) -> String {
    if in_composer(&app.state()) {
        app.send_keys("C-c C-o");
    }
    let since = Instant::now();
    loop {
        let state = app.state();
        let text = text(&state);
        if state["buffer"]["name"] == SESSION && text.contains(row) {
            return text;
        }
        assert!(
            since.elapsed() < Duration::from_secs(30),
            "no {row:?} in {}:\n{text}",
            state["buffer"]["name"]
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Waits until the row above `app`'s composer says that a turn of the fake's ended, and the time its
/// result gave: the transcript of an answer without tools says neither (ADR 0327).
pub(super) fn turn_ends(app: &mut App) {
    app.wait_for("the turn's end and its time", |state| {
        (state["composer"]["doing"].as_str()).is_some_and(|does| does.starts_with("done 900 ms"))
    });
}

/// Waits until the echo area says something with `what`.
pub(super) fn echo_says(app: &mut App, what: &str) {
    app.wait_for(&format!("the echo saying {what:?}"), |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains(what))
    });
}

/// Shows `*Session Hosts*` in `app`, filled, and puts point on the row of host `pid`: its text.
pub(super) fn host_row(app: &mut App, pid: u32) -> String {
    app.send_keys(&format!("M-x {} RET", keys("session-hosts")));
    let pid = format!("{pid:>7}  ");
    let state = app.wait_for("the host's row", |state| {
        state["buffer"]["name"] == "*Session Hosts*"
            && rows(state).iter().any(|row| row.starts_with(&pid))
    });
    let rows = rows(&state);
    let at = rows.iter().position(|row| row.starts_with(&pid)).unwrap();
    app.send_keys("M-<");
    for _ in 0..at {
        app.send_keys("n");
    }
    app.wait_for("point on the host's row", |state| {
        state["cursor"]["row"] == at
    });
    rows[at].clone()
}

fn rows(state: &Value) -> Vec<String> {
    (state["text"]["rows"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// Whether process `pid` has gone within `within`: looked at once at least, so that none is
/// whether it has gone now.
pub(super) fn gone_within(pid: u32, within: Duration) -> bool {
    let since = Instant::now();
    loop {
        if matches!(oso_platform::process::start_time(pid), Ok(None)) {
            return true;
        }
        if since.elapsed() >= within {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
