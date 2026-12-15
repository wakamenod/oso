//! An idle native session carried over a real `oso-restart` with its running `claude -p`
//! (ADR 0281, step 5b): the instance going pauses its stream, exports it and hands its pipes
//! over, and the new instance takes them. Its process goes on: the same one, still running, and
//! no second start; the next message goes to it, and its answer is drawn; the transcript the
//! CLI wrote is drawn again before the note that says it was carried.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::fs;
use std::time::{Duration, Instant};

use super::super::super::harness::{App, sockets};
use super::super::super::spaces::trust_restricted;
use super::modes::{MODES_FAKE, send};
use super::restart::session_id;
use super::{Flow, in_composer, text};

/// [`MODES_FAKE`], which writes its process id to `pid.N` too.
fn fake() -> String {
    let fake = MODES_FAKE.replacen("tier=", "echo $$ > \"$dir/pid.$n\"\ntier=", 1);
    assert_ne!(fake, MODES_FAKE, "the fake says its process id");
    fake
}

/// Writes session `id`'s transcript as the CLI writes it, under the flow's home: the person's
/// message and the reply the fake gave it.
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
        r#"{{"parentUuid":"u1","isSidechain":false,"cwd":{cwd},"sessionId":"{id}","type":"assistant","message":{{"id":"m11","role":"assistant","content":[{{"type":"text","text":"reply 1.1"}}]}},"uuid":"a1"}}"#
    );
    fs::write(
        dir.join(format!("{id}.jsonl")),
        format!("{user}\n{reply}\n"),
    )
    .unwrap();
}

/// Waits until `app`'s transcript, selected, says every one of `rows`; else fails with what
/// it said.
fn transcript_shows(app: &mut App, rows: &[&str]) {
    let since = Instant::now();
    loop {
        let state = app.state();
        let text = text(&state);
        let shown = state["buffer"]["name"] == "*claude: proj*";
        if shown && rows.iter().all(|row| text.contains(row)) {
            return;
        }
        assert!(
            since.elapsed() < Duration::from_secs(30),
            "no {rows:?} in {}:\n{text}",
            state["buffer"]["name"]
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_idle_session_goes_on_in_the_new_instance_with_its_own_process() {
    let flow = Flow::with("native-carried-idle", &fake(), "").without_hosts();
    flow.scratch.write("tier", b"2");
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
    assert_eq!(flow.wait_for_file("sent.1.1").trim(), "one");
    let pid: u32 = flow.wait_for_file("pid.1").trim().parse().unwrap();
    let id = session_id(&flow);
    transcript(&flow, &id);
    old.send_keys("C-c C-o");
    transcript_shows(&mut old, &["reply 1.1"]);

    let before = sockets();
    old.run_command("oso-restart", None)
        .expect("oso-restart runs");
    let mut new = App::started_by_a_restart(&before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();

    // The transcript is drawn again, then the note; the process runs on, and none started.
    new.wait_for("the session shown again", |state| {
        state["buffer"]["name"] == "*claude: proj*" || in_composer(state)
    });
    if in_composer(&new.state()) {
        new.send_keys("C-c C-o");
    }
    transcript_shows(&mut new, &["one", "reply 1.1", "Carried over oso-restart."]);
    let started = oso_platform::process::start_time(pid).unwrap();
    assert!(started.is_some(), "the carried process {pid} runs");
    assert!(
        !flow.scratch.path().join("run.2").exists(),
        "a second process"
    );

    // The next message goes to the same process, and its answer is drawn.
    new.send_keys("i");
    new.wait_for("the composer", in_composer);
    send(&mut new, "two");
    assert_eq!(flow.wait_for_file("sent.1.2").trim(), "two");
    new.send_keys("C-c C-o");
    transcript_shows(&mut new, &["reply 1.1", "reply 1.2"]);
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(1) {
        assert!(
            !flow.scratch.path().join("run.2").exists(),
            "a second process"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = new.exchange("exit", None);
}
