//! When a program counts as built from the texts that are kept.
//!
//! Must not depend on: the file system.

use std::time::{Duration, UNIX_EPOCH};

use super::*;

fn stamp(second: u64, inode: u64) -> FileStamp {
    FileStamp {
        modified: UNIX_EPOCH + Duration::from_secs(second),
        len: 10,
        mode: 0o755,
        identity: Some((1, inode)),
    }
}

fn shop(second: u64, inode: u64) -> Program {
    Program {
        path: "/w/shop".into(),
        stamp: stamp(second, inode),
    }
}

fn sources(files: &[(&str, u64)]) -> Sources {
    (files.iter())
        .map(|(path, second)| (PathBuf::from(path), Some(stamp(*second, 7))))
        .collect()
}

#[test]
fn a_program_that_the_command_wrote_is_made_by_it() {
    let known = Known::default();
    let now = shop(5, 1);
    let none = Sources::new();
    assert!(known.is_made(Ok(None), &now, &none));
    assert!(known.is_made(Ok(Some(&shop(4, 1))), &now, &none));
    assert!(
        known.is_made(Ok(Some(&shop(5, 2))), &now, &none),
        "put in its place"
    );
    assert!(
        !known.is_made(Ok(Some(&now)), &now, &none),
        "a linter's command"
    );
    let mut executable = now.clone();
    executable.stamp.mode = 0o700;
    assert!(!known.is_made(Ok(Some(&executable)), &now, &none), "chmod");
    assert!(!known.is_made(Err(NoBuild), &now, &none));
}

#[test]
fn a_known_program_needs_its_sources_as_they_were() {
    let mut known = Known::default();
    let now = shop(5, 1);
    known.keep(now.clone(), sources(&[("/w/a.rs", 3), ("/w/b.rs", 4)]));
    let made = |sources| known.is_made(Ok(Some(&now)), &now, &sources);
    assert!(made(sources(&[("/w/a.rs", 3), ("/w/b.rs", 4)])));
    assert!(made(sources(&[("/w/a.rs", 3)])), "one breakpoint less");
    assert!(!made(sources(&[("/w/a.rs", 6)])), "written since");
    assert!(!made(sources(&[("/w/a.rs", 1)])), "an older copy");
    assert!(!made(sources(&[("/w/c.rs", 1)])), "not looked at then");
    assert!(
        !made(HashMap::from([("/w/a.rs".into(), None)])),
        "not read now"
    );
    assert!(known.is_made(Err(NoBuild), &now, &sources(&[("/w/a.rs", 3)])));
    let other = shop(6, 1);
    assert!(!known.is_made(Ok(Some(&other)), &other, &sources(&[("/w/a.rs", 3)])));
}

#[test]
fn a_program_is_known_once_and_can_be_forgotten() {
    let mut known = Known::default();
    let (old, new) = (shop(5, 1), shop(6, 1));
    let none = Sources::new();
    known.keep(old.clone(), Sources::new());
    known.keep(new.clone(), Sources::new());
    assert!(!known.is_made(Err(NoBuild), &old, &none));
    assert!(known.is_made(Err(NoBuild), &new, &none));
    known.forget(&new.path);
    assert!(!known.is_made(Err(NoBuild), &new, &none));
}

#[test]
fn a_copy_of_a_known_program_is_known_by_its_time_and_size() {
    let mut known = Known::default();
    let then = sources(&[("/w/a.rs", 3)]);
    known.keep(shop(5, 1), then.clone());
    assert!(known.is_known_copy(&shop(5, 2), &then));
    assert!(!known.is_known_copy(&shop(6, 1), &then), "another build");
    assert!(!known.is_known_copy(&shop(5, 2), &sources(&[("/w/a.rs", 4)])));
    let mut other = shop(5, 1);
    other.path = "/w/other".into();
    assert!(!known.is_known_copy(&other, &then));
    known.forget(Path::new("/w/shop"));
    assert!(!known.is_known_copy(&shop(5, 1), &then));
}
