//! A turn's end is told once, whoever runs (ADR 0312, "An end already told, as amended"): a
//! worker's turn that ended before `oso-restart` wakes its orchestrator once and not again after
//! it, and its session stays done; one that ends while no oso runs wakes it, once; and what the
//! host replays of a finished turn shows once, whether its transcript has it or not.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets.

use std::thread;
use std::time::Duration;

use serde_json::Value;

use super::super::super::harness::App;
use super::super::super::spaces::PrivateRoot;
use super::super::super::worktrees::Flow;
use super::hosted::{self, Hosted, gone_within, show_session, shows};
use super::joined;
use super::wakes::{self, ORCHESTRATOR, WORKER, flow_of, orchestrated, select, start_worker};

/// How long a wake told again has to show. It shows as the hosts are attached: that it waits
/// out the minute after the wake before it is said too.
const AGAIN: Duration = Duration::from_secs(5);

/// The wakes' fake, whose worker's stream is as the CLI's: each line has its uuid, a request is
/// said as it goes, and the brief is replayed.
fn fake() -> String {
    let fake = wakes::FAKE;
    let ends = r#"  printf '{"type":"result","subtype":"success","duration_ms":4000}\n'"#;
    let read = r#"  while [ ! -f "$dir/work" ]; do"#;
    let begun = format!(
        r#"  printf '{{"type":"system","subtype":"status","status":"requesting","uuid":"r1"}}\n'
  printf '%s\n' "$first" | sed 's/^{{/{{"uuid":"u1","isReplay":true,/'
{read}"#
    );
    let ended = ends.replace(r#""duration_ms""#, r#""uuid":"e1","duration_ms""#);
    let with = fake.replacen(read, &begun, 1).replacen(ends, &ended, 1);
    assert!(with.contains(r#""uuid":"e1""#) && with.contains("requesting"));
    with
}

/// The state `*Spaces*` gives session `name`.
fn state_of(state: &Value, name: &str) -> Option<String> {
    (state["sessions"]["sessions"].as_array()?.iter())
        .find(|session| session["name"] == name)
        .and_then(|session| Some(session["state"].as_str()?.to_owned()))
}

/// Waits until the worker is done.
fn worker_is_done(app: &mut App) {
    app.wait_for("the worker done", |state| {
        state_of(state, WORKER).as_deref() == Some("done")
    });
}

/// For [`AGAIN`], no wake waits for the orchestrator, whose transcript `app` shows; the worker is
/// done still, as nobody saw it.
fn nothing_is_told(app: &mut App) {
    let since = std::time::Instant::now();
    while since.elapsed() < AGAIN {
        let shown = joined(&app.state());
        assert!(!shown.contains("d drops it"), "a wake waits:\n{shown}");
        thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(state_of(&app.state(), WORKER).as_deref(), Some("done"));
}

/// The instance `oso-restart` starts in place of `old`, once the sessions run in it. `gone` keeps
/// `old`, whose log the new one writes to: it must go after it.
pub(super) fn restarted(flow: &Flow, mut old: App, gone: &mut Vec<App>) -> App {
    let before = flow.runtime.instances();
    (old.run_command("oso-restart", None)).expect("oso-restart runs");
    let mut new = App::started_by_a_restart_in(flow.runtime.path(), &before);
    if gone.is_empty() {
        assert!(old.wait_for_exit().success(), "the instance going exits");
    } else {
        // A restart started it, not the harness.
        let pid = old.pid();
        assert!(
            gone_within(pid, Duration::from_secs(20)),
            "{pid} going exits"
        );
    }
    gone.push(old);
    new.wait_until_ready();
    new.wait_for("the sessions, attached", |state| {
        let runs = |name| state_of(state, name).is_some_and(|state| state != "stopped");
        runs(WORKER) && runs("fix-login")
    });
    new
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_ended_turn_is_told_once_over_two_restarts() {
    let spaces = PrivateRoot::new("native-told-once");
    let flow = flow_of("native-told-once", &spaces, "", &fake());
    let mut gone = Vec::new();
    let (mut app, mut bridge) = orchestrated(&flow, &spaces);
    start_worker(&flow, &mut app, &mut bridge);
    flow.scratch.write("work", b"");
    let told = wakes::sent_until(&flow, 1);
    assert!(told[0].contains("proj: turn ended after 4s"), "{told:?}");
    worker_is_done(&mut app);

    for _ in 0..2 {
        app = restarted(&flow, app, &mut gone);
        select(&mut app, ORCHESTRATOR);
        nothing_is_told(&mut app);
    }
    assert_eq!(wakes::sent(&flow).len(), 1, "one wake in all");
    flow.scratch.write("go", b"0");
    let _ = app.exchange("exit", None);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_turn_that_ends_while_no_oso_runs_wakes_once() {
    let spaces = PrivateRoot::new("native-told-gap");
    let flow = flow_of("native-told-gap", &spaces, "", &fake());
    let mut gone = Vec::new();
    let (mut app, mut bridge) = orchestrated(&flow, &spaces);
    start_worker(&flow, &mut app, &mut bridge);
    app.wait_for("the worker's turn", |state| {
        state_of(state, WORKER).as_deref() == Some("working")
    });
    app.crash();
    flow.scratch.write("work", b"");
    // The fake's last line is printed at once after this one's.
    thread::sleep(Duration::from_secs(1));

    let mut next = flow.start_again();
    let told = wakes::sent_until(&flow, 1);
    assert!(told[0].contains("proj: turn ended after 4s"), "{told:?}");
    worker_is_done(&mut next);

    let mut last = restarted(&flow, next, &mut gone);
    select(&mut last, ORCHESTRATOR);
    nothing_is_told(&mut last);
    assert_eq!(wakes::sent(&flow).len(), 1, "one wake in all");
    flow.scratch.write("go", b"0");
    let _ = last.exchange("exit", None);
}

/// The hosted fake, which says each request and gives its first turn's result a uuid, as the CLI
/// does.
fn finished() -> String {
    let result = r#"{"type":"result","subtype":"success","duration_ms":900}"#;
    let init = r#"        printf '%s\n' '{"type":"system","subtype":"init""#;
    let fake = hosted::FAKE
        .replacen(result, &result.replace(r#""duration"#, r#""uuid":"e1","duration"#), 1)
        .replacen(
            init,
            &format!(
                "        printf '%s\\n' '{{\"type\":\"system\",\"subtype\":\"status\",\"status\":\"requesting\",\"uuid\":\"r1\"}}'\n{init}"
            ),
            1,
        );
    assert!(fake.contains(r#""uuid":"e1""#) && fake.contains("requesting"));
    fake
}

/// The fake's whole first turn, as its transcript has it: both halves are one reply's here.
const WHOLE: &str = r#"[{"type":"text","text":"First half."}]"#;

/// What the transcript holds of a finished turn as oso restarts.
#[derive(Clone, Copy, Debug)]
enum Transcript {
    /// The person's message and the reply's first half: its second is not written yet.
    Behind,
    /// The person's message alone.
    MessageOnly,
    Missing,
}

/// A finished turn, its transcript as `has` says, over `oso-restart`: the message and both halves
/// show once each, and the session is as it was.
fn a_finished_turn_shows_once(name: &str, has: Transcript) {
    let hosted = Hosted::with(name, &finished());
    let mut old = hosted.start(&[]);
    let pid = hosted.start_session_with(&mut old, "Paint the door");
    shows(&mut old, "First half.");
    let id = super::restart::session_id(&hosted.flow);
    match has {
        Transcript::Behind => hosted.transcript_of(&id, "Paint the door", Some(WHOLE)),
        Transcript::MessageOnly => hosted.transcript_of(&id, "Paint the door", None),
        Transcript::Missing => {}
    }
    hosted.owned_by(&old);
    hosted.go();
    hosted::turn_ends(&mut old);
    let before = hosted.flow.runtime.instances();
    (old.run_command("oso-restart", None)).expect("oso-restart runs");
    let mut new = App::started_by_a_restart_in(hosted.flow.runtime.path(), &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    show_session(&mut new);
    shows(&mut new, "Second half.");
    // Whatever was to be drawn twice is by then.
    thread::sleep(Duration::from_secs(1));
    let shown = shows(&mut new, "Second half.");
    for said in ["Paint the door", "First half.", "Second half."] {
        assert_eq!(shown.matches(said).count(), 1, "{has:?}, {said}:\n{shown}");
    }
    assert!(
        !gone_within(pid, Duration::from_millis(300)),
        "its claude {pid} ended"
    );
    assert!(!hosted.started_again(), "a second process");
    let _ = new.exchange("exit", None);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_finished_turn_shows_once_with_its_transcript_behind() {
    a_finished_turn_shows_once("hosted-told-behind", Transcript::Behind);
    a_finished_turn_shows_once("hosted-told-message", Transcript::MessageOnly);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_finished_turn_shows_once_with_no_transcript() {
    a_finished_turn_shows_once("hosted-told-missing", Transcript::Missing);
}
