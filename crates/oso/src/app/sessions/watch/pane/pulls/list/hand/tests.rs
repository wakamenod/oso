//! The words of an add that `hand` says itself: why it was not made, and what is under way.
//!
//! Must not depend on: `gh`, the network or a window.

use std::path::Path;

use super::{NAMING, not_read, not_trusted, reading, under_way, wanted};

#[test]
fn what_names_no_pull_request_says_what_to_type() {
    let why = wanted("seven").unwrap_err();
    assert_eq!(
        why,
        ["type a number, REPO#NUMBER or the pull request's address"]
    );
    assert_eq!(wanted("web#31").unwrap().number, 31);
}

#[test]
fn one_not_read_says_whether_trust_or_gh_was_why() {
    assert_eq!(
        not_trusted(Path::new("/src/tools")),
        "oso does not trust /src/tools, and gh runs only in a trusted repository"
    );
    assert_eq!(
        not_read(31, "no such number"),
        "PR #31 was not read: no such number"
    );
}

#[test]
fn what_is_under_way_names_the_number_typed() {
    assert_eq!(under_way("web#31"), [reading(31), NAMING.to_owned()]);
    assert_eq!(under_way("seven"), [NAMING]);
}
