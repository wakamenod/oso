//! The record of the Org files that tangle unasked: its format, its bounds, and its file.
//!
//! Must not depend on: the person's state directory; these use scratch directories of their own.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use oso_core::buffer::FileStamp;

use super::{
    Job, MOST_FILES, MOST_PATH, MOST_TARGETS, Record, Remembered, apply, parse, read, text,
};
use crate::app::agent::sites::TANGLE_FILES;

fn paths(paths: &[&str]) -> Vec<PathBuf> {
    paths.iter().map(PathBuf::from).collect()
}

fn record(file: &str, targets: &[&str]) -> Record {
    Record {
        file: PathBuf::from(file),
        targets: paths(targets),
        stamp: None,
    }
}

/// A scratch directory of mode `0700`, as the state directory's `org/` is.
fn scratch() -> PathBuf {
    let test = std::thread::current();
    let test = test.name().unwrap_or("test").replace("::", "-");
    let name = format!("oso-tangle-files-{}-{test}", std::process::id());
    let dir = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

#[test]
fn records_go_to_the_file_and_back() {
    let records = [
        record("/a/init.org", &["/a/.zshrc", "/b/x.toml"]),
        record("/a/notes.org", &[]),
    ];
    let text = text(&records);
    assert_eq!(
        text,
        "/a/init.org\n\t/a/.zshrc\n\t/b/x.toml\n/a/notes.org\n"
    );
    assert_eq!(parse(text.as_bytes()), records);
}

#[test]
fn a_stamp_goes_after_the_org_file_and_back_and_one_it_cannot_read_is_none() {
    let at = |seconds, nanos| SystemTime::UNIX_EPOCH + Duration::new(seconds, nanos);
    let stamped = |identity| Record {
        stamp: Some(FileStamp {
            modified: at(1_765_000_000, 5),
            len: 42,
            mode: 0,
            identity,
        }),
        ..record("/a/init.org", &["/a/.zshrc"])
    };
    let records = [stamped(Some((16_777_232, 99))), {
        let mut other = stamped(None);
        other.file = PathBuf::from("/a/other.org");
        other
    }];
    let text = text(&records);
    assert_eq!(
        text,
        "/a/init.org\t1765000000.000000005 42 16777232:99\n\t/a/.zshrc\n\
         /a/other.org\t1765000000.000000005 42 -\n\t/a/.zshrc\n"
    );
    assert_eq!(parse(text.as_bytes()), records);
    // Step 6's records, and stamps it cannot read, keep the record with no stamp.
    for line in [
        "/a/init.org",
        "/a/init.org\t",
        "/a/init.org\t1765000000.5 42 -",
        "/a/init.org\t1765000000.000000005 42",
        "/a/init.org\t1765000000.000000005 42 - more",
        "/a/init.org\t1765000000.000000005 x -",
        "/a/init.org\t1765000000.000000005 42 1:x",
    ] {
        let read = parse(format!("{line}\n\t/a/.zshrc\n").as_bytes());
        assert_eq!(read, [record("/a/init.org", &["/a/.zshrc"])], "{line:?}");
    }
    // A path with a tab or a line break is never kept, so neither part passes for the other.
    let mut remembered = Remembered::default();
    for bad in ["/a/x\t1 2 -.org", "/a/x\n\t/b.org"] {
        assert!(!remembered.remember(Path::new(bad), &[], None), "{bad:?}");
    }
}

#[test]
fn a_kept_file_takes_a_new_stamp_and_one_not_kept_none() {
    let mut remembered = Remembered::default();
    let stamp = FileStamp {
        modified: SystemTime::UNIX_EPOCH + Duration::from_secs(9),
        len: 1,
        mode: 0,
        identity: None,
    };
    let org = Path::new("/a/one.org");
    remembered.restamp(org, stamp);
    assert_eq!(remembered.stamp(org), None, "not kept");
    assert!(remembered.remember(org, &paths(&["/x"]), None));
    assert_eq!(remembered.stamp(org), None);
    remembered.restamp(org, stamp);
    assert_eq!(remembered.stamp(org), Some(stamp));
    assert_eq!(remembered.targets(org), Some(&paths(&["/x"])[..]));
}

#[test]
fn a_record_with_a_line_it_would_not_keep_is_dropped_whole() {
    let bytes = b"/a/one.org\n\t/x\n\trelative\n/a/two.org\n\t/y\n\t/b/\xff\nrelative.org\n\t/z\n/a/three.org\n\t/w\n";
    assert_eq!(parse(bytes), [record("/a/three.org", &["/w"])]);
    // A target with no record before it is dropped; a later record stands.
    assert_eq!(
        parse(b"\t/x\n/a/one.org\n\t/y\n"),
        [record("/a/one.org", &["/y"])]
    );
}

#[test]
fn a_file_is_kept_once_the_newest_last_and_its_targets_sorted() {
    let bytes = b"/a/one.org\n\t/x\n/a/two.org\n/a/one.org\n\t/z\n\t/y\n\t/y\n";
    assert_eq!(
        parse(bytes),
        [
            record("/a/two.org", &[]),
            record("/a/one.org", &["/y", "/z"])
        ]
    );
}

#[test]
fn paths_it_cannot_keep_are_never_remembered() {
    let mut remembered = Remembered::start(None, || {});
    let long = format!("/{}", "a".repeat(MOST_PATH));
    for bad in ["/a/b\nc.org", "/a/b\tc.org", "relative.org", long.as_str()] {
        assert!(
            !remembered.remember(Path::new(bad), &paths(&["/x"]), None),
            "{bad:?}"
        );
        assert!(
            !remembered.remember(Path::new("/a/ok.org"), &paths(&[bad]), None),
            "{bad:?}"
        );
    }
    let many: Vec<PathBuf> = (0..=MOST_TARGETS)
        .map(|n| PathBuf::from(format!("/t/{n}")))
        .collect();
    assert!(!remembered.remember(Path::new("/a/ok.org"), &many, None));
    assert!(remembered.remember(Path::new("/a/ok.org"), &many[..MOST_TARGETS], None));
    assert_eq!(
        remembered
            .targets(Path::new("/a/ok.org"))
            .map(<[PathBuf]>::len),
        Some(MOST_TARGETS)
    );
    #[cfg(unix)]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let not_utf8 = Path::new(OsStr::from_bytes(b"/a/\xff.org"));
        assert!(!remembered.remember(not_utf8, &paths(&["/x"]), None));
    }
}

#[test]
fn the_oldest_file_goes_past_the_most() {
    let mut remembered = Remembered::start(None, || {});
    for n in 0..=MOST_FILES {
        assert!(remembered.remember(Path::new(&format!("/o/{n}.org")), &[], None));
    }
    assert_eq!(remembered.files().count(), MOST_FILES);
    assert!(remembered.targets(Path::new("/o/0.org")).is_none());
    assert!(
        remembered
            .targets(Path::new(&format!("/o/{MOST_FILES}.org")))
            .is_some()
    );
    // The newest first.
    assert_eq!(
        remembered.files().next(),
        Some(Path::new(&format!("/o/{MOST_FILES}.org")))
    );
}

#[test]
fn a_file_is_remembered_and_forgotten_here_without_a_file() {
    let mut remembered = Remembered::start(None, || {});
    assert!(remembered.ready());
    let org = Path::new("/a/init.org");
    assert!(remembered.remember(org, &paths(&["/a/x"]), None));
    assert_eq!(remembered.targets(org), Some(paths(&["/a/x"]).as_slice()));
    // A changed set replaces the old.
    assert!(remembered.remember(org, &paths(&["/a/x", "/a/y"]), None));
    assert_eq!(remembered.targets(org).map(<[PathBuf]>::len), Some(2));
    assert!(remembered.forget(org));
    assert!(!remembered.forget(org));
    assert!(remembered.targets(org).is_none());
}

#[test]
fn each_change_goes_to_what_the_file_holds_by_then() {
    let dir = scratch();
    assert!(read(&dir).unwrap().is_empty());
    apply(&dir, &Job::Set(record("/a/one.org", &["/x"]))).unwrap();
    // Another instance's record, written meanwhile, stays.
    let file = dir.join(TANGLE_FILES.file);
    let mut held = fs::read_to_string(&file).unwrap();
    held.push_str("/b/other.org\n\t/y\n");
    fs::write(&file, held).unwrap();
    apply(&dir, &Job::Set(record("/a/two.org", &["/z"]))).unwrap();
    apply(&dir, &Job::Forget(PathBuf::from("/a/one.org"))).unwrap();
    assert_eq!(
        read(&dir).unwrap(),
        [
            record("/b/other.org", &["/y"]),
            record("/a/two.org", &["/z"])
        ]
    );
    let mode = fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(!dir.join(TANGLE_FILES.part).exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_cannot_be_read_is_never_replaced() {
    let dir = scratch();
    let file = dir.join(TANGLE_FILES.file);
    // Past what is read in all.
    let big = "/a/x.org\n".repeat(30_000);
    fs::write(&file, &big).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(read(&dir).is_err());
    assert!(apply(&dir, &Job::Set(record("/a/one.org", &["/x"]))).is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), big);
    // The thread reads it, finds it unreadable, says so, and writes nothing after.
    let (woke_tx, woke) = std::sync::mpsc::channel();
    let mut remembered = Remembered::start(Some(dir.clone()), move || {
        let _ = woke_tx.send(());
    });
    woke.recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    remembered.take_read();
    assert!(remembered.ready());
    assert!(remembered.remember(Path::new("/a/one.org"), &paths(&["/x"]), None));
    drop(remembered);
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(fs::read_to_string(&file).unwrap(), big);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn what_the_thread_read_comes_under_what_was_kept_since() {
    let dir = scratch();
    let file = dir.join(TANGLE_FILES.file);
    fs::write(&file, "/a/one.org\n\t/old\n/a/two.org\n\t/y\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let (woke_tx, woke) = std::sync::mpsc::channel();
    let mut remembered = Remembered::start(Some(dir.clone()), move || {
        let _ = woke_tx.send(());
    });
    // Kept before the read was taken in.
    assert!(remembered.remember(Path::new("/a/one.org"), &paths(&["/new"]), None));
    woke.recv_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    remembered.take_read();
    assert_eq!(
        remembered.targets(Path::new("/a/one.org")),
        Some(paths(&["/new"]).as_slice())
    );
    assert_eq!(
        remembered.targets(Path::new("/a/two.org")),
        Some(paths(&["/y"]).as_slice())
    );
    let _ = fs::remove_dir_all(&dir);
}
