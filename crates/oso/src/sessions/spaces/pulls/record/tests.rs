//! The `space-pulls-2` file: what is written is read back, a bad line is left out, another
//! instance's lines are kept, and a file that may not be read is not replaced. Version 1's file
//! is read while version 2's is missing, and never written. Any bytes, and
//! lines made from the format's parts, parse within the caps.
//!
//! Must not depend on: `app`; these use a scratch directory of their own.

use std::collections::HashSet;
use std::path::PathBuf;

use proptest::prelude::*;

use super::{FILE, FIRST, MAX_BYTES, line, parse, parse_line, read, write};
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::{MAX_ALL, PullState, SpacePull};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "oso-space-pulls-{name}-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn oso(&self) -> PathBuf {
        self.0.join("oso")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn space(n: u8) -> SpaceId {
    SpaceId::from_random([n; 16])
}

fn pull(n: u8, number: u64) -> SpacePull {
    let id = SessionId::parse("0000000a-0000-4000-8000-000000000000").unwrap();
    SpacePull {
        space: space(n),
        repo: "github.com/o/r".to_owned(),
        root: PathBuf::from("/src/r"),
        number,
        branch: format!("b{number}"),
        title: "Fix \"quotes\" and\nlines".to_owned(),
        state: PullState::Merged,
        created: Some(1_000),
        ended: Some(2_000),
        worktree: PathBuf::from(format!("/src/r/.claude/worktrees/b{number}")),
        sessions: vec![(id, "worker".to_owned())],
        read: 1_794_512_815_000,
        base: None,
        head: None,
        merge: None,
        landed: None,
        judged: None,
        by_hand: false,
    }
}

#[test]
fn what_is_written_is_read_back() {
    let scratch = Scratch::new("back");
    assert!(read(&scratch.oso()).is_empty());
    let mut open = pull(1, 2);
    open.state = PullState::Draft;
    open.ended = None;
    open.created = None;
    let pulls = vec![pull(1, 1), open];
    let known = HashSet::from([space(1)]);
    write(&scratch.oso(), &pulls, &known).unwrap();
    assert_eq!(read(&scratch.oso()), pulls);
}

#[test]
fn another_instance_s_spaces_are_kept() {
    let scratch = Scratch::new("theirs");
    let theirs = pull(2, 9);
    write(
        &scratch.oso(),
        &[theirs.clone(), pull(1, 3)],
        &HashSet::new(),
    )
    .unwrap();
    // This instance knows space 1 only: its own replace what was there; space 2's stay.
    let ours = vec![pull(1, 1)];
    write(&scratch.oso(), &ours, &HashSet::from([space(1)])).unwrap();
    assert_eq!(read(&scratch.oso()), vec![pull(1, 1), theirs]);
}

#[test]
fn a_bad_line_is_left_out() {
    let good = line(&pull(1, 1)).unwrap();
    let text = format!("not json\n{{}}\n{good}\n");
    assert_eq!(parse(text.as_bytes()), vec![pull(1, 1)]);
    for (key, bad) in [
        ("repo", "\"github.com/o/r/x\""),
        ("repo", "\"github.com/o/../r\""),
        ("state", "\"OPEN\""),
        ("number", "0"),
        ("root", "\"relative\""),
        ("branch", "\"a b\""),
        ("space", "\"nope\""),
        ("sessions", "[[\"x\",\"y\"]]"),
        ("created", "\"soon\""),
        ("base", "\"-x\""),
        ("head", "\"abc\""),
        ("merge", "7"),
        ("judged", "\"now\""),
    ] {
        let mut value: serde_json::Value = serde_json::from_str(&good).unwrap();
        value[key] = serde_json::from_str(bad).unwrap();
        assert_eq!(parse_line(value.to_string().as_bytes()), None, "{key}");
    }
}

/// A merged pull request's base, commits and landing go both ways; `landed` needs its time.
#[test]
fn a_landed_one_is_written_and_read_back() {
    let mut landed = pull(1, 4);
    landed.base = Some("develop".into());
    landed.head = Some("a".repeat(40));
    landed.merge = Some("b".repeat(40));
    landed.landed = Some(1_796_500_000);
    landed.judged = Some(1_796_500_000_123);
    let text = line(&landed).unwrap();
    assert!(text.contains("\"state\":\"landed\""), "{text}");
    assert_eq!(parse_line(text.as_bytes()), Some(landed));
    let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
    value.as_object_mut().unwrap().remove("landed");
    assert_eq!(parse_line(value.to_string().as_bytes()), None);
}

/// One added by hand is marked so, with no new version; a line without the mark was found, and
/// a mark of another word is no line of this version.
#[test]
fn one_added_by_hand_is_marked_and_read_back() {
    let mut hand = pull(1, 9);
    hand.by_hand = true;
    let text = line(&hand).unwrap();
    assert!(text.contains("\"added\":\"hand\""), "{text}");
    assert_eq!(parse_line(text.as_bytes()), Some(hand.clone()));
    assert!(!line(&pull(1, 9)).unwrap().contains("added"));
    let other = text.replace("\"added\":\"hand\"", "\"added\":\"agent\"");
    assert_eq!(parse_line(other.as_bytes()), None);
}

/// Version 2 has a file of its own under a version line: version 1's, which an older build
/// reads and writes, is read only while it is missing, and left as it was.
#[test]
fn version_one_s_file_is_read_until_version_two_s_is_written() {
    let scratch = Scratch::new("versions");
    let dir = scratch.oso();
    std::fs::create_dir_all(&dir).unwrap();
    let private = std::os::unix::fs::PermissionsExt::from_mode(0o700);
    std::fs::set_permissions(&dir, private).unwrap();
    let old = format!("{}\n", line(&pull(1, 1)).unwrap());
    std::fs::write(dir.join(FIRST), &old).unwrap();
    assert_eq!(read(&dir), vec![pull(1, 1)]);

    let mut landed = pull(1, 1);
    landed.landed = Some(5);
    write(
        &dir,
        std::slice::from_ref(&landed),
        &HashSet::from([space(1)]),
    )
    .unwrap();
    assert_eq!(std::fs::read_to_string(dir.join(FIRST)).unwrap(), old);
    let written = std::fs::read_to_string(dir.join(FILE)).unwrap();
    assert!(written.starts_with("{\"version\":2}\n"), "{written}");
    assert_eq!(read(&dir), vec![landed]);

    // Another version's file is neither read nor replaced.
    let later = "{\"version\":3}\n";
    std::fs::write(dir.join(FILE), later).unwrap();
    assert!(read(&dir).is_empty());
    assert!(write(&dir, &[pull(1, 2)], &HashSet::new()).is_err());
    assert_eq!(std::fs::read_to_string(dir.join(FILE)).unwrap(), later);
}

#[test]
fn a_file_that_may_not_be_read_is_not_replaced() {
    let scratch = Scratch::new("refused");
    write(&scratch.oso(), &[pull(1, 1)], &HashSet::new()).unwrap();
    let file = scratch.oso().join(FILE);
    let big = "x".repeat(usize::try_from(MAX_BYTES).unwrap() + 1);
    std::fs::write(&file, &big).unwrap();
    assert!(read(&scratch.oso()).is_empty());
    assert!(write(&scratch.oso(), &[pull(1, 2)], &HashSet::new()).is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), big);
}

#[test]
fn a_write_stays_within_the_caps() {
    let scratch = Scratch::new("caps");
    let many: Vec<SpacePull> = (1..=u64::try_from(MAX_ALL).unwrap() + 5)
        .map(|n| pull(1, n))
        .collect();
    write(&scratch.oso(), &many, &HashSet::from([space(1)])).unwrap();
    let size = std::fs::metadata(scratch.oso().join(FILE)).unwrap().len();
    assert!(size <= MAX_BYTES);
    let back = read(&scratch.oso());
    assert!(!back.is_empty() && back.len() <= MAX_ALL);
}

proptest! {
    #[test]
    fn any_bytes_parse_within_the_caps(bytes in proptest::collection::vec(any::<u8>(), 0..4096)) {
        prop_assert!(parse(&bytes).len() <= MAX_ALL);
    }

    #[test]
    fn what_parses_is_written_back_the_same(
        title in "\\PC{0,250}",
        branch in "[a-z0-9/._-]{1,40}",
        number in 1u64..100_000,
        state in 0usize..4,
        judged in proptest::option::of(0u64..u64::MAX / 2),
    ) {
        let mut p = pull(3, number);
        p.title = title.chars().take(crate::sessions::spaces::pulls::MAX_TITLE).collect();
        p.branch = branch;
        p.state = [PullState::Open, PullState::Draft, PullState::Merged, PullState::Closed][state];
        p.judged = judged;
        let text = line(&p).unwrap();
        prop_assert_eq!(parse_line(text.as_bytes()), Some(p));
    }
}
