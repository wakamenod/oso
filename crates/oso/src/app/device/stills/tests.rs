//! Tests of a still's file and its directory, each in a scratch state directory.
//!
//! Must not depend on: a simulator, or oso's own state directory.

use std::fs::DirBuilder;
use std::io::Read;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use super::*;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("oso-stills-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        DirBuilder::new().mode(0o700).create(&dir).unwrap();
        Self(dir)
    }

    fn all(&self) -> PathBuf {
        self.0.join(DIRECTORY)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn at(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

/// This process, started at 1000 s, and process 7, at 500 s; 8 cannot be told.
fn table(pid: u32) -> io::Result<Option<SystemTime>> {
    match pid {
        7 => Ok(Some(at(500))),
        8 => Err(io::Error::other("not said")),
        _ if pid == std::process::id() => Ok(Some(at(1000))),
        _ => Ok(None),
    }
}

fn same(e: io::Error) -> io::Error {
    e
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = (fs::read_dir(dir).unwrap())
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_still_is_private_while_written_and_its_name_is_gone_once_open() {
    let scratch = Scratch::new("take");
    let mut stills = Stills::open(&scratch.0, table).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(stills.directory.path()), 0o700);
    let mut file = stills
        .take(
            |path| {
                assert_eq!(mode(path), 0o600);
                fs::write(path, "picture")
            },
            same,
        )
        .unwrap();
    assert!(names(stills.directory.path()).is_empty());
    let mut read = String::new();
    file.read_to_string(&mut read).unwrap();
    assert_eq!(read, "picture");
    drop(stills);
    assert!(names(&scratch.all()).is_empty());
}

#[test]
fn what_is_not_as_oso_made_it_is_not_taken_and_goes() {
    let scratch = Scratch::new("refused");
    let mut stills = Stills::open(&scratch.0, table).unwrap();
    let outside = scratch.0.join("outside");
    fs::write(&outside, "not a still").unwrap();
    fs::set_permissions(&outside, fs::Permissions::from_mode(0o600)).unwrap();
    let link = |path: &Path| fs::remove_file(path).and_then(|()| symlink(&outside, path));
    assert!(stills.take(link, same).is_err(), "a link");
    let hard = |path: &Path| fs::remove_file(path).and_then(|()| fs::hard_link(&outside, path));
    assert!(stills.take(hard, same).is_err(), "a second name");
    let open = |path: &Path| {
        fs::write(path, "x")?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o644))
    };
    assert!(stills.take(open, same).is_err(), "readable by others");
    assert!(stills.take(|_| Ok(()), same).is_err(), "empty");
    let large = |path: &Path| {
        let file = OpenOptions::new().write(true).open(path)?;
        file.set_len(MAX_STILL + 1)
    };
    assert!(stills.take(large, same).is_err(), "too large");
    let fails = |path: &Path| {
        fs::write(path, "half")?;
        Err(io::Error::other("simctl failed"))
    };
    let failed = stills.take(fails, same).unwrap_err();
    assert_eq!(failed.to_string(), "simctl failed");
    assert!(names(stills.directory.path()).is_empty());
    assert_eq!(fs::read_to_string(&outside).unwrap(), "not a still");
}
