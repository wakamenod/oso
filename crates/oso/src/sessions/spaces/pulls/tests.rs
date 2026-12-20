//! A space's pull requests: which a worktree's branch takes, how a later read changes them, and
//! the bounds.
//!
//! Must not depend on: `app`.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use proptest::prelude::*;

use super::{
    Found, HeldWorktree, Judged, MAX_ALL, MAX_FOLLOWED, MAX_JUDGED, MAX_PER_SPACE, MAX_TITLE,
    PullState, ReadAsked, SpacePull, SpacePulls, ToJudge, first_of, made_after, runs_pr_create,
    to_follow,
};
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::vcs::pr::status::PullStatus;

const REPO: &str = "github.com/o/r";

fn space(n: u8) -> SpaceId {
    SpaceId::from_random([n; 16])
}

fn session(n: u8) -> (SessionId, String) {
    let id = format!("{n:08x}-0000-4000-8000-000000000000");
    (SessionId::parse(&id).unwrap(), format!("s{n}"))
}

/// Seconds since 1970 as a time.
fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

fn held(n: u8, branch: &str, made: Option<u64>) -> HeldWorktree {
    HeldWorktree {
        space: space(n),
        root: PathBuf::from("/src/r"),
        path: PathBuf::from(format!("/src/r/.claude/worktrees/{branch}")),
        branch: branch.to_owned(),
        made: made.map(at),
        sessions: vec![session(n)],
    }
}

fn found(number: u64, branch: &str, state: PullState, created: Option<u64>) -> Found {
    Found {
        number,
        branch: branch.to_owned(),
        title: format!("Pull {number}"),
        state,
        created,
        ended: (!state.is_open()).then_some(created.unwrap_or(0) + 10),
        judged: None,
    }
}

fn status(number: u64, branch: &str, state: PullState) -> PullStatus {
    PullStatus {
        number,
        state,
        title: "Renamed".to_owned(),
        branch: branch.to_owned(),
        cross: false,
        created: Some(1_000),
        ended: (!state.is_open()).then_some(2_000),
        base: None,
        head: None,
        merge: None,
    }
}

#[test]
fn a_worktree_s_branch_takes_its_pull_request() {
    let mut pulls = SpacePulls::default();
    let w = held(1, "fix", Some(1_000));
    assert!(pulls.seen(REPO, &found(7, "fix", PullState::Open, None), &w, 5));
    assert!(!pulls.seen(REPO, &found(8, "other", PullState::Open, None), &w, 5));
    let first = space(1);
    let kept: Vec<&SpacePull> = pulls.of_space(&first).collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].number, 7);
    assert_eq!(kept[0].sessions, vec![session(1)]);
    assert_eq!(pulls.of_space(&space(2)).count(), 0);
    assert!(pulls.take_unsaved().is_some());
    assert!(pulls.take_unsaved().is_none());
}

#[test]
fn a_reused_branch_s_older_ended_pull_request_is_not_the_worktree_s() {
    let mut pulls = SpacePulls::default();
    let w = held(1, "fix", Some(10_000));
    // Merged long before the worktree was made: another's work on a branch of that name.
    assert!(!pulls.seen(
        REPO,
        &found(1, "fix", PullState::Merged, Some(5_000)),
        &w,
        5
    ));
    // Within the clocks' slack, and after: the worktree's.
    assert!(pulls.seen(
        REPO,
        &found(2, "fix", PullState::Merged, Some(9_990)),
        &w,
        5
    ));
    assert!(pulls.seen(
        REPO,
        &found(3, "fix", PullState::Closed, Some(20_000)),
        &w,
        5
    ));
    // An open one made before counts: a worktree moved into the space may carry it.
    assert!(pulls.seen(REPO, &found(4, "fix", PullState::Open, Some(1)), &w, 5));
    assert!(made_after(None, Some(at(10))));
    assert!(made_after(Some(1), None));
}

#[test]
fn a_later_read_changes_what_is_kept() {
    let mut pulls = SpacePulls::default();
    let w = held(1, "fix", None);
    pulls.seen(REPO, &found(7, "fix", PullState::Open, None), &w, 5);
    pulls.status(REPO, &status(7, "fix", PullState::Merged), 9);
    let kept = &pulls.all()[0];
    assert_eq!(kept.state, PullState::Merged);
    assert_eq!(kept.title, "Renamed");
    assert_eq!(
        (kept.created, kept.ended, kept.read),
        (Some(1_000), Some(2_000), 9)
    );
    // Seen again with no session: the names kept stay.
    let mut alone = held(1, "fix", None);
    alone.sessions.clear();
    pulls.seen(REPO, &found(7, "fix", PullState::Merged, None), &alone, 10);
    assert_eq!(pulls.all()[0].sessions, vec![session(1)]);
    assert_eq!(pulls.all()[0].created, Some(1_000));
    // Its head now names another branch, or a fork's: no longer the space's.
    pulls.status(REPO, &status(7, "other", PullState::Open), 11);
    assert!(pulls.all().is_empty());
}

#[test]
fn a_worktree_s_row_says_its_newest_pull_request_once_it_ended() {
    let mut pulls = SpacePulls::default();
    // An open one, then a merged one made after it: the merged one is the newest.
    let fix = held(1, "fix", None);
    pulls.seen(REPO, &found(4, "fix", PullState::Open, Some(100)), &fix, 5);
    pulls.seen(
        REPO,
        &found(5, "fix", PullState::Merged, Some(200)),
        &fix,
        5,
    );
    // Only an open one: the tree's own line says it.
    let open = held(1, "open", None);
    pulls.seen(
        REPO,
        &found(6, "open", PullState::Open, Some(100)),
        &open,
        5,
    );
    // A closed one, then an open one: the open one is the newest, so no line here.
    let again = held(1, "again", None);
    pulls.seen(
        REPO,
        &found(7, "again", PullState::Closed, Some(100)),
        &again,
        5,
    );
    pulls.seen(
        REPO,
        &found(8, "again", PullState::Open, Some(300)),
        &again,
        5,
    );
    let shut = held(2, "shut", None);
    pulls.seen(
        REPO,
        &found(9, "shut", PullState::Closed, Some(100)),
        &shut,
        5,
    );
    let lines = pulls.ended_lines();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[fix.path.as_path()], "PR #5 merged");
    assert_eq!(lines[shut.path.as_path()], "PR #9 closed");
}

#[test]
fn a_row_acts_on_the_open_one_else_the_newest() {
    let mut pulls = SpacePulls::default();
    let fix = held(1, "fix", None);
    pulls.seen(
        REPO,
        &found(3, "fix", PullState::Merged, Some(500)),
        &fix,
        5,
    );
    pulls.seen(REPO, &found(2, "fix", PullState::Open, Some(100)), &fix, 5);
    pulls.seen(
        REPO,
        &found(1, "fix", PullState::Closed, Some(900)),
        &fix,
        5,
    );
    let first = space(1);
    assert_eq!(first_of(pulls.of_space(&first)).map(|p| p.number), Some(2));
    let ended = pulls.of_space(&first).filter(|p| !p.state.is_open());
    assert_eq!(first_of(ended).map(|p| p.number), Some(1));
    assert_eq!(first_of(pulls.of_space(&space(2))), None);
}

#[test]
fn a_command_runs_gh_pr_create_only_as_a_part_s_first_words() {
    for runs in [
        "gh pr create --fill",
        "cd x && gh pr create",
        "git push -u origin HEAD; gh pr create --title t",
        "false || gh  pr  create",
        "git push\ngh pr create --draft",
        "gh pr create | cat",
        "\tgh\tpr\tcreate",
    ] {
        assert!(runs_pr_create(runs), "{runs:?}");
    }
    for runs_not in [
        "echo \"gh pr create\"",
        "gh pr list",
        "ghx pr create",
        "gh pr",
        "gh pr view 3; echo create",
        "git commit -m 'gh pr create'",
        "",
    ] {
        assert!(!runs_pr_create(runs_not), "{runs_not:?}");
    }
}

#[test]
fn a_fork_s_head_is_dropped() {
    let mut pulls = SpacePulls::default();
    pulls.seen(
        REPO,
        &found(7, "fix", PullState::Open, None),
        &held(1, "fix", None),
        5,
    );
    let mut fork = status(7, "fix", PullState::Open);
    fork.cross = true;
    pulls.status(REPO, &fork, 6);
    assert!(pulls.all().is_empty());
}

#[test]
fn the_open_ones_left_out_of_a_list_are_followed_up_at_most_eight() {
    let mut pulls = SpacePulls::default();
    for n in 1..=12u64 {
        let branch = format!("b{n}");
        let w = held(1, &branch, None);
        pulls.seen(REPO, &found(n, &branch, PullState::Open, None), &w, n);
    }
    let w = held(1, "done", None);
    pulls.seen(REPO, &found(99, "done", PullState::Merged, None), &w, 99);
    assert_eq!(
        pulls.open_numbers(std::path::Path::new("/src/other")),
        Vec::<u64>::new()
    );
    // Read most recently first, those still listed left out, the merged one never.
    let open = pulls.open_numbers(std::path::Path::new("/src/r"));
    let follow = to_follow(&open, &[12, 11]);
    assert_eq!(follow.len(), MAX_FOLLOWED);
    assert_eq!(follow[0], 10);
    assert!(!follow.contains(&99));
}

#[test]
fn renamed_sessions_show_in_the_record() {
    let mut pulls = SpacePulls::default();
    let w = held(1, "fix", None);
    pulls.seen(REPO, &found(7, "fix", PullState::Open, None), &w, 5);
    pulls.take_unsaved();
    let (id, _) = session(1);
    pulls.name_sessions(&w.path, &[(id.clone(), "new".to_owned())]);
    assert_eq!(pulls.all()[0].sessions, vec![(id, "new".to_owned())]);
    assert!(pulls.take_unsaved().is_some());
    pulls.name_sessions(&w.path, &[]);
    assert!(pulls.take_unsaved().is_none());
}

#[test]
fn a_space_keeps_its_open_ones_and_the_newest_ended() {
    let mut pulls = SpacePulls::default();
    for n in 0..5u64 {
        let branch = format!("open{n}");
        let w = held(1, &branch, None);
        pulls.seen(
            REPO,
            &found(1_000 + n, &branch, PullState::Open, None),
            &w,
            1,
        );
    }
    for n in 0..(MAX_PER_SPACE as u64 + 10) {
        let branch = format!("m{n}");
        let w = held(1, &branch, None);
        pulls.seen(
            REPO,
            &found(n + 1, &branch, PullState::Merged, Some(n)),
            &w,
            1,
        );
    }
    let first = space(1);
    let kept: Vec<&SpacePull> = pulls.of_space(&first).collect();
    assert_eq!(kept.len(), MAX_PER_SPACE);
    assert_eq!(kept.iter().filter(|p| p.state.is_open()).count(), 5);
    // The oldest ended went first.
    assert!(kept.iter().all(|p| p.state.is_open() || p.number > 15));
}

#[test]
fn the_whole_record_is_bounded() {
    let mut items = Vec::new();
    for n in 0..(MAX_ALL as u64 + 30) {
        let s = u8::try_from(n % 200).unwrap();
        items.push(SpacePull {
            space: space(s),
            repo: REPO.to_owned(),
            root: PathBuf::from("/src/r"),
            number: n + 1,
            branch: format!("b{n}"),
            title: String::new(),
            state: PullState::Closed,
            created: None,
            ended: Some(n),
            worktree: PathBuf::from("/w"),
            sessions: Vec::new(),
            read: 0,
            base: None,
            head: None,
            merge: None,
            landed: None,
            judged: None,
            by_hand: false,
        });
    }
    let pulls = SpacePulls::recalled(items);
    assert!(pulls.all().len() <= MAX_ALL);
    assert!(pulls.all().iter().all(|p| p.number > 30));
}

proptest! {
    #[test]
    fn gh_pr_create_after_any_separator_runs(
        before in "[^\n\r;|&]{0,40}",
        separator in prop::sample::select(vec!["&&", "||", ";", "|", "\n"]),
        after in "[^\n\r;|&]{0,40}",
    ) {
        let command = format!("{before} {separator} gh pr create {after}");
        prop_assert!(runs_pr_create(&command), "{command:?}");
    }

    #[test]
    fn a_command_without_create_never_runs_it(command in "\\PC{0,200}") {
        prop_assume!(!command.contains("create"));
        prop_assert!(!runs_pr_create(&command));
    }

    #[test]
    fn a_title_is_kept_cut(title in "\\PC{0,400}") {
        let mut pulls = SpacePulls::default();
        let mut f = found(1, "b", PullState::Open, None);
        f.title.clone_from(&title);
        pulls.seen(REPO, &f, &held(1, "b", None), 1);
        let kept = &pulls.all()[0].title;
        prop_assert!(kept.chars().count() <= MAX_TITLE);
        prop_assert!(title.starts_with(kept.as_str()));
    }
}

fn judged(number: u64, base: &str, landed: bool) -> Judged {
    Judged {
        number,
        landed,
        base: base.to_owned(),
        head: "a".repeat(40),
        merge: Some("b".repeat(40)),
    }
}

/// A merged pull request says on its row whether it landed once judged, and stays landed
/// (ADR 0275).
#[test]
fn a_merged_one_is_judged_landed_once_and_stays_so() {
    let mut pulls = SpacePulls::default();
    let worktree = held(1, "feat", None);
    pulls.seen(
        REPO,
        &found(5, "feat", PullState::Merged, Some(100)),
        &worktree,
        1_000,
    );
    let line = |pulls: &SpacePulls| pulls.ended_lines()[worktree.path.as_path()].clone();
    assert_eq!(line(&pulls), "PR #5 merged");
    assert_eq!(pulls.to_judge(&worktree.root).len(), 1);

    pulls.judged(REPO, &judged(5, "develop", false), 60_000);
    assert_eq!(line(&pulls), "PR #5 merged into develop, not landed");
    let kept = &pulls.all()[0];
    assert_eq!((kept.judged, kept.landed), (Some(60_000), None));
    assert_eq!(kept.head.as_deref(), Some("a".repeat(40).as_str()));

    pulls.judged(REPO, &judged(5, "develop", true), 120_000);
    assert_eq!(line(&pulls), "PR #5 landed");
    assert_eq!(pulls.all()[0].landed, Some(120));
    assert!(pulls.to_judge(&worktree.root).is_empty());
    pulls.judged(REPO, &judged(5, "develop", false), 180_000);
    assert_eq!(
        pulls.all()[0].landed,
        Some(120),
        "a landed one stays landed"
    );
    let again = found(5, "feat", PullState::Merged, Some(100));
    pulls.seen(REPO, &again, &worktree, 240_000);
    assert_eq!(
        line(&pulls),
        "PR #5 landed",
        "a later read keeps what was judged"
    );
}

/// A worktree's merged test says at once whether its pull request landed.
#[test]
fn a_worktree_s_merged_test_records_whether_it_landed() {
    let mut pulls = SpacePulls::default();
    let worktree = held(1, "feat", None);
    let mut merged = found(5, "feat", PullState::Merged, Some(100));
    merged.judged = Some(judged(5, "main", true));
    pulls.seen(REPO, &merged, &worktree, 5_000);
    assert_eq!(pulls.all()[0].word(), "landed");
    assert_eq!(pulls.all()[0].base.as_deref(), Some("main"));
    // A judgment of an open one is not taken.
    let mut open = found(6, "feat", PullState::Open, Some(100));
    open.judged = Some(judged(6, "main", true));
    pulls.seen(REPO, &open, &worktree, 5_000);
    let six = pulls.all().iter().find(|p| p.number == 6).unwrap();
    assert_eq!((six.landed, six.judged), (None, None));
}

/// A read judges at most eight, those judged longest ago first; it asks `gh` again for the
/// base and head the record lacks, and judges only those it knows them of, what `gh` says now
/// first.
#[test]
fn a_read_judges_what_it_knows_the_base_and_head_of() {
    let mut pulls = SpacePulls::default();
    let worktree = held(1, "feat", None);
    for n in 1..=(MAX_JUDGED as u64 + 2) {
        pulls.seen(
            REPO,
            &found(n, "feat", PullState::Merged, Some(100 + n)),
            &worktree,
            1,
        );
    }
    pulls.judged(REPO, &judged(10, "develop", false), 50);
    let asked = pulls.to_judge(&worktree.root);
    assert_eq!(asked.len(), MAX_JUDGED);
    assert!(
        !asked.iter().any(|one| one.number == 10),
        "judged most recently"
    );

    let read = ReadAsked {
        held: Vec::new(),
        lacking: Vec::new(),
        open: vec![1],
        merged: vec![
            ToJudge {
                number: 20,
                base: None,
                head: None,
                merge: None,
            },
            ToJudge {
                number: 21,
                base: Some("develop".into()),
                head: Some("c".repeat(40)),
                merge: None,
            },
        ],
    };
    assert_eq!(read.followed(&[]), vec![1, 20]);
    let mut now = status(20, "x", PullState::Merged);
    now.base = Some("main".into());
    now.head = Some("d".repeat(40));
    let statuses = vec![(20, Ok(now)), (1, Ok(status(1, "y", PullState::Open)))];
    let numbers: Vec<u64> = read.to_judge(&statuses).iter().map(|j| j.number).collect();
    assert_eq!(numbers, vec![20, 21]);
    assert!(read.to_judge(&[]).iter().all(|j| j.number == 21));
}

/// A worktree's move to another space (ADR 0275, step 9) takes the pull requests found in it,
/// open or ended, and leaves another worktree's.
#[test]
fn a_moved_worktree_takes_its_pull_requests_along() {
    let mut pulls = SpacePulls::default();
    let fix = held(1, "fix", Some(1_000));
    let other = held(1, "other", Some(1_000));
    assert!(pulls.seen(REPO, &found(7, "fix", PullState::Open, None), &fix, 5));
    assert!(pulls.seen(
        REPO,
        &found(8, "fix", PullState::Merged, Some(2_000)),
        &fix,
        5
    ));
    assert!(pulls.seen(REPO, &found(9, "other", PullState::Open, None), &other, 5));
    let _ = pulls.take_unsaved();
    assert_eq!(pulls.move_worktree(&fix.path, &space(2)), 2);
    let numbers = |n| {
        let mut kept: Vec<u64> = pulls.of_space(&space(n)).map(|p| p.number).collect();
        kept.sort_unstable();
        kept
    };
    assert_eq!(numbers(2), [7, 8]);
    assert_eq!(numbers(1), [9]);
    assert!(pulls.take_unsaved().is_some());
    // Moved again to where they are, nothing changes.
    assert_eq!(pulls.move_worktree(&fix.path, &space(2)), 0);
    assert!(pulls.take_unsaved().is_none());
}
