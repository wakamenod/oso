//! Tests of the files that are not open as a program is built (ADR 0371).
//!
//! Must not depend on: the UI thread.

use std::fs::{Permissions, set_permissions, write};
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::PathBuf;

use oso_core::editor::Editor;

use super::*;

/// A fresh directory for one test, removed when dropped, with a project in it.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let test = std::thread::current();
        let test = test.name().unwrap_or("test").replace("::", "-");
        let name = format!("oso-sources-{}-{test}", std::process::id());
        let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("project")).unwrap();
        Self(path)
    }

    fn root(&self) -> PathBuf {
        self.0.join("project")
    }

    /// Where a breakpoint on the first line of the project's file `name` is, read from the disk.
    fn first(&self, name: &str) -> Result<usize, Unplaced> {
        let (path, root) = (self.root().join(name), self.root());
        let mut editor = Editor::default();
        let mut set = Buffer::visiting(path.clone());
        set.apply_load(decode_all(b"one\ntwo\n", TabWidth::default()));
        set.toggle_breakpoint(0);
        let id = editor.add_buffer(set);
        editor.kill_buffer(id);
        let seen: Vec<_> = (read(&root, editor.closed_files_to_build(&root)).into_iter())
            .map(|file| {
                let state = state_of(fs::symlink_metadata(&file.location));
                (file, state, state)
            })
            .collect();
        editor.built_files_seen(&seen);
        editor.breakpoints_as_built(&root)[0].1[0].built
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_regular_file_of_the_project_is_read_also_through_a_link() {
    let scratch = Scratch::new();
    write(scratch.root().join("a.rs"), "new\none\n").unwrap();
    symlink("a.rs", scratch.root().join("link.rs")).unwrap();
    assert_eq!(scratch.first("a.rs"), Ok(1));
    assert_eq!(scratch.first("link.rs"), Ok(1));
}

#[test]
fn what_is_no_file_of_the_project_or_may_hold_secrets_is_not_read() {
    let scratch = Scratch::new();
    let root = scratch.root();
    assert_eq!(scratch.first("gone.rs"), Err(Unplaced::NotRead));
    fs::create_dir(root.join("dir.rs")).unwrap();
    assert_eq!(scratch.first("dir.rs"), Err(Unplaced::NotRead));
    write(scratch.0.join("outside.rs"), "one\n").unwrap();
    symlink("../outside.rs", root.join("out.rs")).unwrap();
    assert_eq!(scratch.first("out.rs"), Err(Unplaced::NotRead));
    write(root.join(".env"), "one\n").unwrap();
    symlink(".env", root.join("plain.rs")).unwrap();
    assert_eq!(scratch.first("plain.rs"), Err(Unplaced::Secret));
    write(root.join("shut.rs"), "one\n").unwrap();
    set_permissions(root.join("shut.rs"), Permissions::from_mode(0o000)).unwrap();
    assert_eq!(scratch.first("shut.rs"), Err(Unplaced::NotRead));
}

#[test]
fn a_file_too_large_is_not_read_nor_one_past_what_is_left() {
    let scratch = Scratch::new();
    let path = scratch.root().join("a.rs");
    let line = "one\n".repeat(1 << 21);
    write(&path, &line).unwrap();
    assert_eq!(scratch.first("a.rs"), Ok(0));
    write(&path, line + "x").unwrap();
    assert_eq!(scratch.first("a.rs"), Err(Unplaced::TooLarge));
}
