//! Files in the running app (ADR 0087): `C-x C-f` listing a real directory on the lister's
//! threads, opening the file chosen and a new one, and `C-x C-w` writing under a new name.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. Planning a path,
//! its segments and the save path have their own tests.

use serde_json::Value;

use super::harness::{App, Scratch};
use super::typing;

/// The state once the prompt that reads a path has its listing.
fn listed(app: &mut App) -> Value {
    app.wait_for("a listing", |state| {
        state["prompts"][0]["completion"]["pending"] == false
    })
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_x_c_f_lists_the_directory_and_opens_the_file_chosen() {
    let scratch = Scratch::new("files-find");
    let notes = scratch.write("notes.md", b"agenda\n");
    scratch.write("plan.md", b"budget\n");
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();

    app.send_keys("C-x C-f");
    let state = listed(&mut app);
    let completion = &state["prompts"][0]["completion"];
    let rows: Vec<&str> = completion["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(rows.contains(&"plan.md"), "{rows:?}");
    app.send_keys(&typing("plan"));
    app.send_keys("RET");
    let state = app.wait_until_ready();
    assert_eq!(state["prompts"], serde_json::json!([]));
    assert_eq!(state["buffer"]["name"], "plan.md");

    // A name that matches nothing opens as a new file, which nothing writes yet.
    app.send_keys("C-x C-f");
    listed(&mut app);
    app.send_keys(&typing("fresh.md"));
    app.send_keys("RET");
    let state = app.wait_until_ready();
    assert_eq!(state["buffer"]["name"], "fresh.md");
    assert!(!scratch.path().join("fresh.md").exists());
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn c_x_c_w_writes_under_a_new_name_and_the_buffer_visits_it() {
    let scratch = Scratch::new("files-write");
    let notes = scratch.write("notes.md", b"agenda\n");
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    app.send_keys("x C-x C-w");
    listed(&mut app);
    app.send_keys(&typing("copy.md"));
    app.send_keys("RET");
    let state = app.wait_for("the write", |state| {
        state["buffer"]["name"] == "copy.md" && state["buffer"]["modified"] == false
    });
    assert_eq!(state["buffer"]["name"], "copy.md");
    let copy = std::fs::read_to_string(scratch.path().join("copy.md")).unwrap();
    assert_eq!(copy, "xagenda\n");
    assert_eq!(
        std::fs::read_to_string(&notes).unwrap(),
        "agenda\n",
        "untouched"
    );
}

/// Whether the modeline names `project` after the buffer's name.
fn names_project(state: &Value, project: &str) -> bool {
    state["modeline"]
        .as_str()
        .is_some_and(|modeline| modeline.contains(&format!("  {project}  ")))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_modeline_names_the_files_project_and_a_write_elsewhere_leaves_it() {
    let scratch = Scratch::new("files-project");
    let main = scratch.write("proj-e2e/src/main.rs", b"fn main() {}\n");
    std::fs::create_dir(scratch.path().join("proj-e2e/.git")).unwrap();
    std::fs::create_dir(scratch.path().join("loose")).unwrap();
    let mut app = App::start(Some(&main), scratch.path());
    app.wait_until_ready();
    let state = app.wait_for("the project", |state| names_project(state, "proj-e2e"));
    assert_eq!(state["buffer"]["name"], "main.rs");

    // Written outside it, the buffer is in no project there.
    app.send_keys("C-x C-w");
    listed(&mut app);
    app.send_keys("C-a C-k");
    let target = scratch.path().join("loose/main.rs");
    app.send_keys(&typing(target.to_str().expect("a UTF-8 scratch path")));
    app.send_keys("M-RET");
    let state = app.wait_for("the write", |state| {
        state["buffer"]["path"]
            .as_str()
            .is_some_and(|path| path.ends_with("loose/main.rs"))
            && state["buffer"]["modified"] == false
    });
    assert!(!names_project(&state, "proj-e2e"), "{}", state["modeline"]);
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_link_to_a_file_open_already_shows_that_buffer() {
    let scratch = Scratch::new("files-link");
    let notes = scratch.write("notes.md", b"agenda\n");
    scratch.symlink("link.md", &notes);
    let mut app = App::start(Some(&notes), scratch.path());
    app.wait_until_ready();
    app.send_keys("C-x C-f");
    listed(&mut app);
    app.send_keys(&typing("link.md"));
    app.send_keys("M-RET");
    let state = app.wait_for("the open buffer", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.contains("already open"))
    });
    assert_eq!(state["buffer"]["name"], "notes.md");
    let names: Vec<&Value> = state["buffers"]
        .as_array()
        .expect("buffers")
        .iter()
        .map(|buffer| &buffer["name"])
        .collect();
    assert!(!names.iter().any(|name| *name == "link.md"), "{names:?}");
}

/// The names of the buffers that visit a file.
fn names(state: &Value) -> Vec<&str> {
    let buffers = state["buffers"].as_array().expect("buffers");
    (buffers.iter())
        .filter(|buffer| !buffer["path"].is_null())
        .filter_map(|buffer| buffer["name"].as_str())
        .collect()
}

/// Whether the cursor is at `row` and `column`, each from 0.
fn at(state: &Value, row: u64, column: u64) -> bool {
    state["cursor"]["row"] == row && state["cursor"]["column"] == column
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn several_files_open_at_their_places_with_the_first_shown() {
    let scratch = Scratch::new("files-named");
    scratch.write("one.txt", b"a\nbcd\ne\n");
    scratch.write("two.txt", b"f\ng\nhij\n");
    std::fs::create_dir(scratch.path().join("sub")).expect("a directory");
    let named = ["one.txt:2:3", "+3:2", "two.txt", "sub", "new.txt:5"];
    let mut app = App::start_naming(&named, scratch.path());
    let state = app.wait_until_ready();
    assert_eq!(state["buffer"]["name"], "one.txt");
    app.wait_for("the first file's place", |state| at(state, 1, 2));
    // The directory took no window, and is said.
    let state = app.wait_for("the directory's refusal", |state| {
        !names(state).contains(&"sub")
    });
    assert_eq!(state["buffer"]["name"], "one.txt");

    app.send_keys("C-x b");
    app.send_keys(&typing("two"));
    app.send_keys("RET");
    let state = app.wait_until_ready();
    assert_eq!(state["buffer"]["name"], "two.txt");
    app.wait_for("the second file's place", |state| at(state, 2, 1));

    // A place after nothing that is there is part of a new file's name.
    app.send_keys("C-x b");
    app.send_keys(&typing("new.txt:5"));
    app.send_keys("RET");
    let state = app.wait_until_ready();
    assert_eq!(state["buffer"]["name"], "new.txt:5");
}

#[cfg(unix)]
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_file_named_twice_opens_once_at_its_first_place() {
    let scratch = Scratch::new("files-twice");
    scratch.write("one.txt", b"a\nb\nc\n");
    scratch.write("two.txt", b"d\ne\nf\n");
    for (link, file) in [("link-one", "one.txt"), ("link-two", "two.txt")] {
        std::os::unix::fs::symlink(file, scratch.path().join(link)).expect("a link");
    }
    let named = [
        "one.txt:2",
        "two.txt:3",
        "link-two:1",
        "link-one:3",
        "one.txt:3",
        "new.txt",
        "./new.txt",
    ];
    let mut app = App::start_naming(&named, scratch.path());
    app.wait_until_ready();
    // Which of two names a file keeps is the one that loaded first.
    let state = app.wait_for("one buffer a file", |state| names(state).len() == 3);
    assert_eq!(
        names(&state)
            .iter()
            .filter(|name| **name == "new.txt")
            .count(),
        1
    );
    let first = state["buffer"]["name"].as_str().expect("a name").to_owned();
    assert!(["one.txt", "link-one"].contains(&&*first), "{first}");
    app.wait_for("the first name's place", |state| at(state, 1, 0));

    let second = names(&state).into_iter().find(|name| name.contains("two"));
    let second = second.expect("the second file").to_owned();
    app.send_keys("C-x b");
    app.send_keys(&typing(&second));
    app.send_keys("RET");
    app.wait_for("the second file's place", |state| {
        state["buffer"]["name"] == *second && at(state, 2, 0)
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn files_behind_the_first_that_do_not_open_are_each_said_in_messages() {
    let scratch = Scratch::new("files-refused");
    scratch.write("one.txt", b"a\n");
    std::fs::create_dir(scratch.path().join("sub")).expect("a directory");
    // 2 GiB that take no room on the disk: a load stops before it reads any.
    let large = std::fs::File::create(scratch.path().join("large.bin")).expect("a file");
    large.set_len(1 << 31).expect("a long file");
    let named = ["one.txt", "large.bin", "sub", "no/such/new.txt"];
    let mut app = App::start_naming(&named, scratch.path());
    app.wait_until_ready();
    let state = app.wait_for("the two that stay", |state| names(state).len() == 2);
    assert_eq!(state["buffer"]["name"], "one.txt");
    // A file in a directory that is not there opens as a new one, as with `C-x C-f`.
    assert!(names(&state).contains(&"new.txt"));

    app.send_keys("C-x b");
    app.send_keys(&typing("*Messages*"));
    app.send_keys("RET");
    let state = app.wait_for("the messages", |state| {
        state["buffer"]["name"] == "*Messages*"
    });
    let said = state["text"].to_string();
    assert!(
        said.contains("large.bin is 2.0 GiB; C-x C-f asks to open it"),
        "{said}"
    );
    assert!(said.contains("Cannot open: a directory"), "{said}");
}
