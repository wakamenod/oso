//! `M-.` going on from an interface's method to its implementation in the running app (ADR 0365),
//! against the fake server: the one implementation is gone to and `M-,` comes back in one step,
//! `C-u M-.` goes to the method, several are listed with the mocks last, and the method is gone
//! to when only mocks implement it, or when the server fails or takes too long.
//!
//! Must not depend on: the app's internals, or what a real server answers.

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{lsp_log_with, modeline_has};
use super::starts::record_line;

const MAIN: &str = "mod store;\nfn main() { store.get(); }\n";
const STORE: &str = "// The store.\npub trait Store {\n    fn get(&self);\n}\n";
const DISK: &str = "impl Store for Disk {\n    fn get(&self) {}\n}\n";

/// A trusted project whose server answers with `rules` made of the places of its files, by
/// their names, and the app at the call in `main.rs`.
fn at_the_call(name: &str, rules: impl Fn(&dyn Fn(&str) -> Value) -> Vec<Value>) -> (Scratch, App) {
    let scratch = Scratch::new(name);
    set_mode(scratch.path(), 0o700);
    std::fs::create_dir_all(scratch.path().join("proj/.git")).unwrap();
    for (file, text) in [
        ("src/main.rs", MAIN),
        ("src/store.rs", STORE),
        ("src/disk.rs", DISK),
        ("src/mem.rs", DISK),
        ("tests/fake.rs", DISK),
    ] {
        scratch.write(&format!("proj/{file}"), text.as_bytes());
    }
    let root = scratch.path().join("proj");
    let place = |file: &str| {
        let line = if file == "src/store.rs" { 2 } else { 1 };
        json!({
            "uri": oso_lsp::uri::from_path(&root.join(file)).unwrap(),
            "range": {"start": {"line": line, "character": 7}, "end": {"line": line, "character": 10}},
        })
    };
    let mut all = vec![
        json!({"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "implementationProvider": true,
        }}}]}),
    ];
    all.extend(rules(&place));
    all.push(json!({"method": "shutdown", "do": [{"reply": null}]}));
    let script = json!({
        "rules": all,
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
    modeline_has(&mut app, "the server", "lsp");
    lsp_log_with(&mut app, "main.rs", "stderr: doc ", 1);
    app.send_keys("C-n C-e");
    (scratch, app)
}

fn at(app: &mut App, name: &'static str, row: u64) -> Value {
    app.wait_for(name, move |state| {
        state["buffer"]["name"] == name && state["cursor"]["row"] == row
    })
}

fn back(app: &mut App) {
    app.send_keys("M-,");
    app.wait_for("back at the call", |state| {
        state["buffer"]["name"] == "main.rs"
            && state["cursor"]["row"] == 1
            && state["cursor"]["column"] == 26
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_one_implementation_is_gone_to_and_a_prefix_goes_to_the_method() {
    let (_scratch, mut app) = at_the_call("lsp-onward-one", |place| {
        vec![
            json!({"method": "textDocument/definition", "nth": 3, "do": [{"reply": place("src/disk.rs")}]}),
            json!({"method": "textDocument/definition", "do": [{"reply": place("src/store.rs")}]}),
            json!({"method": "textDocument/implementation", "nth": 1, "do": [
                {"reply": [place("tests/fake.rs"), place("src/disk.rs"), place("src/store.rs")]}
            ]}),
            json!({"method": "textDocument/implementation", "nth": 2, "do": [
                {"reply": [place("tests/fake.rs")]}
            ]}),
        ]
    });
    app.send_keys("M-.");
    let state = at(&mut app, "disk.rs", 1);
    let echo = state["echo"].as_str().unwrap_or_default();
    assert!(echo.starts_with("The one implementation"), "{echo}");
    back(&mut app);
    app.send_keys("C-u M-.");
    at(&mut app, "store.rs", 2);
    back(&mut app);
    // A method with a body is gone to, and the server is asked for nothing more.
    app.send_keys("M-.");
    at(&mut app, "disk.rs", 1);
    back(&mut app);
    // Only a test implements it.
    app.send_keys("M-.");
    let state = at(&mut app, "store.rs", 2);
    let echo = state["echo"].as_str().unwrap_or_default();
    assert_eq!(echo, "Implemented only in test or generated files");
    back(&mut app);
    let log = lsp_log_with(
        &mut app,
        "main.rs",
        "asked textDocument/implementation 1:26",
        2,
    );
    let asked = log
        .matches("asked textDocument/implementation 1:26")
        .count();
    assert_eq!(asked, 2, "{log}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn several_implementations_are_listed_with_the_method_after_them_and_the_mocks_last() {
    let (_scratch, mut app) = at_the_call("lsp-onward-several", |place| {
        vec![
            json!({"method": "textDocument/definition", "do": [{"reply": place("src/store.rs")}]}),
            json!({"method": "textDocument/implementation", "do": [
                {"reply": [place("tests/fake.rs"), place("src/disk.rs"), place("src/mem.rs")]}
            ]}),
        ]
    });
    app.send_keys("M-.");
    let state = app.wait_for("the list", |state| {
        state["prompts"][0]["completion"]["count"] == 4
    });
    let prompt = &state["prompts"][0];
    assert_eq!(prompt["prompt"], "Implementations:");
    let rows: Vec<&str> = (prompt["completion"]["rows"].as_array().unwrap().iter())
        .map(|row| row.as_str().unwrap().split(':').next().unwrap())
        .collect();
    assert_eq!(
        rows,
        ["src/disk.rs", "src/mem.rs", "src/store.rs", "tests/fake.rs"]
    );
    app.send_keys("RET");
    at(&mut app, "disk.rs", 1);
    back(&mut app);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_server_that_fails_or_is_slow_leaves_the_method() {
    let (_scratch, mut app) = at_the_call("lsp-onward-slow", |place| {
        vec![
            json!({"method": "textDocument/definition", "do": [{"reply": place("src/store.rs")}]}),
            json!({"method": "textDocument/implementation", "nth": 1, "do": [
                {"error": {"code": -32603, "message": "no"}}
            ]}),
            json!({"method": "textDocument/implementation", "do": [{"hang": true}]}),
        ]
    });
    app.send_keys("M-.");
    at(&mut app, "store.rs", 2);
    back(&mut app);
    app.send_keys("M-.");
    let state = at(&mut app, "store.rs", 2);
    let echo = state["echo"].as_str().unwrap_or_default();
    assert_eq!(echo, "The implementations took too long");
    back(&mut app);
    // A person who moved on is not moved: the ask that hangs has 2 s. Nothing says when it was
    // sent but `*LSP*`, and showing that would be moving on.
    app.send_keys("M-.");
    std::thread::sleep(std::time::Duration::from_millis(700));
    app.send_keys("C-a");
    std::thread::sleep(std::time::Duration::from_millis(2000));
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "main.rs");
    assert_eq!(state["cursor"]["column"], 0);
}

// The agent channel has no transport elsewhere yet (ADR 0032).
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agents_goes_to_the_method_alone() {
    let (_scratch, mut app) = at_the_call("lsp-onward-agent", |place| {
        vec![
            json!({"method": "textDocument/definition", "do": [{"reply": place("src/store.rs")}]}),
            json!({"method": "textDocument/implementation", "do": [{"reply": place("src/disk.rs")}]}),
        ]
    });
    let mut agent = super::agent::let_in(&mut app);
    agent
        .run("lsp-find-definition", None, "look")
        .expect("it asks");
    at(&mut app, "store.rs", 2);
    let log = lsp_log_with(&mut app, "store.rs", "asked textDocument/definition", 1);
    assert!(!log.contains("asked textDocument/implementation"), "{log}");
}
