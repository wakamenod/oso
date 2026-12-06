//! A space's pull requests read again by number (ADR 0243), against a stand-in `gh`: its state
//! read, a `gh` not logged in said as such, and an answer about another pull request refused.
//!
//! Must not depend on: `app`, `dispatch` or winit; these run `gh` as a job does.

use super::super::git::{NOT_LOGGED_IN, open_pulls, pull_statuses};
use super::Scratch;
use crate::git::GhRepo;
use crate::vcs::pr::status::PullState;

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
