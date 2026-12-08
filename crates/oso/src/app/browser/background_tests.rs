//! A page a session opened away (ADR 0253): which of them stay open past `[browser]
//! hidden_pages` until seen.
//!
//! Must not depend on: CEF or a window.

use std::time::{Duration, Instant};

use super::{MOST_UNSEEN, kept_of};

#[test]
fn the_newest_unseen_pages_stay_open_and_the_others_go_as_any_hidden_page() {
    let start = Instant::now();
    let at = |seconds: u64| Some(start + Duration::from_secs(seconds));
    // Two seen or shut pages, then ten unseen ones opened a second apart.
    let mut since = vec![None, None];
    since.extend((0..10).map(at));
    let kept = kept_of(since.into_iter());
    assert_eq!(kept.len(), 12);
    assert!(!kept[0] && !kept[1], "not unseen ones");
    assert!(
        !kept[2] && !kept[3],
        "the two oldest unseen go past {MOST_UNSEEN}"
    );
    assert!(
        kept[4..].iter().all(|&kept| kept),
        "the newest {MOST_UNSEEN} stay"
    );
}

#[test]
fn a_few_unseen_pages_all_stay_open() {
    let now = Instant::now();
    assert_eq!(
        kept_of([Some(now), None, Some(now)].into_iter()),
        [true, false, true]
    );
    assert!(kept_of(std::iter::empty()).is_empty());
}
