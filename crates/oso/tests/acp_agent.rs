//! The fake ACP agent as a process (ADR 0341, step 5): started as oso's flows will start it, it
//! reads and writes a message a line and ends as its script says. What a script can say is its
//! own unit tests' to check. The fake is a binary of this crate's dev builds, so these are here.
//!
//! Must not depend on: the app, the editor or the configuration, or oso's reader of the protocol.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::Output;

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
use serde_json::{Value, json};

/// A directory of a test's own, gone at its end.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let name = format!("oso-acp-agent-{}-{name}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir(&dir).expect("a fresh directory");
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs the fake with `args`, gives it `input` whole and waits for its end. It answers a message
/// at a time, in order, so all of them can be written before it reads the first.
fn run(args: &[&OsStr], input: &str) -> Output {
    let fake = Executable::absolute(env!("CARGO_BIN_EXE_fake-acp-agent")).expect("the fake");
    let args: Vec<OsString> = args.iter().map(|&arg| arg.to_owned()).collect();
    let mut child = spawn(&Spawn {
        executable: &fake,
        args: &args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Piped,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .expect("the fake starts");
    let mut stdin = child.stdin.take().expect("its input");
    // One that ends without reading closes its input first.
    let _ = stdin.write_all(input.as_bytes());
    drop(stdin);
    child.wait_with_output().expect("the fake ends")
}

/// Runs `script`, with `input` a message a line.
fn play(name: &str, script: &Value, input: &[Value]) -> Output {
    let scratch = Scratch::new(name);
    let path = scratch.0.join("script.json");
    fs::write(&path, script.to_string()).expect("the script");
    let input: String = input.iter().map(|message| format!("{message}\n")).collect();
    run(&[path.as_os_str(), OsStr::new("acp")], &input)
}

/// What it wrote, a message a line.
fn messages(output: &Output) -> Vec<Value> {
    let lines = output.stdout.split_inclusive(|byte| *byte == b'\n');
    lines
        .map(|line| {
            assert!(line.ends_with(b"\n"));
            serde_json::from_slice(line).expect("a message")
        })
        .collect()
}

#[test]
fn a_turn_asks_and_ends_by_the_answer() {
    let update = json!({ "sessionId": "ses_1", "update": {
        "sessionUpdate": "agent_message_chunk",
        "content": { "type": "text", "text": "⟨hi⟩\n" },
    }});
    let script = json!({ "log": true, "rules": [
        { "method": "initialize", "do": [{ "reply": { "protocolVersion": 1 } }] },
        { "method": "session/new", "do": [{ "reply": { "sessionId": "ses_1" } }] },
        { "method": "session/prompt", "do": [
            { "notify": { "method": "session/update", "params": update } },
            { "request": { "method": "session/request_permission", "params": {}, "then": [
                {
                    "answer": { "result": { "outcome": { "optionId": "once" } } },
                    "do": [{ "reply": { "stopReason": "end_turn" } }],
                },
                { "answer": {}, "do": [{ "reply": { "stopReason": "cancelled" } }] },
            ]}},
        ]},
    ]});
    for (option, stop) in [("once", "end_turn"), ("no", "cancelled")] {
        let outcome = json!({ "outcome": "selected", "optionId": option });
        let input = [
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {} }),
            json!({ "jsonrpc": "2.0", "id": 3, "method": "session/prompt", "params": {} }),
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "outcome": outcome } }),
        ];
        let output = play(option, &script, &input);
        assert!(output.status.success());
        let [ready, new, said, asked, ended] = &messages(&output)[..] else {
            panic!("{output:?}");
        };
        assert_eq!(ready["result"]["protocolVersion"], 1);
        assert_eq!(new["result"]["sessionId"], "ses_1");
        assert_eq!(said["params"], update);
        assert_eq!(asked["method"], "session/request_permission");
        assert_eq!(
            (&ended["id"], &ended["result"]["stopReason"]),
            (&json!(3), &json!(stop))
        );
        let read = String::from_utf8(output.stderr).expect("its log");
        assert_eq!(
            read.lines()
                .filter(|line| line.starts_with("read: "))
                .count(),
            4
        );
    }
}

#[test]
fn it_ends_and_breaks_its_stream_as_its_script_says() {
    // One byte over what oso reads (ADR 0312), written whole.
    let long = (16 << 20) + 1;
    let script = json!({ "start": [{ "oversized": long }, { "raw": "{\"half" }, { "exit": 3 }] });
    let output = play("breaks", &script, &[]);
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(output.stdout.len(), long + 1 + "{\"half".len());
    assert!(output.stdout.ends_with(b" \n{\"half"));
}

#[test]
fn what_it_is_not_given_right_ends_it() {
    let acp = OsStr::new("acp");
    let missing = std::env::temp_dir().join("oso-acp-agent-no-such-script.json");
    for args in [&[][..], &[acp], &[missing.as_os_str(), acp]] {
        assert_eq!(run(args, "").status.code(), Some(64), "{args:?}");
    }
    let scratch = Scratch::new("given");
    let path = scratch.0.join("script.json");
    fs::write(&path, "{}").expect("the script");
    let path = path.as_os_str();
    assert_eq!(
        run(&[path, OsStr::new("serve")], "").status.code(),
        Some(64)
    );
    assert_eq!(run(&[path, acp], "").status.code(), Some(0));
    assert_eq!(run(&[path, acp], "no JSON\n").status.code(), Some(2));
}
