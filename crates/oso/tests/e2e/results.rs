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

use super::agent::let_in;
use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{answering_places, fnv, lsp_log_with, modeline_has, reporting};
use super::starts::{project, record_line};
use super::{cursor, runs, typing};

/// Lists the lines that hold `query`, and types `X` in the first of each of `files` files.
fn typed_in_each(app: &mut App, query: &str, files: usize) {
    listed(app, "M-s r", query, files);
    app.send_keys("e X");
    for _ in 1..files {
        app.send_keys("M-n X");
    }
}

/// Lists the `rows` lines that the search `keys` opens finds for `query`.
fn listed(app: &mut App, keys: &str, query: &str, rows: usize) {
    app.send_keys(keys);
    app.send_keys(&typing(query));
    app.wait_for("the search", |state| {
        state["prompts"][0]["completion"]["pending"] == false
            && state["prompts"][0]["completion"]["total"] == rows
    });
    app.send_keys("M-s o");
    app.wait_for("the list", |state| {
        (state["buffer"]["name"].as_str()).is_some_and(|name| name.starts_with("*search: "))
            && cursor(state) == (3, 7)
    });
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
    let state = echo_has(&mut app, "Changed 2 lines in 2 files; 4 refused");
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
        assert_eq!(app.state()["buffer"]["modified"], false);
        let saved = String::from_utf8(fs::read(at(name)).unwrap()).unwrap();
        assert_eq!(saved.trim_end(), text.trim_end());
        // One undo step, which saves nothing.
        app.send_keys("C-z");
        app.wait_for("the undo", |state| state["buffer"]["modified"] == true);
        assert!(!rows(&mut app).contains('X'));
        assert_eq!(fs::read_to_string(at(name)).unwrap(), saved);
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
    let state = echo_has(&mut app, "Changed 1 line in 1 file");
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

#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_save_changes_only_the_line_and_leaves_what_was_unsaved_or_is_gone() {
    let scratch = Scratch::new("results-save");
    let mine = scratch.write("proj/mine.txt", b"a needle\n");
    fs::create_dir(scratch.path().join("proj/.git")).unwrap();
    let bytes: [(&str, &[u8]); 4] = [
        ("bom", b"\xef\xbb\xbfa needle\nx\n"),
        ("crlf", b"one\r\na needle\r\n\ttwo\r\n"),
        ("mixed", b"one\r\na needle\ntwo\r\n"),
        ("open", b"one\na needle"),
    ];
    for (name, bytes) in bytes {
        scratch.write(&format!("proj/{name}.txt"), bytes);
    }
    let gone = scratch.write("proj/gone.txt", b"a needle\n");
    let mut app = App::start(Some(&mine), scratch.path());
    app.wait_until_ready();
    // Two buffers are open: one with a change of the person's, and one whose file then goes.
    app.open_file(&gone);
    app.wait_until_ready();
    app.send_keys(&format!("C-x b {} RET", typing("mine.txt")));
    app.wait_for("mine", |state| state["buffer"]["name"] == "mine.txt");
    app.send_keys("M-> m i n e");
    app.wait_for("the change", |state| state["buffer"]["modified"] == true);
    typed_in_each(&mut app, "needle", 6);
    fs::remove_file(&gone).unwrap();
    app.send_keys("C-c C-c");
    let state = echo_has(&mut app, "Changed 6 lines in 6 files; 2 not saved");
    assert!(names(&state).contains(&"gone.txt"), "{state}");

    assert!(!gone.exists(), "a file that is gone was made again");
    assert_eq!(fs::read(&mine).unwrap(), b"a needle\n");
    for (name, before) in bytes {
        let after = fs::read(scratch.path().join(format!("proj/{name}.txt"))).unwrap();
        let mut without: Vec<u8> = after.iter().copied().filter(|&byte| byte != b'X').collect();
        assert_eq!(after.len(), without.len() + 1, "{name}: {after:?}");
        // Every save ends the last line (ADR 0030).
        if name == "open" {
            assert_eq!(without.pop(), Some(b'\n'));
        }
        assert_eq!(without, before, "{name}");
    }
    let started = Instant::now();
    let mut shown = rows(&mut app);
    while !shown.contains('✓') && started.elapsed() < Duration::from_secs(20) {
        thread::sleep(Duration::from_millis(50));
        shown = rows(&mut app);
    }
    for said in [
        "gone.txt  not saved: the file is gone",
        "mine.txt  not saved: it had unsaved changes before",
    ] {
        assert!(shown.contains(said), "{said}: {shown}");
    }
}

/// One file alone, so that its save's end is the list's too, and the look at the file which that
/// save asks for comes after the list's message.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_file_found_gone_is_not_told_again_over_what_the_list_said() {
    let scratch = Scratch::new("results-gone");
    let gone = scratch.write("proj/gone.txt", b"a needle\n");
    fs::create_dir(scratch.path().join("proj/.git")).unwrap();
    let mut app = App::start(Some(&gone), scratch.path());
    app.wait_until_ready();
    typed_in_each(&mut app, "needle", 1);
    fs::remove_file(&gone).unwrap();
    app.send_keys("C-c C-c");
    text_of(&mut app, "gone.txt");
    modeline_has(&mut app, "the file seen gone", "[deleted on disk]");
    let messages = text_of(&mut app, "*Messages*");
    let (_, after) = messages.split_once("Changed 1 line in 1 file").unwrap();
    assert!(!after.contains("is gone from disk"), "{messages}");
}

#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_files_own_lines_are_listed_and_changed_also_through_a_link() {
    let scratch = Scratch::new("results-lines");
    let real = scratch.write("else/real.txt", b"one\na needle\ntwo\nb needle\n");
    let other = scratch.write("else/other.txt", b"one\na needle\ntwo\nb needle\n");
    fs::create_dir(scratch.path().join("proj")).unwrap();
    let link = scratch.path().join("proj/link.txt");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let mut app = App::start(Some(&link), scratch.path());
    app.wait_until_ready();

    listed(&mut app, "M-s l", "needle", 2);
    let state = app.state();
    assert_eq!(state["buffer"]["name"], "*search: link.txt*", "{state}");
    app.send_keys("e X C-n X C-c C-c");
    echo_has(&mut app, "Changed 2 lines in 1 file");
    let saved = fs::read_to_string(&real).unwrap();
    assert_eq!(saved.matches('X').count(), 2, "{saved}");
    assert_eq!(saved.replace('X', ""), "one\na needle\ntwo\nb needle\n");

    // With a change of the person's in it, the buffer changes and the file does not.
    text_of(&mut app, "link.txt");
    app.send_keys("M-> m i n e");
    app.wait_for("the change", |state| state["buffer"]["modified"] == true);
    listed(&mut app, "M-s l", "needle", 2);
    app.send_keys("e Y C-c C-c");
    echo_has(&mut app, "not saved: it had unsaved changes before");
    assert_eq!(fs::read_to_string(&real).unwrap(), saved);
    assert!(text_of(&mut app, "link.txt").contains('Y'));
    app.send_keys("C-x C-s");
    app.wait_for("the save", |state| state["buffer"]["modified"] == false);
    let saved = fs::read_to_string(&real).unwrap();
    assert!(saved.contains('Y'), "{saved}");

    // Once it was closed, its path must lead where it did.
    listed(&mut app, "M-s l", "needle", 2);
    app.send_keys("e Z");
    app.send_keys(&format!("C-x k {} RET", typing("link.txt")));
    app.wait_for("the kill", |state| !names(state).contains(&"link.txt"));
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&other, &link).unwrap();
    app.send_keys("C-c C-c");
    echo_has(&mut app, "Nothing changed; 1 refused");
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    app.send_keys("C-c C-c");
    echo_has(&mut app, "Changed 1 line in 1 file");
    assert_eq!(fs::read_to_string(&real).unwrap().matches('Z').count(), 1);
    assert!(!fs::read_to_string(&other).unwrap().contains('Z'));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn references_are_listed_and_changed_and_one_outside_the_root_is_refused() {
    let (scratch, mut app, _) = answering_places("results-references");
    let outside = scratch.path().join("lib/std.rs");
    let main = scratch.path().join("proj-lsp/src/main.rs");
    let before = fs::read_to_string(&outside).unwrap();
    app.send_keys("M-?");
    app.wait_for("the references", |state| {
        state["prompts"][0]["completion"]["count"] == 3
    });
    app.send_keys("M-s o");
    app.wait_for("the list", |state| {
        state["buffer"]["name"] == "*references: proj-lsp*" && state["cursor"]["row"] == 3
    });
    let list = rows(&mut app);
    // Two places on one line are one.
    let title = "2 lines in 2 files with references in proj-lsp";
    assert!(list.starts_with(title), "{list}");
    app.send_keys("g");
    echo_has(&mut app, "Ask the server again with M-?");

    app.send_keys("e X M-n X C-c C-c");
    app.wait_for("the question", |state| {
        (state["prompts"][0]["prompt"].as_str())
            .is_some_and(|prompt| prompt.contains("1 of 2 lines can be changed, 1 cannot"))
    });
    app.send_keys("y");
    echo_has(&mut app, "Changed 1 line in 1 file; 1 refused");
    assert_eq!(fs::read_to_string(&main).unwrap().matches('X').count(), 1);
    assert_eq!(fs::read_to_string(&outside).unwrap(), before);
    let list = rows(&mut app);
    assert!(list.contains("outside the directory searched"), "{list}");

    // Also once the person has the file open.
    app.send_keys(&format!(
        "C-x C-f C-a C-k {} RET",
        typing(outside.to_str().unwrap())
    ));
    app.wait_for("the file outside", |state| {
        state["buffer"]["name"] == "std.rs"
    });
    app.send_keys("C-x b RET");
    app.wait_for("the list again", |state| {
        state["buffer"]["name"] == "*references: proj-lsp*"
    });
    app.send_keys("C-c C-c");
    echo_has(&mut app, "Nothing changed; 1 refused");
    assert_eq!(fs::read_to_string(&outside).unwrap(), before);
    assert!(!text_of(&mut app, "std.rs").contains('X'));
}

/// `M-s o` in the list of diagnostics lists their lines with each message under its line; one
/// changed there is saved, and `g` lists what the server reports now.
#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn diagnostics_are_listed_with_their_messages_changed_and_listed_again() {
    let (scratch, mut app) = reporting("results-diagnostics");
    let lib = scratch.path().join("proj-lsp/src/lib.rs");
    app.send_keys("M-g d");
    app.wait_for("the diagnostics", |state| {
        state["prompts"][0]["completion"]["count"] == 2
    });
    app.send_keys("M-s o");
    app.wait_for("the list", |state| {
        state["buffer"]["name"] == "*diagnostics: proj-lsp*" && state["cursor"]["row"] == 3
    });
    let list = rows(&mut app);
    let title = "2 lines in 2 files with diagnostics in proj-lsp";
    assert!(list.starts_with(title), "{list}");
    let said = "    3  pub fn unused() {}\n       warning: unused function";
    assert!(list.contains("\n       error: mismatched types"), "{list}");
    assert!(list.contains(said), "{list}");

    // Files go by their paths, so `lib.rs` is first.
    app.send_keys("e X C-c C-c");
    echo_has(&mut app, "Changed 1 line in 1 file");
    let changed = "// one\n// two\nXpub fn unused() {}\n";
    assert_eq!(fs::read_to_string(&lib).unwrap(), changed);
    let list = rows(&mut app);
    assert!(list.contains("warning: unused function"), "{list}");

    let started = Instant::now();
    while !rows(&mut app).starts_with("1 line in 1 file with diagnostics in proj-lsp") {
        assert!(started.elapsed() < Duration::from_secs(10), "the old list");
        app.send_keys("g");
        thread::sleep(Duration::from_millis(100));
    }
    let list = rows(&mut app);
    assert!(
        !list.contains("lib.rs") && list.contains("mismatched"),
        "{list}"
    );
}

/// A run's errors are listed the same way, and an agent is told nothing of the list.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_runs_errors_are_listed_with_its_words_and_changed() {
    let scratch = Scratch::new("results-runs");
    let file = runs::project(&scratch);
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    let keys = format!("{} SPC {}", typing("cat"), typing("out.txt"));
    runs::compile(&mut app, &keys);
    let started = Instant::now();
    while app.call("get-state", None)["cursor"]["row"] != 2 {
        assert!(started.elapsed() < Duration::from_secs(10), "no error");
        app.send_keys("C-c c 1");
        thread::sleep(Duration::from_millis(100));
    }
    let mut agent = let_in(&mut app);
    app.send_keys("C-c c l");
    app.wait_for("the errors", |state| {
        state["prompts"][0]["completion"]["count"] == 3
    });
    app.send_keys("M-s o");
    app.wait_for("the list", |state| {
        state["buffer"]["name"] == "*errors: shop*" && state["cursor"]["row"] == 3
    });
    let list = rows(&mut app);
    assert!(
        list.starts_with("3 lines in 2 files with errors in shop"),
        "{list}"
    );
    assert!(list.contains("    3      three\n       "), "{list}");
    assert!(
        list.contains("    2  int b\n       error: expected ';'"),
        "{list}"
    );
    thread::sleep(Duration::from_millis(1200));
    for method in ["state", "screen"] {
        let seen = agent.call(method, None).unwrap().to_string();
        for told in ["src/b.c", "expected", "mismatched", "int b"] {
            assert!(!seen.contains(told), "{method} tells {told}: {seen}");
        }
    }
    app.send_keys("g");
    echo_has(&mut app, "Run again for its errors");
    app.send_keys("e M-n C-e ; C-c C-c");
    echo_has(&mut app, "Changed 1 line in 1 file");
    let c = fs::read_to_string(scratch.path().join("shop/src/b.c")).unwrap();
    assert_eq!(c, "int a;\nint b;\n");
}

/// `C-c C-z` puts back what an apply changed, on disk too, but for a file edited since, which is
/// told and stays.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_apply_is_taken_back_in_every_file_not_edited_since() {
    let scratch = Scratch::new("results-taken-back");
    let start = scratch.write("proj/start.md", b"start\n");
    fs::create_dir(scratch.path().join("proj/.git")).unwrap();
    let files = ["a", "b", "c"].map(|name| {
        let before = format!("first {name}\na needle\n");
        scratch.write(&format!("proj/{name}.txt"), before.as_bytes())
    });
    let read = |at: usize| fs::read_to_string(&files[at]).unwrap();
    let mut app = App::start(Some(&start), scratch.path());
    app.wait_until_ready();
    typed_in_each(&mut app, "needle", 3);
    app.send_keys("C-c C-c");
    echo_has(&mut app, "Changed 3 lines in 3 files");
    for (at, name) in ["a", "b", "c"].iter().enumerate() {
        assert_eq!(read(at), format!("first {name}\nXa needle\n"));
    }

    app.send_keys(&format!("C-x b {} RET", typing("c.txt")));
    app.wait_for("c.txt", |state| state["buffer"]["name"] == "c.txt");
    app.send_keys("Z C-x b RET");
    app.wait_for("the list again", |state| {
        state["buffer"]["name"] == "*search: proj*"
    });
    app.send_keys("C-c C-z");
    app.wait_for("the question", |state| {
        (state["prompts"][0]["prompt"].as_str())
            .is_some_and(|prompt| prompt.contains("2 of 3 lines can be taken back, 1 cannot"))
    });
    app.send_keys("y");
    let state = echo_has(&mut app, "Took back 2 lines in 2 files; 1 refused");
    // What the apply opened stays open.
    assert!(names(&state).contains(&"a.txt"), "{state}");
    assert_eq!(read(0), "first a\na needle\n");
    assert_eq!(read(1), "first b\na needle\n");
    assert_eq!(
        read(2),
        "first c\nXa needle\n",
        "with no save of what was typed"
    );
    let started = Instant::now();
    while !rows(&mut app).contains("its file was edited since the change") {
        assert!(started.elapsed() < Duration::from_secs(10), "no reason");
        thread::sleep(Duration::from_millis(50));
    }
}
