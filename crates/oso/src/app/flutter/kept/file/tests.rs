//! The file: what it keeps, what it refuses, and two instances writing it.
//!
//! Must not depend on: the prompt or the window.

use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::PathBuf;
use std::thread;

use super::super::entries::tests::{chosen, package, words};
use super::super::entries::{Given, MAX_ARGUMENTS, MAX_PACKAGES};
use super::*;

/// A fresh private directory for one test, removed when dropped; the file goes in its
/// `flutter/`, made as a write makes it.
pub(in crate::app::flutter::kept) struct Scratch(PathBuf);

impl Scratch {
    pub(in crate::app::flutter::kept) fn new() -> Self {
        let test = thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-flutter-{}-{test}", std::process::id());
        let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        Self(path)
    }

    pub(in crate::app::flutter::kept) fn directory(&self) -> PathBuf {
        self.0.join(DIRECTORY)
    }

    /// Puts `bytes` in the file, as another program might.
    pub(in crate::app::flutter::kept) fn put(&self, bytes: &[u8]) {
        let directory = self.directory();
        fs::create_dir_all(&directory).unwrap();
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(directory.join(FILE), bytes).unwrap();
        fs::set_permissions(directory.join(FILE), fs::Permissions::from_mode(0o600)).unwrap();
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn with(path: &str, device: &str, now: u64) -> Entries {
    let mut entries = Entries::default();
    assert!(entries.choose(&package(path), chosen(device), now));
    entries
}

const NOTHING: &[Clears] = &[Clears::Nothing];

#[test]
fn what_is_written_reads_back_in_a_private_file() {
    let scratch = Scratch::new();
    let mut ours = with("apps/日本", "macos", 1);
    ours.give(&package("apps/日本"), words("--flavor \"dev\""), false, 2);
    ours.choose(&package(""), chosen("chrome"), 3);
    let merged = write(&scratch.directory(), &ours, NOTHING).unwrap();
    let back = read(&scratch.directory()).unwrap();
    assert_eq!(back.entries, merged.entries);
    assert_eq!(back.entries, ours.entries);
    let file = scratch.directory().join(FILE);
    let metadata = fs::metadata(&file).unwrap();
    assert_eq!((metadata.mode() & 0o777, metadata.nlink()), (0o600, 1));
    assert_eq!(
        fs::metadata(scratch.directory()).unwrap().mode() & 0o777,
        0o700
    );
    assert!(!scratch.directory().join(PART).exists());
}

#[test]
fn a_secret_argument_is_never_in_the_file_and_takes_the_old_ones_out() {
    let scratch = Scratch::new();
    let mut ours = Entries::default();
    let app = package("app");
    ours.give(&app, words("--flavor dev"), false, 1);
    write(&scratch.directory(), &ours, NOTHING).unwrap();
    let given = ours.give(&app, words("--dart-define=KEY=hunter2"), false, 2);
    assert_eq!(given, Given::MemoryOnly);
    let merged = write(&scratch.directory(), &ours, NOTHING).unwrap();
    ours.merge(&merged);
    assert_eq!(ours.arguments(&app).words, ["--dart-define=KEY=hunter2"]);
    let text = fs::read_to_string(scratch.directory().join(FILE)).unwrap();
    assert!(
        !text.contains("hunter2") && !text.contains("flavor"),
        "{text}"
    );
    assert!(
        read(&scratch.directory())
            .unwrap()
            .arguments(&app)
            .words
            .is_empty()
    );
}

#[test]
fn two_instances_keep_both_and_a_clear_holds_for_the_other() {
    let scratch = Scratch::new();
    let directory = scratch.directory();
    let mut one = with("a", "macos", 10);
    let two = with("b", "chrome", 20);
    write(&directory, &one, NOTHING).unwrap();
    write(&directory, &two, NOTHING).unwrap();
    assert_eq!(read(&directory).unwrap().entries.len(), 2);
    // The first never read the second's, and clears it all the same.
    one.clear(&package("b"), 15);
    let left = write(&directory, &one, &[Clears::Package(package("b"))]).unwrap();
    assert!(left.device(&package("a")).is_some() && left.device(&package("b")).is_none());
    // The second writes what it still holds: it stays out.
    write(&directory, &two, NOTHING).unwrap();
    assert!(read(&directory).unwrap().device(&package("b")).is_none());
    one.clear_all(30);
    write(&directory, &one, &[Clears::Everything]).unwrap();
    write(&directory, &two, NOTHING).unwrap();
    let left = read(&directory).unwrap();
    assert!(left.device(&package("a")).is_none() && left.device(&package("b")).is_none());
}

#[test]
fn bad_lines_are_left_out_and_the_rest_is_read() {
    let scratch = Scratch::new();
    let good = r#"{"root":"/r","package":"a","used":5,"cleared":0,"device":{"id":"macos","name":"Mac","at":5}}"#;
    let planted =
        |field: &str| format!(r#"{{"root":"/r","package":"b","used":5,"cleared":0,{field}}}"#);
    let lines = [
        r#"{"version":1,"cleared":2}"#.to_owned(),
        good.to_owned(),
        "not json".into(),
        "{}".into(),
        planted(r#""device":{"id":"-x","name":"x","at":5}"#),
        planted(r#""device":{"id":"x","at":5}"#),
        planted(r#""arguments":{"words":["--dart-define=A=b"],"at":5}"#),
        planted(r#""arguments":{"words":[1],"at":5}"#),
        planted(r#""arguments":{"words":["a\u0000b"],"at":5}"#),
        planted(r#""device":{"id":"x","name":"x","at":999999999999999999}"#),
        planted(r#""device":{"id":"x","name":"x","at":2}"#),
        good.replace("\"package\":\"a\"", "\"package\":\"../a\""),
        good.replace("/r", "r"),
    ];
    scratch.put(lines.join("\n").as_bytes());
    let read = read(&scratch.directory()).unwrap();
    assert_eq!(read.entries.len(), 1);
    assert_eq!(read.device(&package("a")).unwrap().name, "Mac");
}

#[test]
fn a_file_that_may_not_be_read_is_never_replaced() {
    let scratch = Scratch::new();
    let ours = with("a", "macos", 1);
    let large = vec![b'\n'; usize::try_from(MAX_BYTES).unwrap() + 1];
    for bytes in [&b"{\"version\":2}\n"[..], &large] {
        scratch.put(bytes);
        assert!(read(&scratch.directory()).is_err());
        for clears in [Clears::Nothing, Clears::Everything] {
            assert!(write(&scratch.directory(), &ours, &[clears]).is_err());
        }
        assert_eq!(fs::read(scratch.directory().join(FILE)).unwrap(), bytes);
    }
    // Nor one that a link leads to.
    let elsewhere = scratch.0.join("elsewhere");
    fs::write(&elsewhere, "theirs").unwrap();
    fs::remove_file(scratch.directory().join(FILE)).unwrap();
    std::os::unix::fs::symlink(&elsewhere, scratch.directory().join(FILE)).unwrap();
    assert!(write(&scratch.directory(), &ours, NOTHING).is_err());
    assert_eq!(fs::read(&elsewhere).unwrap(), b"theirs");
}

#[test]
fn the_most_that_is_kept_stays_within_what_is_read() {
    let mut entries = Entries::default();
    for n in 0..MAX_PACKAGES {
        let package = package(&format!("p{n}/{}", "d".repeat(2000)));
        entries.choose(&package, chosen(&"i".repeat(250)), 1);
        // A quote is two bytes in JSON.
        entries.give(&package, vec!["\"".repeat(MAX_ARGUMENTS - 1)], false, 1);
    }
    let text = text(&entries);
    assert!(text.len() as u64 <= MAX_BYTES);
    let back = parse(text.as_bytes()).unwrap();
    assert!(!back.entries.is_empty() && back.entries.len() < MAX_PACKAGES);
    assert_eq!(back.entries[0], entries.entries[0], "the last used stay");
}
