//! An open pull request tied to a space without its branch's name: to which worktree, and that
//! it stays there.
//!
//! Must not depend on: `app`.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::{
    Found, HeldWorktree, PullState, SpacePull, SpacePulls, first_of,
};
use crate::vcs::pr::status::PullStatus;

const REPO: &str = "github.com/o/r";

fn space(n: u8) -> SpaceId {
    SpaceId::from_random([n; 16])
}

/// A worktree of space `n` on `branch`, made `made` seconds after 1970.
fn held(n: u8, branch: &str, made: u64) -> HeldWorktree {
    HeldWorktree {
        space: space(n),
        root: PathBuf::from("/src/r"),
        path: PathBuf::from(format!("/w/{branch}")),
        branch: branch.to_owned(),
        made: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(made)),
        sessions: Vec::new(),
    }
}

fn open(number: u64, branch: &str) -> Found {
    Found {
        number,
        branch: branch.to_owned(),
        title: format!("Pull {number}"),
        state: PullState::Open,
        created: None,
        ended: None,
        judged: None,
    }
}

fn status(number: u64, branch: &str, state: PullState) -> PullStatus {
    PullStatus {
        number,
        state,
        title: "Read again".to_owned(),
        branch: branch.to_owned(),
        cross: false,
        created: Some(1_000),
        ended: (!state.is_open()).then_some(2_000),
        base: None,
        head: None,
        merge: None,
    }
}

fn paths(held: &[HeldWorktree]) -> Vec<PathBuf> {
    held.iter().map(|w| w.path.clone()).collect()
}

/// The one pull request kept.
fn only(pulls: &SpacePulls) -> &SpacePull {
    assert_eq!(pulls.all().len(), 1, "{pulls:?}");
    &pulls.all()[0]
}

#[test]
fn one_pushed_under_another_name_is_kept_by_its_number() {
    let mut pulls = SpacePulls::default();
    let worktree = [held(1, "fix", 10)];
    pulls.listed((REPO, &open(7, "fix-v2")), &worktree, &paths(&worktree), 5);
    let kept = only(&pulls);
    assert_eq!((kept.space.clone(), kept.number), (space(1), 7));
    // The pull request's own head branch, which a read by number names.
    assert_eq!(kept.branch, "fix-v2");
    assert_eq!(kept.worktree, worktree[0].path);
    // Committed to since: git says nothing of it now.
    let mut renamed = open(7, "fix-v2");
    renamed.title = "Renamed".to_owned();
    renamed.state = PullState::Draft;
    pulls.listed((REPO, &renamed), &worktree, &[], 6);
    let kept = only(&pulls);
    assert_eq!((kept.title.as_str(), kept.read), ("Renamed", 6));
    assert_eq!(kept.state, PullState::Draft);
    // Its worktree gone, and followed up by number: still the space's.
    pulls.listed((REPO, &renamed), &[], &[], 7);
    pulls.status(REPO, &status(7, "fix-v2", PullState::Merged), 8);
    assert_eq!(only(&pulls).state, PullState::Merged);
    // A list read before the merge takes nothing back.
    pulls.listed((REPO, &open(7, "fix-v2")), &worktree, &[], 9);
    assert_eq!(only(&pulls).state, PullState::Merged);
    // Its head moved to another branch: no longer the space's, as before.
    pulls.status(REPO, &status(7, "elsewhere", PullState::Open), 10);
    assert!(pulls.all().is_empty());
}

#[test]
fn a_name_comes_first_and_takes_one_over() {
    let mut pulls = SpacePulls::default();
    let all = [held(1, "fix", 10), held(2, "fix-v2", 20)];
    pulls.listed((REPO, &open(7, "fix-v2")), &all, &paths(&all[..1]), 5);
    assert_eq!(only(&pulls).space, space(2));
    // Tied without its name first, then named.
    let mut pulls = SpacePulls::default();
    pulls.listed((REPO, &open(7, "fix-v2")), &all[..1], &paths(&all[..1]), 5);
    assert_eq!(only(&pulls).space, space(1));
    pulls.listed((REPO, &open(7, "fix-v2")), &all, &[], 6);
    assert_eq!(only(&pulls).space, space(2));
}

#[test]
fn of_several_worktrees_the_first_made_has_it_and_of_several_spaces_none() {
    let mut pulls = SpacePulls::default();
    let one_space = [held(1, "later", 30), held(1, "first", 10)];
    pulls.listed((REPO, &open(7, "x")), &one_space, &paths(&one_space), 5);
    assert_eq!(only(&pulls).worktree, PathBuf::from("/w/first"));
    let mut pulls = SpacePulls::default();
    let two = [held(1, "a", 10), held(2, "b", 20)];
    pulls.listed((REPO, &open(7, "x")), &two, &paths(&two), 5);
    assert!(pulls.all().is_empty());
    assert!(pulls.take_unsaved().is_none());
    // Tied before, it stays.
    pulls.listed((REPO, &open(7, "x")), &two, &paths(&two[1..]), 6);
    pulls.listed((REPO, &open(7, "x")), &two, &paths(&two), 7);
    assert_eq!(only(&pulls).space, space(2));
    // One no space holds is nobody's.
    let mut pulls = SpacePulls::default();
    pulls.listed((REPO, &open(7, "x")), &two, &[PathBuf::from("/w/other")], 5);
    assert!(pulls.all().is_empty());
}

#[test]
fn one_added_by_hand_stays_so_and_is_brought_up_to_date() {
    let mut pulls = SpacePulls::default();
    let added = status(7, "fix-v2", PullState::Open);
    let root = PathBuf::from("/src/r");
    (pulls.add_by_hand(&space(1), (REPO, &root), &added, 5)).unwrap();
    let worktree = [held(2, "fix", 10)];
    pulls.listed((REPO, &open(7, "fix-v2")), &worktree, &paths(&worktree), 6);
    let first = space(1);
    let kept = first_of(pulls.of_space(&first)).unwrap();
    assert!(kept.by_hand && kept.title == "Pull 7" && kept.read == 6);
}

#[test]
fn a_worktree_lacks_one_unless_the_record_knows_an_open_one_of_it() {
    let mut pulls = SpacePulls::default();
    let all = [held(1, "a", 10), held(1, "b", 20), held(2, "c", 30)];
    pulls.listed((REPO, &open(7, "a")), &all, &[], 5);
    pulls.listed((REPO, &open(8, "b")), &all, &[], 5);
    pulls.status(REPO, &status(8, "b", PullState::Merged), 6);
    assert_eq!(pulls.lacking(&paths(&all)), paths(&all[1..]));
}
