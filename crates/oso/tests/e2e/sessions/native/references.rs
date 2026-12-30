//! The names in a native session's composer (ADR 0373), with a fake `claude -p` that keeps each
//! message: `@` lists them, one chosen goes with one press, the code of the cursor's place then with
//! it, and one that was not chosen, or whose row is too narrow to tell, stops the first press and says
//! what would go.
//!
//! Must not depend on: the app's internals; what each name stands for has its own tests.

use std::fs;

use serde_json::Value;

use super::super::super::harness::App;
use super::super::super::spaces::trust_restricted;
use super::super::super::worktrees::keys;
use super::compose::COMPOSE_FAKE;
use super::{Flow, in_composer, text};

/// What the row over the composer's last says goes with the draft.
fn goes(state: &Value) -> &str {
    state["composer"]["goes"].as_str().unwrap_or_default()
}

fn listing(state: &Value) -> bool {
    state["prompts"][0]["prompt"] == "Reference:"
}

fn echoes(state: &Value, words: &str) -> bool {
    state["echo"]
        .as_str()
        .is_some_and(|echo| echo.contains(words))
}

/// Types `@` and takes the row that `typed` leaves selected, once it was drawn.
fn choose(app: &mut App, typed: &str) {
    app.send_keys("@");
    app.wait_for("the list of names", listing);
    app.send_keys(&keys(typed));
    take(app);
}

/// [`choose`], of a project's file: its row comes once the file was found.
#[cfg(unix)]
fn choose_file(app: &mut App, typed: &str, path: &str) {
    app.send_keys("@");
    app.wait_for("the list of names", listing);
    app.send_keys(&keys(typed));
    app.wait_for("the file's row", |state| {
        let rows = state["prompts"][0]["completion"]["rows"].as_array();
        rows.is_some_and(|rows| rows.iter().any(|row| row.as_str() == Some(path)))
    });
    take(app);
}

/// Takes the selected row, once it was drawn.
fn take(app: &mut App) {
    for _ in 0..50 {
        app.send_keys("RET");
        if !listing(&app.state()) {
            return;
        }
    }
    panic!("the list takes no name: {}", app.state());
}

/// An app with `notes.txt` of the trusted project open, and then `file` of 20 lines, the cursor on
/// line 10 and the composer selected. Text files, as a language server's message, from one installed
/// here, would take the echo area from what a stop says.
fn composing(flow: &Flow, file: &str) -> App {
    let notes = flow.project.join("notes.txt");
    let lines: String = (1..=20).map(|n| format!("line {n} here\n")).collect();
    for path in [&notes, &flow.project.join(file)] {
        fs::write(path, &lines).unwrap();
    }
    let mut app = flow.start();
    // First, so that oso knows its project by the time that is trusted: a session is native only there.
    app.open_file(&flow.project.join(file));
    app.open_file(&notes);
    trust_restricted(&mut app, "proj");
    app.wait_for("the project trusted", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| !modeline.contains("restricted"))
    });
    app.open_file(&flow.project.join(file));
    app.wait_for("the file", |state| {
        state["buffer"]["name"] == file && text(state).contains("line 10 here")
    });
    app.send_keys("C-u 9 C-n");
    app.wait_for("the cursor on line 10", |state| state["cursor"]["row"] == 9);
    app.run_command("claude", None).unwrap();
    app.wait_for("the composer", in_composer);
    app
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_name_chosen_goes_with_its_code_and_one_typed_stops_the_first_press() {
    let flow = Flow::with("native-references", COMPOSE_FAKE, "");
    let mut app = composing(&flow, "notes.txt");

    // Chosen from the list: the draft keeps the name, the row says what goes, one press sends.
    app.send_keys(&keys("why "));
    choose(&mut app, "cur");
    let state = app.wait_for("the row", |state| {
        // Also while the session still starts, as it mostly does here: a row laid out says what goes.
        let laid_out = state["composer"]["rect"]["rows"].as_u64() > Some(4);
        assert!(
            !laid_out || !goes(state).is_empty(),
            "an empty row: {state}"
        );
        goes(state).contains("notes.txt:7-13")
    });
    assert_eq!(text(&state), "why @cursor", "{state}");
    app.send_keys("C-c C-c");
    let sent = flow.wait_for_file("sent.1");
    assert!(sent.starts_with("why notes.txt:7-13"), "{sent}");
    assert!(
        sent.contains("line 7 here") && sent.contains("line 13 here"),
        "{sent}"
    );
    assert!(
        !sent.contains("line 14") && !sent.contains("@cursor"),
        "{sent}"
    );
    flow.scratch.write("release.1", b"");
    app.send_keys("C-c C-o");
    app.wait_for("the code in the conversation", |state| {
        text(state).contains("line 10 here") && text(state).contains("reply 1")
    });

    // What comes back is what was typed; brought back, the name is one not chosen.
    app.send_keys("i");
    app.wait_for("the composer", in_composer);
    app.send_keys("M-p");
    app.wait_for("the message as typed", |state| {
        in_composer(state) && text(state) == "why @cursor"
    });
    app.send_keys("C-c C-c");
    app.wait_for("the stop", |state| echoes(state, "notes.txt:7-13"));
    let state = app.state();
    assert_eq!(text(&state), "why @cursor", "the draft stays");
    assert!(!flow.scratch.path().join("sent.2").exists());
    app.send_keys("C-c C-c");
    assert!(flow.wait_for_file("sent.2").contains("line 10 here"));
    flow.scratch.write("release.2", b"");

    // A name that stands for nothing stops each press, with its reason.
    app.send_keys("@");
    app.wait_for("the list of names", listing);
    app.send_keys(&keys("region"));
    app.send_keys("C-g");
    app.wait_for("what was typed", |state| {
        in_composer(state) && text(state) == "@region"
    });
    for _ in 0..2 {
        app.send_keys("C-c C-c");
        app.wait_for("the reason", |state| {
            echoes(state, "No region in notes.txt")
        });
    }
    assert!(!flow.scratch.path().join("sent.3").exists());
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// A row too narrow for the file's name, as any is for this one, tells nothing: the first press says
/// it whole, and the second sends, though the row is as narrow as before.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_row_too_narrow_for_the_file_stops_one_press_and_no_more() {
    let flow = Flow::with("native-narrow", COMPOSE_FAKE, "");
    let file = format!("{}.txt", "long-name-".repeat(20));
    let mut app = composing(&flow, &file);
    app.send_keys(&keys("why "));
    choose(&mut app, "cur");
    app.wait_for("a row without the name", |state| {
        goes(state).contains(":7-13") && !goes(state).contains("long-name-")
    });
    app.send_keys("C-c C-c");
    app.wait_for("the stop", |state| echoes(state, "long-name-"));
    let state = app.state();
    assert_eq!(text(&state), "why @cursor", "the draft stays");
    assert!(goes(&state).contains(":7-13"), "as narrow: {state}");
    assert!(!flow.scratch.path().join("sent.1").exists());
    app.send_keys("C-c C-c");
    let sent = flow.wait_for_file("sent.1");
    assert!(sent.contains("line 10 here"), "{sent}");
    flow.scratch.write("release.1", b"");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}

/// The project's files are listed after the names: one goes in as `@PATH`, which the session reads, and
/// one that may hold secrets as its path alone, with nothing of it shown. A link is not listed. The row
/// says the size of the one read, as it changes, and once it is gone no press sends.
#[test]
#[cfg(unix)]
#[ignore = "opens windows; run with `just e2e`"]
fn a_projects_file_goes_in_as_its_mention_and_a_secret_one_as_its_path() {
    let flow = Flow::with("native-files", COMPOSE_FAKE, "");
    fs::create_dir(flow.project.join("src")).unwrap();
    fs::write(flow.project.join("src/walker.txt"), "walker's first line\n").unwrap();
    fs::write(flow.project.join(".env"), "TOKEN=never-shown\n").unwrap();
    std::os::unix::fs::symlink(".env", flow.project.join("linked.txt")).unwrap();
    let mut app = composing(&flow, "notes.txt");
    let lists = |state: &Value, row: &str| state["prompts"][0].to_string().contains(row);

    app.send_keys(&keys("see "));
    app.send_keys("@");
    app.wait_for("the names and the files", |state| {
        listing(state) && lists(state, "diagnostics") && lists(state, "src/walker.txt")
    });
    assert!(!lists(&app.state(), "linked.txt"), "{}", app.state());
    app.send_keys("C-g");
    app.wait_for("the sign alone", |state| {
        in_composer(state) && text(state) == "see @"
    });
    app.send_keys("DEL");
    choose_file(&mut app, "walker", "src/walker.txt");
    app.wait_for("the mention", |state| text(state) == "see @src/walker.txt ");
    app.wait_for("its size", |state| {
        goes(state).ends_with("/walker.txt, 20 bytes")
    });
    app.send_keys("C-a !");
    app.wait_for("a shell command, which reads no file", |state| {
        text(state) == "!see @src/walker.txt " && goes(state).is_empty()
    });
    app.send_keys("DEL M->");
    app.wait_for("its size again", |state| {
        goes(state).ends_with("/walker.txt, 20 bytes")
    });

    app.send_keys("@");
    app.wait_for("the list", listing);
    app.send_keys(&keys(".env"));
    app.wait_for("the file", |state| lists(state, ".env"));
    assert!(!app.state().to_string().contains("never-shown"));
    app.send_keys("C-g");
    app.wait_for("what was typed", |state| {
        in_composer(state) && text(state) == "see @src/walker.txt @.env"
    });
    app.send_keys("DEL DEL DEL DEL DEL");
    choose_file(&mut app, ".env", ".env");
    let state = app.wait_for("the path alone", |state| {
        text(state) == "see @src/walker.txt .env "
    });
    assert!(echoes(&state, "Only the path goes"), "{state}");
    assert!(!goes(&state).contains(".env"), "{state}");

    let walker = flow.project.join("src/walker.txt");
    fs::remove_file(&walker).unwrap();
    app.wait_for("the file gone", |state| goes(state).contains("is gone"));
    app.send_keys("C-c C-c");
    app.wait_for("the reason", |state| echoes(state, "is gone"));
    assert_eq!(text(&app.state()), "see @src/walker.txt .env ");
    assert!(!flow.scratch.path().join("sent.1").exists());
    fs::write(&walker, "walker's\n").unwrap();
    app.wait_for("its new size", |state| {
        goes(state).ends_with("/walker.txt, 9 bytes")
    });

    app.send_keys("C-c C-c");
    let sent = flow.wait_for_file("sent.1");
    assert_eq!(sent.trim(), "see @src/walker.txt .env");
    flow.scratch.write("release.1", b"");
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
}
