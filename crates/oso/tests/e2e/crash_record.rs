//! The crash record in the running app: a panic that ends oso leaves one, and the next start
//! says so once (ADR 0279). A hang's record is `hang`'s.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test.

use std::fs;
use std::path::Path;

use super::harness::{App, FAKE_SECRET, Scratch};
use super::{FAKE_TEXT, typing};

/// Checks what no record may break: a private directory and file, and no text in it.
pub fn assert_private_record(record: &Path) {
    use std::os::unix::fs::MetadataExt;
    let mode = |path: &Path| std::fs::symlink_metadata(path).expect("cannot look").mode() & 0o7777;
    assert_eq!(
        mode(record.parent().expect("a directory")),
        0o700,
        "the directory is private"
    );
    assert_eq!(mode(record), 0o600, "a record is private");
    let text = std::fs::read_to_string(record).expect("cannot read the record");
    assert!(
        text.starts_with("oso-crash-record 1\n"),
        "a record's header"
    );
    assert!(!text.contains(FAKE_TEXT), "a record quotes the text");
    assert!(!text.contains(FAKE_SECRET), "a record quotes the secret");
}

/// The names in `directory`, sorted, and nothing if it does not exist.
fn names(directory: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|entry| {
            let name = entry.expect("an entry").file_name();
            name.into_string().expect("a UTF-8 name")
        })
        .collect();
    names.sort();
    names
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_panic_leaves_a_record_that_the_next_start_says_once() {
    let scratch = Scratch::new("crash-record");
    let secret = scratch.write(".env", FAKE_SECRET.as_bytes());
    let mut app = App::start(None, scratch.path());
    app.wait_until_ready();
    app.send_keys(&typing(FAKE_TEXT));
    app.open_file(&secret);
    app.wait_until_ready();
    app.send_keys(&typing(FAKE_TEXT));
    assert_eq!(app.state()["buffer"]["secret"], true);

    // The secret buffer is shown, so the panic's message quotes the secret.
    let _ = app.exchange("dev-panic", None);
    assert!(!app.wait_for_exit().success(), "a panic is a failure");
    let log = app.stop_and_read_log();

    let records = scratch.path().join("state").join("crashes");
    let found = names(&records);
    assert_eq!(found.len(), 1, "one record: {found:?}");
    assert!(found[0].ends_with("-panic.txt"), "{found:?}");
    let record = records.join(&found[0]);
    assert_private_record(&record);
    let text = fs::read_to_string(&record).expect("cannot read the record");
    assert!(text.contains("\nwhat panic\n"), "it says what");
    assert!(text.contains("\nthread main\n"), "on which thread");
    assert!(
        text.lines()
            .any(|line| line.starts_with("at ") && line.contains("control.rs")),
        "and where"
    );
    assert!(text.contains("\nstack\n"), "with the stack");
    assert!(
        log.contains(&format!("oso: the crash record is {}", record.display())),
        "stderr names it"
    );

    // The next start says so once, and the record counts as seen.
    let seen = records.join(found[0].replace("-panic.txt", "-panic.seen.txt"));
    let mut app = App::start(None, scratch.path());
    app.wait_until_ready();
    let said = format!("Record: {}", seen.display());
    let state = app.wait_for("the announcement", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with("oso crashed last time (panic at "))
    });
    let echo = state["echo"].as_str().unwrap_or_default();
    assert!(echo.ends_with(&said), "it names the record");
    assert!(echo.contains("control.rs"), "and where");
    assert!(
        seen.exists() && !record.exists(),
        "the record counts as seen"
    );
    let log = app.stop_and_read_log();
    assert!(
        log.contains("oso crashed last time (panic at "),
        "the log says it too"
    );
    assert_eq!(names(&records).len(), 1, "nothing new");
}
