//! Python's server in the running app (ADR 0347): a trusted project's own `.venv/bin/ty` starts,
//! with nothing of the environment oso itself was started in, and one for a worktree with no
//! `.venv` is given its main repository's. ruff stands beside it.
//!
//! Must not depend on: a `ty` installed; the fake server stands in for it. What each check of an
//! environment refuses is `servers/find/venv.rs`'s own tests'.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::config::{messages, set_mode};
use super::harness::{App, Scratch};
use super::lsp::{lsp_log_with, modeline_has};
use super::starts::{project, record_line};

/// A program at `at` that says what it was given and becomes the fake server.
fn ty(scratch: &Scratch, at: &str) -> PathBuf {
    let script = scratch.write(
        "conf/fake-lsp.json",
        json!({"rules": [
            {"method": "initialize", "do": [{"reply": {"capabilities": {}}}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ]})
        .to_string()
        .as_bytes(),
    );
    set_mode(&scratch.path().join("conf"), 0o700);
    let program = scratch.write(
        at,
        format!(
            "#!/bin/sh\necho \"ty ran with $* in ${{VIRTUAL_ENV-none}}.\" >&2\nexec {:?} {:?}\n",
            super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
            script.to_str().unwrap()
        )
        .as_bytes(),
    );
    set_mode(&program, 0o755);
    program
}

/// A ruff that is not there, so that one on this machine is never started.
const NO_RUFF: &str = "[lsp.servers.ruff]\ncommand = [\"/made/up/ruff\", \"server\"]\n";

/// The app visiting `file`, the projects at `roots` trusted, started in an environment of
/// another project's.
fn visiting(scratch: &Scratch, file: &Path, toml: &str, roots: &[&Path]) -> App {
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&config, 0o644);
    let records: String = roots.iter().map(|root| record_line(root)).collect();
    let record = scratch.write("conf/trusted-projects", records.as_bytes());
    set_mode(&record, 0o600);
    let elsewhere = scratch.path().join("elsewhere/.venv");
    let active = [("VIRTUAL_ENV", elsewhere.as_os_str())];
    let mut app = App::start_with_file_config_and_env(file, scratch.path(), &config, &active);
    app.wait_until_ready();
    app
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_python_file_starts_its_projects_own_ty() {
    let scratch = Scratch::new("python-own");
    set_mode(scratch.path(), 0o700);
    let file = scratch.write("proj-py/a.py", b"x = 1\n");
    let own = ty(&scratch, "proj-py/.venv/bin/ty");
    let root = project(&scratch, "proj-py", &[]);
    let mut app = visiting(&scratch, &file, NO_RUFF, &[&root]);
    modeline_has(&mut app, "Python's server", "proj-py  lsp  ");
    let log = lsp_log_with(&mut app, "a.py", "ty ran with server in none.", 1);
    assert!(log.contains(own.to_str().unwrap()), "{log}");
    // Not everyone wants ruff: only the log says that it is missing.
    lsp_log_with(&mut app, "a.py", "[ruff proj-py] not started: ", 1);
    let said = json!(messages(&mut app)).to_string();
    assert!(!said.contains("ruff"), "{said}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_worktree_with_no_environment_is_given_its_main_repositorys() {
    let scratch = Scratch::new("python-tree");
    set_mode(scratch.path(), 0o700);
    // A command of the person's, as no flow may set the `PATH` that `ty` is looked for on.
    let program = ty(&scratch, "tools/ty");
    let toml = format!("[lsp.servers.ty]\ncommand = [{program:?}, \"server\"]\n{NO_RUFF}");
    scratch.write("proj-main/.venv/pyvenv.cfg", b"home = /made/up\n");
    let main = project(&scratch, "proj-main", &[]);
    let file = scratch.write("proj-tree/a.py", b"x = 1\n");
    let tree = scratch.path().join("proj-tree");
    let entry = main.join(".git/worktrees/proj-tree");
    let gitdir = format!("gitdir: {}\n", entry.display());
    std::fs::write(tree.join(".git"), gitdir).unwrap();
    scratch.write(
        "proj-main/.git/worktrees/proj-tree/gitdir",
        format!("{}\n", tree.join(".git").display()).as_bytes(),
    );
    let mut app = visiting(&scratch, &file, &toml, &[&main, &tree]);
    let given = format!(
        "ty ran with server in {}.",
        main.join(".venv").to_str().unwrap()
    );
    let log = lsp_log_with(&mut app, "a.py", &given, 1);
    assert!(
        log.contains("the packages are the main repository's"),
        "{log}"
    );
}

/// The fake server as `name`, with `rules`: its table in the configuration.
fn standing_in(scratch: &Scratch, name: &str, rules: &serde_json::Value) -> String {
    let script = scratch.write(
        &format!("conf/{name}.json"),
        json!({"rules": rules, "log_documents": true, "log_positions": true})
            .to_string()
            .as_bytes(),
    );
    set_mode(&scratch.path().join("conf"), 0o700);
    format!(
        "[lsp.servers.{name}]\ncommand = [{:?}, {script:?}]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
    )
}

/// One diagnostic of `uri`'s first line, reported as it opens.
fn reports(uri: &str, severity: u32, message: &str) -> serde_json::Value {
    let range = json!({"start": {"line": 0, "character": 7}, "end": {"line": 0, "character": 9}});
    let one = json!([{"range": range, "severity": severity, "message": message}]);
    let params = json!({"uri": uri, "version": 1, "diagnostics": one});
    json!({"method": "textDocument/didOpen", "do": [
        {"notify": {"method": "textDocument/publishDiagnostics", "params": params}},
    ]})
}

/// An edit of `uri` that puts `line` first.
fn puts_first(uri: &str, line: &str) -> serde_json::Value {
    let top = json!({"line": 0, "character": 0});
    json!({"changes": {uri: [{"range": {"start": top, "end": top}, "newText": line}]}})
}

/// ty's rules and ruff's: each reports one thing and offers one action, ty's second answer to
/// that slow, as ruff's third, and ruff formats, its action's edit coming with its resolve.
fn two_servers(uri: &str) -> [serde_json::Value; 2] {
    let sync = json!({"openClose": true, "change": 2, "save": true});
    let types = json!([{"title": "Types it", "edit": puts_first(uri, "# types\n")}]);
    let ty = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8", "textDocumentSync": sync, "codeActionProvider": true,
        }}}]},
        reports(uri, 1, "no such module"),
        {"method": "textDocument/codeAction", "nth": 1, "do": [{"reply": types.clone()}]},
        {"method": "textDocument/codeAction", "do": [{"sleep_ms": 5000}, {"reply": types}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let whole = json!({"start": {"line": 1, "character": 1}, "end": {"line": 1, "character": 2}});
    let ruff = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": sync,
            "codeActionProvider": {"resolveProvider": true},
            "documentFormattingProvider": true,
        }}}]},
        reports(uri, 2, "unused import"),
        {"method": "textDocument/codeAction", "nth": 3, "do": [{"sleep_ms": 3000}, {"reply": null}]},
        {"method": "textDocument/codeAction", "do": [
            {"reply": [{"title": "Lint it", "kind": "quickfix", "data": 1}]},
        ]},
        {"method": "codeAction/resolve", "do": [
            {"reply": {"title": "Lint it", "edit": puts_first(uri, "# lint\n")}},
        ]},
        {"method": "textDocument/formatting", "do": [
            {"reply": [{"range": whole, "newText": " = "}]},
        ]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    [ty, ruff]
}

/// The echo area says `part`.
fn echo_has(app: &mut App, part: &'static str) {
    app.wait_for(part, move |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains(part))
    });
}

/// `C-c C-r` lists `rows`.
fn actions_listed(app: &mut App, rows: &serde_json::Value) {
    app.send_keys("C-c C-r");
    let state = app.wait_for("the list of code actions", |state| {
        state["prompts"][0]["prompt"] == "Code action:"
    });
    assert_eq!(&state["prompts"][0]["completion"]["rows"], rows, "{state}");
}

/// ADR 0347, step 6: a Python buffer has both servers. Their diagnostics are one set, their code
/// actions one list, which a slow server does not hold up, `lsp-format-buffer` asks ruff, and
/// the commands that start and stop are for both.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn ruff_stands_beside_ty() {
    let scratch = Scratch::new("python-two");
    set_mode(scratch.path(), 0o700);
    let file = scratch.write("proj-py/a.py", b"import os\nx=1\n");
    let root = project(&scratch, "proj-py", &[]);
    let uri = oso_lsp::uri::from_path(&root.join("a.py")).unwrap();
    let [ty, ruff] = two_servers(&uri);
    let toml = standing_in(&scratch, "ty", &ty) + &standing_in(&scratch, "ruff", &ruff);
    let mut app = visiting(&scratch, &file, &toml, &[&root]);
    modeline_has(&mut app, "both servers' reports", "proj-py  lsp E1 W1  ");
    let mut agent = super::agent::let_in(&mut app);
    let answer = agent.call("diagnostics", None).unwrap();
    let said: Vec<_> = (answer["entries"].as_array().unwrap().iter())
        .map(|entry| (entry["server"].clone(), entry["message"].clone()))
        .collect();
    assert_eq!(
        said,
        [
            (json!("ty"), json!("no such module")),
            (json!("ruff"), json!("unused import")),
        ]
    );
    drop(agent);

    // Each action goes back to its own server: ruff's is resolved by ruff.
    actions_listed(&mut app, &json!(["Types it", "Lint it"]));
    app.send_keys("C-n RET");
    echo_has(&mut app, "Lint it");
    let row = |app: &mut App, row: usize| {
        let rows = app.call("get-text", Some(json!({"start_row": row, "rows": 1})));
        rows["rows"][0].as_str().unwrap_or_default().to_owned()
    };
    assert_eq!(row(&mut app, 0), "# lint");
    app.send_keys("C-z");
    app.wait_for("the action undone", |state| {
        state["buffer"]["modified"] == false
    });
    // ty is slow now: the list opens without it.
    actions_listed(&mut app, &json!(["Lint it"]));
    app.send_keys("C-g");
    // Both are slow now, and `C-g` stops the wait.
    app.send_keys("C-c C-r");
    app.send_keys("C-g");
    echo_has(&mut app, "ty, ruff: code actions stopped");

    app.send_keys(&format!("M-x {} RET", super::typing("lsp-format-buffer")));
    echo_has(&mut app, "ruff formatted the buffer");
    assert_eq!(row(&mut app, 1), "x = 1");
    // Both have the text as it is now.
    let log = lsp_log_with(&mut app, "a.py", " v4 len=16 ", 2);
    assert!(!log.contains("ty: asked textDocument/formatting"), "{log}");

    app.send_keys(&format!("M-x {} RET", super::typing("lsp-shutdown")));
    echo_has(&mut app, "ty and ruff stop for");
    app.wait_for("neither follows it", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|line| !line.contains("  lsp"))
    });
    app.send_keys(&format!("M-x {} RET", super::typing("lsp-start")));
    modeline_has(&mut app, "both again", "proj-py  lsp E1 W1  ");
    lsp_log_with(&mut app, "a.py", "] initialized in ", 4);
}
