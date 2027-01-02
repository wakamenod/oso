//! C#'s server in the running app, which is off until the person turns it on (ADR 0390, step 4), against the fake server: what
//! oso says of it, once a run and when asked for, where its program is installed and where it is not; that a changed
//! configuration turns it on and off; and that nothing of it runs while it is off.
//!
//! Must not depend on: the app's internals, or what a real server answers.

use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{lsp_log_with, modeline_has};
use super::starts::record_line;

const SAYS: &str = "C#'s server is installed but off: daily-use.md says how to turn it on";

/// `[lsp.servers.roslyn-language-server]` with the fake server as its program, and `more` keys.
fn table(scratch: &Scratch, more: &str) -> String {
    let script = scratch.path().join("conf/fake-lsp.json");
    format!(
        "[lsp.servers.roslyn-language-server]\ncommand = [{:?}, {:?}]\n{more}",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().unwrap(),
    )
}

fn configure(scratch: &Scratch, toml: &str) -> PathBuf {
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    config
}

/// Two trusted projects with C# files, and the app at `a/One.cs` with the configuration `toml` gives.
fn started(name: &str, toml: impl Fn(&Scratch) -> String) -> (Scratch, PathBuf, App) {
    let scratch = Scratch::new(name);
    set_mode(scratch.path(), 0o700);
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {"textDocumentSync": 1}}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let script = json!({"rules": rules}).to_string();
    scratch.write("conf/fake-lsp.json", script.as_bytes());
    let config = configure(&scratch, &toml(&scratch));
    let mut records = String::new();
    for project in ["a", "b"] {
        std::fs::create_dir_all(scratch.path().join(project).join(".git")).unwrap();
        for file in ["One.cs", "Two.cs"] {
            scratch.write(&format!("{project}/{file}"), b"class A { }\n");
        }
        records += &record_line(&scratch.path().join(project));
    }
    let record = scratch.write("conf/trusted-projects", records.as_bytes());
    set_mode(&record, 0o600);
    let root = scratch.path().join("a");
    let mut app =
        App::start_with_file_config_and_env(&root.join("One.cs"), scratch.path(), &config, &[]);
    app.wait_until_ready();
    (scratch, root, app)
}

fn echo_is(app: &mut App, what: &str, text: &'static str) -> Value {
    app.wait_for(what, move |state| state["echo"] == text)
}

/// How often `*Messages*` has the echo area's line.
fn told(app: &mut App) -> usize {
    let back = app.state()["buffer"]["name"].clone();
    app.send_keys("C-h e");
    app.wait_for("*Messages*", |state| {
        state["buffer"]["name"] == "*Messages*"
    });
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 2000 })));
    app.send_keys("C-x b RET");
    app.wait_for("the file again", move |state| {
        state["buffer"]["name"] == back
    });
    let rows = text["rows"].as_array().unwrap();
    (rows.iter().filter_map(Value::as_str))
        .filter(|row| row.contains(SAYS))
        .count()
}

/// Installed, it is told of once, in no header and with no process; asked for, again. Turned on it starts by itself, goes on
/// when its key is taken away, and is off again at the next `lsp-restart`.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_server_that_is_off_is_told_of_once_and_follows_the_configuration() {
    let (scratch, root, mut app) = started("lsp-off", |scratch| table(scratch, ""));
    echo_is(&mut app, "the server that is off", SAYS);
    let log = lsp_log_with(&mut app, "One.cs", "serial number", 1);
    assert!(!log.contains("] started "), "{log}");
    // Another file, and another project.
    let other = scratch.path().join("b/One.cs");
    for file in [&root.join("Two.cs"), &other] {
        app.open_file(file);
        std::thread::sleep(Duration::from_millis(500));
        let modeline = app.state()["modeline"].as_str().unwrap().to_owned();
        assert!(!modeline.contains("lsp"), "{modeline}");
    }
    assert_eq!(told(&mut app), 1);
    app.run_command("lsp-start", None).expect("lsp-start");
    echo_is(&mut app, "the one asked for", SAYS);
    app.run_command("lsp-shutdown", None).expect("lsp-shutdown");
    echo_is(
        &mut app,
        "nothing to stop",
        "No language server follows this buffer",
    );

    configure(&scratch, &table(&scratch, "enabled = true\n"));
    modeline_has(&mut app, "the server turned on", "lsp");
    lsp_log_with(
        &mut app,
        "One.cs",
        "[roslyn-language-server b] initialized",
        1,
    );

    // What runs goes on without the key, until it is started again.
    configure(&scratch, &table(&scratch, "# off again\n"));
    std::thread::sleep(Duration::from_millis(1500));
    modeline_has(&mut app, "the server still there", "lsp");
    app.run_command("lsp-restart", None).expect("lsp-restart");
    echo_is(&mut app, "off again", SAYS);
    app.wait_for("no server in the header", |state| {
        (state["modeline"].as_str()).is_some_and(|modeline| !modeline.contains("lsp"))
    });
}

/// Not installed, nothing is said of it at a visit, and when asked for, that it is not installed.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_server_that_is_off_and_not_installed_is_told_of_only_when_asked_for() {
    let (_scratch, root, mut app) = started("lsp-off-none", |_| {
        "[lsp.servers.roslyn-language-server]\ncommand = [\"oso-no-such-server\"]\n".to_owned()
    });
    app.open_file(&root.join("Two.cs"));
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(told(&mut app), 0);
    app.run_command("lsp-start", None).expect("lsp-start");
    app.wait_for("that it is not installed", |state| {
        (state["echo"].as_str())
            .is_some_and(|echo| echo.contains("oso-no-such-server is not installed"))
    });
    let log = lsp_log_with(&mut app, "Two.cs", "oso-no-such-server is not installed", 1);
    assert!(!log.contains("serial number"), "{log}");
}
