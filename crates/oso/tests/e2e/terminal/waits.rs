//! Programs in a terminal that wait for the person to edit a file (ADR 0394, step 2b), with the
//! machine's own `git`: a commit done, given up and asked about, a rebase that asks for one file after
//! another, and a program that goes first.
//!
//! Must not depend on: the app's internals. The saving, the question's answers and who may ask have
//! tests of their own.
//!
//! - Should no oso take a file, the command goes on as `vi` in the flow's own terminal, and the flow
//!   ends at its time limit.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::super::harness::{App, Scratch, sockets};
use super::super::review::git;
use super::super::typing;
use super::{open_terminal, start, type_line, wait_for_row};

/// A repository of three commits, `one`, `two` and `three`, and a change that is staged.
fn repository(scratch: &Scratch) -> PathBuf {
    let root = scratch.path().join("repo");
    std::fs::create_dir(&root).expect("a directory");
    git(&root, &["init", "-q", "-b", "main"]);
    for (name, value) in [("user.name", "A"), ("user.email", "a@example.com")] {
        git(&root, &["config", name, value]);
    }
    for name in ["one", "two", "three"] {
        std::fs::write(root.join(name), name).expect("a file");
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", name]);
    }
    std::fs::write(root.join("four"), "four").expect("a file");
    git(&root, &["add", "-A"]);
    root
}

/// The subjects of the commits, the newest first, as git wrote them to a file.
fn subjects(scratch: &Scratch, root: &Path) -> Vec<String> {
    let out = scratch.path().join("subjects");
    let format = format!("--output={}", out.display());
    git(root, &["log", "--format=%s", &format]);
    let text = std::fs::read_to_string(&out).expect("the log");
    text.lines().map(str::to_owned).collect()
}

/// Types into the terminal a script that runs git with `args`, and then says its status. Its editor is
/// the one that oso's terminal names.
fn runs_git(app: &mut App, scratch: &Scratch, root: &Path, args: &str) {
    runs(app, scratch, root, &format!("git {args}"));
}

/// [`runs_git`] for any `command`.
fn runs(app: &mut App, scratch: &Scratch, root: &Path, command: &str) {
    let text = format!(
        "cd '{}'\nexport GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1\n\
         unset VISUAL GIT_EDITOR\nexport OSO_STATE_DIR='{}'\n{command}\necho status $?\n",
        root.display(),
        // Of the flow's own: a build that shows no window starts with no other.
        scratch.path().join("other").display()
    );
    let script = scratch.write("run.sh", text.as_bytes());
    type_line(app, &format!("sh {}", script.display()));
}

/// To the buffer called `name`.
fn go_to(app: &mut App, name: &str) {
    app.send_keys("C-x b");
    app.send_keys(&typing(name));
    app.send_keys("RET");
    app.wait_for(name, |state| state["buffer"]["name"] == name);
}

fn wait_for_question(app: &mut App, wanted: &str) {
    app.wait_for(wanted, |state| {
        let asked = state["prompts"][0]["prompt"].as_str().unwrap_or_default();
        asked.contains(wanted)
    });
}

fn wait_for_echo(app: &mut App, wanted: &str) -> Value {
    app.wait_for(wanted, |state| {
        let echo = state["echo"].as_str().unwrap_or_default();
        echo.contains(wanted)
    })
}

/// The buffer called `name` in `state`, if it is open.
fn buffer<'a>(state: &'a Value, name: &str) -> Option<&'a Value> {
    let buffers = state["buffers"].as_array().expect("buffers");
    buffers.iter().find(|buffer| buffer["name"] == name)
}

/// Waits for the file `name` in the terminal's place, whose header says who waits.
fn waited(app: &mut App, name: &str) -> Value {
    app.wait_for(name, |state| state["buffer"]["name"] == name);
    // The echo area has the file's path, kept from agents and so from this state, and the header with
    // it, until a key takes it away.
    app.send_keys("C-g");
    let state = app.wait_for("who waits", |state| {
        let header = state["modeline"].as_str().unwrap_or_default();
        state["buffer"]["name"] == name && header.contains("*terminal* waits")
    });
    let windows = state["windows"].as_array().expect("windows");
    assert_eq!(windows.len(), 1, "in the terminal's place: {state}");
    state
}

fn back_in_the_terminal(app: &mut App, status: &str) -> Value {
    app.wait_for("the terminal", |state| {
        state["buffer"]["name"] == "*terminal*"
    });
    let state = wait_for_row(app, status);
    let buffers = state["buffers"].as_array().expect("buffers");
    let left = buffers
        .iter()
        .any(|buffer| buffer["name"] == "COMMIT_EDITMSG");
    assert!(!left, "the file's buffer went: {state}");
    state
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_commit_s_message_is_written_in_the_terminal_s_place_and_git_goes_on() {
    let (scratch, mut app) = start("terminal-wait-commit");
    let root = repository(&scratch);
    open_terminal(&mut app);
    runs_git(&mut app, &scratch, &root, "commit");
    waited(&mut app, "COMMIT_EDITMSG");
    app.send_keys(&typing("four"));
    // A kill asks what it means, and `n` changes nothing.
    app.send_keys("C-x k RET");
    app.wait_for("the question", |state| {
        let asked = state["prompts"][0]["prompt"].as_str().unwrap_or_default();
        asked.contains("*terminal* waits for COMMIT_EDITMSG: done?")
    });
    app.send_keys("n");
    waited(&mut app, "COMMIT_EDITMSG");
    assert_eq!(subjects(&scratch, &root).len(), 3, "git waits still");
    app.send_keys("C-c C-c");
    back_in_the_terminal(&mut app, "status 0");
    assert_eq!(subjects(&scratch, &root), ["four", "three", "two", "one"]);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_given_up_makes_no_commit() {
    let (scratch, mut app) = start("terminal-wait-give-up");
    let root = repository(&scratch);
    open_terminal(&mut app);
    runs_git(&mut app, &scratch, &root, "commit");
    waited(&mut app, "COMMIT_EDITMSG");
    app.send_keys(&typing("four"));
    // Saved, and given up all the same.
    app.send_keys("C-x C-s");
    app.wait_for("the save", |state| state["buffer"]["modified"] == false);
    app.send_keys("C-c C-k");
    back_in_the_terminal(&mut app, "status 1");
    assert_eq!(subjects(&scratch, &root), ["three", "two", "one"]);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_rebase_asks_for_one_file_after_another_in_the_same_place() {
    let (scratch, mut app) = start("terminal-wait-rebase");
    let root = repository(&scratch);
    git(&root, &["commit", "-q", "-m", "four"]);
    open_terminal(&mut app);
    runs_git(&mut app, &scratch, &root, "rebase -i HEAD~2");
    let state = waited(&mut app, "git-rebase-todo");
    assert!(state["text"].to_string().contains("pick"), "{state}");
    // `four` into `three`.
    app.send_keys("C-n C-a C-d C-d C-d C-d");
    app.send_keys(&typing("squash"));
    app.send_keys("C-c C-c");
    let state = waited(&mut app, "COMMIT_EDITMSG");
    assert!(
        state["text"]
            .to_string()
            .contains("combination of 2 commits"),
        "{state}"
    );
    app.send_keys("C-c C-c");
    back_in_the_terminal(&mut app, "status 0");
    assert_eq!(subjects(&scratch, &root), ["three", "two", "one"]);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_program_that_goes_first_leaves_a_changed_file_as_the_person_s() {
    let (scratch, mut app) = start("terminal-wait-gone");
    let root = repository(&scratch);
    open_terminal(&mut app);
    runs_git(&mut app, &scratch, &root, "commit");
    waited(&mut app, "COMMIT_EDITMSG");
    app.send_keys(&typing("four"));
    go_to(&mut app, "*terminal*");
    app.send_keys("C-c C-c");
    let state = app.wait_for("no program waits", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains("waits no more"))
    });
    let buffers = state["buffers"].as_array().expect("buffers");
    let kept = buffers
        .iter()
        .find(|buffer| buffer["name"] == "COMMIT_EDITMSG");
    assert_eq!(kept.expect("the changed file")["modified"], true);
    assert_eq!(subjects(&scratch, &root).len(), 3);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_save_that_fails_lets_git_wait_on() {
    use std::os::unix::fs::PermissionsExt as _;
    let (scratch, mut app) = start("terminal-wait-unsaved");
    let root = repository(&scratch);
    open_terminal(&mut app);
    runs_git(&mut app, &scratch, &root, "commit");
    waited(&mut app, "COMMIT_EDITMSG");
    app.send_keys(&typing("four"));
    let message = root.join(".git/COMMIT_EDITMSG");
    let allow = |mode| {
        let mode = std::fs::Permissions::from_mode(mode);
        std::fs::set_permissions(&message, mode).expect("the mode");
    };
    allow(0o400);
    app.send_keys("C-c C-c");
    app.wait_for("the refused save", |state| {
        let echo = state["echo"].as_str().unwrap_or_default();
        echo.contains("denied") && state["buffer"]["modified"] == true
    });
    waited(&mut app, "COMMIT_EDITMSG");
    assert_eq!(subjects(&scratch, &root).len(), 3, "git heard nothing");
    allow(0o600);
    app.send_keys("C-c C-c");
    back_in_the_terminal(&mut app, "status 0");
    assert_eq!(subjects(&scratch, &root)[0], "four");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn after_a_give_up_the_next_file_leaves_the_person_in_the_terminal() {
    let (scratch, mut app) = start("terminal-wait-again");
    let root = repository(&scratch);
    open_terminal(&mut app);
    runs_git(&mut app, &scratch, &root, "commit || git commit");
    waited(&mut app, "COMMIT_EDITMSG");
    app.send_keys(&typing("four"));
    app.send_keys("C-c C-k");
    let state = app.wait_for("the second file, unseen", |state| {
        let header = state["modeline"].as_str().unwrap_or_default();
        header.contains("waits for COMMIT_EDITMSG")
    });
    assert_eq!(state["buffer"]["name"], "*terminal*");
    // Back from elsewhere they see it, and the message they gave up is there again.
    go_to(&mut app, "*scratch*");
    // No wait for the terminal itself, as the file shows at once.
    app.send_keys("C-x b");
    app.send_keys(&typing("*terminal*"));
    app.send_keys("RET");
    waited(&mut app, "COMMIT_EDITMSG");
    app.send_keys("M-p");
    app.wait_for("the message", |state| {
        state["text"].to_string().contains("four")
    });
    app.send_keys("C-c C-c");
    let state = back_in_the_terminal(&mut app, "status 0");
    let header = state["modeline"].as_str().unwrap_or_default();
    assert!(!header.contains("waits for"), "{header}");
    assert_eq!(subjects(&scratch, &root)[0], "four");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_terminal_that_is_closed_leaves_a_changed_file_as_the_person_s() {
    let (scratch, mut app) = start("terminal-wait-closed");
    let root = repository(&scratch);
    open_terminal(&mut app);
    runs_git(&mut app, &scratch, &root, "commit");
    waited(&mut app, "COMMIT_EDITMSG");
    app.send_keys(&typing("four"));
    go_to(&mut app, "*terminal*");
    app.send_keys("C-x k RET");
    app.wait_for("the question", |state| {
        state["prompts"]
            .as_array()
            .is_some_and(|open| !open.is_empty())
    });
    app.send_keys("y");
    let state = app.wait_for("no program waits", |state| {
        let echo = state["echo"].as_str().unwrap_or_default();
        echo.contains("*terminal* waits no more; COMMIT_EDITMSG stays")
    });
    let buffers = state["buffers"].as_array().expect("buffers");
    assert!(!buffers.iter().any(|buffer| buffer["name"] == "*terminal*"));
    assert_eq!(subjects(&scratch, &root).len(), 3);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_file_given_up_leaves_another_changed_one_as_the_person_s() {
    let (scratch, mut app) = start("terminal-wait-two");
    let root = repository(&scratch);
    open_terminal(&mut app);
    // As a program with two files runs its editor.
    runs(&mut app, &scratch, &root, "eval \"$EDITOR one two\"");
    waited(&mut app, "one");
    go_to(&mut app, "two");
    app.send_keys(&typing("new"));
    go_to(&mut app, "one");
    app.send_keys("C-c C-k");
    let state = wait_for_echo(&mut app, "Gave up; two stays as an ordinary file");
    assert!(buffer(&state, "one").is_none(), "{state}");
    assert_eq!(buffer(&state, "two").expect("two")["modified"], true);
    back_in_the_terminal(&mut app, "status 1");
    let kept = std::fs::read_to_string(root.join("two")).expect("two");
    assert_eq!(kept, "two", "nothing was saved");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_message_left_open_never_goes_over_git_s_new_one_unasked() {
    let (scratch, mut app) = start("terminal-wait-left");
    let root = repository(&scratch);
    let message = root.join(".git/COMMIT_EDITMSG");
    open_terminal(&mut app);
    runs_git(&mut app, &scratch, &root, "commit");
    waited(&mut app, "COMMIT_EDITMSG");
    app.send_keys(&typing("four"));
    go_to(&mut app, "*terminal*");
    app.send_keys("C-c C-c");
    wait_for_echo(&mut app, "COMMIT_EDITMSG stays as an ordinary file");
    // A second commit asks for the same file, which git wrote anew.
    runs_git(&mut app, &scratch, &root, "commit");
    wait_for_echo(
        &mut app,
        "COMMIT_EDITMSG has your unsaved changes from before",
    );
    let fresh = std::fs::read_to_string(&message).expect("git's message");
    waited(&mut app, "COMMIT_EDITMSG");
    app.send_keys("C-c C-c");
    wait_for_echo(&mut app, "changed on disk");
    assert_eq!(subjects(&scratch, &root).len(), 3, "git heard nothing");
    let there = std::fs::read_to_string(&message).expect("git's message");
    assert_eq!(there, fresh, "nothing was written over it");
    // The person says so, and it is theirs.
    app.send_keys("C-x C-s");
    wait_for_question(&mut app, "Save over COMMIT_EDITMSG?");
    app.send_keys("y");
    app.wait_for("the save", |state| state["buffer"]["modified"] == false);
    app.send_keys("C-c C-c");
    wait_for_row(&mut app, "status 0");
    assert_eq!(subjects(&scratch, &root)[0], "four");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_unchanged_message_left_open_shows_git_s_new_one() {
    let (scratch, mut app) = start("terminal-wait-reread");
    let root = repository(&scratch);
    let message = root.join(".git/COMMIT_EDITMSG");
    app.send_keys("C-x C-f C-a C-k");
    app.send_keys(&typing(&message.display().to_string()));
    app.send_keys("RET");
    app.wait_for("the last commit's message", |state| {
        state["buffer"]["name"] == "COMMIT_EDITMSG" && state["text"].to_string().contains("three")
    });
    open_terminal(&mut app);
    runs_git(&mut app, &scratch, &root, "commit");
    app.wait_for("git's new message", |state| {
        let text = state["text"].to_string();
        state["buffer"]["name"] == "COMMIT_EDITMSG" && text.contains("Please enter")
    });
    app.send_keys("C-g");
    app.send_keys(&typing("four"));
    app.send_keys("C-c C-c");
    wait_for_row(&mut app, "status 0");
    assert_eq!(subjects(&scratch, &root)[0], "four");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_restart_asks_and_keeps_the_words_while_git_makes_no_commit() {
    let (scratch, mut old) = start("terminal-wait-restart");
    let root = repository(&scratch);
    open_terminal(&mut old);
    runs_git(&mut old, &scratch, &root, "commit");
    waited(&mut old, "COMMIT_EDITMSG");
    old.send_keys(&typing("four"));
    let before = sockets();
    old.send_keys("M-x");
    old.send_keys(&typing("oso-restart"));
    old.send_keys("RET");
    wait_for_question(
        &mut old,
        "a program waits for COMMIT_EDITMSG; restart anyway?",
    );
    old.send_keys("y");
    let mut new = App::started_by_a_restart(&before);
    assert!(old.wait_for_exit().success(), "the instance going exits");
    new.wait_until_ready();
    wait_for_row(&mut new, "status 1");
    assert_eq!(subjects(&scratch, &root).len(), 3, "no commit");
    new.send_keys("C-g");
    let state = new.wait_for("the words", |state| {
        state["buffer"]["name"] == "COMMIT_EDITMSG" && state["modeline"].is_string()
    });
    assert_eq!(state["buffer"]["modified"], true);
    assert!(state["text"].to_string().contains("four"), "{state}");
    let header = state["modeline"].as_str().unwrap_or_default();
    assert!(!header.contains("waits"), "{header}");
    go_to(&mut new, "*terminal*");
    let state = new.state();
    let header = state["modeline"].as_str().unwrap_or_default();
    assert!(!header.contains("waits"), "{header}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_exit_names_the_file_that_git_waits_for() {
    let (scratch, mut app) = start("terminal-wait-exit");
    let root = repository(&scratch);
    open_terminal(&mut app);
    runs_git(&mut app, &scratch, &root, "commit");
    waited(&mut app, "COMMIT_EDITMSG");
    app.send_keys(&typing("four"));
    app.send_keys("C-x C-c");
    wait_for_question(&mut app, "a program waits for COMMIT_EDITMSG");
    app.send_keys("n");
    waited(&mut app, "COMMIT_EDITMSG");
    app.send_keys("C-x C-c");
    wait_for_question(&mut app, "a program waits for COMMIT_EDITMSG");
    app.send_keys("y");
    assert!(app.wait_for_exit().success());
    assert_eq!(subjects(&scratch, &root).len(), 3, "no commit");
}
