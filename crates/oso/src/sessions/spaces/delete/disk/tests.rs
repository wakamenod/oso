//! A deleted space's directory: looked at for the plan, moved into `.deleted` beside it under a
//! name nothing has, with its instructions copied there and oso's own file removed; one gone is
//! only forgotten, one replaced is kept.
//!
//! Must not depend on: `app`; these use a scratch directory of their own.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use super::{Look, Place, look, move_aside};
use crate::sessions::spaces::dir::make;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "oso-space-delete-{name}-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A space's directory `name` made under a root in `scratch`, with instructions of `text` in a
/// private state directory beside it.
fn space(scratch: &Scratch, name: &str, text: &str) -> Look {
    let root = scratch.0.join("spaces");
    let (path, identity, _) = make(&root, name, &[]).unwrap();
    let state = scratch.0.join("state");
    fs::create_dir_all(&state).unwrap();
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).unwrap();
    let file = state.join(format!("{name}.md"));
    if !text.is_empty() {
        fs::write(&file, text).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    }
    Look {
        directory: Some(path),
        identity,
        instructions: Some(file),
        orders: None,
    }
}

#[test]
fn a_directory_moves_aside_with_its_instructions_and_never_over_another() {
    let scratch = Scratch::new("moves");
    let looked_at = space(&scratch, "login", "be brief\nand kind\n");
    let directory = looked_at.directory.clone().unwrap();
    fs::write(directory.join("handoff.md"), "notes").unwrap();
    let deleted = scratch.0.join("spaces/.deleted");
    // Something already holds the day's name: the move takes the next.
    fs::create_dir_all(deleted.join("login-20261212")).unwrap();
    fs::set_permissions(&deleted, fs::Permissions::from_mode(0o700)).unwrap();
    let looked = look(&looked_at, "20261212");
    assert_eq!(looked.place, Place::Aside(deleted.join("login-20261212-2")));
    assert!(looked.handoff);
    assert_eq!(looked.instructions, Ok(2));
    let moved = move_aside(&looked_at, "20261212").unwrap();
    let to = deleted.join("login-20261212-2");
    assert_eq!(moved.to.as_deref(), Some(to.as_path()));
    assert_eq!(moved.instructions, Ok(true));
    assert!(!directory.exists());
    assert_eq!(fs::read_to_string(to.join("handoff.md")).unwrap(), "notes");
    let copy = to.join("instructions.md");
    assert_eq!(fs::read_to_string(&copy).unwrap(), "be brief\nand kind\n");
    assert_eq!(
        fs::metadata(&copy).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert!(!looked_at.instructions.unwrap().exists());
    assert_eq!(
        fs::metadata(&deleted).unwrap().permissions().mode() & 0o777,
        0o700
    );
}

#[test]
fn one_gone_is_forgotten_and_one_replaced_is_kept() {
    let scratch = Scratch::new("gone");
    let gone = space(&scratch, "gone", "");
    fs::remove_dir(gone.directory.as_ref().unwrap()).unwrap();
    assert_eq!(look(&gone, "20261212").place, Place::Missing);
    let moved = move_aside(&gone, "20261212").unwrap();
    assert_eq!((moved.to, moved.instructions), (None, Ok(false)));
    let replaced = space(&scratch, "replaced", "");
    let path = replaced.directory.clone().unwrap();
    // Moved away, not removed: ext4 gives a removed directory's inode to the next one made,
    // and within one clock tick its birth time too (ADR 0285).
    fs::rename(&path, scratch.0.join("away")).unwrap();
    fs::create_dir(&path).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(look(&replaced, "20261212").place, Place::Kept(_)));
    assert!(move_aside(&replaced, "20261212").is_err());
    assert!(path.exists(), "another directory is never moved");
}

#[test]
fn a_space_with_no_directory_moves_nothing() {
    let none = Look {
        directory: None,
        identity: None,
        instructions: None,
        orders: None,
    };
    assert_eq!(look(&none, "20261212").place, Place::None);
    assert_eq!(move_aside(&none, "20261212").unwrap().to, None);
}
