//! A space's pull requests read again by number (ADR 0243), against a stand-in `gh`: its state
//! read, a `gh` not logged in said as such, and an answer about another pull request refused.
//! And the tree's read in two steps: the list first, with no check asked for and reported before
//! any is read; then the checks of those a row shows, which may fail or run out of time.
//!
//! Must not depend on: `app`, `dispatch` or winit; these run `gh` as a job does.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use oso_platform::process::Executable;

use super::super::git::{NOT_LOGGED_IN, OpenPull, open_pulls, pull_statuses};
use super::super::jobs::Report;
use super::super::open_pulls::{CHECKS_LIMIT, MAX_CHECKED, read_all_checks, to_check};
use super::Scratch;
use super::jobs::jobs;
use crate::git::{Gh, GhRepo};
use crate::sessions::list::Worktree;
use crate::sessions::spaces::pulls::ReadAsked;
use crate::vcs::pr::status::{PullChecks, PullState};
use crate::vcs::pr::{Counts, Review};

fn repo() -> GhRepo {
    GhRepo::from_url("https://github.com/o/r.git", None).unwrap()
}

#[test]
fn a_followed_up_pull_request_s_state_is_read() {
    let s = Scratch::new("pull-status");
    let answer = r#"{"number":12,"state":"MERGED","isDraft":false,"title":"Fix","headRefName":"fix",
        "isCrossRepository":false,"createdAt":"2026-12-06T10:00:00Z","mergedAt":"2026-12-06T11:00:00Z"}"#;
    let gh = s.fake_gh(answer, 0);
    let read = pull_statuses(&gh, &repo(), &[12], &s.hooks);
    assert_eq!(read.len(), 1);
    let (number, status) = &read[0];
    let status = status.as_ref().unwrap();
    assert_eq!((*number, status.state), (12, PullState::Merged));
    assert_eq!(status.branch, "fix");
    // An answer about another pull request is none.
    let read = pull_statuses(&gh, &repo(), &[13], &s.hooks);
    assert!(read[0].1.is_err());
}

#[test]
fn a_gh_not_logged_in_is_said_as_such() {
    let s = Scratch::new("pull-login");
    let gh = s.fake_gh("", 4);
    let read = pull_statuses(&gh, &repo(), &[1], &s.hooks);
    assert_eq!(read[0].1.as_ref().unwrap_err(), NOT_LOGGED_IN);
    assert_eq!(
        open_pulls(&gh, &repo(), &s.hooks).unwrap_err(),
        NOT_LOGGED_IN
    );
    let failed = s.fake_gh("", 1);
    let said = open_pulls(&failed, &repo(), &s.hooks).unwrap_err();
    assert!(said.starts_with("gh failed"), "{said}");
}

#[test]
fn an_open_list_keeps_numbers_titles_and_drafts() {
    let s = Scratch::new("pull-open");
    let answer = r#"[{"number":5,"title":"Draft it","headRefName":"d","author":{"login":"a"},
        "isDraft":true,"reviewDecision":"","statusCheckRollup":[],"url":"u","isCrossRepository":false},
        {"number":6,"title":"Fork","headRefName":"d","author":{"login":"b"},"isDraft":false,
        "reviewDecision":"","statusCheckRollup":[],"url":"u","isCrossRepository":true}]"#;
    let gh = s.fake_gh(answer, 0);
    let open = open_pulls(&gh, &repo(), &s.hooks).unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!((open[0].number, open[0].draft), (5, true));
    assert_eq!(open[0].title, "Draft it");
}

/// A `gh` that logs what it was asked to `gh-two.asked` and answers `pr list` with the open
/// pull requests #7 (`side`) and #8 (`gone`); `pr view 7` and `pr view 9`, once `gh-two.go`
/// exists, with a review and checks; and fails for any other.
fn gh_in_two_steps(s: &Scratch) -> Gh {
    let script = s.dir.join("gh-two");
    let text = r#"#!/bin/sh
printf '%s\n' "$*" >> "$0.asked"
case "$1 $2 $3" in
'pr list '*) printf '%s' '[{"number":8,"title":"Gone","headRefName":"gone","isDraft":false,"isCrossRepository":false},
{"number":7,"title":"Side","headRefName":"side","isDraft":false,"isCrossRepository":false}]' ;;
'pr view 7'|'pr view 9') while [ ! -e "$0.go" ]; do sleep 0.02; done
printf '%s' '{"number":7,"isDraft":false,"reviewDecision":"APPROVED","statusCheckRollup":[{"status":"COMPLETED","conclusion":"SUCCESS"}]}' ;;
*) exit 1 ;;
esac
"#;
    fs::write(&script, text).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    Gh::at(Executable::absolute(script).unwrap())
}

fn on_branch(path: &str, branch: &str) -> Worktree {
    Worktree {
        path: PathBuf::from(path),
        branch: Some(branch.to_owned()),
        ..Worktree::default()
    }
}

fn open(number: u64, branch: &str) -> OpenPull {
    OpenPull {
        number,
        branch: branch.to_owned(),
        head: None,
        title: String::new(),
        draft: false,
        review: None,
        counts: Counts::default(),
    }
}

#[test]
fn the_open_list_is_reported_before_any_check_is_read_and_asks_for_none() {
    let s = Scratch::new("pull-steps");
    s.git(&["remote", "add", "origin", "https://github.com/o/r.git"]);
    let gh = gh_in_two_steps(&s);
    let (jobs, _) = jobs(&s);
    let (sent, got) = mpsc::channel();
    let next = || got.recv_timeout(Duration::from_secs(20)).expect("a report");
    let listed = [on_branch("/w/side", "side"), on_branch("/w/gone", "gone")];
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let asked = ReadAsked::default();
            let send = |report| sent.send(report).unwrap();
            jobs.read_pulls_with(&s.repo(), gh, (&s.root, &asked, &listed), &send);
        });
        // No check has been answered: `gh-two.go` is not there yet.
        let Report::TreePulls { read: Ok(read), .. } = next() else {
            panic!("the list comes first");
        };
        let plain = |number, pull: &OpenPull| {
            (pull.number, pull.review, pull.counts) == (number, None, Counts::default())
        };
        assert!(
            plain(8, &read.open[0]) && plain(7, &read.open[1]),
            "{read:?}"
        );
        assert_eq!(read.repo, "github.com/o/r");
        fs::write(s.dir.join("gh-two.go"), "").unwrap();
        // #8's run fails: it has none, and what the list found of it stands.
        let Report::TreeChecks { checks, .. } = next() else {
            panic!("the checks come second");
        };
        let counts = Counts {
            pass: 1,
            ..Counts::default()
        };
        let approved = PullChecks {
            number: 7,
            draft: false,
            review: Some(Review::Approved),
            counts,
        };
        assert_eq!(checks, [approved]);
        assert!(matches!(next(), Report::TreeFollowed { .. }));
    });
    let asked = fs::read_to_string(s.dir.join("gh-two.asked")).unwrap();
    let list = asked.lines().next().unwrap();
    assert!(list.starts_with("pr list --repo github.com/o/r --state open"));
    for slow in ["statusCheckRollup", "reviewDecision", "author", "url"] {
        assert!(!list.contains(slow), "{list}");
    }
}

#[test]
fn checks_that_run_out_of_time_are_none() {
    let s = Scratch::new("pull-checks-late");
    // `gh-two.go` never comes: #7's run is killed at the end of the time they have together.
    let gh = gh_in_two_steps(&s);
    let began = Instant::now();
    let within = Duration::from_millis(300);
    assert!(read_all_checks(&gh, &repo(), &[7, 7, 7, 7, 7, 7], &s.hooks, within).is_empty());
    assert!(began.elapsed() < CHECKS_LIMIT, "{:?}", began.elapsed());
    // An answer about another pull request is none.
    fs::write(s.dir.join("gh-two.go"), "").unwrap();
    assert!(read_all_checks(&gh, &repo(), &[9], &s.hooks, CHECKS_LIMIT).is_empty());
}

#[test]
fn the_space_in_front_s_checks_are_read_first_and_at_most_so_many() {
    let pulls = [open(5, "e"), open(4, "d"), open(3, "c"), open(2, "b")];
    let listed = [
        on_branch("/w/main", "main"),
        on_branch("/w/b", "refs/heads/b"),
        on_branch("/w/c", "c"),
        on_branch("/w/e", "e"),
    ];
    let asked = ReadAsked {
        // The front space's worktree, then another's; one git did not list is passed over.
        held: ["/w/e", "/w/not-listed", "/w/c"]
            .map(PathBuf::from)
            .to_vec(),
        // #4's worktree is gone; #1 is open in the record only, so it is followed up instead.
        open: vec![1, 4, 3],
        ..ReadAsked::default()
    };
    assert_eq!(to_check(&asked, &pulls, &[], &listed), [5, 3, 4, 2]);
    let many: Vec<OpenPull> = (1..=40).map(|n| open(n, &format!("b{n}"))).collect();
    let asked = ReadAsked {
        open: (1..=40).collect(),
        ..ReadAsked::default()
    };
    assert_eq!(to_check(&asked, &many, &[], &[]).len(), MAX_CHECKED);
}
