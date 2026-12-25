//! Tests of a still's file and its directory, each in a scratch state directory.
//!
//! Must not depend on: a simulator, or oso's own state directory.

use std::io::Read;
use std::os::unix::fs::{PermissionsExt, symlink};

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
    assert_eq!(mode(&stills.directory), 0o700);
    let mut file = stills
        .take(
            |path| {
                assert_eq!(mode(path), 0o600);
                fs::write(path, "picture")
            },
            same,
        )
        .unwrap();
    assert!(names(&stills.directory).is_empty());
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
    assert!(names(&stills.directory).is_empty());
    assert_eq!(fs::read_to_string(&outside).unwrap(), "not a still");
}

#[test]
fn a_start_empties_only_what_dead_processes_left() {
    let scratch = Scratch::new("sweep");
    let all = PrivateDir::open(scratch.all()).unwrap();
    let make = |name: &str| {
        let dir = all.path().join(name);
        DirBuilder::new().mode(0o700).create(&dir).unwrap();
        fs::write(dir.join("1"), "a still").unwrap();
    };
    let (dead, again) = (name_of(9, at(400)), name_of(7, at(100)));
    let (runs, unsure) = (name_of(7, at(500)), name_of(8, at(500)));
    for name in [&dead, &again, &runs, &unsure, "a person's", "9-0400000000"] {
        make(name);
    }
    let link = all.path().join(name_of(10, at(400)));
    symlink(all.path().join("a person's"), &link).unwrap();
    let stills = Stills::open(&scratch.0, table).unwrap();
    let left = names(all.path());
    assert!(!left.contains(&dead) && !left.contains(&again), "{left:?}");
    for kept in [&runs, &unsure, "a person's", "9-0400000000"] {
        assert!(all.path().join(kept).join("1").exists(), "{kept}");
    }
    assert!(link.is_symlink());
    // Another of this process's is not made over the one there.
    assert!(Stills::open(&scratch.0, table).is_err());
    assert!(stills.directory.exists());
}

#[test]
fn a_link_in_the_directorys_place_is_refused() {
    let scratch = Scratch::new("linked");
    let elsewhere = scratch.0.join("elsewhere");
    DirBuilder::new().mode(0o700).create(&elsewhere).unwrap();
    symlink(&elsewhere, scratch.all()).unwrap();
    assert!(Stills::open(&scratch.0, table).is_err());
    assert!(names(&elsewhere).is_empty());
}
