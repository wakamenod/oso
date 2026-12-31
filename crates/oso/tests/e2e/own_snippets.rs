//! A person's own snippets in the running app (ADR 0383): beside a server's rows and first, with no
//! server at all, in prose by `C-M-i` alone, and one saved in oso there a moment later.
//!
//! Must not depend on: a real server or the person's files. The snippets are beside the flow's own
//! `config.toml`.

use std::path::Path;

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{fake_as, lsp_log_with};
use super::starts::{project, record_line};

const TEST: &[u8] = b"description = \"A test\"\n---\n#[test]\nfn ${1:name}() {\n    $0\n}\n";

/// The words of the list's rows, none with no list.
fn rows(state: &Value) -> Vec<String> {
    (state["popup"]["rows"].as_array().into_iter().flatten())
        .filter_map(|row| row.as_str().map(str::to_owned))
        .collect()
}

/// Visits `path`, and waits until it is read: what is typed before goes nowhere.
fn visit(app: &mut App, path: &Path) {
    app.open_file(path);
    let name = path.file_name().unwrap().to_str().unwrap();
    app.wait_for(name, |state| {
        state["buffer"]["name"] == name && state["buffer"]["loading"].is_null()
    });
}

fn line(state: &Value, at: usize) -> String {
    let row = state["text"]["rows"][at].as_str().unwrap_or("");
    row.trim_end().to_owned()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn own_snippets_lead_a_server_s_rows_and_are_filled_in() {
    let scratch = Scratch::new("own-snippets");
    set_mode(scratch.path(), 0o700);
    let item =
        |name: &str| json!({"label": name, "filterText": name, "kind": 3, "insertText": name});
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "completionProvider": {"triggerCharacters": ["."]},
        }}}]},
        {"method": "textDocument/completion", "do": [
            {"reply": {"isIncomplete": false, "items": [item("tf_all"), item("tf_of")]}},
        ]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = fake_as(&scratch, "rust-analyzer", &rules);
    scratch.write("conf/snippets/rust/tfn", TEST);
    let root = project(&scratch, "proj", &["main.rs"]);
    scratch.write("proj/src/main.rs", b"mod tests {\n\n}\n");
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let file = root.join("src/main.rs");
    let mut app = App::start_with_file_config_and_env(&file, scratch.path(), &config, &[]);
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.rs", "stderr: doc ", 1);
    app.send_keys("C-n TAB t f C-M-i");
    let state = app.wait_for("the list", |state| rows(state).len() == 3);
    assert_eq!(rows(&state), ["tfn", "tf_all", "tf_of"], "{state}");
    app.send_keys("RET o n e TAB x");
    app.wait_for("the test", |state| {
        line(state, 1) == "    #[test]"
            && line(state, 2) == "    fn one() {"
            && line(state, 3) == "        x"
            && line(state, 4) == "    }"
    });
    // A member's list is the server's alone.
    app.send_keys("; RET a .");
    let state = app.wait_for("the server's rows", |state| !rows(state).is_empty());
    assert_eq!(rows(&state), ["tf_all", "tf_of"], "{state}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn own_snippets_are_there_with_no_server_and_in_prose_when_asked() {
    let scratch = Scratch::new("own-snippets-alone");
    set_mode(scratch.path(), 0o700);
    // No server of the person's Mac answers here.
    let config = scratch.write(
        "conf/config.toml",
        b"[lsp.servers.bash-language-server]\nenabled = false\n",
    );
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    scratch.write(
        "conf/snippets/bash/each",
        b"for ${1:f} in $2; do\n\t$0\ndone\n",
    );
    scratch.write("conf/snippets/sign", b"-- ${1:me}\n");
    let script = scratch.write("run.sh", b"");
    let note = scratch.write("note.md", b"");
    let mut app = App::start_with_config(Some(&script), scratch.path(), &config);
    app.wait_until_ready();
    app.send_keys("e a c");
    app.wait_for("the list by itself", |state| rows(state) == ["each"]);
    app.send_keys("RET x TAB * TAB y");
    app.wait_for("the loop", |state| {
        line(state, 0) == "for x in *; do"
            && line(state, 1).trim() == "y"
            && line(state, 2) == "done"
    });
    // In prose only when asked. A key after a rest shows that none opened.
    visit(&mut app, &note);
    app.send_keys("s i g");
    std::thread::sleep(std::time::Duration::from_millis(600));
    assert_eq!(rows(&app.state()), Vec::<String>::new());
    app.send_keys("C-M-i");
    app.wait_for("the signature", |state| line(state, 0) == "-- me");
    // One saved in oso is there a moment later.
    let new = scratch.path().join("conf/snippets/markdown");
    std::fs::create_dir(&new).unwrap();
    visit(
        &mut app,
        &scratch.write("conf/snippets/markdown/todo", b"x"),
    );
    app.send_keys("C-k - SPC [ SPC ] SPC C-x C-s");
    visit(&mut app, &note);
    app.send_keys("C-e RET t o d");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        app.send_keys("C-M-i");
        std::thread::sleep(std::time::Duration::from_millis(300));
        if line(&app.state(), 1) == "- [ ]" {
            break;
        }
        assert!(std::time::Instant::now() < until, "{}", app.state());
    }
}
