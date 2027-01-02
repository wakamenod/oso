//! EditorConfig in the running app (ADR 0115): a file visited under an `.editorconfig` is
//! shown with its tab width and indented with tabs, `describe-indentation` names the file in
//! the project, and `C-x C-w` into a directory with another `.editorconfig` takes its
//! indentation when the read comes back. A file with no `.editorconfig` is indented as its own text
//! is (ADR 0392).
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The parser, the
//! walk and the precedence have their own tests.

use serde_json::{Value, json};

use super::config::{replace, with_config};
use super::harness::{App, Scratch};
use super::typing;

/// The buffer's first `rows` rows.
fn rows(app: &mut App, rows: usize) -> Value {
    app.call("get-text", Some(json!({ "start_row": 0, "rows": rows })))["rows"].clone()
}

/// The state once the prompt that reads a path has its listing.
fn listed(app: &mut App) -> Value {
    app.wait_for("a listing", |state| {
        state["prompts"][0]["completion"]["pending"] == false
    })
}

/// The echo area once it says something that starts with `start`.
fn echoed(app: &mut App, start: &str) -> String {
    let state = app.wait_for("the echo", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with(start))
    });
    state["echo"].as_str().unwrap_or_default().to_owned()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_file_under_an_editorconfig_takes_its_tab_width_and_indents_with_tabs() {
    let scratch = Scratch::new("editorconfig");
    scratch.write(
        "proj/.editorconfig",
        b"root = true\n\n[*.rs]\nindent_style = tab\ntab_width = 4\n",
    );
    std::fs::create_dir(scratch.path().join("proj/.git")).unwrap();
    let file = scratch.write("proj/src/main.rs", b"fn main() {\n\tlet x = 1;\n}\n");
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();

    // A tab four columns wide: past it, the cursor is at column 4.
    app.send_keys("C-n C-f");
    assert_eq!(app.state()["cursor"]["column"], 4);

    // `RET` indents the new line with a tab, and `TAB` puts spaces back to one.
    app.send_keys("C-e RET y ; RET SPC SPC z ; TAB");
    assert_eq!(
        rows(&mut app, 5),
        json!(["fn main() {", "\tlet x = 1;", "\ty;", "\tz;", "}"])
    );

    // Named by its path in the project, once the project is found.
    app.wait_for("the project", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains("  proj  "))
    });
    app.run_command("describe-indentation", None).unwrap();
    assert_eq!(
        echoed(&mut app, "Rust mode"),
        "Rust mode: indent size 4 (EditorConfig .editorconfig), tabs (EditorConfig \
         .editorconfig), tab width 4 (EditorConfig .editorconfig)"
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_x_c_w_takes_the_indentation_of_where_the_file_now_is() {
    let scratch = Scratch::new("editorconfig-write");
    scratch.write(
        "tabs/.editorconfig",
        b"root = true\n[*]\nindent_style = tab\n",
    );
    let notes = scratch.write("plain/notes.rs", b"fn f() {\nx;\n}\n");
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();

    app.send_keys("C-x C-w");
    listed(&mut app);
    // The prompt starts in the file's directory.
    app.send_keys(&typing("../tabs/notes.rs"));
    // Once its listing is in, so that `RET` takes the name typed, not a row.
    listed(&mut app);
    app.send_keys("RET");
    // The buffer has that name before too: wait for the new place.
    app.wait_for("the write", |state| {
        state["buffer"]["path"]
            .as_str()
            .is_some_and(|path| path.ends_with("tabs/notes.rs"))
            && state["buffer"]["modified"] == false
    });
    // The read comes back on a thread of its own.
    let mut said = String::new();
    for _ in 0..100 {
        app.run_command("describe-indentation", None).unwrap();
        said = echoed(&mut app, "Rust mode");
        if said.contains("tabs") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        said.contains("tabs (EditorConfig outside the project)"),
        "{said}"
    );
    app.send_keys("C-n TAB");
    assert_eq!(rows(&mut app, 3), json!(["fn f() {", "\tx;", "}"]));
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_file_keeps_the_indentation_of_its_own_text_until_it_is_turned_off() {
    // The unknown table makes oso say so, which tells that the file is in force.
    let (scratch, config) = with_config("indent-from-text", b"[later]\n[save]\nindent = \"all\"\n");
    // Two columns a level, and one line out of place, which a save puts right.
    let narrow = "fn main() {\n  if a {\n    b();\n        z();\n  }\n}\n";
    let file = scratch.write("proj/main.rs", narrow.as_bytes());
    let mut app = App::start_with_config(Some(&file), scratch.path(), &config);
    app.wait_until_ready();
    app.wait_for("the look", |state| {
        state["echo"] == "Configuration: 1 problem, see *Messages*"
    });

    app.send_keys("C-n C-n C-e RET c ; C-x C-s");
    let state = app.wait_for("the save", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.starts_with("Wrote "))
    });
    let echo = state["echo"].as_str().unwrap();
    assert!(echo.ends_with("main.rs (1 line reindented)"), "{echo}");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "fn main() {\n  if a {\n    b();\n    c;\n    z();\n  }\n}\n"
    );
    app.run_command("describe-indentation", None).unwrap();
    assert_eq!(
        echoed(&mut app, "Rust mode"),
        "Rust mode: indent size 2 (read from the text), spaces (read from the text), tab width 8 \
         (the default)"
    );

    // Another program writes it with tabs: read again with the new text.
    replace(&file, "fn main() {\n\tif a {\n\t\tb();\n\t}\n}\n");
    app.wait_for("the reload", |state| state["echo"] == "Reloaded main.rs");
    app.run_command("describe-indentation", None).unwrap();
    let said = echoed(&mut app, "Rust mode");
    assert!(said.contains("tabs (read from the text)"), "{said}");

    // Turned off in the configuration, the open file goes by its mode's.
    replace(&config, "[indent]\nfrom-text = false\n");
    // Said once the settings are in force; a command before it would have its words covered.
    app.wait_for("the look again", |state| {
        state["echo"] == "Configuration loaded"
    });
    app.run_command("describe-indentation", None).unwrap();
    let said = echoed(&mut app, "Rust mode");
    assert!(said.contains("indent size 4 (the default)"), "{said}");
}
