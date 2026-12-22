//! The file: what it keeps, what it refuses, and two instances writing it.
//!
//! Must not depend on: the popup or the window.

use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::PathBuf;
use std::thread;

use super::*;

/// A fresh private directory for one test, removed when dropped; the file goes in its
/// `completion/`, made as a write makes it.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let test = thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-chosen-{}-{test}", std::process::id());
        let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        Self(path)
    }

    fn directory(&self) -> PathBuf {
        self.0.join(DIRECTORY)
    }

    /// Puts `bytes` in the file, as another program might.
    fn put(&self, bytes: &[u8]) {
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

fn history(chosen: &[(&str, &str, u64)]) -> History {
    let mut history = History::default();
    for (mode, label, now) in chosen {
        history.note(mode, label, *now);
    }
    history
}

fn labels(history: &History) -> Vec<(&str, &str)> {
    (history.entries.iter())
        .map(|entry| (&*entry.mode, &*entry.label))
        .collect()
}

#[test]
fn what_is_written_reads_back_in_a_private_file() {
    let scratch = Scratch::new();
    let ours = history(&[("Ruby", "new", 1), ("Rust", "\"quoted\" 日本", 2)]);
    let merged = write(&scratch.directory(), &ours, false).unwrap();
    let read_back = read(&scratch.directory()).unwrap();
    assert_eq!(read_back.entries, merged.entries);
    assert_eq!(
        labels(&read_back),
        [("Rust", "\"quoted\" 日本"), ("Ruby", "new")]
    );
    let mode = |path: PathBuf| fs::metadata(path).unwrap().mode() & 0o777;
    assert_eq!(mode(scratch.directory()), 0o700);
    assert_eq!(mode(scratch.directory().join(FILE)), 0o600);
    assert!(!scratch.directory().join(PART).exists());
}

#[test]
fn a_write_keeps_what_another_instance_wrote() {
    let scratch = Scratch::new();
    let theirs = history(&[("Ruby", "each", 5)]);
    write(&scratch.directory(), &theirs, false).unwrap();
    let ours = history(&[("Ruby", "new", 1)]);
    let merged = write(&scratch.directory(), &ours, false).unwrap();
    assert_eq!(labels(&merged), [("Ruby", "each"), ("Ruby", "new")]);
}

#[test]
fn a_clear_takes_out_what_the_file_holds_and_holds_against_a_later_write_back() {
    let scratch = Scratch::new();
    let theirs = history(&[("Ruby", "each", 5)]);
    write(&scratch.directory(), &theirs, false).unwrap();
    let mut ours = history(&[("Ruby", "new", 1)]);
    ours.clear(2);
    let cleared = write(&scratch.directory(), &ours, true).unwrap();
    assert!(cleared.entries.is_empty());
    // The other instance writes what it knew: it stays out.
    let after = write(&scratch.directory(), &theirs, false).unwrap();
    assert!(after.entries.is_empty(), "{after:?}");
}

#[test]
fn bad_lines_and_lines_past_the_bounds_are_left_out() {
    let scratch = Scratch::new();
    scratch.put(
        b"{\"version\":1,\"cleared\":0}\n\
          not json\n\
          {\"mode\":\"Ruby\",\"label\":\"new\",\"at\":3}\n\
          {\"mode\":\"Ruby\",\"label\":\"a\\nb\",\"at\":2}\n\
          {\"mode\":\"Ruby\",\"at\":1}\n",
    );
    let read_back = read(&scratch.directory()).unwrap();
    assert_eq!(labels(&read_back), [("Ruby", "new")]);
}

#[test]
fn a_file_that_may_not_be_read_is_never_replaced() {
    let scratch = Scratch::new();
    scratch.put(b"{\"version\":2}\n");
    assert!(read(&scratch.directory()).is_err());
    let ours = history(&[("Ruby", "new", 1)]);
    assert!(write(&scratch.directory(), &ours, false).is_err());
    assert!(
        write(&scratch.directory(), &ours, true).is_err(),
        "nor by a clear"
    );
    let kept = fs::read(scratch.directory().join(FILE)).unwrap();
    assert_eq!(kept, b"{\"version\":2}\n");
    // Nor one too large, or not private.
    let scratch = Scratch::new();
    scratch.put(&vec![b' '; usize::try_from(MAX_BYTES).unwrap() + 1]);
    assert!(write(&scratch.directory(), &ours, false).is_err());
    let scratch = Scratch::new();
    scratch.put(b"");
    fs::set_permissions(scratch.directory(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(write(&scratch.directory(), &ours, false).is_err());
}

#[test]
fn the_file_stays_within_its_bytes_the_oldest_going() {
    // All in one go: `note` settles the whole history for each choice, which took 43 s here.
    let mut big = History::default();
    let label = "x".repeat(oso_core::editor::COMPLETION_LABEL_MAX);
    let modes = oso_core::editor::COMPLETION_HISTORY_MODES;
    let length = oso_core::editor::COMPLETION_HISTORY_LENGTH;
    for n in 0..modes * length {
        big.entries.push(Entry {
            mode: format!("Mode{}", n / length).into(),
            label: format!("{}{label}", n % length)[..label.len()].into(),
            at: n as u64 + 1,
        });
    }
    big.settle();
    assert_eq!(big.len(), modes * length);
    let written = text(&big);
    assert!(written.len() as u64 <= MAX_BYTES);
}
