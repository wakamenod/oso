//! Tests of the opencode that reads earlier turns, with a stand-in for it: what it is started with and sent, which
//! program it is, and that nothing of it is left, however the reading ends.
//!
//! Must not depend on: a real opencode, the person's configuration or their shell's files.

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime};

use oso_platform::process::{Carried, Executable, Sink, Source, Spawn, spawn, start_time};
use serde_json::{Value, json};

use super::{Answer, Ask, EMPTY, Loaded, Missing, read, read_with};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::opencode::config::NO_PROJECT_VARIABLES;

const CONVERSATION: &str = "ses_0000000000abcdefABCDEF0001";
/// Long enough on a busy machine.
const LONG: Duration = Duration::from_secs(30);

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A directory with a project, oso's state and `opencode`, a script that says it is `version` and, as `acp`, runs
/// `acp`. It was started once ([`first_start`]).
fn scratch(name: &str, version: &str, acp: &str) -> (Scratch, PathBuf, Ask) {
    let root = std::env::temp_dir().join(format!("oso-earlier-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for made in ["", "work", "state"] {
        fs::create_dir(root.join(made)).unwrap();
        fs::set_permissions(root.join(made), fs::Permissions::from_mode(0o700)).unwrap();
    }
    let root = root.canonicalize().unwrap();
    let program = root.join("opencode");
    let at = root.display();
    let script = format!(
        "#!/bin/sh\n[ \"$1\" = first ] && exit 0\ncd '{at}' || exit 1\necho \"$$ $*\" >> started\n\
         case $1 in --version) {version};; acp) env > env; {acp};; esac\n"
    );
    crate::loopback::script::write(&program, &script);
    first_start(&program);
    let ask = Ask {
        process: Carried::new(std::process::id(), SystemTime::UNIX_EPOCH),
        version: "2.6.7".to_owned(),
        conversation: CONVERSATION.to_owned(),
        directory: root.join("work"),
        project: None,
        shell: Executable::absolute("/bin/sh").unwrap(),
        env: (Vec::new(), Vec::new()),
        state: root.join("state"),
    };
    (Scratch(root), program, ask)
}

/// Starts `program` once and waits for its end, however long that takes: macOS checks a new program at its first
/// start, which took over 10 s on a busy Mac, and the version is waited for 5 s alone. It notes nothing.
fn first_start(program: &Path) {
    let mut child = spawn(&Spawn {
        executable: &Executable::absolute(program).unwrap(),
        args: &["first".into()],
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
    assert!(child.wait().unwrap().success());
}

/// Whether `reading`, in `root`, comes to nothing because of `why`; if not, how long it took and how far it came.
#[track_caller]
fn gives_none(name: &str, root: &Scratch, reading: impl FnOnce() -> Answer, why: Missing) {
    let began = Instant::now();
    let answer = reading();
    assert_eq!(
        answer,
        Err(why),
        "{name}, after {:?}; started: {:?}; got: {:?}",
        began.elapsed(),
        text(root, "started"),
        text(root, "got"),
    );
}

const SAYS: &str = "echo 'opencode v2.6.7'";

/// Shell that reads a line into `got`, then writes `answers`. It ends where no line comes, as oso closes its input
/// before it signals it.
fn turn(answers: &[Value]) -> String {
    let echo = answers
        .iter()
        .map(|answer| format!("printf '%s\\n' '{answer}'; "));
    format!(
        "read -r l || exit 0; printf '%s\\n' \"$l\" >> got; {}",
        echo.collect::<String>()
    )
}

fn greets(version: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": 1, "result": { "protocolVersion": 1,
        "agentInfo": { "name": "OpenCode", "version": version } } })
}

fn chunk(kind: &str, id: &str, text: &str) -> Value {
    json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": CONVERSATION,
        "update": { "sessionUpdate": kind, "messageId": id, "content": { "type": "text", "text": text } } } })
}

/// Greets, then sends two turns' worth and the load's answer, and stays.
fn sends() -> String {
    let answer = json!({ "jsonrpc": "2.0", "id": 2, "result": {} });
    let sent = [
        chunk("user_message_chunk", "u1", "ask"),
        chunk("agent_message_chunk", "a1", "reply"),
        answer,
    ];
    format!("{}{}sleep 60", turn(&[greets("2.6.7")]), turn(&sent))
}

fn text(root: &Scratch, name: &str) -> String {
    fs::read_to_string(root.0.join(name)).unwrap_or_default()
}

/// Whether every process that the stand-in noted as started has gone, by [`LONG`] at the latest: less than a
/// child left running would sleep.
///
/// One that another of them started is not oso's to reap: killed with the group, it is seen until it has ended
/// and the system has reaped it, which may be a moment after the call returned.
fn all_gone(root: &Scratch) -> bool {
    let started = text(root, "started");
    assert!(!started.is_empty());
    let pids = started
        .lines()
        .map(|line| line.split(' ').next().unwrap().parse().unwrap());
    let until = Instant::now() + LONG;
    for pid in pids {
        while start_time(pid).unwrap().is_some() {
            if Instant::now() >= until {
                return false;
            }
            sleep(Duration::from_millis(5));
        }
    }
    true
}

fn yes() -> bool {
    true
}

fn said(loaded: &Loaded) -> usize {
    let shown = |event: &&Event| matches!(event, Event::User { .. } | Event::Message(_));
    loaded.events.iter().filter(shown).count()
}

#[test]
fn it_reads_the_turns_with_nothing_of_the_persons_and_ends() {
    let (root, program, ask) = scratch("reads", SAYS, &sends());
    let began = Instant::now();
    let loaded = read_with(&program, &ask, yes, LONG).unwrap();
    assert_eq!(said(&loaded), 2);
    assert!(
        began.elapsed() < LONG,
        "it does not wait for a process that stays"
    );
    assert!(all_gone(&root));
    let got = text(&root, "got");
    let methods: Vec<Value> = (got.lines())
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["method"].clone())
        .collect();
    assert_eq!(methods, ["initialize", "session/load"]);
    let env = text(&root, "env");
    let empty = format!("OPENCODE_CONFIG_DIR={}", ask.state.join(EMPTY).display());
    assert!(env.lines().any(|line| line == empty), "{env}");
    for off in NO_PROJECT_VARIABLES {
        let off = format!("{off}=1");
        assert!(env.lines().any(|line| line == off), "{env}");
    }
    assert!(
        !env.lines().any(|line| line.starts_with("OPENCODE_CONFIG=")),
        "{env}"
    );
    assert!(!env.contains("plugins") && !env.contains("mcp"), "{env}");
}

/// The path of the program is an argument of the shell's, whatever is in it.
#[test]
fn a_path_that_a_shell_would_read_is_not_read_by_it() {
    let (root, program, ask) = scratch("path", SAYS, &sends());
    let odd = root.0.join("a $(touch pwned) ; touch pwned '");
    fs::rename(&program, &odd).unwrap();
    first_start(&odd);
    assert!(read_with(&odd, &ask, yes, LONG).is_ok());
    assert!(!root.0.join("pwned").exists() && !root.0.join("work/pwned").exists());
}

#[test]
fn another_version_is_not_started() {
    let (root, program, ask) = scratch("updated", "echo 'opencode v2.7.0'", &sends());
    let reading = || read_with(&program, &ask, yes, LONG);
    gives_none("updated", &root, reading, Missing::Updated);
    assert_eq!(text(&root, "started").lines().count(), 1, "--version alone");
    assert!(all_gone(&root));
}

/// It was updated between the two starts: nothing is asked of it but its greeting. Deaf to the signal, it would
/// note whatever more came.
#[test]
fn another_version_that_greets_is_asked_nothing() {
    let acp = format!(
        "trap '' TERM; {}{}sleep 60",
        turn(&[greets("2.7.0")]),
        turn(&[])
    );
    let (root, program, ask) = scratch("greets", SAYS, &acp);
    let reading = || read_with(&program, &ask, yes, LONG);
    gives_none("greets", &root, reading, Missing::Updated);
    assert_eq!(text(&root, "got").lines().count(), 1);
    assert!(all_gone(&root));
}

/// A script's program is its interpreter, which says another name.
#[test]
fn another_program_is_not_started() {
    for (name, says) in [
        ("node", "echo v22.1.0"),
        ("more", "echo opencode v2.6.7 and more"),
        ("none", ":"),
    ] {
        let (root, program, ask) = scratch(name, says, &sends());
        let reading = || read_with(&program, &ask, yes, LONG);
        gives_none(name, &root, reading, Missing::NoProgram);
        assert_eq!(text(&root, "started").lines().count(), 1, "{name}");
    }
    let (root, program, ask) = scratch("gone", SAYS, &sends());
    fs::remove_file(&program).unwrap();
    let reading = || read_with(&program, &ask, yes, LONG);
    gives_none("gone", &root, reading, Missing::NoProgram);
    // The process of the one at work is another by now.
    assert_eq!(read(&ask, yes), Err(Missing::NoProgram));
}

#[test]
fn trust_is_looked_at_before_each_start() {
    let (root, program, ask) = scratch("trust", SAYS, &sends());
    let reading = || read_with(&program, &ask, || false, LONG);
    gives_none("before the first", &root, reading, Missing::NotTrusted);
    assert_eq!(text(&root, "started"), "");
    let asked = Cell::new(0);
    let once = || asked.replace(asked.get() + 1) == 0;
    let reading = || read_with(&program, &ask, once, LONG);
    gives_none("before the second", &root, reading, Missing::NotTrusted);
    assert_eq!(text(&root, "started").lines().count(), 1, "--version alone");
}

/// However the reading fails, nothing of it is left, what it started neither.
#[test]
fn one_that_refuses_ends_or_says_nothing_leaves_nothing() {
    let refused =
        json!({ "jsonrpc": "2.0", "id": 2, "error": { "code": -32603, "message": "no" } });
    let greet = turn(&[greets("2.6.7")]);
    let child = "sleep 60 & echo \"$! child\" >> started; ";
    for (name, acp, within, why) in [
        (
            "refuses",
            format!("{child}{greet}{}sleep 60", turn(&[refused])),
            LONG,
            Missing::Refused,
        ),
        ("ends", format!("{greet}exit 0"), LONG, Missing::Failed),
        (
            "silent",
            format!("{child}{greet}sleep 60"),
            Duration::from_secs(1),
            Missing::Failed,
        ),
        (
            "deaf",
            format!("trap '' TERM; {child}{greet}while :; do sleep 1; done"),
            Duration::from_secs(1),
            Missing::Failed,
        ),
    ] {
        let (root, program, ask) = scratch(name, SAYS, &acp);
        let began = Instant::now();
        let reading = || read_with(&program, &ask, yes, within);
        gives_none(name, &root, reading, why);
        assert!(began.elapsed() < LONG, "{name}");
        assert!(all_gone(&root), "{name}: {}", text(&root, "started"));
    }
}

/// A file put there would be configuration that nobody reviewed.
#[test]
fn a_directory_for_no_configuration_that_holds_something_is_not_used() {
    let (root, program, ask) = scratch("empty", SAYS, &sends());
    let empty = ask.state.join(EMPTY);
    assert!(read_with(&program, &ask, yes, LONG).is_ok());
    fs::write(Path::new(&empty).join("opencode.json"), "{}").unwrap();
    let before = text(&root, "started");
    let reading = || read_with(&program, &ask, yes, LONG);
    gives_none("not empty", &root, reading, Missing::Failed);
    assert_eq!(text(&root, "started"), before);
}
