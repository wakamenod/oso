//! A closed space deleted: gone from the spaces, its slug never given again, and refused while
//! it is open.
//!
//! Must not depend on: the app, threads or processes.

use std::path::Path;

use oso_core::buffer::Buffer;
use oso_core::editor::Editor;

use crate::sessions::spaces::edit::Naming;
use crate::sessions::spaces::{Member, SpaceId, Spaces};

#[test]
fn a_closed_space_is_deleted_and_its_slug_stays_taken() {
    let mut spaces = Spaces::default();
    let ids = (1..=4).map(|n| SpaceId::from_random([n; 16])).collect();
    spaces.recall(Vec::new(), ids, false);
    let naming = Naming {
        description: "Login".into(),
        display: "Login".into(),
        slug: "login".into(),
        issue: String::new(),
    };
    let make = |spaces: &mut Spaces| {
        (spaces.new_space(&naming, Member::at(Path::new("/a")), 1, &|_| false)).unwrap()
    };
    let at = make(&mut spaces);
    let id = spaces.get(at).unwrap().id().clone();
    assert!(
        spaces.delete(at, 5).is_none(),
        "an open space is not deleted"
    );
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "a\n"));
    spaces.archive(&mut editor, at, 2).unwrap();
    let gone = spaces.delete(at, 5).unwrap();
    assert_eq!(gone.id, id);
    assert!(spaces.find(&id).is_none() && spaces.is_deleted(&id));
    assert!(
        spaces.known_ids().contains(&id),
        "the next write drops its line"
    );
    let (kept, deleted, _) = spaces.take_unsaved().unwrap();
    assert!(kept.is_empty());
    assert_eq!(deleted[0].slug, "login");
    // A new space of the same name takes another slug.
    let again = make(&mut spaces);
    assert_eq!(spaces.stored(again).unwrap().name, "login-2");
    // The file's spaces leave a deleted one out.
    spaces.recall(vec![gone], Vec::new(), false);
    assert!(spaces.find(&id).is_none());
}
