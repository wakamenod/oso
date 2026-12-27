//! Applying the changes of a list of search results in the running app (ADR 0368): the files are
//! opened and changed, those that went or lead out since the search are refused after one
//! question, and a file opened so starts its language server only once a window shows it.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Finding a line's
//! place again, and what each refusal says, have their own tests.

use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{fnv, lsp_log_with};
use super::starts::{project, record_line};
use super::{cursor, typing};

/// Lists the lines that hold `query`, and types `X` in the first of each of `files` files.
fn typed_in_each(app: &mut App, query: &str, files: usize) {
    app.send_keys("M-s r");
    app.send_keys(&typing(query));
    app.wait_for("the search", |state| {
        state["prompts"][0]["completion"]["pending"] == false
            && state["prompts"][0]["completion"]["total"] == files
    });
    app.send_keys("M-s o");
    app.wait_for("the list", |state| {
        (state["buffer"]["name"].as_str()).is_some_and(|name| name.starts_with("*search: "))
            && cursor(state) == (3, 7)
    });
    app.send_keys("e X");
    for _ in 1..files {
        app.send_keys("M-n X");
    }
}

fn echo_has(app: &mut App, part: &str) -> Value {
    app.wait_for(part, |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains(part))
    })
}

/// The text of the buffer `name`, which the selected window then shows.
fn text_of(app: &mut App, name: &str) -> String {
    app.send_keys(&format!("C-x b {} RET", typing(name)));
    app.wait_for(name, |state| state["buffer"]["name"] == name);
    rows(app)
}

/// The rows of the buffer the selected window shows.
fn rows(app: &mut App) -> String {
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 100 })));
    let rows = text["rows"].as_array().unwrap();
    let rows: Vec<&str> = rows.iter().filter_map(Value::as_str).collect();
    rows.join("\n")
}

fn names(state: &Value) -> Vec<&str> {
    let buffers = state["buffers"].as_array().unwrap();
    (buffers.iter().filter_map(|buffer| buffer["name"].as_str())).collect()
}

#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn changes_reach_the_buffers_and_files_that_went_or_lead_out_are_refused() {
    let scratch = Scratch::new("results-apply");
    let start = scratch.write("proj/start.md", b"start\n");
    fs::create_dir(scratch.path().join("proj/.git")).unwrap();
    for name in ["a", "b", "dir", "git", "gone", "out"] {
        scratch.write(&format!("proj/{name}.txt"), b"a needle\n");
    }
    let outside = scratch.write("outside.txt", b"a needle\n");
    let mut app = App::start(Some(&start), scratch.path());
    app.wait_until_ready();
    typed_in_each(&mut app, "needle", 6);

    let at = |name: &str| scratch.path().join("proj").join(name);
    fs::remove_file(at("gone.txt")).unwrap();
    fs::remove_file(at("dir.txt")).unwrap();
    fs::create_dir(at("dir.txt")).unwrap();
    fs::remove_file(at("out.txt")).unwrap();
    std::os::unix::fs::symlink(&outside, at("out.txt")).unwrap();
    fs::remove_file(at("git.txt")).unwrap();
    fs::write(at(".git/kept"), b"a needle\n").unwrap();
    std::os::unix::fs::symlink(at(".git/kept"), at("git.txt")).unwrap();

    // One question, and nothing changes on `C-g`.
    let question = "2 of 6 lines can be changed, 4 cannot: apply the 2 lines?";
    let asked = |state: &Value| {
        (state["prompts"][0]["prompt"].as_str()).is_some_and(|prompt| prompt.contains(question))
    };
    app.send_keys("C-c C-c");
    app.wait_for("the question", asked);
    app.send_keys("C-g");
    let state = echo_has(&mut app, "Stopped: nothing changed");
    assert!(!names(&state).contains(&"a.txt"), "{state}");

    app.send_keys("C-x C-s");
    app.wait_for("the question again", asked);
    app.send_keys("y");
    let state = echo_has(
        &mut app,
        "Changed 2 lines in 2 buffers, not saved; 4 refused",
    );
    for name in [
        "dir.txt",
        "git.txt",
        "gone.txt",
        "kept",
        "out.txt",
        "outside.txt",
    ] {
        assert!(!names(&state).contains(&name), "{name}: {state}");
    }
    // The list says why of each.
    let started = Instant::now();
    let mut shown = rows(&mut app);
    while !shown.contains('✓') && started.elapsed() < Duration::from_secs(20) {
        thread::sleep(Duration::from_millis(50));
        shown = rows(&mut app);
    }
    for why in [
        "✓",
        "no file is at that path now",
        "its file could not be opened",
        "its file is in a .git directory",
        "its file is outside the directory searched",
    ] {
        assert!(shown.contains(why), "{why}: {shown}");
    }
    for name in ["a.txt", "b.txt"] {
        let text = text_of(&mut app, name);
        assert!(text.contains('X'), "{name}: {text}");
        assert_eq!(text.replace('X', "").trim_end(), "a needle");
        assert_eq!(app.state()["buffer"]["modified"], true);
        assert_eq!(fs::read(at(name)).unwrap(), b"a needle\n");
        // One undo step.
        app.send_keys("C-z");
        app.wait_for("the undo", |state| state["buffer"]["modified"] == false);
    }
    assert!(!at("gone.txt").exists());
    for kept in [outside, at(".git/kept")] {
        assert_eq!(fs::read(kept).unwrap(), b"a needle\n");
    }
}

#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_file_opened_for_its_changes_starts_its_server_once_it_is_shown() {
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
        }}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let scratch = Scratch::new("results-apply-server");
    set_mode(scratch.path(), 0o700);
    let script = json!({"rules": rules, "log_documents": true, "encoding": "utf-8"});
    let script = scratch.write("conf/fake-lsp.json", script.to_string().as_bytes());
    let toml = format!(
        "[lsp.servers.rust-analyzer]\ncommand = [{:?}, {:?}]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().unwrap(),
    );
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let root = project(&scratch, "proj-lsp", &["main.rs"]);
    let start = scratch.write("proj-lsp/start.txt", b"start\n");
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(&start, scratch.path(), &config, &[]);
    app.wait_until_ready();
    typed_in_each(&mut app, "main", 1);
    app.send_keys("C-c C-c");
    let state = echo_has(&mut app, "Changed 1 line in 1 buffer, not saved");
    assert!(names(&state).contains(&"main.rs"), "{state}");

    // No server's log is there, long after an open would have started one.
    thread::sleep(Duration::from_secs(2));
    app.send_keys(&format!("C-x b {} RET", typing("*LSP*")));
    let state = app.wait_for("the buffer", |state| state["buffer"]["name"] == "*LSP*");
    let log = app.call("get-text", Some(json!({ "start_row": 0, "rows": 100 })));
    assert_ne!(state["buffer"]["read_only"], "internal", "{log}");
    app.send_keys("C-x k RET");

    // Shown, it starts, with the text as changed.
    let text = text_of(&mut app, "main.rs");
    assert!(text.contains('X'), "{text}");
    let hash = format!(
        "hash={:016x}",
        fnv(format!("{}\n", text.trim_end()).as_bytes())
    );
    lsp_log_with(&mut app, "main.rs", &hash, 1);
}
