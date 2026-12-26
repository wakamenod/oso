//! Tests of the opencode that reads earlier turns, with a stand-in for it: what it is started with and sent, which
//! program it is, and that nothing of it is left, however the reading ends.
//!
//! Must not depend on: a real opencode, the person's configuration or their shell's files.

use std::cell::Cell;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use oso_platform::process::{Carried, Executable, start_time};
use serde_json::{Value, json};

use super::{Ask, EMPTY, Loaded, Missing, read, read_with};
use crate::sessions::driver::event::Event;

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
/// `acp`.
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
        "#!/bin/sh\ncd '{at}' || exit 1\necho \"$$ $*\" >> started\n\
         case $1 in --version) {version};; acp) env > env; {acp};; esac\n"
    );
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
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

const SAYS: &str = "echo 'opencode v2.6.7'";

/// Shell that reads a line into `got`, then writes `answers`.
fn turn(answers: &[Value]) -> String {
    let echo = answers
        .iter()
        .map(|answer| format!("printf '%s\\n' '{answer}'; "));
    format!(
        "read -r l; printf '%s\\n' \"$l\" >> got; {}",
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

/// Whether every process that the stand-in noted as started has gone.
fn all_gone(root: &Scratch) -> bool {
    let started = text(root, "started");
    assert!(!started.is_empty());
    let mut pids = started
        .lines()
        .filter_map(|line| line.split(' ').next()?.parse().ok());
    pids.all(|pid: u32| start_time(pid).unwrap().is_none())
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
    assert!(env.contains("OPENCODE_DISABLE_PROJECT_CONFIG=1"), "{env}");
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
    assert!(read_with(&odd, &ask, yes, LONG).is_ok());
    assert!(!root.0.join("pwned").exists() && !root.0.join("work/pwned").exists());
}

#[test]
fn another_version_is_not_started() {
    let (root, program, ask) = scratch("updated", "echo 'opencode v2.7.0'", &sends());
    assert_eq!(read_with(&program, &ask, yes, LONG), Err(Missing::Updated));
    assert_eq!(text(&root, "started").lines().count(), 1, "--version alone");
    assert!(all_gone(&root));
}

/// It was updated between the two starts: nothing is asked of it but its greeting.
#[test]
fn another_version_that_greets_is_asked_nothing() {
    let acp = format!("{}{}sleep 60", turn(&[greets("2.7.0")]), turn(&[]));
    let (root, program, ask) = scratch("greets", SAYS, &acp);
    assert_eq!(read_with(&program, &ask, yes, LONG), Err(Missing::Updated));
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
        assert_eq!(
            read_with(&program, &ask, yes, LONG),
            Err(Missing::NoProgram),
            "{name}"
        );
        assert_eq!(text(&root, "started").lines().count(), 1, "{name}");
    }
    let (_root, program, ask) = scratch("gone", SAYS, &sends());
    fs::remove_file(&program).unwrap();
    assert_eq!(
        read_with(&program, &ask, yes, LONG),
        Err(Missing::NoProgram)
    );
    // The process of the one at work is another by now.
    assert_eq!(read(&ask, yes), Err(Missing::NoProgram));
}

#[test]
fn trust_is_looked_at_before_each_start() {
    let (root, program, ask) = scratch("trust", SAYS, &sends());
    assert_eq!(
        read_with(&program, &ask, || false, LONG),
        Err(Missing::NotTrusted)
    );
    assert_eq!(text(&root, "started"), "");
    let asked = Cell::new(0);
    let once = || asked.replace(asked.get() + 1) == 0;
    assert_eq!(
        read_with(&program, &ask, once, LONG),
        Err(Missing::NotTrusted)
    );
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
        assert_eq!(read_with(&program, &ask, yes, within), Err(why), "{name}");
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
    assert_eq!(read_with(&program, &ask, yes, LONG), Err(Missing::Failed));
    assert_eq!(text(&root, "started"), before);
}
