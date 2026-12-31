//! A language server's life in the running app (ADR 0138, step 3), against the fake server
//! that the configuration names as rust-analyzer's command: a visit starts it and the modeline
//! says `lsp`, `*LSP*` says what it did and the echo area names it before its message,
//! `lsp-shutdown` stops it and a visit does not start it again, `lsp-start` does, untrusting
//! the project stops it, a server that crashes starts again and stops after three crashes with
//! `lsp!`, and quitting oso ends it. The dev socket's keys and commands stand in for the
//! person's.
//!
//! Must not depend on: the app's internals, or what the client's own tests check.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::starts::{project, record_line};

/// A configuration whose rust-analyzer is the fake server with `rules`.
fn config(scratch: &Scratch, rules: &Value) -> PathBuf {
    config_of(scratch, &json!({ "rules": rules }))
}

/// [`config`], with the fake server's whole script.
fn config_of(scratch: &Scratch, script: &Value) -> PathBuf {
    let script = scratch.write("conf/fake-lsp.json", script.to_string().as_bytes());
    let toml = format!(
        "[lsp.servers.rust-analyzer]\ncommand = [{:?}, {:?}]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().expect("a UTF-8 scratch path"),
    );
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    config
}

/// A trusted project with `main.rs`, and the app visiting it with `rules`.
pub(super) fn started(name: &str, rules: &Value) -> (Scratch, PathBuf, App) {
    let scratch = Scratch::new(name);
    set_mode(scratch.path(), 0o700);
    let config = config(&scratch, rules);
    let root = project(&scratch, "proj-lsp", &["main.rs", "lib.rs"]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    (scratch, root, app)
}

pub(super) fn modeline_has(app: &mut App, what: &str, part: &'static str) -> Value {
    app.wait_for(what, move |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains(part))
    })
}

/// The rows of `*LSP*`, read in the selected window, which then shows `back` again.
/// The rows of `*LSP*`, the servers' own: until a server's first row has made it, `C-x b`
/// makes an ordinary buffer of that name, which is killed, and asked for again. The state lists
/// no internal buffer, so the one shown is told by its being read-only as one.
fn lsp_log(app: &mut App, back: &str) -> String {
    let started = Instant::now();
    loop {
        app.send_keys(&format!("C-x b {} RET", super::typing("*LSP*")));
        if app.state()["buffer"]["read_only"] == "internal" {
            break;
        }
        app.send_keys("C-x k RET");
        app.send_keys(&format!("C-x b {} RET", super::typing(back)));
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "no *LSP* of the servers' after 30 s"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 2000 })));
    app.send_keys(&format!("C-x b {} RET", super::typing(back)));
    text["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The rows of `*LSP*` once `count` of them hold `part`, which must exist. The modeline's
/// `lsp` reads the same while a server starts as when it is ready, so a flow waits on what it
/// reads.
pub(super) fn lsp_log_with(app: &mut App, back: &str, part: &str, count: usize) -> String {
    let started = Instant::now();
    loop {
        let log = lsp_log(app, back);
        if log.matches(part).count() >= count {
            return log;
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "no {count} of {part:?} in *LSP*:\n{log}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The process the log says the server started as, the last one.
fn server_pid(log: &str) -> u32 {
    let line = log
        .lines()
        .rev()
        .find(|line| line.contains("] started "))
        .unwrap_or_else(|| panic!("no start in *LSP*:\n{log}"));
    let after = line.split("(process ").nth(1).unwrap();
    after.split(')').next().unwrap().parse().unwrap()
}

/// Whether process `pid` runs, as `ps` says: one gone, or a zombie, does not.
fn runs(pid: u32) -> bool {
    use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
    let ps = spawn(&Spawn {
        executable: &Executable::from_path("ps", None).unwrap(),
        args: &[
            "-o".into(),
            "stat=".into(),
            "-p".into(),
            pid.to_string().into(),
        ],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    let out = ps.wait_with_output().unwrap();
    let stat = String::from_utf8_lossy(&out.stdout);
    !stat.trim().is_empty() && !stat.trim().starts_with('Z')
}

fn until_gone(pid: u32) {
    let started = Instant::now();
    while runs(pid) {
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "the server {pid} still runs"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn answering() -> Value {
    json!([
        {"method": "initialize", "do": [
            {"reply": {"capabilities": {"positionEncoding": "utf-8"}, "serverInfo": {"name": "fake"}}}
        ]},
        {"method": "initialized", "do": [
            {"notify": {"method": "window/showMessage", "params": {"type": 3, "message": "hello"}}}
        ]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ])
}

#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_server_starts_on_a_visit_stops_when_asked_and_ends_with_oso() {
    let (_scratch, root, mut app) = started("lsp-life", &answering());
    modeline_has(&mut app, "the server is ready", "proj-lsp  lsp  ");
    app.wait_for("its message", |state| {
        state["echo"].as_str() == Some("rust-analyzer: hello")
    });
    let log = lsp_log_with(&mut app, "main.rs", "] initialized as fake in", 1);
    assert!(
        log.contains("[rust-analyzer proj-lsp] initialized as fake in"),
        "{log}"
    );
    let first = server_pid(&log);
    assert!(runs(first));

    // lsp-shutdown stops it, and a visit of another file does not start it again.
    app.run_command("lsp-shutdown", None).unwrap();
    app.wait_for("the server stopped", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| !modeline.contains("proj-lsp  lsp"))
    });
    until_gone(first);
    app.open_file(&root.join("src/lib.rs"));
    std::thread::sleep(Duration::from_millis(500));
    let modeline = app.state()["modeline"].as_str().unwrap().to_owned();
    assert!(!modeline.contains("proj-lsp  lsp"), "{modeline}");

    // lsp-start does.
    app.run_command("lsp-start", None).unwrap();
    modeline_has(&mut app, "the server is ready again", "proj-lsp  lsp  ");
    let second = server_pid(&lsp_log_with(
        &mut app,
        "lib.rs",
        "] initialized as fake in",
        2,
    ));
    assert_ne!(first, second);

    // Untrusting the project stops it.
    app.run_command("untrust-project", None).unwrap();
    modeline_has(
        &mut app,
        "the project is restricted",
        "proj-lsp  restricted  ",
    );
    until_gone(second);
    let modeline = app.state()["modeline"].as_str().unwrap().to_owned();
    assert!(!modeline.contains("proj-lsp  lsp"), "{modeline}");
}

#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn quitting_oso_ends_its_servers() {
    let (_scratch, _root, mut app) = started("lsp-quit", &answering());
    // Its message comes after `initialize`, in a report that made `*LSP*`: `C-x b` before that
    // would make a buffer of that name of the person's.
    app.wait_for("its message", |state| {
        state["echo"].as_str() == Some("rust-analyzer: hello")
    });
    let pid = server_pid(&lsp_log_with(
        &mut app,
        "main.rs",
        "] initialized as fake in",
        1,
    ));
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
    until_gone(pid);
}

#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_server_that_keeps_crashing_stops_after_three_crashes() {
    let crashing = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {}}}]},
        {"method": "initialized", "do": [{"exit": 3}]},
    ]);
    let (_scratch, _root, mut app) = started("lsp-crash", &crashing);
    // A crash, a start again after 1 s, another after 5 s, and a third that stops it.
    app.wait_for("the server stopped for the session", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains("proj-lsp  lsp!  "))
    });
    let echo = app.state()["echo"].as_str().unwrap_or_default().to_owned();
    assert!(
        echo.starts_with("rust-analyzer: stopped after crashing 3 times"),
        "{echo}"
    );
    let log = lsp_log_with(&mut app, "main.rs", "] crashed: ", 3);
    assert_eq!(log.matches("] crashed: ").count(), 3, "{log}");
    // lsp-restart tries again.
    app.run_command("lsp-restart", None).unwrap();
    modeline_has(&mut app, "it starts again", "proj-lsp  lsp  ");
}

/// FNV-1a, 64 bits, as the fake server hashes its copy of a document.
pub(super) fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn listed(app: &mut App) {
    app.wait_for("a listing", |state| {
        state["prompts"][0]["completion"]["pending"] == false
    });
}

#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn edits_reach_the_servers_copy_and_a_write_or_a_kill_closes_it() {
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-16",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
        }}}]},
        {"method": "textDocument/didOpen", "nth": 1, "do": [
            {"notify": {"method": "window/showMessage", "params": {"type": 3, "message": "opened"}}}
        ]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let scratch = Scratch::new("lsp-sync");
    set_mode(scratch.path(), 0o700);
    let script = scratch.write(
        "conf/fake-lsp.json",
        json!({"rules": rules, "log_documents": true, "encoding": "utf-16"})
            .to_string()
            .as_bytes(),
    );
    let toml = format!(
        "[lsp.servers.rust-analyzer]\ncommand = [{:?}, {:?}]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().unwrap(),
    );
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    // The server says so once main.rs is open with it.
    app.wait_for("main.rs open with the server", |state| {
        state["echo"].as_str() == Some("rust-analyzer: opened")
    });

    // A key's edit reaches the server's copy.
    app.send_keys("é");
    let typed = format!("hash={:016x}", fnv("éfn main() {}\n".as_bytes()));
    lsp_log_with(&mut app, "main.rs", &typed, 1);

    // `C-x C-w` closes main.rs's document and opens renamed.rs's.
    app.send_keys("C-x C-w");
    listed(&mut app);
    app.send_keys(&super::typing("renamed.rs"));
    listed(&mut app);
    app.send_keys("RET");
    app.wait_for("the write", |state| {
        state["buffer"]["name"] == "renamed.rs" && state["buffer"]["modified"] == false
    });
    let log = lsp_log_with(&mut app, "renamed.rs", "/src/renamed.rs v", 1);
    assert!(
        log.lines()
            .any(|row| row.contains("stderr: closed") && row.ends_with("/src/main.rs")),
        "{log}"
    );

    // Killing the buffer closes its document.
    app.send_keys("C-x k RET");
    let back = app.state()["buffer"]["name"].as_str().unwrap().to_owned();
    let started = Instant::now();
    loop {
        let log = lsp_log(&mut app, &back);
        if log
            .lines()
            .any(|row| row.contains("stderr: closed") && row.ends_with("/src/renamed.rs"))
        {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "no close of renamed.rs:\n{log}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The built-in table's other servers start as rust-analyzer does: a Go file in a trusted
/// project starts gopls, here the fake server named by `[lsp.servers.gopls] command`, which is
/// told gopls's settings, and the modeline says nothing of a server that is not installed.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_go_file_starts_gopls_with_its_settings_and_a_missing_server_shows_nothing() {
    let scratch = Scratch::new("lsp-gopls");
    set_mode(scratch.path(), 0o700);
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {}}}]},
        {"method": "initialized", "do": [
            {"request": {"method": "workspace/configuration", "params": {"items": [{"section": "gopls"}]}}}
        ]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let script = scratch.write(
        "conf/fake-lsp.json",
        json!({"rules": rules, "log_answers": true})
            .to_string()
            .as_bytes(),
    );
    // gopls is the fake server; marksman, for the README, is a program that is not there.
    let toml = format!(
        "[lsp.servers.gopls]\ncommand = [{:?}, {:?}]\n[lsp.servers.marksman]\ncommand = [\"oso-no-such-marksman\"]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().unwrap(),
    );
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    scratch.write("proj-go/main.go", b"package main\n");
    scratch.write("proj-go/README.md", b"# go\n");
    scratch.write("proj-go/NOTES.md", b"# notes\n");
    let root = project(&scratch, "proj-go", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app =
        App::start_with_file_config_and_env(&root.join("main.go"), scratch.path(), &config, &[]);
    app.wait_until_ready();
    let state = modeline_has(&mut app, "gopls follows main.go", "proj-go  lsp  ");
    assert!(
        state["modeline"].as_str().unwrap().contains("Go"),
        "{}",
        state["modeline"]
    );
    let log = lsp_log_with(&mut app, "main.go", "stderr: answer: ", 1);
    assert!(log.contains("[gopls proj-go] initialized"), "{log}");
    assert!(log.contains(r#""usePlaceholders":true"#), "{log}");
    assert!(log.contains(r#""matcher":"CaseSensitive""#), "{log}");

    // A server that is not installed is said once, and the modeline says nothing of it.
    app.open_file(&root.join("README.md"));
    app.wait_for("marksman said not to be there", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains("oso-no-such-marksman is not installed"))
    });
    let modeline = app.state()["modeline"].as_str().unwrap().to_owned();
    assert!(!modeline.contains("lsp"), "{modeline}");

    // Another Markdown file of the project: not looked for, nor said, again.
    app.open_file(&root.join("NOTES.md"));
    std::thread::sleep(Duration::from_millis(500));
    let log = lsp_log(&mut app, "NOTES.md");
    assert_eq!(
        log.matches("oso-no-such-marksman is not installed").count(),
        1,
        "{log}"
    );
}

/// The rows of the buffer called `name`, read in the selected window, which then shows `back`.
fn rows_of(app: &mut App, name: &str, back: &str) -> String {
    app.send_keys(&format!("C-x b {} RET", super::typing(name)));
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 2000 })));
    app.send_keys(&format!("C-x b {} RET", super::typing(back)));
    text["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}

/// A configuration whose entry `name` is the fake server with `rules`, logging its answers and
/// documents.
pub(super) fn fake_as(scratch: &Scratch, name: &str, rules: &Value) -> PathBuf {
    let script = scratch.write(
        "conf/fake-lsp.json",
        json!({"rules": rules, "log_answers": true, "log_documents": true})
            .to_string()
            .as_bytes(),
    );
    let toml = format!(
        "[lsp.servers.{name}]\ncommand = [{:?}, {:?}]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().unwrap(),
    );
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    config
}

/// A trusted shell project with a zsh file and a script, the fake server as
/// bash-language-server: the app visiting `.zshrc`, and the root.
fn shell_project() -> (Scratch, PathBuf, App) {
    let scratch = Scratch::new("lsp-bash");
    set_mode(scratch.path(), 0o700);
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
        }}}]},
        {"method": "initialized", "do": [
            {"request": {"method": "workspace/configuration", "params": {"items": [{"section": "bashIde"}]}}}
        ]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = fake_as(&scratch, "bash-language-server", &rules);
    scratch.write("proj-sh/run.sh", b"echo hi\n");
    scratch.write("proj-sh/.zshrc", b"setopt prompt_subst\n");
    scratch.write("proj-sh/prompt.zsh", b"PS1='%~ '\n");
    let root = project(&scratch, "proj-sh", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let app =
        App::start_with_file_config_and_env(&root.join(".zshrc"), scratch.path(), &config, &[]);
    (scratch, root, app)
}

/// What the app's lookup finds for the helper `name`: `PATH` is passed to no child, so the app
/// has this process's, and finds the program as this does, the project left out. Its path, or
/// `""` when it is not installed.
fn helper_on_path(name: &str, root: &std::path::Path) -> String {
    oso_platform::process::Executable::from_path(name, Some(root))
        .map(|found| found.path().to_str().unwrap().to_owned())
        .unwrap_or_default()
}

/// ADR 0346, step 4: sourcekit-lsp is told of a file the person saves, one another program
/// changes, removes or makes under its buffer, and a new one the person saves; an agent's save
/// waits for the person's.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_swift_server_is_told_of_the_files_changed_on_disk() {
    let scratch = Scratch::new("lsp-files");
    set_mode(scratch.path(), 0o700);
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
        }}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = fake_as(&scratch, "sourcekit-lsp", &rules);
    let app_file = scratch.write("proj-swift/App.swift", b"let a = 1\n");
    let lib = scratch.write("proj-swift/Lib.swift", b"let b = 1\n");
    let root = project(&scratch, "proj-swift", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(&app_file, scratch.path(), &config, &[]);
    app.wait_until_ready();
    app.open_file(&lib);
    app.open_file(&app_file);
    lsp_log_with(&mut app, "App.swift", "stderr: doc ", 2);

    // The person's save, once.
    app.send_keys("x C-x C-s");
    saved_saying(&mut app, "Wrote ");
    lsp_log_with(&mut app, "App.swift", "/App.swift v2", 1);
    let log = lsp_log_with(&mut app, "App.swift", "stderr: file 2 ", 1);
    assert!(log.contains("/proj-swift/App.swift"), "{log}");

    // Another program, under a buffer no window shows: each change once.
    std::fs::write(&lib, "let b = 22\n").unwrap();
    lsp_log_with(&mut app, "App.swift", "stderr: file 2 ", 2);
    std::fs::remove_file(&lib).unwrap();
    lsp_log_with(&mut app, "App.swift", "stderr: file 3 ", 1);
    std::fs::write(&lib, "let b = 333\n").unwrap();
    lsp_log_with(&mut app, "App.swift", "stderr: file 1 ", 1);

    // The agent's save waits, and the watcher does not tell it either, over two of its looks.
    let mut agent = super::agent::let_in(&mut app);
    super::agent::insert(&mut agent, "y");
    let saved = agent.run("save-buffer", None, "change").unwrap();
    assert_eq!(saved["saved"], true, "{saved}");
    assert_eq!(saved["waits"], "server waits for the person in App.swift");
    std::thread::sleep(Duration::from_millis(2500));
    let log = lsp_log(&mut app, "App.swift");
    assert_eq!(log.matches("stderr: file ").count(), 4, "{log}");
    app.send_keys("C-x C-s");
    lsp_log_with(&mut app, "App.swift", "stderr: file 2 ", 3);

    // A new file, made by its first save. It takes neither text nor a save until it has loaded.
    app.open_file(&root.join("New.swift"));
    app.wait_until_ready();
    app.send_keys("z C-x C-s");
    saved_saying(&mut app, "Wrote ");
    let log = lsp_log_with(&mut app, "New.swift", "stderr: file 1 ", 2);
    assert_eq!(log.matches("stderr: file ").count(), 6, "{log}");
    assert!(log.contains("/proj-swift/New.swift"), "{log}");
}

/// ADR 0364, step 4: in a project not trusted a `.m` file starts nothing; trusted, one
/// sourcekit-lsp follows it, a `.mm`, a header of Objective-C's and a Swift file, each under its own
/// language, and no clangd starts for the header.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_objective_c_file_shares_swift_s_server_in_a_trusted_project() {
    let scratch = Scratch::new("lsp-objc");
    set_mode(scratch.path(), 0o700);
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
        }}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = fake_as(&scratch, "sourcekit-lsp", &rules);
    let other = scratch.write("proj-other/Far.m", b"int far;\n");
    project(&scratch, "proj-other", &[]);
    let plain = scratch.write("proj-objc/Tide.m", b"@implementation Tide\n@end\n");
    let mixed = scratch.write("proj-objc/Port.mm", b"int port;\n");
    let header = scratch.write("proj-objc/Tide.h", b"@class Tide;\n");
    let swift = scratch.write("proj-objc/App.swift", b"let a = 1\n");
    let root = project(&scratch, "proj-objc", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(&other, scratch.path(), &config, &[]);
    app.wait_until_ready();
    std::thread::sleep(Duration::from_millis(500));
    for file in [&plain, &mixed, &header, &swift] {
        app.open_file(file);
    }
    let log = lsp_log_with(&mut app, "App.swift", "stderr: doc ", 4);
    assert!(!log.contains("clangd"), "{log}");
    assert_eq!(
        log.matches("[sourcekit-lsp proj-objc] started").count(),
        1,
        "{log}"
    );
    for (name, language) in [
        ("Tide.m", "objective-c"),
        ("Port.mm", "objective-cpp"),
        ("Tide.h", "objective-cpp"),
        ("App.swift", "swift"),
    ] {
        let opened = |line: &str| {
            line.contains(&format!("stderr: language {language} "))
                && line.ends_with(&format!("/proj-objc/{name}"))
        };
        assert!(log.lines().any(opened), "{name}: {log}");
    }
    assert!(
        !log.contains("proj-other"),
        "nothing for the one not trusted: {log}"
    );
}

/// ADR 0192, step 3: a zsh file visited first starts nothing; a `.sh` of the project then
/// starts bash-language-server, which is told ShellCheck's and shfmt's absolute paths, as found
/// on `PATH`, or `""` for one not installed, which `*LSP*` and `*Messages*` say once; the zsh
/// file, a buffer of the project, is never opened with it. That the project's own copy is
/// left out is `find`'s unit test: no test may set the app's `PATH`.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_shell_script_starts_bash_language_server_with_its_helpers_and_zsh_s_files_none() {
    let (_scratch, root, mut app) = shell_project();
    app.wait_until_ready();
    let modeline = app.state()["modeline"].as_str().unwrap().to_owned();
    assert!(modeline.contains("Bash"), "{modeline}");
    app.open_file(&root.join("prompt.zsh"));
    std::thread::sleep(Duration::from_millis(500));
    let modeline = app.state()["modeline"].as_str().unwrap().to_owned();
    assert!(
        !modeline.contains("lsp"),
        "zsh's files start nothing: {modeline}"
    );

    app.open_file(&root.join("run.sh"));
    modeline_has(
        &mut app,
        "bash-language-server follows run.sh",
        "proj-sh  lsp  ",
    );
    let log = lsp_log_with(&mut app, "run.sh", "stderr: answer: ", 1);
    let answer: Value = log
        .lines()
        .find_map(|line| line.split("stderr: answer: ").nth(1))
        .map(|answer| serde_json::from_str(answer).unwrap())
        .unwrap();
    let (shellcheck, shfmt) = (
        helper_on_path("shellcheck", &root),
        helper_on_path("shfmt", &root),
    );
    assert_eq!(
        answer["result"],
        json!([{
            "explainshellEndpoint": "",
            "shellcheckPath": shellcheck,
            "shfmt": {"path": shfmt},
        }]),
        "{log}"
    );
    let helpers = [
        ("shellcheck", &shellcheck, "lint"),
        ("shfmt", &shfmt, "formatting"),
    ];
    let said = |log: &str| {
        for (name, path, without) in helpers {
            let line = format!("{name} is not installed: no {without}");
            let count = if path.is_empty() { 1 } else { 0 };
            assert_eq!(log.matches(line.as_str()).count(), count, "{log}");
        }
    };
    said(&log);
    let log = lsp_log_with(&mut app, "run.sh", "/run.sh v", 1);
    assert!(!log.contains(".zshrc"), "{log}");
    assert!(!log.contains("prompt.zsh"), "{log}");
    let messages = rows_of(&mut app, "*Messages*", "run.sh");
    for (name, path, without) in helpers {
        let line = format!("bash-language-server: {name} is not installed: no {without}");
        assert_eq!(messages.contains(&line), path.is_empty(), "{messages}");
    }

    // Started again, it is told the same, and nothing is said again.
    app.send_keys(&format!("M-x {} RET", super::typing("lsp-restart")));
    said(&lsp_log_with(&mut app, "run.sh", "stderr: answer: ", 2));
    zsh_files_stay_without_the_server(&mut app);
}

/// With bash-language-server running for `run.sh`: `.zshrc`'s buffer has no server's mark, and
/// with its mode set by hand `lsp-start` starts nothing there; `run.sh` written to a zsh name
/// is closed and not opened again.
fn zsh_files_stay_without_the_server(app: &mut App) {
    app.send_keys(&format!("C-x b {} RET", super::typing(".zshrc")));
    let modeline = app.state()["modeline"].as_str().unwrap().to_owned();
    assert!(!modeline.contains("lsp"), "{modeline}");
    app.send_keys(&format!("M-x {} RET", super::typing("bash-mode")));
    app.send_keys(&format!("M-x {} RET", super::typing("lsp-start")));
    app.wait_for("no server for a zsh file", |state| {
        state["echo"].as_str().is_some_and(|echo| {
            echo.contains("No language server for this buffer's mode and project")
        })
    });

    app.send_keys(&format!("C-x b {} RET", super::typing("run.sh")));
    app.send_keys("C-x C-w");
    listed(app);
    app.send_keys(&super::typing("run2.zsh"));
    listed(app);
    app.send_keys("RET");
    app.wait_for("the write", |state| {
        state["buffer"]["name"] == "run2.zsh" && state["buffer"]["modified"] == false
    });
    let log = lsp_log_with(app, "run2.zsh", "stderr: closed ", 1);
    assert!(
        log.lines()
            .any(|line| line.contains("stderr: closed ") && line.ends_with("/run.sh")),
        "{log}"
    );
    std::thread::sleep(Duration::from_millis(500));
    let log = lsp_log(app, "run2.zsh");
    assert!(!log.contains("run2.zsh"), "{log}");
}

/// ADR 0192, step 6: scripts whose names give no mode take their shebang's once loaded. `bin/prompt`
/// (zsh) is Bash, highlighted, and starts nothing; `bin/up` (`env -S bash`) is Bash and starts
/// bash-language-server, which opens it again after `lsp-restart`, as the buffers whose file
/// gives their mode are; `bin/console` (`ruby3.3`) is Ruby. The zsh script is never opened. That
/// a buffer that may hold secrets keeps Fundamental is the glue's unit test: the state leaves its
/// modeline out.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_script_s_shebang_gives_its_mode_and_the_server_that_follows_it() {
    let (scratch, root, mut app) = shell_project();
    scratch.write(
        "proj-sh/bin/prompt",
        b"#!/usr/bin/env zsh\nsetopt prompt_subst\n",
    );
    scratch.write("proj-sh/bin/up", b"#!/usr/bin/env -S bash -eu\necho up\n");
    scratch.write("proj-sh/bin/console", b"#!/usr/bin/env ruby3.3\nputs 1\n");
    app.wait_until_ready();

    app.open_file(&root.join("bin/prompt"));
    app.wait_for("the zsh script in Bash mode, highlighted", |state| {
        state["buffer"]["name"] == "prompt"
            && state["buffer"]["highlighted"] == true
            && state["modeline"]
                .as_str()
                .is_some_and(|modeline| modeline.contains("Bash"))
    });
    std::thread::sleep(Duration::from_millis(500));
    let modeline = app.state()["modeline"].as_str().unwrap().to_owned();
    assert!(
        !modeline.contains("lsp"),
        "a zsh shebang starts nothing: {modeline}"
    );

    app.open_file(&root.join("bin/up"));
    modeline_has(
        &mut app,
        "bash-language-server follows bin/up",
        "proj-sh  lsp  ",
    );
    let modeline = app.state()["modeline"].as_str().unwrap().to_owned();
    assert!(modeline.contains("Bash"), "{modeline}");
    lsp_log_with(&mut app, "up", "/bin/up v", 1);

    app.open_file(&root.join("bin/console"));
    modeline_has(&mut app, "the Ruby script", "Ruby");

    app.send_keys(&format!("C-x b {} RET", super::typing("up")));
    app.send_keys(&format!("M-x {} RET", super::typing("lsp-restart")));
    let log = lsp_log_with(&mut app, "up", "/bin/up v", 2);
    assert!(!log.contains("/bin/prompt"), "{log}");
    assert!(!log.contains("/bin/console"), "{log}");
}

/// ADR 0192, step 3: a `.cpp` file starts clangd with no arguments, and a `.h` of the project
/// goes to it too; with no compilation database under the root, `*LSP*` and the echo area say
/// so once.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_cpp_file_starts_clangd_and_no_database_is_said_once() {
    let scratch = Scratch::new("lsp-clangd");
    set_mode(scratch.path(), 0o700);
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
        }}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = fake_as(&scratch, "clangd", &rules);
    scratch.write("proj-cpp/main.cpp", b"int main() {}\n");
    scratch.write("proj-cpp/main.h", b"class A {};\n");
    // A database deeper than `build/` is not one clangd finds from the root.
    scratch.write("proj-cpp/out/build/compile_commands.json", b"[]\n");
    let root = project(&scratch, "proj-cpp", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app =
        App::start_with_file_config_and_env(&root.join("main.cpp"), scratch.path(), &config, &[]);
    app.wait_until_ready();
    modeline_has(&mut app, "clangd follows main.cpp", "proj-cpp  lsp  ");
    let note = format!(
        "no compile_commands.json under {}; it guesses the flags",
        root.display()
    );
    app.open_file(&root.join("main.h"));
    let log = lsp_log_with(&mut app, "main.h", "/main.h v", 1);
    assert!(log.contains("[clangd proj-cpp]"), "{log}");
    assert_eq!(log.matches(note.as_str()).count(), 1, "{log}");
    let messages = rows_of(&mut app, "*Messages*", "main.h");
    assert!(messages.contains(&format!("clangd: {note}")), "{messages}");
    let modeline = app.state()["modeline"].as_str().unwrap().to_owned();
    assert!(modeline.contains("C++"), "a header is C++'s: {modeline}");
}

/// ADR 0379, step 2: clangd is told that oso takes snippets, and a call it offers goes in with its
/// arguments, each selected in turn: typing replaces it, `TAB` goes on and `)` steps out. Step 4: one
/// put in as an argument is filled in first, and then the call around it.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_call_goes_in_with_its_arguments_and_tab_goes_through_them() {
    let scratch = Scratch::new("lsp-snippet");
    set_mode(scratch.path(), 0o700);
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "completionProvider": {},
        }}}]},
        {"method": "textDocument/completion", "do": [{"reply": {"isIncomplete": false, "items": [
            {
                "label": " add(int a, int b)",
                "filterText": "add",
                "kind": 3,
                "insertTextFormat": 2,
                "insertText": "add(${1:int a}, ${2:int b})",
            },
            {
                "label": " twice(int x)",
                "filterText": "twice",
                "kind": 3,
                "insertTextFormat": 2,
                "insertText": "twice(${1:int x})",
            },
        ]}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = fake_as(&scratch, "clangd", &rules);
    scratch.write("proj-call/main.cpp", b"\n");
    let root = project(&scratch, "proj-call", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app =
        App::start_with_file_config_and_env(&root.join("main.cpp"), scratch.path(), &config, &[]);
    app.wait_until_ready();
    // The modeline reads the same while the server starts; it is ready once it has the document.
    lsp_log_with(&mut app, "main.cpp", "stderr: doc ", 1);
    let row = |state: &Value| state["text"]["rows"][0].as_str().unwrap_or("").to_owned();
    app.send_keys("a d C-M-i");
    app.wait_for("the call", |state| row(state) == "add(int a, int b)");
    app.send_keys("1 TAB 2 )");
    let state = app.wait_for("its arguments", |state| row(state) == "add(1, 2)");
    assert_eq!(state["cursor"]["column"], 9, "{state}");
    app.send_keys("C-a C-k a d C-M-i");
    app.wait_for("the call again", |state| row(state) == "add(int a, int b)");
    app.send_keys("t w C-M-i");
    app.wait_for("one in it", |state| {
        row(state) == "add(twice(int x), int b)"
    });
    app.send_keys("5 TAB TAB 2 )");
    let state = app.wait_for("both", |state| row(state) == "add(twice(5), 2)");
    assert_eq!(state["cursor"]["column"], 16, "{state}");
    // Step 4b: at two cursors, each call has its arguments typed at once.
    app.send_keys("C-a C-k RET M-< C-SPC C-n C-x SPC");
    app.wait_for("two cursors", |state| state["cursor"]["count"] == 2);
    app.send_keys("a d C-M-i");
    let rows = |state: &Value| {
        let rows = state["text"]["rows"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        (rows.iter().take(2))
            .map(|row| row.as_str().unwrap_or("").to_owned())
            .collect::<Vec<_>>()
    };
    app.wait_for("both calls", |state| {
        rows(state) == ["add(int a, int b)"; 2]
    });
    app.send_keys("1 TAB 2 )");
    let state = app.wait_for("their arguments", |state| rows(state) == ["add(1, 2)"; 2]);
    assert_eq!(state["cursor"]["count"], 2, "{state}");
}

/// Step 3 (ADR 0379): a template goes in with its lines indented, `TAB` going on to its body, and
/// `M-RET` puts in a function's name alone.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_template_goes_in_indented_and_m_ret_puts_in_a_name_alone() {
    let scratch = Scratch::new("lsp-template");
    set_mode(scratch.path(), 0o700);
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "completionProvider": {},
        }}}]},
        {"method": "textDocument/completion", "do": [{"reply": {"isIncomplete": false, "items": [
            {
                "label": " while (condition) {statements}",
                "filterText": "while",
                "kind": 15,
                "insertTextFormat": 2,
                "insertText": "while (${1:condition}) {\n$0\n}",
            },
            {
                "label": " do {statements}while (expression)",
                "filterText": "do",
                "kind": 15,
                "insertTextFormat": 2,
                "insertText": "do {\n${1:statements}\n}while ($0)",
            },
            {
                "label": " add(int a, int b)",
                "filterText": "add",
                "kind": 3,
                "insertTextFormat": 2,
                "insertText": "add(${1:int a}, ${2:int b})",
            },
            {
                "label": " adder(int a)",
                "filterText": "adder",
                "kind": 3,
                "insertTextFormat": 2,
                "insertText": "adder(${1:int a})",
            },
        ]}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = fake_as(&scratch, "clangd", &rules);
    scratch.write("proj-loop/main.cpp", b"int main() {\n    \n}\n");
    let root = project(&scratch, "proj-loop", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app =
        App::start_with_file_config_and_env(&root.join("main.cpp"), scratch.path(), &config, &[]);
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.cpp", "stderr: doc ", 1);
    let row = |state: &Value, at: usize| {
        let row = state["text"]["rows"][at].as_str().unwrap_or("");
        row.trim_end().to_owned()
    };
    app.send_keys("C-n C-e w h i C-M-i");
    app.wait_for("the loop", |state| {
        row(state, 1) == "    while (condition) {" && row(state, 3) == "    }"
    });
    // Two rows start with `ad`, so the list opens; its first goes in by its name.
    app.send_keys("g o TAB a d C-M-i");
    app.wait_for("the list", |state| !state["popup"].is_null());
    app.send_keys("M-RET ;");
    let state = app.wait_for("its body", |state| row(state, 2) == "      add;");
    assert_eq!(row(&state, 1), "    while (go) {", "{state}");
    // A body with text in it goes one level in too.
    app.send_keys("RET d o C-M-i");
    app.wait_for("the body's text", |state| {
        row(state, 3) == "      do {"
            && row(state, 4) == "        statements"
            && row(state, 5) == "      }while ()"
    });
    app.send_keys("g o ; TAB x");
    app.wait_for("the condition", |state| {
        row(state, 4) == "        go;" && row(state, 5) == "      }while (x)"
    });
}

/// ADR 0379, step 5a: rust-analyzer is told that oso takes snippets. A row after a value takes the
/// value in, also when more was typed since, and with two cursors it goes in only at the
/// one the list is at.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_row_after_a_value_takes_it_in_at_the_list_s_cursor() {
    let scratch = Scratch::new("lsp-value");
    set_mode(scratch.path(), 0o700);
    let range = |start: u32, end: u32| json!({"start": {"line": 0, "character": start}, "end": {"line": 0, "character": end}});
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "completionProvider": {"triggerCharacters": ["."]},
        }}}]},
        {"method": "textDocument/completion", "do": [{"reply": {"isIncomplete": false, "items": [
            {
                "label": "len",
                "filterText": "len",
                "kind": 2,
                "insertTextFormat": 2,
                "textEdit": {"newText": "len()$0", "range": range(2, 2)},
            },
            {
                "label": "dbg",
                "filterText": "dbg",
                "kind": 15,
                "insertTextFormat": 2,
                "textEdit": {"newText": "dbg!(${1:c})", "range": range(2, 2)},
                "additionalTextEdits": [{"newText": "", "range": range(0, 2)}],
            },
        ]}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = fake_as(&scratch, "rust-analyzer", &rules);
    let root = project(&scratch, "proj-value", &["main.rs"]);
    scratch.write("proj-value/src/main.rs", b"\n\n");
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let file = root.join("src/main.rs");
    let mut app = App::start_with_file_config_and_env(&file, scratch.path(), &config, &[]);
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.rs", "stderr: doc ", 1);
    let rows = |state: &Value| {
        [0, 1].map(|at| {
            state["text"]["rows"][at]
                .as_str()
                .unwrap_or("")
                .trim_end()
                .to_owned()
        })
    };
    app.send_keys("c .");
    app.wait_for("the list", |state| !state["popup"].is_null());
    app.send_keys("d b TAB");
    app.wait_for("the value in the row", |state| rows(state)[0] == "dbg!(c)");
    app.send_keys("x )");
    let state = app.wait_for("its argument", |state| rows(state)[0] == "dbg!(x)");
    assert_eq!(state["cursor"]["column"], 7, "{state}");
    // The list is at the cursor where the region ended: the first line's.
    app.send_keys("C-a C-k C-n C-SPC C-p C-x SPC");
    app.wait_for("two cursors", |state| state["cursor"]["count"] == 2);
    app.send_keys("c .");
    app.wait_for("the list again", |state| !state["popup"].is_null());
    app.send_keys("d b TAB");
    app.wait_for("the list's alone", |state| {
        rows(state) == ["dbg!(c)", "c.db"]
    });
}

/// Step 6 (ADR 0138, Diagnostics): a report for `main.rs`'s first version, which the fake server
/// sends as the file opens, shows its counts in the modeline; `M-g n` and `M-g p` move to each
/// diagnostic and wrap, and the echo area says the one at point once the cursor stays on it;
/// an edit before it keeps the move on it.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn diagnostics_are_counted_moved_to_and_said_at_point() {
    let scratch = Scratch::new("lsp-diagnostics");
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    let uri = oso_lsp::uri::from_path(&root.join("src/main.rs")).unwrap();
    let range = |start: u32, end: u32| json!({"start": {"line": 0, "character": start}, "end": {"line": 0, "character": end}});
    // `fn main() {}`: a warning on `fn`, an error on `main`, and a hint, which is not counted.
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
        }}}]},
        {"method": "textDocument/didOpen", "nth": 1, "do": [
            {"notify": {"method": "textDocument/publishDiagnostics", "params": {
                "uri": uri,
                "version": 1,
                "diagnostics": [
                    {"range": range(0, 2), "severity": 2, "message": "unused"},
                    {"range": range(3, 7), "severity": 1, "message": "mismatched types\nmore"},
                    {"range": range(8, 9), "severity": 4, "message": "a hint"},
                ],
            }}}
        ]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = config(&scratch, &rules);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    modeline_has(&mut app, "the counts", "proj-lsp  lsp E1 W1  ");

    // `M-g n` goes to `main`, and the echo area says its first line once the cursor stays.
    app.send_keys("M-g n");
    app.wait_for("the message at point", |state| {
        state["echo"].as_str() == Some("rust-analyzer: mismatched types")
            && state["cursor"]["column"] == 3
    });
    // Past the last it wraps to the first, the hint skipped, and says so before its line.
    app.send_keys("M-g M-n");
    app.wait_for("the wrap", |state| {
        state["echo"].as_str() == Some("Wrapped \u{b7} rust-analyzer: unused")
            && state["cursor"]["column"] == 0
    });
    // Before the first it wraps to the last.
    app.send_keys("M-g p");
    app.wait_for("the wrap back", |state| state["cursor"]["column"] == 3);

    // Text typed before `main` moves it, and `M-g n` from the start still lands on it.
    app.send_keys("C-a x x");
    app.send_keys("C-a M-g n M-g n");
    app.wait_for("main, moved", |state| state["cursor"]["column"] == 5);
    let modeline = app.state()["modeline"].as_str().unwrap().to_owned();
    assert!(modeline.contains("lsp E1 W1  "), "{modeline}");
}

/// ADR 0192, step 4: a Ruby file in a trusted project starts ruby-lsp, here the fake server
/// named by `[lsp.servers.ruby-lsp] command`, which publishes nothing and answers pulls only: the
/// pull as the file opens shows its counts, and typing asks again once it rests, giving back the
/// last result's id, whose new report replaces the old.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_ruby_file_s_diagnostics_are_pulled_from_ruby_lsp() {
    let scratch = Scratch::new("lsp-ruby-pull");
    set_mode(scratch.path(), 0o700);
    scratch.write("proj-rb/app.rb", b"def x; end\n");
    let root = project(&scratch, "proj-rb", &[]);
    let range = |start: u32, end: u32| json!({"start": {"line": 0, "character": start}, "end": {"line": 0, "character": end}});
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "diagnosticProvider": {"interFileDependencies": false, "workspaceDiagnostics": false},
        }}}]},
        {"method": "textDocument/diagnostic", "nth": 1, "do": [{"reply": {
            "kind": "full", "resultId": "r1",
            "items": [{"range": range(0, 3), "severity": 1, "message": "a def"}],
        }}]},
        {"method": "textDocument/diagnostic", "do": [{"reply": {
            "kind": "full", "resultId": "r2",
            "items": [{"range": range(4, 5), "severity": 2, "message": "a name"}],
        }}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let script = scratch.write(
        "conf/fake-lsp.json",
        json!({"rules": rules, "log_positions": true})
            .to_string()
            .as_bytes(),
    );
    let toml = format!(
        "[lsp.servers.ruby-lsp]\ncommand = [{:?}, {:?}]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().unwrap(),
    );
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app =
        App::start_with_file_config_and_env(&root.join("app.rb"), scratch.path(), &config, &[]);
    app.wait_until_ready();
    let state = modeline_has(&mut app, "the pulled counts", "proj-rb  lsp E1  ");
    assert!(
        state["modeline"].as_str().unwrap().contains("Ruby"),
        "{}",
        state["modeline"]
    );
    let log = lsp_log_with(
        &mut app,
        "app.rb",
        "stderr: asked textDocument/diagnostic",
        1,
    );
    assert!(log.contains("[ruby-lsp proj-rb] initialized"), "{log}");
    assert!(log.contains("app.rb id=2 previous=null"), "{log}");

    // Typing asks again once it rests, with the last result's id; the new report replaces it.
    app.send_keys("C-e x");
    modeline_has(&mut app, "the counts of the next pull", "proj-rb  lsp W1  ");
    let log = lsp_log_with(
        &mut app,
        "app.rb",
        "stderr: asked textDocument/diagnostic",
        2,
    );
    assert!(log.contains(r#"previous="r1""#), "{log}");
}

/// `C-c C-d` shows the server's description in a float at point, `C-v` scrolls it, a press over
/// it keeps it (ADR 0269), and the next key closes it and does what it always does.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_description_shows_at_point_scrolls_and_goes_with_the_next_key() {
    let scratch = Scratch::new("lsp-hover");
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    let lines: String = (1..=40)
        .map(|n| format!("Line {n} of the docs.\n\n"))
        .collect();
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "hoverProvider": true,
        }}}]},
        {"method": "textDocument/hover", "do": [{"reply": {"contents": {
            "kind": "markdown",
            "value": format!("```rust\nfn main()\n```\n\n{lines}"),
        }}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = config(&scratch, &rules);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    modeline_has(&mut app, "the server is ready", "proj-lsp  lsp  ");
    // `lsp` reads the same while the server starts; it is ready once `*LSP*` says so.
    lsp_log_with(&mut app, "main.rs", "] initialized in ", 1);

    let before = app.screenshot();
    app.send_keys("C-c C-d");
    app.wait_for("the description", |state| state["hover"]["top"] == 0);
    let shown = app.screenshot();
    // The whole frame, as the float sits below the first line, past the topmost block of text
    // that `foreground` reads.
    let rows = 0..shown.height;
    assert!(
        shown.differs_in(&before, rows.clone()) > 0,
        "the float is drawn"
    );
    // `C-v` scrolls it, not the buffer. Only macOS draws text so far (ADR 0036): elsewhere
    // the float's rows look the same scrolled, and the state alone is checked.
    app.send_keys("C-v");
    let state = app.wait_for("its next page", |state| state["hover"]["top"] == 18);
    if cfg!(target_os = "macos") {
        assert!(
            app.screenshot().differs_in(&shown, rows) > 0,
            "the float shows its next rows"
        );
    }
    // A press over it keeps it, and its release (ADR 0269).
    let px = |part: usize| state["hover"]["px"][part].as_f64().unwrap();
    let over = json!({ "x": px(0) + px(2) / 2.0, "y": px(1) + px(3) / 2.0 });
    app.call("mouse", Some(json!({ "press": "left", "at": over })));
    app.call("mouse", Some(json!({ "release": "left", "at": over })));
    assert_eq!(app.state()["hover"]["top"], 18, "it stays");
    // The next key closes it and moves the cursor as ever.
    app.send_keys("C-f");
    app.wait_for("it closed and the key ran", |state| {
        state["hover"].is_null() && state["cursor"]["column"] == 1
    });
}

/// A project whose `main.rs` the fake server follows; it reports an error in it and a warning in
/// `lib.rs`, which no buffer holds, and none in that any more once it is told of a save.
#[cfg(unix)]
pub(super) fn reporting(name: &str) -> (Scratch, App) {
    let scratch = Scratch::new(name);
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    scratch.write(
        "proj-lsp/src/lib.rs",
        b"// one\n// two\npub fn unused() {}\n",
    );
    let main = oso_lsp::uri::from_path(&root.join("src/main.rs")).unwrap();
    let lib = oso_lsp::uri::from_path(&root.join("src/lib.rs")).unwrap();
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
        }}}]},
        {"method": "textDocument/didOpen", "nth": 1, "do": [
            {"notify": {"method": "textDocument/publishDiagnostics", "params": {
                "uri": lib,
                "diagnostics": [
                    {"range": range(2, 7, 13), "severity": 2, "source": "rustc", "message": "unused   function"},
                ],
            }}},
            {"notify": {"method": "textDocument/publishDiagnostics", "params": {
                "uri": main,
                "version": 1,
                "diagnostics": [
                    {"range": range(0, 3, 7), "severity": 1, "message": "mismatched types"},
                ],
            }}},
        ]},
        {"method": "textDocument/didSave", "nth": 1, "do": [
            {"notify": {"method": "textDocument/publishDiagnostics", "params": {"uri": lib, "diagnostics": []}}},
        ]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = config(&scratch, &rules);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    modeline_has(&mut app, "the counts", "proj-lsp  lsp E1  ");
    (scratch, app)
}

/// `M-g d` lists the project's diagnostics, the current buffer's first, then a file no buffer
/// holds, whose row previews its place read from the file; `RET` visits it at that place.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn diagnostics_are_listed_previewed_and_gone_to() {
    let (_scratch, mut app) = reporting("lsp-diagnostics-list");
    app.send_keys("M-g d");
    let state = app.wait_for("the rows", |state| {
        state["prompts"][0]["completion"]["count"] == 2
    });
    let prompt = &state["prompts"][0];
    assert_eq!(prompt["prompt"], "Diagnostics in proj-lsp:");
    assert_eq!(
        prompt["completion"]["rows"],
        json!([
            "src/main.rs:1: error: mismatched types",
            "src/lib.rs:3: warning: unused function"
        ])
    );
    assert_eq!(
        prompt["completion"]["selected"], 0,
        "the first at or after point"
    );
    assert_eq!(prompt["completion"]["preview_kind"], "buffer");

    // The file no buffer holds is read for the preview, by its line.
    app.send_keys("C-n");
    app.wait_for("the file's excerpt", |state| {
        state["prompts"][0]["completion"]["preview_kind"] == "excerpt"
    });

    app.send_keys("RET");
    app.wait_for("the place in lib.rs", |state| {
        state["buffer"]["name"] == "lib.rs"
            && state["cursor"]["row"] == 2
            && state["cursor"]["column"] == 7
    });
}

/// An agent reads a buffer's diagnostics through the channel's `diagnostics`, hints left out,
/// and `state` gives the buffer's server and its counts (step 11).
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_reads_the_diagnostics_and_the_counts() {
    let scratch = Scratch::new("lsp-agent-diagnostics");
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    let uri = oso_lsp::uri::from_path(&root.join("src/main.rs")).unwrap();
    let range = |start: u32, end: u32| json!({"start": {"line": 0, "character": start}, "end": {"line": 0, "character": end}});
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
        }}}]},
        {"method": "textDocument/didOpen", "nth": 1, "do": [
            {"notify": {"method": "textDocument/publishDiagnostics", "params": {
                "uri": uri,
                "version": 1,
                "diagnostics": [
                    {"range": range(0, 2), "severity": 2, "message": "unused"},
                    {"range": range(3, 7), "severity": 1, "message": "mismatched\u{202e} types"},
                    {"range": range(8, 9), "severity": 4, "message": "a hint"},
                ],
            }}}
        ]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = config(&scratch, &rules);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    modeline_has(&mut app, "the counts", "proj-lsp  lsp E1 W1  ");
    let mut agent = super::agent::let_in(&mut app);

    let answer = agent.call("diagnostics", None).unwrap();
    let entries = answer["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "no hint: {answer}");
    assert_eq!(
        (&entries[0]["severity"], &entries[0]["column"]),
        (&json!("warning"), &json!(1))
    );
    assert_eq!(
        entries[1]["message"], "mismatched\\u{202e} types",
        "escaped for the agent"
    );
    assert_eq!(entries[1]["server"], "rust-analyzer");
    assert_eq!(answer["more"], 0);

    let state = agent.call("state", None).unwrap();
    assert_eq!(state["version"], 4);
    let buffer = state["buffers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|buffer| buffer["name"] == "main.rs")
        .unwrap();
    assert_eq!(buffer["server"]["name"], "rust-analyzer");
    assert_eq!(
        buffer["diagnostics"],
        json!({ "errors": 1, "warnings": 1, "information": 0 })
    );
}

/// A project whose `main.rs` the fake server follows, scripted with definitions and references
/// in it and in `lib/std.rs`, outside any project; the app on `main.rs`, its server following
/// it, and the file outside's URI.
pub(super) fn answering_places(name: &str) -> (Scratch, App, String) {
    let scratch = Scratch::new(name);
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    // Outside any project: no `.git` above it in the scratch directory.
    let outside = scratch.write("lib/std.rs", b"// std\npub fn main() {}\n");
    let here = oso_lsp::uri::from_path(&root.join("src/main.rs")).unwrap();
    let there = oso_lsp::uri::from_path(&outside).unwrap();
    let range = |line: u32, character: u32| json!({"start": {"line": line, "character": character}, "end": {"line": line, "character": character + 4}});
    let script = json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {
                "positionEncoding": "utf-8",
                "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            }}}]},
            {"method": "textDocument/definition", "nth": 1, "do": [
                {"reply": {"uri": here, "range": range(0, 3)}}
            ]},
            {"method": "textDocument/definition", "nth": 2, "do": [
                {"reply": [{"uri": there, "range": range(1, 7)}, {"uri": here, "range": range(0, 3)}]}
            ]},
            {"method": "textDocument/definition", "nth": 3, "do": [
                {"sleep_ms": 800},
                {"reply": {"uri": there, "range": range(1, 7)}}
            ]},
            {"method": "textDocument/references", "nth": 1, "do": [
                {"reply": [
                    {"uri": here, "range": range(0, 3)},
                    {"uri": there, "range": range(1, 7)},
                    {"uri": here, "range": range(0, 0)},
                ]}
            ]},
            {"method": "textDocument/references", "nth": 2, "do": [
                {"reply": [{"uri": here, "range": range(0, 3)}]}
            ]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "log_documents": true,
        "log_positions": true,
        "encoding": "utf-8",
    });
    let script = scratch.write("conf/fake-lsp.json", script.to_string().as_bytes());
    let toml = format!(
        "[lsp.servers.rust-analyzer]\ncommand = [{:?}, {:?}]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().expect("a UTF-8 scratch path"),
    );
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.rs", "stderr: doc ", 1);
    (scratch, app, there)
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_definition_is_gone_to_and_back_and_a_file_outside_the_project_joins() {
    let (_scratch, mut app, there) = answering_places("lsp-definition");

    // One answer: there, then back and forward again.
    app.send_keys("C-e M-.");
    app.wait_for("the definition", |state| state["cursor"]["column"] == 3);
    app.send_keys("M-,");
    app.wait_for("back", |state| state["cursor"]["column"] == 12);
    app.send_keys("C-M-,");
    app.wait_for("forward", |state| state["cursor"]["column"] == 3);

    // Two answers: listed, in the server's order, the file outside the project read for its
    // row, and for `C-M-n`, which draws it behind the float (ADR 0233); `RET` on it goes there,
    // and it joins the server.
    app.send_keys("M-.");
    let state = app.wait_for("the list of definitions", |state| {
        state["prompts"][0]["completion"]["count"] == 2
    });
    let prompt = &state["prompts"][0];
    assert_eq!(prompt["prompt"], "Definitions:");
    let rows = prompt["completion"]["rows"].clone();
    let first = rows[0].as_str().unwrap_or_default();
    assert!(first.ends_with("std.rs:2: pub fn main() {}"), "{rows}");
    assert_eq!(rows[1], "src/main.rs:1: fn main() {}", "{rows}");
    assert!(
        prompt["completion"]["behind_kind"].is_null(),
        "nothing until C-M-n"
    );
    app.send_keys("C-M-n");
    app.wait_for("the file's lines behind", |state| {
        state["prompts"][0]["completion"]["behind_kind"] == "excerpt"
    });
    app.send_keys("RET");
    app.wait_for("the file outside", |state| {
        state["buffer"]["name"] == "std.rs"
            && state["cursor"]["row"] == 1
            && state["cursor"]["column"] == 7
    });
    let log = lsp_log_with(&mut app, "std.rs", "stderr: doc ", 2);
    assert!(log.contains(&format!("stderr: doc {there} v1")), "{log}");
    assert!(log.contains("asked textDocument/definition 0:3"), "{log}");
    modeline_has(&mut app, "the server follows it", "lsp");

    // Back to main.rs; killing std.rs closes it with the server.
    app.send_keys("M-,");
    app.wait_for("back in main.rs", |state| {
        state["buffer"]["name"] == "main.rs"
    });
    app.send_keys(&format!("C-x k {} RET", super::typing("std.rs")));
    let log = lsp_log_with(&mut app, "main.rs", "stderr: closed ", 1);
    assert!(log.contains(&format!("stderr: closed {there}")), "{log}");

    // An answer that comes once the person moved on does not move them back.
    app.send_keys("C-a M-. C-e");
    lsp_log_with(&mut app, "main.rs", "answered with 1 place in", 2);
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "main.rs");
    assert_eq!(state["cursor"]["column"], 12);
}

/// `M-?` lists the references grouped by file, in the order the server first named each; `RET`
/// goes to the one picked in a file no buffer holds, `M-,` comes back, and one reference is gone
/// to at once.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn references_are_listed_by_file_and_one_is_gone_to_at_once() {
    let (_scratch, mut app, _) = answering_places("lsp-references");
    app.send_keys("C-e");
    app.wait_for("the line's end", |state| state["cursor"]["column"] == 12);

    app.send_keys("M-?");
    let state = app.wait_for("the list of references", |state| {
        state["prompts"][0]["completion"]["count"] == 3
    });
    let prompt = &state["prompts"][0];
    assert_eq!(prompt["prompt"], "References:");
    let rows = prompt["completion"]["rows"].clone();
    assert_eq!(rows[0], "src/main.rs:1: fn main() {}", "{rows}");
    assert_eq!(rows[1], "src/main.rs:1: fn main() {}", "{rows}");
    let last = rows[2].as_str().unwrap_or_default();
    assert!(last.ends_with("std.rs:2: pub fn main() {}"), "{rows}");
    // `C-M-n` draws the open buffer's place behind the float, and moving keeps it (ADR 0233).
    app.send_keys("C-M-n");
    app.wait_for("main.rs's place behind", |state| {
        state["prompts"][0]["completion"]["behind_kind"] == "place"
    });
    app.send_keys("C-n C-n");
    let state = app.state();
    assert_eq!(state["prompts"][0]["completion"]["behind_kind"], "place");
    assert_eq!(
        state["cursor"]["column"], 12,
        "the window itself never moved"
    );
    app.send_keys("RET");
    app.wait_for("the reference outside", |state| {
        state["buffer"]["name"] == "std.rs"
            && state["cursor"]["row"] == 1
            && state["cursor"]["column"] == 7
    });
    app.send_keys("M-,");
    app.wait_for("back in main.rs", |state| {
        state["buffer"]["name"] == "main.rs" && state["cursor"]["column"] == 12
    });

    // One reference is gone to at once.
    app.send_keys("M-?");
    app.wait_for("the one reference", |state| {
        state["cursor"]["column"] == 3 && state["echo"] == "1 reference"
    });
}

/// The agent reads the list of references the person has open as the person sees it: its rows
/// and the one selected, with no preview, as the person's shows behind the float on `C-M-n`
/// only (ADR 0233); its own `M-?` is still refused, and says where to look (ADR 0138, step 15).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agent_reads_the_list_of_references_the_person_has_open() {
    let (_scratch, mut app, _) = answering_places("lsp-agent-references");
    let mut agent = super::agent::let_in(&mut app);
    app.send_keys("C-e");
    app.wait_for("the line's end", |state| state["cursor"]["column"] == 12);
    // The list opens once the answer came; a key before then moves on and drops it.
    app.send_keys("M-?");
    app.wait_for("the list of references", |state| {
        state["prompts"][0]["completion"]["count"] == 3
    });
    app.send_keys("C-n");
    app.wait_for("the second reference selected", |state| {
        let completion = &state["prompts"][0]["completion"];
        completion["count"] == 3 && completion["selected"] == 1
    });
    let started = std::time::Instant::now();
    let list = loop {
        let state = agent.call("state", None).unwrap();
        let list = state["prompts"][0]["list"].clone();
        if list["selected"] == 1 {
            break list;
        }
        assert!(started.elapsed().as_secs() < 10, "no list: {state}");
        std::thread::sleep(std::time::Duration::from_millis(50));
    };
    assert_eq!(list["of"], "references");
    assert_eq!(list["server"], "rust-analyzer");
    assert_eq!(list["count"], 3);
    let rows = &list["rows"];
    assert_eq!(
        rows[0],
        json!({ "path": "src/main.rs", "line": 1, "text": "fn main() {}" }),
        "{list}"
    );
    let outside = rows[2]["path"].as_str().unwrap_or_default();
    assert!(outside.ends_with("std.rs"), "{list}");
    assert_eq!(
        (&rows[2]["line"], &rows[2]["text"]),
        (&json!(2), &json!("pub fn main() {}"))
    );
    assert_eq!(list["preview"], Value::Null, "{list}");

    app.send_keys("C-g");
    app.wait_for("the list closed", |state| state["prompts"] == json!([]));
    std::thread::sleep(std::time::Duration::from_millis(1300));
    let why = agent
        .run("lsp-find-references", None, "look")
        .expect_err("the agent's own M-? is refused");
    assert!(why.contains("`state`"), "{why}");
}

/// `C-M-i` asks for completions and opens the popup under the word, its items matched against
/// it in the server's order; typing narrows it, and `TAB` inserts the server's edit, replacing
/// the word. The matches' common prefix goes in first, and a sole match goes in whole, as
/// Emacs's `completion-at-point` does with Corfu, and a row not the first is previewed in place
/// of the word, going in before a key not the popup's own (ADR 0238).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn completion_at_point_pops_up_narrows_and_inserts() {
    let scratch = Scratch::new("lsp-completion");
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    let script = completion_at_point_script();
    let script = scratch.write("conf/fake-lsp.json", script.to_string().as_bytes());
    let toml = format!(
        "[lsp.servers.rust-analyzer]\ncommand = [{:?}, {:?}]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().expect("a UTF-8 scratch path"),
    );
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.rs", "stderr: doc ", 1);

    app.send_keys("M-> f o C-M-i");
    let state = app.wait_for("the popup", |state| !state["popup"].is_null());
    assert_eq!(state["popup"]["rows"], json!(["foo", "format"]), "{state}");
    assert_eq!(state["popup"]["selected"], 0);

    app.send_keys("r");
    app.wait_for("narrowed", |state| {
        state["popup"]["rows"] == json!(["format"])
    });
    app.send_keys("TAB");
    let state = app.wait_for("inserted", |state| state["popup"].is_null());
    assert_eq!(state["cursor"]["row"], 1);
    assert_eq!(state["cursor"]["column"], 9);
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 3 })));
    assert!(text.to_string().contains("format!()"), "{text}");

    // The second answer's matches share `print`, which goes in before the popup shows. The
    // rows below are read trimmed, whatever `RET` indented them by.
    let row = |state: &Value, at: usize| {
        let row = state["text"]["rows"][at].as_str().unwrap_or_default();
        (row.trim_start().to_owned(), row.len())
    };
    app.send_keys("RET p r i C-M-i");
    let state = app.wait_for("the popup after the prefix", |state| {
        !state["popup"].is_null()
    });
    assert_eq!(
        state["popup"]["rows"],
        json!(["println", "printf"]),
        "{state}"
    );
    let (text, end) = row(&state, 2);
    assert_eq!(text, "print", "{state}");
    assert_eq!(state["cursor"]["column"], end, "{state}");
    // The second row is previewed in place of the word, nothing changed yet (ADR 0238); a key
    // not the popup's own puts it in first.
    app.send_keys("C-n");
    let state = app.wait_for("the preview", |state| {
        state["popup"]["preview"] == json!("printf")
    });
    assert_eq!(row(&state, 2).0, "print", "{state}");
    app.send_keys("C-e");
    let state = app.wait_for("the preview in", |state| row(state, 2).0 == "printf");
    assert!(state["popup"].is_null(), "{state}");
    // The third's one match goes in whole, with no popup.
    app.send_keys("C-g RET p r i n t l C-M-i");
    let state = app.wait_for("the sole match in", |state| row(state, 3).0 == "println");
    assert!(state["popup"].is_null(), "{state}");
    assert_eq!(state["cursor"]["column"], row(&state, 3).1, "{state}");
    // Last: showing the log closes a popup.
    // The fake server's stderr comes in its own time: waited for, as each line below.
    lsp_log_with(&mut app, "main.rs", "asked textDocument/completion 1:2", 1);
    lsp_log_with(&mut app, "main.rs", "answered with 3 completions", 1);
}

/// The fake server's script for `C-M-i`: a list with a server's edit, then one whose matches
/// share a prefix longer than the word, then one with a single match.
fn completion_at_point_script() -> Value {
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {
                "positionEncoding": "utf-8",
                "textDocumentSync": {"openClose": true, "change": 2, "save": true},
                "completionProvider": {},
            }}}]},
            {"method": "textDocument/completion", "nth": 2, "do": [{"reply": {"isIncomplete": false, "items": [
                {"label": "println", "kind": 3, "sortText": "1"},
                {"label": "printf", "kind": 3, "sortText": "2"},
            ]}}]},
            {"method": "textDocument/completion", "nth": 3, "do": [{"reply": {"isIncomplete": false, "items": [
                {"label": "println", "kind": 3},
                {"label": "format", "kind": 3},
            ]}}]},
            {"method": "textDocument/completion", "do": [{"reply": {"isIncomplete": false, "items": [
                {"label": "format", "kind": 3, "detail": "macro format!", "textEdit": {"range": range(1, 0, 2), "newText": "format!()"}},
                {"label": "foo", "kind": 6},
                {"label": "bar", "kind": 6},
            ]}}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "log_documents": true,
        "log_positions": true,
        "encoding": "utf-8",
    })
}

/// Row `row` of the file's text, as `get-text` gives it.
fn text_row(app: &mut App, row: usize) -> String {
    let text = app.call("get-text", Some(json!({ "start_row": row, "rows": 1 })));
    text.to_string()
}

/// Where row `index` of the popup `state` shows is, its middle, or its left padding's: the
/// popup's rows share its height, and a column of padding is at each side.
fn popup_row_at(state: &Value, index: usize, padding: bool) -> Value {
    let px = |part: usize| state["popup"]["px"][part].as_f64().unwrap();
    let rows = state["popup"]["rows"].as_array().unwrap().len();
    let row = px(3) / rows as f64;
    let x = if padding {
        px(0) + 2.0
    } else {
        px(0) + px(2) / 2.0
    };
    json!({ "x": x, "y": px(1) + (index as f64 + 0.5) * row })
}

/// The mouse over the completion popup, as Corfu's (ADR 0269, step 2): the wheel over it
/// scrolls its rows, a press of another button or on its padding keeps it, as its release does,
/// and a left press on a row inserts that row. A press outside puts the previewed row in first,
/// as a key not the popup's own does (ADR 0238), then acts beneath; so does a wheel turn
/// elsewhere, before it scrolls.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_mouse_scrolls_the_popup_inserts_a_clicked_row_and_a_press_outside_its_preview() {
    let scratch = Scratch::new("lsp-popup-mouse");
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    let items: Vec<Value> = (1..=15)
        .map(|n| json!({ "label": format!("fo{n:02}"), "kind": 3, "sortText": format!("{n:02}") }))
        .collect();
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "completionProvider": {},
        }}}]},
        {"method": "textDocument/completion", "do": [{"reply": {"isIncomplete": false, "items": items}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = config(&scratch, &rules);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.rs", "] initialized in ", 1);

    app.send_keys("M-> f o C-M-i");
    let state = app.wait_for("the popup", |state| !state["popup"].is_null());
    assert_eq!(state["popup"]["rows"][0], "fo01", "{state}");
    // The wheel over it scrolls its rows; the selection stays among them.
    let middle = popup_row_at(&state, 5, false);
    app.call("wheel", Some(json!({ "lines": [0, -1], "at": middle })));
    let state = app.wait_for("its rows scrolled", |state| {
        state["popup"]["rows"][0] == "fo04"
    });
    assert_eq!(state["popup"]["selected"], 0, "{state}");
    // A right press and its release, and a left press on its padding, keep it.
    app.call("mouse", Some(json!({ "press": "right", "at": middle })));
    app.call("mouse", Some(json!({ "release": "right", "at": middle })));
    let padding = popup_row_at(&state, 2, true);
    app.call("mouse", Some(json!({ "press": "left", "at": padding })));
    app.call("mouse", Some(json!({ "release": "left", "at": padding })));
    let state = app.state();
    assert_eq!(state["popup"]["rows"][0], "fo04", "it stays: {state}");
    // A left press on a row inserts it.
    let row = popup_row_at(&state, 2, false);
    app.call("mouse", Some(json!({ "press": "left", "at": row })));
    app.call("mouse", Some(json!({ "release": "left", "at": row })));
    let state = app.wait_for("the row in", |state| state["popup"].is_null());
    assert!(text_row(&mut app, 1).contains("fo06"), "{state}");

    // A press outside puts the previewed row in, then moves point beneath. The row clicked in
    // leads now, the one chosen before (ADR 0295).
    app.send_keys("RET f o C-M-i");
    let state = app.wait_for("the popup again", |state| !state["popup"].is_null());
    let rows = &state["popup"]["rows"];
    assert_eq!(
        (&rows[0], &rows[1]),
        (&json!("fo06"), &json!("fo01")),
        "{state}"
    );
    app.send_keys("C-n");
    app.wait_for("the preview", |state| state["popup"]["preview"] == "fo01");
    // On the first row's text, under the window's header and past the gutter, where a press
    // moves point (ADR 0183, ADR 0300).
    let first = state["windows"][0]["area"]["row"].clone();
    let corner = json!({ "row": first, "column": 6 });
    app.call("mouse", Some(json!({ "press": "left", "at": corner })));
    app.call("mouse", Some(json!({ "release": "left", "at": corner })));
    let state = app.wait_for("the preview in", |state| state["popup"].is_null());
    assert!(text_row(&mut app, 2).contains("fo01"), "{state}");
    assert_eq!(state["cursor"]["row"], 0, "point moved beneath: {state}");

    // A wheel turn elsewhere puts it in too. The previewed row that went in leads now, then the
    // row clicked in.
    app.send_keys("M-> RET f o C-M-i");
    let state = app.wait_for("the popup a third time", |state| !state["popup"].is_null());
    let rows = &state["popup"]["rows"];
    let first = (&rows[0], &rows[1], &rows[2]);
    assert_eq!(
        first,
        (&json!("fo01"), &json!("fo06"), &json!("fo02")),
        "{state}"
    );
    app.send_keys("C-n C-n");
    app.wait_for("the third row's preview", |state| {
        state["popup"]["preview"] == "fo02"
    });
    app.call("wheel", Some(json!({ "lines": [0, 1], "at": corner })));
    app.wait_for("the wheel's preview in", |state| state["popup"].is_null());
    assert!(text_row(&mut app, 3).contains("fo02"));
}

/// The person's typing asks by itself: a trigger character at once, three identifier
/// characters once the typing rests. The selected item is resolved, and `TAB` inserts it with
/// the `use` line its resolve gave, as one step. `RET` inserts the first row at once, as
/// `corfu-preselect` `valid`, and a word typed whole that is the only item opens nothing, so
/// `RET` then breaks the line (ADR 0236).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn typing_opens_the_completion_popup_and_a_resolved_use_line_goes_in_with_it() {
    let scratch = Scratch::new("lsp-completion-typed");
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    let script = typed_completion_script();
    let script = scratch.write("conf/fake-lsp.json", script.to_string().as_bytes());
    let toml = format!(
        "[lsp.servers.rust-analyzer]\ncommand = [{:?}, {:?}]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().expect("a UTF-8 scratch path"),
    );
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.rs", "stderr: doc ", 1);

    // A trigger character asks at once; the first row is resolved.
    app.send_keys("M-> x .");
    let state = app.wait_for("the popup", |state| !state["popup"].is_null());
    assert_eq!(state["popup"]["rows"], json!(["len", "abcdef"]), "{state}");
    // Its resolve's edit comes with it: wait for it to be asked and answered, then insert.
    std::thread::sleep(Duration::from_millis(400));
    app.send_keys("TAB");
    app.wait_for("inserted", |state| state["popup"].is_null());
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 4 })));
    let rows = text["rows"].clone();
    assert_eq!(rows[0], "use std::fmt;", "{text}");
    assert_eq!(rows[2], "x.len", "{text}");

    // Three identifier characters ask once the typing rests.
    app.send_keys("RET a b c");
    let state = app.wait_for("the popup after the rest", |state| {
        !state["popup"].is_null()
    });
    assert_eq!(state["popup"]["rows"], json!(["abcdef"]), "{state}");
    assert_eq!(state["popup"]["selected"], 0, "{state}");
    // `RET` inserts the first row at once, and breaks no line: the cursor ends the row, which
    // the `RET` before indented.
    app.send_keys("RET");
    let state = app.wait_for("inserted by RET", |state| state["popup"].is_null());
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 4 })));
    let row = text["rows"][3].as_str().unwrap_or_default();
    assert_eq!(row.trim_start(), "abcdef", "{text}");
    assert_eq!(state["cursor"]["row"], 3, "{state}");
    assert_eq!(state["cursor"]["column"], row.len(), "{state}");

    // The word typed whole, the server's only match for it: no popup, and `RET` breaks the line.
    app.send_keys("RET a b c d e f");
    lsp_log_with(&mut app, "main.rs", "answered with 2 completions", 3);
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        app.state()["popup"].is_null(),
        "a sole exact match opens nothing"
    );
    app.send_keys("RET");
    app.wait_for("the line broken", |state| state["cursor"]["row"] == 5);
    let text = app.call("get-text", Some(json!({ "start_row": 4, "rows": 1 })));
    assert_eq!(
        text["rows"][0].as_str().map(str::trim_start),
        Some("abcdef"),
        "{text}"
    );
    lsp_log_with(&mut app, "main.rs", "resolved with 1 more edits", 1);
}

/// A trigger character's ask answered with no items, or failed, asks once more at once, as a
/// server may answer from the text before the character went in (ruby-lsp while its worker is
/// busy); the second answer opens the popup. Only once: two empty answers in a row open
/// nothing and ask no third time.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_trigger_characters_empty_or_failed_answer_asks_once_more() {
    let scratch = Scratch::new("lsp-completion-trigger-again");
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    let items = json!([
        {"label": "len", "kind": 2, "sortText": "1"},
        {"label": "abcdef", "kind": 3, "sortText": "2"},
    ]);
    let method = "textDocument/completion";
    let completion = |n: usize, step: Value| json!({"method": method, "nth": n, "do": [step]});
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "completionProvider": {"triggerCharacters": ["."]},
        }}}]},
        completion(1, json!({"reply": []})),
        completion(2, json!({"reply": items})),
        completion(3, json!({"error": {"code": -32603, "message": "stale"}})),
        completion(4, json!({"reply": items})),
        completion(5, json!({"reply": []})),
        completion(6, json!({"reply": []})),
        {"method": "textDocument/completion", "do": [{"reply": items}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = config(&scratch, &rules);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.rs", "] initialized in ", 1);
    let asked = "asked textDocument/completion";

    // An empty answer: asked again, and the second answer's items show.
    app.send_keys("M-> x .");
    let state = app.wait_for("the popup after an empty answer", |state| {
        !state["popup"].is_null()
    });
    assert_eq!(state["popup"]["rows"], json!(["len", "abcdef"]), "{state}");
    app.send_keys("C-g");
    app.wait_for("closed", |state| state["popup"].is_null());
    // The log is read in its own buffer, so only once no answer is awaited.
    lsp_log_with(&mut app, "main.rs", asked, 2);

    // A failed answer: the same, and nothing is said of the failure.
    app.send_keys("RET y .");
    let state = app.wait_for("the popup after a failed answer", |state| {
        !state["popup"].is_null()
    });
    assert_eq!(state["popup"]["rows"], json!(["len", "abcdef"]), "{state}");
    let echo = state["echo"].as_str().unwrap_or_default();
    assert!(!echo.contains("stale"), "{state}");
    app.send_keys("C-g");
    app.wait_for("closed", |state| state["popup"].is_null());
    lsp_log_with(&mut app, "main.rs", asked, 4);

    // Two empty answers: no popup, and no third ask.
    app.send_keys("RET z .");
    std::thread::sleep(Duration::from_millis(1000));
    assert!(app.state()["popup"].is_null(), "nothing to show");
    let log = lsp_log_with(&mut app, "main.rs", "answered with 0 completions", 3);
    assert_eq!(log.matches(asked).count(), 6, "{log}");
}

/// The fake server's script for typed completion: two items, a `.` trigger, and a `use` line
/// from the first resolve only.
fn typed_completion_script() -> Value {
    let at = |line: u32, character: u32| json!({"line": line, "character": character});
    json!({
        "rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {
                "positionEncoding": "utf-8",
                "textDocumentSync": {"openClose": true, "change": 2, "save": true},
                "completionProvider": {"triggerCharacters": ["."], "resolveProvider": true},
            }}}]},
            {"method": "textDocument/completion", "do": [{"reply": [
                {"label": "len", "kind": 2, "sortText": "1", "data": 1},
                {"label": "abcdef", "kind": 3, "sortText": "2", "data": 2},
            ]}]},
            {"method": "completionItem/resolve", "nth": 1, "do": [{"reply": {
                "label": "len",
                "additionalTextEdits": [{"range": {"start": at(0, 0), "end": at(0, 0)}, "newText": "use std::fmt;\n"}],
            }}]},
            // Later resolves give nothing more, so that the flow's `RET` inserts one row.
            {"method": "completionItem/resolve", "do": [{"reply": {"label": "abcdef"}}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ],
        "log_documents": true,
        "encoding": "utf-8",
    })
}

/// The fake server's rules for code actions in the file at `uri`: one with its edit, one
/// disabled, and the preferred one, whose edit comes with its resolve.
fn code_action_rules(uri: &str) -> Value {
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "codeActionProvider": {"resolveProvider": true},
        }}}]},
        {"method": "textDocument/codeAction", "do": [{"reply": [
            {"title": "Add a comment", "kind": "refactor", "edit": {"changes": {uri: [
                {"range": range(0, 0, 0), "newText": "// hi\n"},
            ]}}},
            {"title": "Inline it", "kind": "refactor.inline", "disabled": {"reason": "nothing to inline"}},
            {"title": "Rename to start", "kind": "quickfix", "isPreferred": true, "data": {"id": 1}},
        ]}]},
        {"method": "codeAction/resolve", "do": [{"reply": {
            "title": "Rename to start",
            "edit": {"changes": {uri: [{"range": range(0, 3, 7), "newText": "start"}]}},
        }}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ])
}

/// `C-c C-r` lists the server's code actions, the preferred one selected and a disabled one
/// refused; `RET` resolves the picked action's edit and applies it, and another applies at once,
/// each one step to undo.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn code_actions_are_listed_picked_resolved_and_applied_one_step_each() {
    let scratch = Scratch::new("lsp-code-actions");
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    let uri = oso_lsp::uri::from_path(&root.join("src/main.rs")).unwrap();
    let rules = code_action_rules(&uri);
    let config = config(&scratch, &rules);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.rs", "] initialized in ", 1);
    let text = |app: &mut App| {
        app.call("get-text", Some(json!({ "start_row": 0, "rows": 3 })))
            .to_string()
    };

    app.send_keys("C-c C-r");
    let state = app.wait_for("the list of code actions", |state| {
        state["prompts"][0]["completion"]["count"] == 3
    });
    let prompt = &state["prompts"][0];
    assert_eq!(prompt["prompt"], "Code action:");
    assert_eq!(
        prompt["completion"]["rows"],
        json!(["Add a comment", "Inline it", "Rename to start"]),
        "{prompt}"
    );
    assert_eq!(prompt["completion"]["selected"], 2, "the preferred one");
    // A disabled one is refused, and the list stays.
    app.send_keys("C-p RET");
    app.wait_for("refused", |state| {
        state["prompts"][0]["message"] == "This code action is disabled: nothing to inline"
    });
    app.send_keys("C-n RET");
    // The echo first: showing `*LSP*` below clears it.
    app.wait_for("resolved and applied", |state| {
        state["prompts"].as_array().is_some_and(Vec::is_empty)
            && state["echo"]
                .as_str()
                .is_some_and(|echo| echo.contains("1 edit in 1 buffer"))
    });
    lsp_log_with(&mut app, "main.rs", "resolved a code action", 1);
    assert!(text(&mut app).contains("fn start()"), "{}", text(&mut app));

    // Another applies at once, its edit in the answer.
    app.send_keys("C-c C-r");
    app.wait_for("the list again", |state| {
        state["prompts"][0]["completion"]["count"] == 3
    });
    app.send_keys("C-p C-p RET");
    app.wait_for("commented", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains("Add a comment"))
    });
    assert!(text(&mut app).contains("// hi"), "{}", text(&mut app));
    // One undo takes the whole action back, and only it.
    app.send_keys("C-z");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut after = text(&mut app);
    while after.contains("// hi") && std::time::Instant::now() < deadline {
        after = text(&mut app);
    }
    assert!(
        !after.contains("// hi") && after.contains("fn start()"),
        "{after}"
    );
}

/// The fake server's rules for 13b: an action whose edit changes `lib`, a file no buffer holds,
/// and one that runs a declared command, whose edit of `main` comes as `workspace/applyEdit`.
fn code_action_file_rules(main: &str, lib: &str) -> Value {
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "codeActionProvider": true,
            "executeCommandProvider": {"commands": ["fake.fix"]},
        }}}]},
        {"method": "textDocument/codeAction", "do": [{"reply": [
            {"title": "Edit the library", "edit": {"changes": {lib: [
                {"range": range(0, 0, 0), "newText": "// edited\n"},
            ]}}},
            {"title": "Fix by command", "command": {"title": "Fix", "command": "fake.fix"}},
        ]}]},
        {"method": "workspace/executeCommand", "do": [
            {"request": {"method": "workspace/applyEdit", "params": {"edit": {"changes": {main: [
                {"range": range(0, 3, 7), "newText": "begin"},
            ]}}}}},
            {"sleep_ms": 300},
            {"reply": null},
        ]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ])
}

/// An action that changes a file no buffer holds asks first, and `y` opens it and applies the
/// edit; an action that runs a declared command applies the edit the server sends while it runs.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_code_action_opens_a_file_after_a_yes_and_a_command_s_edit_applies() {
    let scratch = Scratch::new("lsp-code-action-files");
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    scratch.write("proj-lsp/src/lib.rs", b"pub fn lib() {}\n");
    let main = oso_lsp::uri::from_path(&root.join("src/main.rs")).unwrap();
    let lib = oso_lsp::uri::from_path(&root.join("src/lib.rs")).unwrap();
    let config = config(&scratch, &code_action_file_rules(&main, &lib));
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.rs", "] initialized in ", 1);

    app.send_keys("C-c C-r");
    app.wait_for("the list", |state| {
        state["prompts"][0]["completion"]["count"] == 2
    });
    app.send_keys("RET");
    let state = app.wait_for("the question", |state| {
        state["prompts"][0]["prompt"]
            .as_str()
            .is_some_and(|prompt| prompt.contains("1 not open"))
    });
    assert!(state["buffers"].to_string().contains("main.rs"), "{state}");
    app.send_keys("y");
    let state = app.wait_for("the library edited", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains("1 edit in 1 buffer"))
    });
    let lib_buffer = state["buffers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|buffer| buffer["name"] == "lib.rs")
        .cloned()
        .unwrap_or_else(|| panic!("lib.rs opened: {state}"));
    assert_eq!(lib_buffer["modified"], true, "{lib_buffer}");
    assert_eq!(state["buffer"]["name"], "main.rs", "it opened unshown");

    // A declared command's edit, as it runs.
    app.send_keys("C-c C-r");
    app.wait_for("the list again", |state| {
        state["prompts"][0]["completion"]["count"] == 2
    });
    app.send_keys("C-n RET");
    app.wait_for("the command's edit", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains("1 edit in 1 buffer"))
            && state["buffer"]["modified"] == true
    });
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 2 })));
    assert!(text.to_string().contains("fn begin()"), "{text}");
}

fn rename_rules(main: &str, lib: &str) -> Value {
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "renameProvider": {"prepareProvider": true},
        }}}]},
        {"method": "textDocument/prepareRename", "do": [{"reply": {
            "range": range(1, 8, 13), "placeholder": "value",
        }}]},
        {"method": "textDocument/rename", "do": [{"reply": {"changes": {
            main: [
                {"range": range(1, 8, 13), "newText": "count"},
                {"range": range(2, 15, 20), "newText": "count"},
            ],
            lib: [{"range": range(0, 7, 12), "newText": "count"}],
        }}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ])
}

/// Renames `value` at its place in `main.rs` to `name`, its old name checked on `M-n`, and
/// gives the rows the preview shows.
fn rename_to_preview(app: &mut App, name: &str) -> String {
    app.send_keys("M-< C-n C-a C-f C-f C-f C-f C-f C-f C-f C-f");
    app.send_keys(&format!("M-x {} RET", super::typing("lsp-rename")));
    app.wait_for("the prompt", |state| {
        state["prompts"][0]["prompt"].as_str() == Some("Rename \u{2018}value\u{2019} to: ")
    });
    app.send_keys("M-n");
    app.wait_for("the old name on M-n", |state| {
        state["prompts"][0]["text"] == "value"
    });
    app.send_keys(&format!("C-a C-k {} RET", super::typing(name)));
    app.wait_for("the preview", |state| {
        state["buffer"]["name"] == "*lsp-rename*"
    });
    let shown = app.call("get-text", Some(json!({ "start_row": 0, "rows": 20 })));
    shown["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}

/// `M-x lsp-rename` reads the new name with the old on `M-n`, shows every changed line in
/// `*lsp-rename*`, a file no buffer holds among them, and `y` applies it all, one step to undo in
/// each buffer, the file opened unshown and unsaved; `n` leaves everything as it was.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_symbol_is_renamed_across_files_after_the_preview() {
    let scratch = Scratch::new("lsp-rename");
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    let text = "fn main() {\n    let value = 1;\n    println!(\"{value}\");\n}\n";
    scratch.write("proj-lsp/src/main.rs", text.as_bytes());
    scratch.write("proj-lsp/src/lib.rs", b"pub fn value() {}\n");
    let main = oso_lsp::uri::from_path(&root.join("src/main.rs")).unwrap();
    let lib = oso_lsp::uri::from_path(&root.join("src/lib.rs")).unwrap();
    let config = config(&scratch, &rename_rules(&main, &lib));
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.rs", "] initialized in ", 1);
    let shown = rename_to_preview(&mut app, "count");
    assert!(
        shown.contains("renames \u{2018}value\u{2019} to \u{2018}count\u{2019}: 3 edits in 2 files (1 opened for it, unshown)"),
        "{shown}"
    );
    assert!(shown.contains("     2 -     let value = 1;"), "{shown}");
    assert!(shown.contains("     2 +     let count = 1;"), "{shown}");
    assert!(
        shown.contains("     3 +     println!(\"{count}\");"),
        "{shown}"
    );
    assert!(shown.contains("src/lib.rs (1 edit)"), "{shown}");
    assert!(shown.contains("     1 + pub fn count() {}"), "{shown}");
    app.send_keys("y");
    let state = app.wait_for("the rename applied", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains("3 edits in 2 buffers, unsaved; C-x s saves"))
    });
    assert_eq!(state["buffer"]["name"], "main.rs", "{state}");
    assert!(
        !state["buffers"].to_string().contains("*lsp-rename*"),
        "{state}"
    );
    let lib_buffer = state["buffers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|buffer| buffer["name"] == "lib.rs")
        .cloned()
        .unwrap_or_else(|| panic!("lib.rs opened: {state}"));
    assert_eq!(lib_buffer["modified"], true, "{lib_buffer}");
    let rows = app.call("get-text", Some(json!({ "start_row": 1, "rows": 2 })));
    assert!(rows.to_string().contains("let count = 1;"), "{rows}");
    assert!(rows.to_string().contains("{count}"), "{rows}");
    // One step to undo in the buffer.
    app.send_keys("C-z");
    let rows = app.call("get-text", Some(json!({ "start_row": 1, "rows": 2 })));
    assert!(rows.to_string().contains("let value = 1;"), "{rows}");
    assert!(rows.to_string().contains("{value}"), "{rows}");

    // `n` drops it, and nothing changes.
    let shown = rename_to_preview(&mut app, "other");
    assert!(shown.contains("to \u{2018}other\u{2019}"), "{shown}");
    app.send_keys("n");
    let state = app.wait_for("the rename dropped", |state| {
        state["buffer"]["name"] == "main.rs"
            && state["echo"]
                .as_str()
                .is_some_and(|echo| echo.contains("rename not applied"))
    });
    assert!(
        !state["buffers"].to_string().contains("*lsp-rename*"),
        "{state}"
    );
    let rows = app.call("get-text", Some(json!({ "start_row": 1, "rows": 1 })));
    assert!(rows.to_string().contains("let value = 1;"), "{rows}");
}

fn format_rules() -> Value {
    let range = |line: u32, start: u32, end: u32| json!({"start": {"line": line, "character": start}, "end": {"line": line, "character": end}});
    let edits = json!([
        {"range": range(1, 0, 2), "newText": "    "},
        {"range": range(2, 9, 10), "newText": " = "},
    ]);
    json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "documentFormattingProvider": true,
        }}}]},
        {"method": "textDocument/formatting", "nth": 1, "do": [{"reply": edits.clone()}]},
        {"method": "textDocument/formatting", "nth": 2, "do": [{"sleep_ms": 1500}, {"reply": edits}]},
        {"method": "textDocument/formatting", "nth": 3, "do": [{"hang": true}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ])
}

/// `M-x lsp-format-buffer` asks with the buffer's indentation and applies the server's edits as
/// one change to undo, the cursor kept on its character and the buffer left unsaved; a buffer
/// changed while the server answers is left as it is; and `C-g` stops a format that waits,
/// telling the server.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_buffer_is_formatted_whole_as_one_change_or_left_as_it_is() {
    let scratch = Scratch::new("lsp-format");
    set_mode(scratch.path(), 0o700);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    let text = "fn main() {\n  let a = 1;\n    let b=2;\n}\n";
    scratch.write("proj-lsp/src/main.rs", text.as_bytes());
    let script = json!({"rules": format_rules(), "log_positions": true});
    let config = config_of(&scratch, &script);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(
        &root.join("src/main.rs"),
        scratch.path(),
        &config,
        &[],
    );
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.rs", "] initialized in ", 1);
    let rows = |app: &mut App| {
        let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 4 })));
        (text["rows"].as_array().unwrap().iter())
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("\n")
    };
    // Past line 2's indentation, wherever `C-a` leaves the cursor: the format widens the
    // indentation from two columns to four, so the cursor's character moves two to the right.
    app.send_keys("M-< C-n C-e C-b C-b C-b C-b");
    let before = app.state();
    assert_eq!(before["cursor"]["row"], 1, "{before}");
    let column = before["cursor"]["column"].as_u64().unwrap();
    assert!(column >= 2, "past the indentation: {before}");
    app.send_keys(&format!("M-x {} RET", super::typing("lsp-format-buffer")));
    let state = app.wait_for("the format applied", |state| {
        state["echo"].as_str().is_some_and(|echo| {
            echo.contains("formatted the buffer: 2 edits, unsaved; C-x C-s saves")
        })
    });
    assert_eq!(state["buffer"]["modified"], true, "{state}");
    assert_eq!(
        (&state["cursor"]["row"], &state["cursor"]["column"]),
        (&json!(1), &json!(column + 2)),
        "on its character still: {state}"
    );
    assert_eq!(
        rows(&mut app),
        "fn main() {\n    let a = 1;\n    let b = 2;\n}"
    );
    let log = lsp_log_with(
        &mut app,
        "main.rs",
        "asked textDocument/formatting tabSize=4 insertSpaces=true",
        1,
    );
    assert!(log.contains("formatted with 2 edits"), "{log}");
    // One change to undo.
    app.send_keys("C-z");
    app.wait_for("the format undone", |state| {
        state["buffer"]["modified"] == false
    });
    assert_eq!(rows(&mut app), "fn main() {\n  let a = 1;\n    let b=2;\n}");

    // Typed into while the server answers: left as it is.
    app.send_keys(&format!("M-x {} RET", super::typing("lsp-format-buffer")));
    app.send_keys("M-> x");
    app.wait_for("the late format refused", |state| {
        state["echo"] == "Buffer changed while formatting; format again"
    });
    assert_eq!(rows(&mut app), "fn main() {\n  let a = 1;\n    let b=2;\n}");
    let typed = app.call("get-text", Some(json!({ "start_row": 4, "rows": 1 })));
    assert_eq!(typed["rows"], json!(["x"]), "{typed}");

    // `C-g` stops one that waits, and the server hears.
    app.send_keys(&format!("M-x {} RET", super::typing("lsp-format-buffer")));
    app.wait_for("the format waiting", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains("formats\u{2026} (C-g stops)"))
    });
    app.send_keys("C-g");
    app.wait_for("the format stopped", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.ends_with(": format stopped"))
    });
    lsp_log_with(&mut app, "main.rs", "stderr: cancel ", 1);
}

/// A trusted project's Dart file, which holds `var a=1;` on its second line, open in the app with
/// the fake server as `dart`, whose formattings are answered by `formats`, each what the server
/// does of the first, the second and so on.
fn dart_formatting(name: &str, formats: &[Value]) -> (Scratch, PathBuf, App) {
    let scratch = Scratch::new(name);
    set_mode(scratch.path(), 0o700);
    let mut rules = vec![
        json!({"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "documentFormattingProvider": true,
        }}}]}),
        json!({"method": "shutdown", "do": [{"reply": null}]}),
    ];
    for (n, does) in formats.iter().enumerate() {
        rules.push(json!({"method": "textDocument/formatting", "nth": n + 1, "do": does}));
    }
    let script = json!({"rules": rules, "log_positions": true});
    let script = scratch.write("conf/fake-lsp.json", script.to_string().as_bytes());
    let toml = format!(
        "[lsp.servers.dart]\ncommand = [{:?}, {:?}]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().expect("a UTF-8 scratch path"),
    );
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let file = scratch.write("proj-dart/main.dart", b"void main() {\n  var a=1;\n}\n");
    let root = project(&scratch, "proj-dart", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(&file, scratch.path(), &config, &[]);
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.dart", "] initialized in ", 1);
    (scratch, file, app)
}

/// The fake server's edit that spaces the `=` of [`dart_formatting`]'s second line.
fn spaced_equals() -> Value {
    json!([{
        "range": {"start": {"line": 1, "character": 7}, "end": {"line": 1, "character": 8}},
        "newText": " = ",
    }])
}

/// Waits until the save ended and the echo area says `said`.
fn saved_saying(app: &mut App, said: &'static str) -> Value {
    app.wait_for(said, move |state| {
        state["buffer"]["modified"] == false
            && state["echo"]
                .as_str()
                .is_some_and(|echo| echo.contains(said))
    })
}

/// ADR 0343, step 5: `C-x C-s` in a Dart buffer writes the text as its server formats it, with
/// the final newline, and one `C-z` takes both back; a file the server gives no formatting for is
/// written as it is, and the echo area says why, as it does with the server stopped.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_dart_save_is_formatted_before_it_is_written_and_undoes_as_one_step() {
    let formats = [
        json!([{"reply": spaced_equals()}]),
        json!([{"reply": null}]),
    ];
    let (_scratch, file, mut app) = dart_formatting("lsp-format-save", &formats);
    app.send_keys("M-> x C-x C-s");
    saved_saying(&mut app, "Wrote ");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "void main() {\n  var a = 1;\n}\nx\n"
    );
    app.send_keys("C-z");
    let undone = app.call("get-text", Some(json!({ "start_row": 0, "rows": 5 })));
    assert_eq!(
        undone["rows"],
        json!(["void main() {", "  var a=1;", "}", "x"]),
        "{undone}"
    );
    app.send_keys("C-x C-s");
    saved_saying(&mut app, "Saved, not formatted: syntax errors");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "void main() {\n  var a=1;\n}\nx\n"
    );

    app.send_keys(&format!("M-x {} RET", super::typing("lsp-shutdown")));
    lsp_log_with(&mut app, "main.dart", "] ended: ", 1);
    app.send_keys("M-> y C-x C-s");
    saved_saying(
        &mut app,
        "Saved, not formatted: no language server follows it",
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "void main() {\n  var a=1;\n}\nx\ny\n"
    );
}

/// ADR 0343, step 5: a server that does not answer within a second is told to stop, and the file
/// is written as it is; the keys go on meanwhile, and `C-g` writes it at once.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_save_whose_server_is_slow_is_written_as_it_is_after_a_second() {
    let formats = [
        json!([{"sleep_ms": 3000}, {"reply": spaced_equals()}]),
        json!([{"hang": true}]),
    ];
    let (_scratch, file, mut app) = dart_formatting("lsp-format-slow", &formats);
    app.send_keys("M-> x C-x C-s");
    app.wait_for("the wait said", |state| {
        state["echo"] == "Formatting\u{2026}"
    });
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "void main() {\n  var a=1;\n}\n",
        "not written yet"
    );
    app.send_keys("M-<");
    assert_eq!(app.state()["cursor"]["row"], 0);
    saved_saying(&mut app, "Saved, not formatted: dart did not answer in 1 s");
    let written = "void main() {\n  var a=1;\n}\nx\n";
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written);
    // The late answer changes nothing.
    lsp_log_with(&mut app, "main.dart", "stderr: cancel ", 1);
    assert_eq!(app.state()["buffer"]["modified"], false);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), written);

    // `C-g` ends the wait, and the file is written at once. Sent apart, as a person's keys are:
    // the wait begins once the save's own event ends.
    app.send_keys("M-> y C-x C-s");
    app.send_keys("C-g");
    saved_saying(&mut app, "Saved, not formatted: stopped");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        format!("{written}y\n")
    );
}

/// ADR 0343, step 5, and ADR 0118: an agent's save writes at once, asks the server nothing and
/// says that the format waits; the person's `C-x C-s` then formats the buffer, unmodified as it
/// is, and lets the mark go.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agents_dart_save_leaves_its_format_to_the_persons_next_save() {
    let formats = [json!([{"reply": spaced_equals()}])];
    let (_scratch, file, mut app) = dart_formatting("lsp-format-agent", &formats);
    app.send_keys("M->");
    let mut agent = super::agent::let_in(&mut app);
    super::agent::insert(&mut agent, "x\n");
    let saved = agent.run("save-buffer", None, "change").unwrap();
    assert_eq!(saved["saved"], true, "{saved}");
    assert_eq!(
        saved["waits"],
        "server, format waits for the person in main.dart"
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "void main() {\n  var a=1;\n}\nx\n"
    );
    modeline_has(&mut app, "what waits", "waits: server, format");
    let log = lsp_log(&mut app, "main.dart");
    assert!(!log.contains("asked textDocument/formatting"), "{log}");

    app.send_keys("C-x C-s");
    let state = saved_saying(&mut app, "Wrote ");
    assert!(!state["modeline"].to_string().contains("waits"), "{state}");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "void main() {\n  var a = 1;\n}\nx\n"
    );
}

/// Three trusted projects with `node_modules`, in a scratch directory with an empty
/// configuration: TypeScript 6's, with its own server and a tsc that fails; TypeScript 7's,
/// with its own tsc and a server not to use; and TypeScript 6's whose tsserver.js anyone can
/// change. Each program says its arguments on stderr, which `*LSP*` shows, and runs the fake
/// server.
#[cfg(unix)]
fn typescript_projects() -> (Scratch, PathBuf, [PathBuf; 3]) {
    let scratch = Scratch::new("lsp-typescript");
    set_mode(scratch.path(), 0o700);
    let script = scratch.write(
        "conf/fake-lsp.json",
        json!({"rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {}, "serverInfo": {"name": "fake"}}}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ]})
        .to_string()
        .as_bytes(),
    );
    let config = scratch.write("conf/config.toml", b"");
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let fake = super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server"));
    // A program of the project's `node_modules/.bin` that says its arguments and runs the fake
    // server, or, as TypeScript 6's tsc does when asked for `--lsp`, fails at once.
    let program = |project: &str, name: &str, runs: bool| {
        let body = if runs {
            format!(
                "#!/bin/sh\necho \"{name} ran with $*\" >&2\nexec {:?} {:?}\n",
                fake,
                script.to_str().unwrap()
            )
        } else {
            "#!/bin/sh\necho \"error TS5023: Unknown compiler option '--lsp'.\"\nexit 1\n".into()
        };
        let path = scratch.write(
            &format!("{project}/node_modules/.bin/{name}"),
            body.as_bytes(),
        );
        set_mode(&path, 0o755);
    };
    let mut records = String::new();
    // Each visits its own file, so that buffers are told by their names.
    let mut root_of = |name: &str| {
        scratch.write(&format!("{name}/{name}.ts"), b"export const a = 1;\n");
        let root = project(&scratch, name, &[]);
        records.push_str(&record_line(&root));
        root
    };
    // TypeScript 6: tsserver.js, its own server and a tsc that fails.
    let six = root_of("proj-ts6");
    scratch.write("proj-ts6/node_modules/typescript/lib/tsserver.js", b"");
    program("proj-ts6", "typescript-language-server", true);
    program("proj-ts6", "tsc", false);
    // TypeScript 7: no tsserver.js, its own tsc, and a server that is not used.
    let seven = root_of("proj-ts7");
    scratch.write("proj-ts7/node_modules/typescript/lib/tsc.js", b"");
    program("proj-ts7", "tsc", true);
    program("proj-ts7", "typescript-language-server", true);
    // TypeScript 6 whose tsserver.js anyone can change.
    let open = root_of("proj-ts6-open");
    let shared = scratch.write("proj-ts6-open/node_modules/typescript/lib/tsserver.js", b"");
    set_mode(&shared, 0o666);
    program("proj-ts6-open", "typescript-language-server", true);
    program("proj-ts6-open", "tsc", true);
    let record = scratch.write("conf/trusted-projects", records.as_bytes());
    set_mode(&record, 0o600);
    (scratch, config, [six, seven, open])
}

/// ADR 0138, "A TypeScript before 7 never runs `tsc --lsp`, as amended": in a project whose
/// TypeScript has `tsserver.js` (before 7), the project's typescript-language-server runs with
/// `--stdio`, never its `tsc`, which knows no `--lsp`; in one without (TypeScript 7), the
/// project's `tsc` runs with `--lsp --stdio`; and one whose `tsserver.js` others can change
/// gets no server, and `*LSP*` says why. Each program in `node_modules/.bin` is a script
/// that says its arguments on stderr, which `*LSP*` shows, and runs the fake server. What `PATH`
/// holds is `find`'s unit tests: no flow may set the app's `PATH`.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_typescript_before_7_runs_its_language_server_and_7_its_tsc() {
    let (scratch, config, [six, seven, open]) = typescript_projects();
    let first = six.join("proj-ts6.ts");
    let mut app = App::start_with_file_config_and_env(&first, scratch.path(), &config, &[]);
    app.wait_until_ready();
    modeline_has(&mut app, "TypeScript 6's server", "proj-ts6  lsp  ");
    lsp_log_with(&mut app, "proj-ts6.ts", "] initialized as fake in", 1);
    // A program's stderr comes in its own time, by another thread: waited for.
    let said = "typescript-language-server ran with --stdio";
    let log = lsp_log_with(&mut app, "proj-ts6.ts", said, 1);
    assert!(
        log.contains(&format!(
            "started {}",
            six.join("node_modules/.bin/typescript-language-server")
                .display()
        )),
        "{log}"
    );
    assert!(!log.contains("TS5023"), "its tsc never runs:\n{log}");

    app.open_file(&seven.join("proj-ts7.ts"));
    modeline_has(&mut app, "TypeScript 7's tsc", "proj-ts7  lsp  ");
    lsp_log_with(&mut app, "proj-ts7.ts", "] initialized as fake in", 2);
    let log = lsp_log_with(&mut app, "proj-ts7.ts", "tsc ran with --lsp --stdio", 1);
    assert_eq!(
        log.matches("typescript-language-server ran with").count(),
        1,
        "only TypeScript 6's server:\n{log}"
    );

    app.open_file(&open.join("proj-ts6-open.ts"));
    app.wait_for("no server starts", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains("typescript: not started"))
    });
    let log = lsp_log_with(&mut app, "proj-ts6-open.ts", "] not started: ", 1);
    assert!(
        log.contains(
            "[typescript proj-ts6-open] not started: the project's TypeScript is older than 7, \
             whose tsc has no --lsp, and its node_modules/typescript/lib/tsserver.js is not \
             used: others can change it, or the way to it"
        ),
        "{log}"
    );
    assert!(!log.contains("[typescript proj-ts6-open] started"), "{log}");
    let modeline = app.state()["modeline"].as_str().unwrap().to_owned();
    assert!(!modeline.contains("proj-ts6-open  lsp"), "{modeline}");
}

/// ADR 0343, step 4: a Dart file's server is the `dart` of the SDK that the project's
/// `.fvm/flutter_sdk` leads to, started with `language-server` and told the settings of `dart`;
/// a link that leads out of the version manager's `versions` starts nothing, and `*LSP*` says
/// why. The SDKs are made up: their `dart` is a script that runs the fake server. Each project
/// has a link, which decides alone, so `PATH`, which no flow may set, is never looked at; and the
/// home and the version manager's directory are the flow's own.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_dart_file_starts_the_server_of_the_sdk_its_project_links_to() {
    let scratch = Scratch::new("lsp-dart");
    set_mode(scratch.path(), 0o700);
    let script = scratch.write(
        "conf/fake-lsp.json",
        json!({"rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {}, "serverInfo": {"name": "fake"}}}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ]})
        .to_string()
        .as_bytes(),
    );
    let config = scratch.write("conf/config.toml", b"");
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let sdk = |name: &str| {
        let dart = scratch.write(
            &format!("{name}/bin/cache/dart-sdk/bin/dart"),
            format!(
                "#!/bin/sh\necho \"dart ran with $*\" >&2\nexec {:?} {:?}\n",
                super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
                script.to_str().unwrap()
            )
            .as_bytes(),
        );
        set_mode(&dart, 0o755);
        scratch.path().join(name)
    };
    let kept = sdk("home/fvm/versions/9.9.9");
    let elsewhere = sdk("elsewhere/9.9.9");
    let mut records = String::new();
    let mut project_with = |name: &str, target: &std::path::Path| {
        scratch.write(&format!("{name}/{name}.dart"), b"void main() {}\n");
        scratch.write(&format!("{name}/pubspec.yaml"), b"name: made_up\n");
        let root = project(&scratch, name, &[]);
        std::fs::create_dir(root.join(".fvm")).unwrap();
        std::os::unix::fs::symlink(target, root.join(".fvm/flutter_sdk")).unwrap();
        records.push_str(&record_line(&root));
        root
    };
    let good = project_with("proj-dart", &kept);
    let bad = project_with("proj-out", &elsewhere);
    let record = scratch.write("conf/trusted-projects", records.as_bytes());
    set_mode(&record, 0o600);
    let home = scratch.path().join("home");
    let cache = home.join("fvm");
    let mut app = App::start_with_file_config_and_env(
        &good.join("proj-dart.dart"),
        scratch.path(),
        &config,
        &[
            ("HOME", home.as_os_str()),
            ("FVM_CACHE_PATH", cache.as_os_str()),
        ],
    );
    app.wait_until_ready();
    modeline_has(&mut app, "Dart's server", "proj-dart  lsp  ");
    lsp_log_with(&mut app, "proj-dart.dart", "] initialized as fake in", 1);
    // Its stderr comes in its own time, by another thread: waited for.
    let said = "dart ran with language-server --client-id oso --client-version ";
    let log = lsp_log_with(&mut app, "proj-dart.dart", said, 1);
    assert!(
        log.contains("fvm/versions/9.9.9/bin/cache/dart-sdk/bin/dart"),
        "{log}"
    );

    app.open_file(&bad.join("proj-out.dart"));
    app.wait_for("no server starts", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains("dart: not started"))
    });
    let log = lsp_log_with(&mut app, "proj-out.dart", "] not started: ", 1);
    assert!(
        log.contains("flutter_sdk is not used: it does not lead to an SDK under"),
        "{log}"
    );
    assert!(!log.contains("[dart proj-out] started"), "{log}");
    assert_eq!(log.matches("dart ran with").count(), 1, "{log}");
}
