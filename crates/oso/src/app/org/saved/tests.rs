//! What a save's tangle does with who changed the text and the set approved, when an opened Org
//! file holds text from outside oso, the question that names who changed it, and how long the
//! exit waits for the tangles saves started.
//!
//! Must not depend on: a window, the person's state directory or home.

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use oso_core::buffer::{ChangedBy, FileStamp};

use super::super::remembered::Remembered;
use super::super::{Next, Tangle};
use super::{not_tangled, read_from_outside};
use crate::saver::FINISH_TIMEOUT;

/// `path`, absolute on this system: the record keeps only absolute paths, and `/a` is not one
/// on Windows.
fn absolute(path: &str) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(format!("C:{path}"))
    } else {
        PathBuf::from(path)
    }
}

fn stamp(seconds: u64, len: u64, inode: u64) -> FileStamp {
    FileStamp {
        modified: SystemTime::UNIX_EPOCH + Duration::from_secs(seconds),
        len,
        mode: 0o644,
        identity: Some((1, inode)),
    }
}

#[test]
fn a_save_tangles_only_an_approved_set_no_one_else_changed_and_says_why_not() {
    let set = Some(vec![PathBuf::from("/a/.zshrc")]);
    assert_eq!(not_tangled("init.org", None, &Next::Write), None);
    assert_eq!(
        not_tangled("init.org", None, &Next::Ask(None)).unwrap(),
        "Not tangled: init.org's targets need a yes; C-c C-v t asks"
    );
    assert_eq!(
        not_tangled("init.org", None, &Next::Ask(set.clone())).unwrap(),
        "Not tangled: init.org's targets need a yes; C-c C-v t asks",
        "a changed set"
    );
    // An agent's change is said first, then one from outside oso, even with the set approved.
    for next in [Next::Write, Next::Ask(set)] {
        assert_eq!(
            not_tangled("init.org", Some(ChangedBy::Agent), &next).unwrap(),
            "Not tangled: an agent changed init.org; C-c C-v t asks"
        );
        assert_eq!(
            not_tangled("init.org", Some(ChangedBy::Outside), &next).unwrap(),
            "Not tangled: init.org changed outside oso; C-c C-v t asks"
        );
    }
}

#[test]
fn an_opened_file_the_record_keeps_holds_text_from_outside_unless_its_stamp_is_the_one_kept() {
    let mut remembered = Remembered::default();
    let (org, other) = (absolute("/a/init.org"), absolute("/a/notes.org"));
    let (org, other) = (org.as_path(), other.as_path());
    let read = stamp(100, 42, 7);
    // A file the record does not keep asks anyway: nothing to mark.
    assert!(!read_from_outside(&remembered, other, Some(read)));
    // Kept with no stamp, as step 6 kept it: asked once.
    assert!(remembered.remember(org, &[absolute("/a/.zshrc")], None));
    assert!(read_from_outside(&remembered, org, Some(read)));
    remembered.restamp(org, read);
    assert!(!read_from_outside(&remembered, org, Some(read)));
    // The mode is no change to the text.
    let chmod = FileStamp {
        mode: 0o600,
        ..read
    };
    assert!(!read_from_outside(&remembered, org, Some(chmod)));
    for changed in [stamp(101, 42, 7), stamp(100, 43, 7), stamp(100, 42, 8)] {
        assert!(
            read_from_outside(&remembered, org, Some(changed)),
            "{changed:?}"
        );
    }
    assert!(read_from_outside(&remembered, org, None), "gone since");
}

#[test]
fn the_exit_waits_for_the_tangles_saves_started_as_long_as_for_a_save() {
    let mut tangle = Tangle::default();
    let now = Instant::now();
    assert!(!tangle.hold_exit(now), "none running");
    tangle.after_saves.insert(1, None);
    assert!(tangle.hold_exit(now));
    assert!(tangle.hold_exit(now + FINISH_TIMEOUT - Duration::from_secs(1)));
    // Asked again later, the limit stays where it was set.
    tangle.after_saves.remove(&1);
    assert!(!tangle.hold_exit(now + Duration::from_secs(1)), "ended");
    assert_eq!(tangle.exit_held, None);
    tangle.after_saves.insert(2, Some(ChangedBy::Agent));
    assert!(tangle.hold_exit(now));
    assert!(!tangle.hold_exit(now + FINISH_TIMEOUT), "past the limit");
    assert!(tangle.after_saves.is_empty(), "given up");
}
