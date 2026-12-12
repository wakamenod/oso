//! The crash record: its form, a hang's end, and the announcement (ADR 0279).
//!
//! Must not depend on: `app` or winit.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use super::{HEADER, KEPT, announce, hang_ended, parse_name, seen_path, write_hang, write_panic};
use crate::emergency::tests::Scratch;

fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

/// The names in `directory`, sorted.
fn names(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_panic_s_record_says_where_and_the_stack_privately() {
    let scratch = Scratch::new();
    let directory = scratch.0.join("crashes");
    let path = write_panic(
        &directory,
        "src/a.rs:3:9",
        "main",
        "  0: frame",
        at(1_790_000_000),
    )
    .unwrap();
    let pid = std::process::id();
    assert_eq!(
        path.file_name().unwrap().to_str().unwrap(),
        format!("1790000000-{pid}-panic.txt")
    );
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        format!(
            "{HEADER}\nversion {}\nwritten 1790000000\nwhat panic\nthread main\nat src/a.rs:3:9\nstack\n  0: frame\n",
            env!("CARGO_PKG_VERSION")
        )
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&directory), 0o700);
        assert_eq!(mode(&path), 0o600);
    }
}

#[test]
fn a_hang_that_ends_says_when_and_counts_as_seen() {
    let scratch = Scratch::new();
    let directory = scratch.0.join("crashes");
    let path = write_hang(&directory, "a key event, which ran dev-stall", 5, at(100)).unwrap();
    let seen = hang_ended(&path, at(112)).unwrap();
    assert_eq!(Some(seen.clone()), seen_path(&path));
    assert!(!path.exists());
    let text = fs::read_to_string(&seen).unwrap();
    assert!(
        text.ends_with("what hang\nin a key event, which ran dev-stall\nseconds 5\nended 112\n"),
        "{text}"
    );
    assert_eq!(
        announce(&directory),
        None,
        "the person was told as it ended"
    );
}

#[test]
fn the_next_start_says_the_newest_once_and_marks_them_all_seen() {
    let scratch = Scratch::new();
    let directory = scratch.0.join("crashes");
    write_hang(&directory, "a frame", 7, at(100)).unwrap();
    let newest = write_panic(&directory, "src/b.rs:1:1", "main", "", at(200)).unwrap();
    let said = announce(&directory).unwrap();
    assert_eq!(
        said,
        format!(
            "oso crashed last time (panic at src/b.rs:1:1). Record: {} (1 earlier beside it)",
            seen_path(&newest).unwrap().display()
        )
    );
    assert!(
        names(&directory)
            .iter()
            .all(|name| name.ends_with(".seen.txt"))
    );
    assert_eq!(announce(&directory), None, "once");
}

#[test]
fn a_hang_that_never_ended_is_said_as_one() {
    let scratch = Scratch::new();
    let directory = scratch.0.join("crashes");
    write_hang(
        &directory,
        "a key event, which ran query-replace",
        6,
        at(100),
    )
    .unwrap();
    let said = announce(&directory).unwrap();
    assert!(
        said.starts_with(
            "oso was stuck last time (in a key event, which ran query-replace, for 6 s or more) and did not come back. Record: "
        ),
        "{said}"
    );
}

#[test]
fn only_the_newest_records_stay() {
    let scratch = Scratch::new();
    let directory = scratch.0.join("crashes");
    for seconds in 0..30 {
        write_hang(&directory, "a frame", 5, at(1000 + seconds)).unwrap();
    }
    fs::write(directory.join("notes.txt"), "mine").unwrap();
    announce(&directory).unwrap();
    let names = names(&directory);
    assert_eq!(names.len(), KEPT + 1, "{names:?}");
    assert!(names.contains(&"notes.txt".to_owned()), "not a record's");
    assert!(names.iter().any(|name| name.starts_with("1029-")));
    assert!(!names.iter().any(|name| name.starts_with("1009-")));
}

#[test]
fn nothing_is_said_or_made_where_there_is_no_directory() {
    let scratch = Scratch::new();
    let directory = scratch.0.join("crashes");
    assert_eq!(announce(&directory), None);
    assert!(!directory.exists());
}

#[test]
fn what_is_quoted_of_a_record_stays_on_one_short_line() {
    let scratch = Scratch::new();
    let directory = scratch.0.join("crashes");
    let long = format!("a frame\u{1b}[2J{}", "x".repeat(500));
    write_hang(&directory, &long, 5, at(100)).unwrap();
    let said = announce(&directory).unwrap();
    assert!(!said.contains('\u{1b}'), "{said}");
    assert!(said.len() < 500, "{said}");
}

#[test]
fn only_a_record_s_names_are_read_as_records() {
    assert_eq!(parse_name("12-34-panic.txt"), Some((12, false)));
    assert_eq!(parse_name("12-34-hang.seen.txt"), Some((12, true)));
    for other in [
        "12-34-oops.txt",
        "12-34-panic.meta",
        "x-34-panic.txt",
        "12-34-5-panic.txt",
        ".oso-save-1",
    ] {
        assert_eq!(parse_name(other), None, "{other}");
    }
}
