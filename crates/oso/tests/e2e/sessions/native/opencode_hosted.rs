//! A session on opencode in its host (ADR 0341, step 7.4): what the next oso finds after a crash and after
//! `oso-restart`, and a resume that a host holds back; with the fake ACP agent and its plugin in their place.
//!
//! Must not depend on: the app's internals; this drives real instances over their sockets. It signals only
//! hosts proven in the flow's own runtime directory.

use std::ffi::OsStr;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use oso_platform::control::{ControlDir, Socket};
use serde_json::{Value, json};

use super::super::super::harness::{App, emergency_dir, output_of, process_exists};
use super::super::super::session_hosts::Host;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::{asks as prompt_of, keys};
use super::hosted::gone_within;
use super::modes::modeline;
use super::opencode::{CONVERSATION, begun_with, read, update};
use super::opencode_requests::{answers, asks, chose, shell};
use super::opencode_restart::{ENDS, WATCHED, exit, never_two, resumable, set_up, show, shows};
use super::opencode_resume::line;
use super::opencode_turns::says;
use super::past::whole;
use super::request::{allow, go, request};
use super::{Flow, MESSAGE, in_composer, text};

/// The branch of the worktree a first message is for.
const BRANCH: &str = "first-work";

/// How the oso before goes.
#[derive(Clone, Copy)]
pub(super) enum Goes {
    Crash,
    Restart,
}

/// A reply `id` of the agent's.
pub(super) fn said(id: &str, words: &str) -> Value {
    let content = json!({ "type": "text", "text": words });
    update(&json!({
        "sessionUpdate": "agent_message_chunk", "messageId": id, "content": content,
    }))
}

/// A session whose agent does `turn` for the first message, written and not sent. Its plugin connects again.
fn written(test: &str, turn: &Value) -> (Flow, App) {
    let mut script = resumable();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.retain(|rule| rule["method"] != "session/prompt" || rule["nth"] != 1);
    rules.insert(
        0,
        json!({ "method": "session/prompt", "nth": 1, "do": turn }),
    );
    let (flow, mut app) = begun_with(test, &script, &WATCHED.replace("RUN", ENDS), "");
    flow.scratch.write("again", b"");
    app.send_keys(&keys(MESSAGE));
    (flow, app)
}

/// [`written`], and sent to an opencode whose plugin stands; the turn runs once it was read.
pub(super) fn at_work(test: &str, turn: &Value) -> (Flow, App) {
    let (flow, mut app) = written(test, turn);
    flow.scratch.write("plug", b"");
    app.send_keys("C-c C-c");
    app.wait_for("the message", |_| !read(&flow, "session/prompt").is_empty());
    let running = json!([CONVERSATION]).to_string();
    flow.scratch.write("running", running.as_bytes());
    app.send_keys("C-c C-o");
    (flow, app)
}

/// An instance on the flow's state directory.
pub(super) fn another(flow: &Flow) -> App {
    another_with(flow, &[])
}

/// [`another`], with `env` set too.
pub(super) fn another_with(flow: &Flow, env: &[(&str, &OsStr)]) -> App {
    let home = flow.scratch.path().join("home");
    let mut set = vec![("HOME", home.as_os_str()), flow.runtime.variable()];
    set.extend(env);
    let mut app = App::start_with_config_and_env(&flow.project, &flow.config, &set);
    app.wait_until_ready();
    app
}

/// The oso after `old`, which `goes` so, the session shown. After a restart the old one comes first: it is dropped
/// last, as its log ends only with the new one, which has it too.
pub(super) fn next(flow: &Flow, old: App, goes: Goes) -> (Option<App>, App) {
    let (old, mut new) = after(flow, old, goes);
    show(&mut new);
    (old, new)
}

/// [`next`], what it shows left as it is.
fn after(flow: &Flow, mut old: App, goes: Goes) -> (Option<App>, App) {
    match goes {
        Goes::Crash => {
            old.crash();
            (None, another(flow))
        }
        Goes::Restart => {
            let before = flow.runtime.instances();
            old.run_command("oso-restart", None).unwrap();
            let mut new = App::started_by_a_restart_in(flow.runtime.path(), &before);
            assert!(old.wait_for_exit().success(), "the instance going exits");
            new.wait_until_ready();
            (Some(old), new)
        }
    }
}

/// That the plugin of the flow's opencode was taken once, which its next connection says anew.
pub(super) struct Plugged(PathBuf);

/// Waits until the plugin says that oso took it, and forgets that.
pub(super) fn plugged(flow: &Flow) -> Plugged {
    assert!(flow.wait_for_file("plugged").starts_with("true"));
    let file = flow.scratch.path().join("plugged");
    fs::remove_file(&file).unwrap();
    Plugged(file)
}

impl Plugged {
    /// Waits until the oso after took the plugin too.
    pub(super) fn again(&self, app: &mut App) {
        app.wait_for("the plugin, taken again", |_| {
            fs::read_to_string(&self.0).is_ok_and(|said| said.starts_with("true"))
        });
    }
}

/// Ends `app`, which a restart may have started.
pub(super) fn exits(mut app: App) {
    let pid = app.pid();
    let _ = app.exchange("exit", None);
    assert!(gone_within(pid, Duration::from_secs(30)), "{pid} runs on");
}

/// The flow's one host.
pub(super) fn host(flow: &Flow) -> Host {
    let hosts = (flow.runtime).wait_for_hosts("one host", |hosts| hosts.len() == 1);
    hosts[0].clone()
}

/// The process of the session's first opencode.
pub(super) fn opencode(flow: &Flow) -> u32 {
    let pids = fs::read_to_string(flow.scratch.path().join("pids")).unwrap();
    pids.lines().next().unwrap().parse().unwrap()
}

/// Waits until the record of sessions names opencode's conversation, which oso writes a moment after opencode opened
/// it: what an oso after a crash knows of the session. Where the record is, and how it names it.
pub(super) fn conversation_recorded(flow: &Flow, app: &mut App) -> (PathBuf, String) {
    let state = emergency_dir(&flow.project);
    let record = state.parent().unwrap().join("sessions");
    let named = format!(r#""conversation":"{CONVERSATION}","#);
    app.wait_for("the record written", |_| {
        fs::read_to_string(&record).is_ok_and(|text| text.contains(&named))
    });
    (record, named)
}

/// What the command that waits over a restart shows (ADR 0374).
const KEPT: &str = "! echo kept";

/// (a) The turn goes on in the same process, and each part of it shows once. Over a restart, so does a shell
/// command's output, whose row keeps its place above a later message.
fn a_turn_goes_on(test: &str, goes: Goes) {
    let turn = json!([
        said("m1", "First half."),
        { "wait_for": "go-on" },
        said("m2", "Second half."),
        { "wait_for": "end" },
        { "reply": { "stopReason": "end_turn" } },
    ]);
    let (flow, mut old) = at_work(test, &turn);
    shows(&mut old, "First half.");
    let keeps = matches!(goes, Goes::Restart);
    if keeps {
        old.send_keys("i");
        old.wait_for("the composer", in_composer);
        old.send_keys(&keys(KEPT));
        old.send_keys("C-c C-c");
        old.wait_for("an empty composer", |state| {
            in_composer(state) && text(state).is_empty()
        });
        old.send_keys("C-c C-o");
        shows(&mut old, "goes next");
    }
    let plugged = plugged(&flow);
    let (_old, mut new) = next(&flow, old, goes);
    shows(&mut new, "First half.");
    plugged.again(&mut new);
    flow.scratch.write("go-on", b"");
    // While it runs: its end may fold what it drew.
    let shown = shows(&mut new, "Second half.");
    for once in [MESSAGE, "First half.", "Second half."] {
        assert_eq!(shown.matches(once).count(), 1, "{once}: {shown}");
    }
    assert!(!shown.contains("Stopped."), "it runs: {shown}");
    flow.scratch.write("end", b"");
    says(&flow, 1, CONVERSATION, "succeeded");
    new.wait_for("the turn's end", |state| super::tracked(state) != "working");
    never_two(&flow, 1);
    assert_eq!(read(&flow, "session/prompt").len(), 1);
    assert_eq!(read(&flow, "session/load"), Vec::<Value>::new());
    // The session takes the next message.
    fs::remove_file(flow.scratch.path().join("running")).unwrap();
    new.send_keys("i");
    new.wait_for("the composer", in_composer);
    new.send_keys(&keys("two"));
    if keeps {
        new.wait_for("what goes with it", |state| {
            (state["composer"]["goes"].as_str()).is_some_and(|goes| goes.contains("goes with it"))
        });
    }
    new.send_keys("C-c C-c");
    new.wait_for("the second message", |_| {
        read(&flow, "session/prompt").len() == 2
    });
    if keeps {
        let sent = read(&flow, "session/prompt")[1].to_string();
        assert!(sent.contains("kept"), "{sent}");
        new.send_keys("C-c C-o");
        new.wait_for("the transcript", |state| text(state).contains("two"));
        let shown = whole(&mut new);
        let row = shown.find(KEPT).expect("the command's row");
        let message = shown.find("two").expect("the second message");
        assert!(row < message, "it keeps its place: {shown}");
    }
    exits(new);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_turn_on_opencode_goes_on_after_a_crash() {
    a_turn_goes_on("ochost-turn-crash", Goes::Crash);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_turn_on_opencode_goes_on_over_a_restart() {
    a_turn_goes_on("ochost-turn-restart", Goes::Restart);
}

/// (b) What opencode asked is asked again, and the answer given there reaches it, once.
fn a_request_waits(test: &str, goes: Goes) {
    let then = json!([{ "answer": chose("once"),
        "do": [said("m1", "It ran."), { "reply": { "stopReason": "end_turn" } }] }]);
    let (flow, mut old) = at_work(test, &json!([asks("c1", &shell("echo one"), &then)]));
    request(&mut old, "the request");
    let (_old, mut new) = next(&flow, old, goes);
    request(&mut new, "the request, again");
    assert_eq!(answers(&flow), Vec::<Value>::new());
    go(&mut new);
    allow(&mut new);
    new.wait_for("the answer", |_| answers(&flow).len() == 1);
    assert_eq!(answers(&flow)[0]["result"], chose("once")["result"]);
    never_two(&flow, 1);
    exits(new);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_request_of_opencodes_is_answered_after_a_crash() {
    a_request_waits("ochost-ask-crash", Goes::Crash);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_request_of_opencodes_is_answered_over_a_restart() {
    a_request_waits("ochost-ask-restart", Goes::Restart);
}

/// (c) A worktree's session, whose first message is its brief: what the host keeps until it goes. Its opencode does
/// what `script` says, was asked `asked` times for the session, and its plugin has not connected.
fn briefed(test: &str, script: &Value, asked: usize) -> (Flow, App) {
    let flow = Flow::new(test);
    let ours = set_up(&flow, ENDS);
    let config = fs::read_to_string(&flow.config).unwrap();
    fs::write(&flow.config, config + "driver = \"opencode\"\n" + &ours).unwrap();
    fs::remove_file(flow.scratch.path().join("plug")).unwrap();
    (flow.scratch).write("script.json", script.to_string().as_bytes());
    flow.scratch.write("again", b"");
    let project = flow.project.to_str().expect("a path in UTF-8");
    for args in [
        &["add", "notes.md"][..],
        &["commit", "-q", "--no-gpg-sign", "-m", "base"],
    ] {
        let set = [
            "-C",
            project,
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "user.name=e2e",
            "-c",
            "user.email=e2e@example.invalid",
        ];
        output_of("git", &[&set[..], args].concat()).expect("git runs");
    }
    let mut app = flow.start();
    app.open_file(&flow.project.join("notes.md"));
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        !modeline(state).contains("restricted")
    });
    app.send_keys("C-c a w");
    app.wait_for("the branch prompt", |state| {
        prompt_of(state).is_some_and(|prompt| prompt.starts_with("Worktree branch"))
    });
    app.send_keys(&format!("{} RET", keys(BRANCH)));
    app.wait_for("*Brief*", |state| state["buffer"]["name"] == "*Brief*");
    app.send_keys(&keys(MESSAGE));
    app.send_keys("C-c C-c");
    // A new session of the person's shows its composer, ready to type (ADR 0308).
    app.wait_for("its composer", |state| {
        state["buffer"]["name"] == format!("*compose: {BRANCH}*")
    });
    app.send_keys("C-c C-o");
    app.wait_for("the worktree's session", |state| {
        state["buffer"]["name"] == format!("*opencode: {BRANCH}*")
    });
    app.wait_for("the session, asked for", |_| {
        read(&flow, "session/new").len() == asked
    });
    host(&flow);
    // The answer is read, and the host told what oso knows.
    std::thread::sleep(Duration::from_secs(1));
    (flow, app)
}

/// The oso after `old`, which crashes, showing the session: it offers the brief, and does not send it.
fn offers_the_brief(flow: &Flow, old: App) -> App {
    old.crash();
    let mut new = another(flow);
    show_brief(&mut new);
    offered(&mut new);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(read(flow, "session/prompt"), Vec::<Value>::new());
    offered(&mut new);
    new
}

fn show_brief(app: &mut App) {
    let name = keys(&format!("*opencode: {BRANCH}*"));
    app.send_keys(&format!("C-x b {name} RET"));
}

/// Runs `oso-restart`, which waits, as the session of the brief still starts.
fn restart_waits(app: &mut App) {
    app.run_command("oso-restart", None).unwrap();
    let waits = format!("oso-restart waits for *opencode: {BRANCH}*");
    app.wait_for("the restart, waiting", |state| {
        state["echo"].as_str().unwrap_or_default().contains(&waits)
    });
}

/// Waits until `app` shows the brief's first line as the one message queued.
fn offered(app: &mut App) {
    app.wait_for("the brief, queued", |state| {
        let shown = line(state);
        (shown.split_once("Queued (1)"))
            .is_some_and(|(_, queued)| queued.contains("1. You are in a git worktree"))
    });
}

/// (c) One whose session is open is taken over, its plugin connecting to the next oso alone.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_first_message_not_sent_before_a_crash_waits_for_the_person() {
    // The first time is refused, as its models are not read yet.
    let (flow, old) = briefed("ochost-first-crash", &resumable(), 2);
    let first = opencode(&flow);
    let mut new = offers_the_brief(&flow, old);
    let shown = shows(&mut new, "Kept running while oso was not");
    assert!(!shown.contains("Stopped."), "it runs: {shown}");
    assert!(!gone_within(first, Duration::ZERO), "{first} ended");
    never_two(&flow, 1);
    exits(new);
}

/// (c) A restart waits until it went, once, and the session goes on in the same process.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_first_message_goes_before_a_restart() {
    let (flow, mut old) = briefed("ochost-first-restart", &resumable(), 2);
    let before = flow.runtime.instances();
    restart_waits(&mut old);
    flow.scratch.write("plug", b"");
    let mut new = App::started_by_a_restart_in(flow.runtime.path(), &before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    show_brief(&mut new);
    shows(&mut new, "There is one file.");
    let sent = read(&flow, "session/prompt");
    assert_eq!(sent.len(), 1, "{sent:?}");
    never_two(&flow, 1);
    exits(new);
}

/// Its `session/new` is never answered.
fn never_opened() -> Value {
    let mut script = resumable();
    let rules = script["rules"].as_array_mut().unwrap();
    rules.retain(|rule| rule["method"] != "session/new");
    rules.push(json!({ "method": "session/new", "do": [] }));
    script
}

/// (c) One whose session is not open yet is ended. There is nothing to resume, and the message waits.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_opencode_that_had_not_opened_its_session_is_ended_after_a_crash() {
    let (flow, old) = briefed("ochost-unopened-crash", &never_opened(), 1);
    let first = opencode(&flow);
    let mut new = offers_the_brief(&flow, old);
    let shown = shows(&mut new, "opencode never opened it");
    assert!(
        shown.contains("opencode never opened its conversation."),
        "{shown}"
    );
    assert!(!shown.contains("opencode keeps"), "{shown}");
    assert!(gone_within(first, Duration::ZERO), "{first} runs");
    never_two(&flow, 1);
    exits(new);
}

/// (c) A restart that waits for it can be cancelled, and it starts on.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_opencode_that_had_not_opened_its_session_holds_a_restart_until_c_g() {
    let (flow, mut old) = briefed("ochost-unopened-restart", &never_opened(), 1);
    let first = opencode(&flow);
    restart_waits(&mut old);
    old.send_keys("C-g");
    old.wait_for("the restart, cancelled", |state| {
        let echo = state["echo"].as_str().unwrap_or_default();
        !echo.contains("oso-restart waits")
    });
    std::thread::sleep(Duration::from_secs(2));
    assert!(!gone_within(first, Duration::ZERO), "{first} ended");
    never_two(&flow, 1);
    exits(old);
}

/// (d) The name its plugin knows is taken by a stranger while no oso has it: the plugin finds nobody, so opencode is
/// ended, and the session resumes. The oso that restarts is the second, as only an instance started here can be told
/// to look for the hosts late: a restart's new one inherits that, and the name is free meanwhile.
fn a_name_is_taken(test: &str, goes: Goes) {
    let (flow, mut old) = at_work(
        test,
        &json!([said("m1", "Done."), { "reply": { "stopReason": "end_turn" } }]),
    );
    shows(&mut old, "Done.");
    says(&flow, 1, CONVERSATION, "succeeded");
    fs::remove_file(flow.scratch.path().join("running")).unwrap();
    let first = opencode(&flow);
    let named = old.pid();
    let dir = ControlDir::at(flow.runtime.path().join("oso")).unwrap();
    let late = [("OSO_DEV_HOST_ATTACH_DELAY_MS", OsStr::new("5000"))];
    old.crash();
    let (_old, _stranger, mut new) = match goes {
        Goes::Crash => {
            let stranger = dir.listen_for_gone(Socket::Session, named).unwrap();
            (None, stranger, another(&flow))
        }
        Goes::Restart => {
            let mut second = another_with(&flow, &late);
            show(&mut second);
            (flow.runtime).wait_for_hosts("the session, taken over", |hosts| {
                hosts.iter().any(|host| host.owner == Some(second.pid()))
            });
            // Its turn is over there too.
            second.wait_for("the session, at rest", |state| {
                !["", "stopped", "working"].contains(&super::tracked(state).as_str())
            });
            let (old, new) = after(&flow, second, goes);
            let stranger = dir.listen_for_gone(Socket::Session, named).unwrap();
            (old, stranger, new)
        }
    };
    show(&mut new);
    shows(&mut new, "the one before could not be taken over.");
    assert!(gone_within(first, Duration::ZERO), "{first} runs");
    never_two(&flow, 2);
    exits(new);
}

/// (d) As above, and the oso crashed before the record named the conversation, which it writes a moment after opencode
/// opened it: the host's log names it, so the session resumes there all the same.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_whose_old_name_is_taken_resumes_where_only_the_hosts_log_names_its_conversation() {
    let turn = json!([said("m1", "Done."), { "reply": { "stopReason": "end_turn" } }]);
    let (flow, mut old) = at_work("ochost-name-unwritten", &turn);
    shows(&mut old, "Done.");
    says(&flow, 1, CONVERSATION, "succeeded");
    fs::remove_file(flow.scratch.path().join("running")).unwrap();
    let (record, named) = conversation_recorded(&flow, &mut old);
    let named_before = old.pid();
    let dir = ControlDir::at(flow.runtime.path().join("oso")).unwrap();
    old.crash();
    let before = (fs::read_to_string(&record).unwrap()).replacen(&named, "", 1);
    assert!(!before.contains(CONVERSATION), "{before}");
    fs::write(&record, before).unwrap();
    let _stranger = (dir.listen_for_gone(Socket::Session, named_before)).unwrap();
    let mut new = another(&flow);
    show(&mut new);
    shows(&mut new, "the one before could not be taken over.");
    // The row stands before opencode has read what it is asked: this oso shows none of its turns yet, so they come too.
    new.wait_for("the load", |_| !read(&flow, "session/load").is_empty());
    let loaded = read(&flow, "session/load");
    assert_eq!(loaded.len(), 1, "{loaded:?}");
    assert_eq!(loaded[0]["params"]["sessionId"], CONVERSATION);
    assert_eq!(read(&flow, "session/new"), Vec::<Value>::new());
    never_two(&flow, 2);
    exits(new);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_whose_old_name_is_taken_after_a_crash_resumes_in_another_process() {
    a_name_is_taken("ochost-name-crash", Goes::Crash);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_session_whose_old_name_is_taken_over_a_restart_resumes_in_another_process() {
    a_name_is_taken("ochost-name-restart", Goes::Restart);
}

/// Runs `session-resume` in `app`, and gives what it says once it holds `words`.
fn refused(app: &mut App, words: &str) {
    app.run_command("session-resume", None).unwrap();
    app.wait_for(words, |state| {
        state["echo"].as_str().unwrap_or_default().contains(words)
            || state.to_string().contains(words)
    });
}

/// (e) A second oso does not resume what the first one's host runs.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_second_oso_does_not_resume_a_session_on_opencode_that_runs() {
    let (flow, mut first) = at_work(
        "ochost-two",
        &json!([said("m1", "Done."), { "reply": { "stopReason": "end_turn" } }]),
    );
    shows(&mut first, "Done.");
    let mut second = another(&flow);
    show(&mut second);
    refused(&mut second, "its host still runs it");
    // From the composer to the transcript.
    second.send_keys("C-c C-o");
    shows(&mut second, "It did not resume: its host still runs it");
    never_two(&flow, 1);
    exit(second);
    exit(first);
}

/// A host stopped by its signal, which goes on again at the end, so that it can be ended.
pub(super) struct Silent(u32);

impl Silent {
    pub(super) fn of(host: &Host) -> Self {
        output_of("kill", &["-STOP", &host.pid.to_string()]).unwrap();
        Self(host.pid)
    }
}

impl Drop for Silent {
    fn drop(&mut self) {
        if process_exists(self.0) {
            let _ = output_of("kill", &["-CONT", &self.0.to_string()]);
        }
    }
}

/// (f) A host that does not answer may run it: the person reads which process that is.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_host_that_does_not_answer_holds_a_resume_on_opencode_back() {
    let (flow, mut old) = at_work(
        "ochost-silent",
        &json!([said("m1", "Done."), { "reply": { "stopReason": "end_turn" } }]),
    );
    shows(&mut old, "Done.");
    let host = host(&flow);
    conversation_recorded(&flow, &mut old);
    old.crash();
    let silent = Silent::of(&host);
    let mut new = another(&flow);
    show(&mut new);
    refused(&mut new, &format!("(process {})", host.pid));
    shows(&mut new, "It did not resume: a host that does not say");
    never_two(&flow, 1);
    drop(silent);
    exit(new);
}
