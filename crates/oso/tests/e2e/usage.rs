//! `*usage*` (ADR 0208): with no native session running, `C-c a U` shows the float and asks a
//! stand-in `claude` started for the question alone, with the options that keep it to itself and
//! `initialize` and `get_usage` on its standard input; `g` asks again, `b` asks without the
//! breakdown, and `q` closes the float. No flow runs a real `claude`.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test: the answer's
//! reading and the text drawn have their own tests.

use std::ffi::OsStr;
use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};

/// A recorded `get_usage` answer, the stand-in's to give.
const ANSWER: &str = include_str!("../../src/sessions/native/fixtures/2.1.332/usage.jsonl");

/// A stand-in `claude` in `scratch`'s `claude` directory: it adds its arguments to `args` and
/// its input to `inputs` there, then answers `initialize` and the recorded `get_usage`.
fn fake_claude(scratch: &Scratch) -> PathBuf {
    let dir = scratch.path().join("claude");
    fs::create_dir_all(&dir).unwrap();
    let initialize = r#"{"type":"control_response","response":{"subtype":"success","request_id":"oso-0","response":{"commands":[]}}}"#;
    fs::write(dir.join("answer.jsonl"), format!("{initialize}\n{ANSWER}")).unwrap();
    let dir = dir.display();
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{dir}/args'\ncat >> '{dir}/inputs'\ncat '{dir}/answer.jsonl'\n"
    );
    let claude = scratch.write("claude/claude", script.as_bytes());
    set_mode(&claude, 0o700);
    claude
}

/// What the stand-in was given: each run's arguments, and every line of input.
fn given(scratch: &Scratch) -> (Vec<String>, Vec<Value>) {
    let read = |name: &str| {
        fs::read_to_string(scratch.path().join("claude").join(name)).unwrap_or_default()
    };
    let args = read("args").lines().map(str::to_owned).collect();
    let inputs = (read("inputs").lines())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (args, inputs)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn with_no_session_a_probe_is_asked_and_the_float_shows_usage() {
    let scratch = Scratch::new("usage-probe");
    set_mode(scratch.path(), 0o700);
    let claude = fake_claude(&scratch);
    let text = format!(
        "[lsp]\nstart = \"manual\"\n\n[terminal]\nshell = \"/bin/sh\"\nlogin = false\n\n\
         [sessions]\nclaude = \"{}\"\n",
        claude.display()
    );
    let config = scratch.write("conf/config.toml", text.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let notes = scratch.write("notes.md", b"x\n");
    let (state, home) = (scratch.path().join("state"), scratch.path().join("home"));
    fs::create_dir_all(&home).unwrap();
    let env: [(&str, &OsStr); 2] = [
        ("OSO_STATE_DIR", state.as_os_str()),
        ("HOME", home.as_os_str()),
    ];
    let mut app = App::start_with_file_config_and_env(&notes, scratch.path(), &config, &env);
    app.wait_until_ready();

    // The Agents menu's `U`: the float, and one run of the stand-in.
    app.send_keys("C-c a U");
    app.wait_for("the float", |state| {
        state["float"] == json!({ "buffer": "*usage*", "shown": true })
    });
    app.wait_for("the probe's run", |_| given(&scratch).1.len() == 2);
    let (args, inputs) = given(&scratch);
    for kept in [
        "--safe-mode",
        "--tools=",
        "--strict-mcp-config",
        "--no-session-persistence",
        "--input-format=stream-json",
        "--output-format=stream-json",
        "disableRemoteControl",
    ] {
        assert!(args[0].contains(kept), "{kept} in {}", args[0]);
    }
    assert_eq!(inputs[0]["request"]["subtype"], "initialize");
    assert_eq!(inputs[1]["request"], json!({ "subtype": "get_usage" }));
    // What the float shows is withheld from the socket.
    assert!(!app.state().to_string().contains("Current week"));
    // Its run's directory went once it ended.
    let probes = state.join("usage-probe");
    app.wait_for("the run's directory gone", |_| {
        fs::read_dir(&probes).is_ok_and(|mut dir| dir.next().is_none())
    });

    // `g` asks again; `b` asks without the breakdown.
    app.send_keys("g");
    app.wait_for("the second run", |_| given(&scratch).1.len() == 4);
    app.send_keys("b");
    // Asked now, or once the second run's answer comes.
    app.wait_for("the breakdown off", |state| {
        (state["echo"].as_str())
            .is_some_and(|echo| echo.starts_with("What spends the limits: not asked for"))
    });
    app.wait_for("the third run", |_| given(&scratch).1.len() == 6);
    let inputs = given(&scratch).1;
    assert_eq!(
        inputs[5]["request"],
        json!({ "subtype": "get_usage", "skip_behaviors": true })
    );
    assert_eq!(app.state()["float"]["shown"], true);

    // `q` closes it.
    app.send_keys("q");
    app.wait_for("the float closed", |state| state["float"].is_null());
}
