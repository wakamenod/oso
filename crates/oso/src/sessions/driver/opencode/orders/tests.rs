//! Tests of an orchestrator's two files: a start gets both as they should be, or none.
//!
//! Must not depend on: opencode.

use std::fs;
use std::io::{self, Write as _};
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};

use super::{FILES, Orders, directory, forget, ready, ready_with};

const ORDERS: Orders<'_> = Orders {
    text: "You are the orchestrator.\n",
    space: "# This space: a\n",
};

/// A state directory of a test's own.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let mut random = [0; 8];
        oso_platform::random::fill(&mut random).unwrap();
        let name = format!("oso-orders-{name}-{:016x}", u64::from_ne_bytes(random));
        // Resolved, as the system's own temporary directory may be reached through a link.
        let dir = std::env::temp_dir().canonicalize().unwrap().join(name);
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, at: usize) -> PathBuf {
        directory(&self.0, "s1").join(FILES[at])
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn names(directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = (fs::read_dir(directory).unwrap())
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn both_are_written_for_this_user_alone() {
    let scratch = Scratch::new("new");
    let paths = ready(&scratch.0, "s1", &ORDERS).unwrap();
    assert_eq!(paths, [scratch.file(0), scratch.file(1)]);
    let read = paths
        .each_ref()
        .map(|path| fs::read_to_string(path).unwrap());
    assert_eq!(read, [ORDERS.text, ORDERS.space]);
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(paths.each_ref().map(|path| mode(path)), [0o600; 2]);
    let dir = directory(&scratch.0, "s1");
    assert_eq!(
        (mode(&dir), names(&dir)),
        (0o700, FILES.map(str::to_owned).to_vec())
    );
}

/// opencode tells a file that changed whole again, so a repository added writes the short one alone.
#[test]
fn only_the_one_that_changed_is_written() {
    let scratch = Scratch::new("changed");
    ready(&scratch.0, "s1", &ORDERS).unwrap();
    let more = Orders {
        space: "# This space: a\n- another\n",
        ..ORDERS
    };
    let mut wrote = Vec::new();
    ready_with(&scratch.0, "s1", &more, |file, text| {
        wrote.push(String::from_utf8(text.to_vec()).unwrap());
        file.write_all(text)
    })
    .unwrap();
    assert_eq!(wrote, [more.space]);
    ready_with(&scratch.0, "s1", &more, |_, _| panic!("both are right")).unwrap();
}

#[test]
fn a_write_that_is_refused_refuses_the_start_and_leaves_no_half() {
    let scratch = Scratch::new("refused");
    let full = |file: &mut fs::File, text: &[u8]| {
        file.write_all(&text[..3])?;
        Err(io::ErrorKind::StorageFull.into())
    };
    let error = ready_with(&scratch.0, "s1", &ORDERS, full).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::StorageFull);
    let path = scratch.file(0).display().to_string();
    assert!(
        error
            .to_string()
            .starts_with(&format!("cannot write {path}: ")),
        "{error}"
    );
    assert!(names(&directory(&scratch.0, "s1")).is_empty());
}

#[test]
fn a_link_in_a_file_s_place_refuses_the_start_and_is_not_followed() {
    for at in [0, 1] {
        let scratch = Scratch::new("link");
        ready(&scratch.0, "s1", &ORDERS).unwrap();
        // To a file with oso's very text, to another, and to nothing.
        for (name, text) in [
            ("same", Some([ORDERS.text, ORDERS.space][at])),
            ("other", Some("kept")),
            ("none", None),
        ] {
            let target = scratch.0.join(name);
            if let Some(text) = text {
                fs::write(&target, text).unwrap();
            }
            let _ = fs::remove_file(scratch.file(at));
            symlink(&target, scratch.file(at)).unwrap();
            let error = ready(&scratch.0, "s1", &ORDERS).unwrap_err().to_string();
            assert!(error.contains("something else is in its place"), "{error}");
            assert_eq!(fs::read_to_string(&target).ok().as_deref(), text);
            assert!(fs::symlink_metadata(scratch.file(at)).unwrap().is_symlink());
        }
    }
}

#[test]
fn a_file_that_reads_back_otherwise_refuses_the_start() {
    let scratch = Scratch::new("back");
    let other = |file: &mut fs::File, text: &[u8]| file.write_all(&text[1..]);
    let error = ready_with(&scratch.0, "s1", &ORDERS, other).unwrap_err();
    assert!(
        error.to_string().contains("does not read back as written"),
        "{error}"
    );
}

#[test]
fn a_deleted_space_leaves_no_file_and_what_oso_did_not_write_stays() {
    let scratch = Scratch::new("forgotten");
    ready(&scratch.0, "s1", &ORDERS).unwrap();
    ready(&scratch.0, "s2", &ORDERS).unwrap();
    let (one, other) = (directory(&scratch.0, "s1"), directory(&scratch.0, "s2"));
    forget(&one);
    assert!(!one.exists());
    assert_eq!(names(&other), FILES);
    fs::write(other.join("kept"), "").unwrap();
    forget(&other);
    assert_eq!(names(&other), ["kept"]);
    forget(&one);
}
