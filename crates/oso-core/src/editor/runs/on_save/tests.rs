//! Tests of the projects whose tests run at each save (ADR 0361, step 9c).
//!
//! Must not depend on: files or processes; the projects are made by hand.

use std::path::{Path, PathBuf};

use crate::buffer::{Acted, Buffer, BufferId, Start, Starts};
use crate::editor::{Editor, Status};
use crate::project::{DirIdentity, Found, RootIdentity, TrustList};

/// The root of the project `name`, as this system writes an absolute path.
fn root(name: &str) -> PathBuf {
    PathBuf::from(if cfg!(windows) { r"C:\w" } else { "/w" }).join(name)
}

fn open(editor: &mut Editor, project: &str) -> BufferId {
    let id = editor.add_buffer(Buffer::visiting(root(project).join("a.rs")));
    let found = Found {
        root: RootIdentity {
            path: root(project),
            identity: cfg!(unix).then_some(DirIdentity::Device {
                device: 1,
                inode: 7,
            }),
        },
        worktree_of: None,
        checked_main: None,
    };
    editor.set_buffer_project(id, Some(found));
    id
}

fn trusted(names: &[&str]) -> Option<TrustList> {
    // Windows records the path alone (ADR 0114).
    let identity = if cfg!(unix) { "\tdev=1 ino=7" } else { "" };
    let lines = names
        .iter()
        .map(|name| format!("{}{identity}\n", root(name).display()));
    Some(TrustList::parse(&lines.collect::<String>()).0)
}

fn header(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.window().id(), &mut status);
    assert!(status.modeline().contains(status.on_save));
    status.on_save.trim_end().to_owned()
}

#[test]
fn it_is_on_for_one_project_and_its_headers_say_so() {
    let mut editor = Editor::default();
    let (shop, other) = (open(&mut editor, "shop"), open(&mut editor, "other"));
    editor.set_trust_list(trusted(&["shop", "other"]));
    editor.show(shop);
    assert_eq!(header(&editor), "");
    editor.set_tests_on_save(&root("shop"), true);
    editor.set_tests_on_save(&root("shop"), true);
    assert_eq!(header(&editor), "tests on save");
    assert!(editor.tests_on_save_for(shop) && !editor.tests_on_save_for(other));
    editor.show(other);
    assert_eq!(header(&editor), "");
    editor.set_tests_on_save(&root("shop"), false);
    assert!(!editor.tests_on_save(&root("shop")));
}

#[test]
fn trust_taken_back_ends_it_and_trust_given_again_does_not_bring_it_back() {
    let mut editor = Editor::default();
    open(&mut editor, "shop");
    let on = |editor: &Editor| editor.tests_on_save(&root("shop"));
    editor.set_trust_list(trusted(&["shop"]));
    editor.set_tests_on_save(&root("shop"), true);
    editor.set_trust_list(trusted(&["shop", "other"]));
    assert!(on(&editor), "another project's trust changes nothing");
    editor.set_trust_list(trusted(&["other"]));
    assert!(!on(&editor));
    editor.set_trust_list(trusted(&["shop"]));
    assert!(!on(&editor));
    // Nor does it stay while the record cannot be read.
    editor.set_tests_on_save(&root("shop"), true);
    editor.set_trust_list(None);
    assert!(!on(&editor));
}

#[test]
fn an_agent_s_save_waits_and_turning_it_off_lets_go_of_that_alone() {
    let mut editor = Editor::default();
    let id = open(&mut editor, "shop");
    editor.set_trust_list(trusted(&["shop"]));
    editor.set_tests_on_save(&root("shop"), true);
    let would = Starts::of(Start::TestRun).with(Start::ServerSave);
    assert_eq!(editor.starts_on_save(id, would, Acted::Agent), Starts::NONE);
    let waits = |editor: &Editor| editor.buffer(id).unwrap().save_waits();
    assert_eq!(waits(&editor), would);
    editor.set_tests_on_save(Path::new("/elsewhere"), false);
    assert_eq!(waits(&editor), would);
    editor.set_tests_on_save(&root("shop"), false);
    assert_eq!(waits(&editor), Starts::of(Start::ServerSave));
}
