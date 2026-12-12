//! Pull requests added by hand: what is added and what refused, forgetting one, what an agent
//! reads of it, the add's rate and the person's input.
//!
//! Must not depend on: `app`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::{ADDS_AN_HOUR, AddRate, Added, for_agent, parse_added};
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::{Found, HeldWorktree, MAX_PER_SPACE, PullState, SpacePulls};
use crate::vcs::pr::status::PullStatus;

const REPO: &str = "github.com/o/r";

fn space(n: u8) -> SpaceId {
    SpaceId::from_random([n; 16])
}

fn root() -> &'static Path {
    Path::new("/src/r")
}

fn status(number: u64, state: PullState) -> PullStatus {
    PullStatus {
        number,
        state,
        title: format!("Release {number}"),
        branch: "develop".to_owned(),
        cross: false,
        created: Some(1_000),
        ended: (!state.is_open()).then_some(2_000 + number),
        base: Some("main".to_owned()),
        head: Some("a".repeat(40)),
        merge: None,
    }
}

#[test]
fn one_added_by_hand_is_kept_at_its_root_and_once() {
    let mut pulls = SpacePulls::default();
    let added = pulls.add_by_hand(&space(1), (REPO, root()), &status(12, PullState::Open), 5);
    assert_eq!(added, Ok(Added::New));
    let kept = pulls.of_space_numbered(&space(1), REPO, 12).unwrap();
    assert!(kept.by_hand);
    assert_eq!(kept.worktree, root());
    assert_eq!(kept.base.as_deref(), Some("main"));
    assert!(kept.sessions.is_empty());
    assert!(pulls.take_unsaved().is_some());
    let again = pulls.add_by_hand(&space(1), (REPO, root()), &status(12, PullState::Open), 9);
    assert_eq!(again, Ok(Added::Already));
    assert_eq!(pulls.of_space(&space(1)).count(), 1);
    // No worktree row says it, as its "worktree" is the repository's root.
    let mut merged = SpacePulls::default();
    let one = status(13, PullState::Merged);
    merged
        .add_by_hand(&space(1), (REPO, root()), &one, 5)
        .unwrap();
    assert!(merged.ended_lines().is_empty());
    // It is read again and judged as one found.
    assert_eq!(merged.to_judge(root()).len(), 1);
    assert_eq!(pulls.open_numbers(root()), vec![12]);
}

#[test]
fn a_fork_s_another_space_s_and_a_full_space_s_are_refused() {
    let mut pulls = SpacePulls::default();
    let mut fork = status(3, PullState::Open);
    fork.cross = true;
    let why = pulls
        .add_by_hand(&space(1), (REPO, root()), &fork, 5)
        .unwrap_err();
    assert!(why.contains("fork"), "{why}");
    pulls
        .add_by_hand(&space(2), (REPO, root()), &status(4, PullState::Open), 5)
        .unwrap();
    let why =
        (pulls.add_by_hand(&space(1), (REPO, root()), &status(4, PullState::Open), 5)).unwrap_err();
    assert_eq!(why, "PR #4 is another space's");
    let mut full = SpacePulls::default();
    for n in 1..=MAX_PER_SPACE as u64 {
        full.add_by_hand(&space(1), (REPO, root()), &status(n, PullState::Open), 5)
            .unwrap();
    }
    let next = status(MAX_PER_SPACE as u64 + 1, PullState::Open);
    let why = full
        .add_by_hand(&space(1), (REPO, root()), &next, 5)
        .unwrap_err();
    assert!(why.contains("open pull requests already"), "{why}");
}

#[test]
fn an_old_merged_one_that_the_bound_drops_is_refused() {
    let mut pulls = SpacePulls::default();
    for n in 1..=MAX_PER_SPACE as u64 {
        let mut newer = status(100 + n, PullState::Closed);
        newer.ended = Some(10_000 + n);
        pulls
            .add_by_hand(&space(1), (REPO, root()), &newer, 5)
            .unwrap();
    }
    let mut old = status(1, PullState::Merged);
    old.ended = Some(1);
    let why = pulls
        .add_by_hand(&space(1), (REPO, root()), &old, 5)
        .unwrap_err();
    assert!(why.contains("each newer than PR #1"), "{why}");
    assert_eq!(pulls.of_space(&space(1)).count(), MAX_PER_SPACE);
}

#[test]
fn forgetting_takes_one_of_its_own_space_only() {
    let mut pulls = SpacePulls::default();
    pulls
        .add_by_hand(&space(1), (REPO, root()), &status(7, PullState::Open), 5)
        .unwrap();
    assert!(pulls.forget(&space(2), REPO, 7).is_none());
    assert!(
        pulls
            .forget(&space(1), REPO, 7)
            .is_some_and(|gone| gone.by_hand)
    );
    assert!(pulls.forget(&space(1), REPO, 7).is_none());
    assert_eq!(pulls.of_space(&space(1)).count(), 0);
}

#[test]
fn a_worktree_s_branch_finds_one_added_by_hand_as_its_own() {
    let mut pulls = SpacePulls::default();
    let mut on_fix = status(8, PullState::Open);
    on_fix.branch = "fix".to_owned();
    pulls
        .add_by_hand(&space(1), (REPO, root()), &on_fix, 5)
        .unwrap();
    let held = HeldWorktree {
        space: space(1),
        root: root().to_owned(),
        path: PathBuf::from("/src/r/.claude/worktrees/fix"),
        branch: "fix".to_owned(),
        made: None,
        sessions: Vec::new(),
    };
    let found = Found {
        number: 8,
        branch: "fix".to_owned(),
        title: "Fix".to_owned(),
        state: PullState::Open,
        created: None,
        ended: None,
        judged: None,
    };
    assert!(pulls.seen(REPO, &found, &held, 9));
    let kept = pulls.of_space_numbered(&space(1), REPO, 8).unwrap();
    assert!(!kept.by_hand);
    assert_eq!(kept.worktree, held.path);
}

#[test]
fn an_agent_reads_its_state_landed_and_no_title() {
    let mut pulls = SpacePulls::default();
    let mut draft = status(1, PullState::Draft);
    draft.title = "secret words".to_owned();
    pulls
        .add_by_hand(&space(1), (REPO, root()), &draft, 5)
        .unwrap();
    pulls
        .add_by_hand(&space(1), (REPO, root()), &status(2, PullState::Merged), 5)
        .unwrap();
    let read = |pulls: &SpacePulls, n: u64| {
        for_agent(pulls.of_space_numbered(&space(1), REPO, n).unwrap())
    };
    let one = read(&pulls, 1);
    assert_eq!(one["state"], "open");
    assert_eq!(one["landed"], false);
    assert_eq!(one["added_by_hand"], true);
    assert_eq!(one["base"], "main");
    assert!(!one.to_string().contains("secret"), "{one}");
    assert!(read(&pulls, 2)["landed"].is_null());
    let judged = crate::sessions::spaces::pulls::Judged {
        number: 2,
        landed: true,
        base: "main".to_owned(),
        head: "a".repeat(40),
        merge: None,
    };
    pulls.judged(REPO, &judged, 7);
    assert_eq!(read(&pulls, 2)["landed"], true);
}

#[test]
fn a_session_adds_at_most_ten_an_hour() {
    let mut rate = AddRate::default();
    let me = SessionId::parse("0000000a-0000-4000-8000-000000000000").unwrap();
    let start = Instant::now();
    for n in 0..ADDS_AN_HOUR {
        assert_eq!(rate.wait(&me, start + Duration::from_secs(n as u64)), None);
        rate.added(&me, start + Duration::from_secs(n as u64));
    }
    let wait = rate.wait(&me, start + Duration::from_secs(60)).unwrap();
    assert_eq!(wait, Duration::from_secs(3600 - 60));
    assert_eq!(rate.wait(&me, start + Duration::from_secs(3600)), None);
}

#[test]
fn the_person_types_a_number_or_repo_and_number() {
    assert_eq!(parse_added("12"), Some((None, 12)));
    assert_eq!(parse_added(" api#7 "), Some((Some("api"), 7)));
    assert_eq!(parse_added("#7"), Some((None, 7)));
    assert_eq!(parse_added("my repo#7"), Some((Some("my repo"), 7)));
    assert_eq!(parse_added("0"), None);
    assert_eq!(parse_added("api#"), None);
    assert_eq!(parse_added("seven"), None);
    assert_eq!(parse_added("1000000000"), None);
}
