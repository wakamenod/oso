//! Where branches go and what their reflogs say, as literal bytes, and arbitrary bytes, which no
//! parser panics on. What a repository's own refs say is told by the ties' users' tests.
//!
//! Must not depend on: git, processes or the file system.

use proptest::prelude::*;

use super::{LogEntry, ref_targets, reflog};

proptest! {
    #[test]
    fn no_parser_panics(bytes in proptest::collection::vec(any::<u8>(), 0..512), max in 0usize..8) {
        prop_assert!(ref_targets(&bytes, max).len() <= max);
        for entry in reflog(&bytes) {
            let _ = (entry.is_work(), entry.made_from());
        }
    }
}

#[test]
fn where_branches_go() {
    let bytes = b"refs/heads/a\0refs/remotes/origin/b\0\0\n\
refs/heads/c\0\0refs/remotes/origin/me/c\0\n\
refs/heads/d\0\0\0\n\0\0\0\nrefs/heads/\xff\0\0\0\n";
    let names = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        ref_targets(bytes, 10),
        [
            ("refs/heads/a".to_owned(), names(&["refs/remotes/origin/b"])),
            (
                "refs/heads/c".to_owned(),
                names(&["refs/remotes/origin/me/c"])
            ),
            ("refs/heads/d".to_owned(), Vec::new()),
        ]
    );
    assert_eq!(ref_targets(bytes, 1).len(), 1);
}

#[test]
fn a_reflog_tells_work_from_moves() {
    let id = "1".repeat(40);
    let entry = |subject: &str| LogEntry {
        branch: "refs/heads/a".to_owned(),
        commit: id.clone(),
        subject: subject.to_owned(),
    };
    let bytes = format!("refs/heads/a@{{0}}\0{id}\0commit: one\0refs/heads/x\0{id}\0y\0");
    assert_eq!(reflog(bytes.as_bytes()), [entry("commit: one")]);
    let other = format!("rebase (finish): refs/heads/a onto {}", "2".repeat(40));
    for work in [
        "commit: move a onto b",
        "commit (amend): a",
        "commit (merge): a",
        "cherry-pick: a",
        "revert: a",
        "am: a",
        "merge side: Merge made by the 'ort' strategy.",
        "pull: Merge made by the 'ort' strategy.",
        other.as_str(),
        &other.replace("rebase (finish)", "pull --rebase (finish)"),
    ] {
        assert!(entry(work).is_work(), "{work}");
        assert_eq!(entry(work).made_from(), None);
    }
    for moved in [
        "branch: Created from origin/x",
        "branch: Reset to x",
        "merge origin/x: Fast-forward",
        "pull: Fast-forward",
        "reset: moving to x",
        "cherry-pick: fast-forward",
        &format!("rebase (finish): refs/heads/a onto {id}"),
    ] {
        assert!(!entry(moved).is_work(), "{moved}");
    }
    let made = entry("branch: Created from origin/x");
    assert_eq!(made.made_from(), Some("origin/x"));
}
