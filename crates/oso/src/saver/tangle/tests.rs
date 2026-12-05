//! Writing tangled targets in a scratch directory: made, replaced, left alone, with their
//! directories, modes and links, and the targets refused before anything is written.
//!
//! Must not depend on: the person's files; these write only in a scratch directory.

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;

use super::{Outcome, Unwritable, look, write};
use crate::saver::tests::Scratch;

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o7777
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn mkfifo(path: &Path) {
    use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
    let mkfifo = Executable::from_path("mkfifo", None).expect("mkfifo is on PATH");
    let status = spawn(&Spawn {
        executable: &mkfifo,
        args: &[path.as_os_str().to_owned()],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .and_then(|mut child| child.wait())
    .expect("cannot run mkfifo");
    assert!(status.success());
}

#[test]
fn a_new_target_is_made_and_one_holding_other_bytes_replaced_keeping_its_mode() {
    let scratch = Scratch::new("tangle-made");
    let made = scratch.path().join("new.sh");
    assert_eq!(write(&made, b"echo 1\n", None, false), Outcome::Created);
    assert_eq!(fs::read(&made).unwrap(), b"echo 1\n");
    let old = scratch.file("old.conf", b"a = 1\n");
    set_mode(&old, 0o640);
    assert_eq!(write(&old, b"a = 2\n", None, false), Outcome::Written);
    assert_eq!(fs::read(&old).unwrap(), b"a = 2\n");
    assert_eq!(mode(&old), 0o640);
    // No temporary file is left.
    assert_eq!(scratch.names(), ["new.sh", "old.conf"]);
}

#[test]
fn a_target_that_holds_the_bytes_is_not_touched() {
    let scratch = Scratch::new("tangle-unchanged");
    let file = scratch.file("same", b"same text\n");
    set_mode(&file, 0o600);
    let before = fs::metadata(&file).unwrap();
    // Not even the mode a block gives: nothing is written, as nothing changed.
    assert_eq!(
        write(&file, b"same text\n", Some(0o755), false),
        Outcome::Unchanged
    );
    let after = fs::metadata(&file).unwrap();
    assert_eq!(after.modified().unwrap(), before.modified().unwrap());
    assert_eq!(after.ino(), before.ino());
    assert_eq!(mode(&file), 0o600);
    // The same length with other bytes is a change.
    assert_eq!(write(&file, b"same TEXT\n", None, false), Outcome::Written);
}

#[test]
fn a_mode_given_is_set_on_a_new_and_on_a_replaced_file() {
    let scratch = Scratch::new("tangle-mode");
    let new = scratch.path().join("run");
    assert_eq!(
        write(&new, b"#!/bin/sh\n", Some(0o755), false),
        Outcome::Created
    );
    assert_eq!(mode(&new), 0o755);
    let old = scratch.file("old", b"x\n");
    set_mode(&old, 0o644);
    assert_eq!(write(&old, b"y\n", Some(0o700), false), Outcome::Written);
    assert_eq!(mode(&old), 0o700);
}

#[test]
fn missing_directories_are_made_only_with_mkdirp() {
    let scratch = Scratch::new("tangle-mkdirp");
    let deep = scratch.path().join("a/b/c.toml");
    match write(&deep, b"x = 1\n", None, false) {
        Outcome::Failed(why) => assert!(why.contains(":mkdirp"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert!(!scratch.path().join("a").exists());
    assert_eq!(write(&deep, b"x = 1\n", None, true), Outcome::Created);
    assert_eq!(fs::read(&deep).unwrap(), b"x = 1\n");
}

#[test]
fn a_link_stays_and_its_target_is_written() {
    let scratch = Scratch::new("tangle-link");
    let real = scratch.file("real.conf", b"old\n");
    let link = scratch.path().join("link.conf");
    symlink(&real, &link).unwrap();
    assert_eq!(write(&link, b"new\n", None, false), Outcome::Written);
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read(&real).unwrap(), b"new\n");
}

#[test]
fn a_second_name_breaks_as_a_save_s_does() {
    let scratch = Scratch::new("tangle-hard-link");
    let first = scratch.file("first", b"old\n");
    let second = scratch.path().join("second");
    fs::hard_link(&first, &second).unwrap();
    assert_eq!(write(&first, b"new\n", None, false), Outcome::Written);
    assert_eq!(fs::read(&first).unwrap(), b"new\n");
    assert_eq!(fs::read(&second).unwrap(), b"old\n");
}

#[test]
fn what_cannot_be_a_target_is_found_before_anything_is_written() {
    let scratch = Scratch::new("tangle-look");
    let source = scratch.file("init.org", b"* x\n");
    assert_eq!(
        look(&scratch.path().join("missing"), &source).unwrap(),
        None
    );
    let fine = scratch.file("fine", b"");
    assert_eq!(look(&fine, &source).unwrap(), None);
    fs::create_dir(scratch.path().join("dir")).unwrap();
    assert_eq!(
        look(&scratch.path().join("dir"), &source).unwrap(),
        Some(Unwritable::Directory)
    );
    let fifo = scratch.path().join("fifo");
    mkfifo(&fifo);
    assert_eq!(look(&fifo, &source).unwrap(), Some(Unwritable::Special));
    let read_only = scratch.file("read-only", b"x\n");
    set_mode(&read_only, 0o444);
    // Root may write anything, and finds nothing to refuse.
    if !nix_root() {
        assert_eq!(
            look(&read_only, &source).unwrap(),
            Some(Unwritable::ReadOnly)
        );
    }
    // The Org file itself, by a link or a second name.
    let link = scratch.path().join("link.org");
    symlink(&source, &link).unwrap();
    assert_eq!(look(&link, &source).unwrap(), Some(Unwritable::Source));
    let second = scratch.path().join("second.org");
    fs::hard_link(&source, &second).unwrap();
    assert_eq!(look(&second, &source).unwrap(), Some(Unwritable::Source));
    assert_eq!(look(&source, &source).unwrap(), Some(Unwritable::Source));
}

/// Whether the tests run as root.
fn nix_root() -> bool {
    fs::metadata("/").is_ok_and(|_| {
        let probe = std::env::temp_dir().join(format!("oso-root-probe-{}", std::process::id()));
        let _ = fs::write(&probe, b"");
        let _ = fs::set_permissions(&probe, fs::Permissions::from_mode(0o444));
        let root = fs::OpenOptions::new().write(true).open(&probe).is_ok();
        let _ = fs::remove_file(&probe);
        root
    })
}
