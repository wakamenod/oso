//! A space's issue in its names (ADR 0275, section 8): the slug starts with its number, the
//! display name ends with `#N`, and a later issue changes only the display name's `#N`, unless
//! the person renamed the space (Q7-3).
//!
//! Must not depend on: `app` or `dispatch`; these drive the spaces alone.

use std::path::Path;

use super::{Naming, no_session, recalled};
use crate::sessions::spaces::Member;
use crate::sessions::spaces::issue::Issue;

fn linked(text: &str, issue: &str) -> Naming {
    Naming {
        description: text.to_owned(),
        display: text.to_owned(),
        slug: text.to_owned(),
        issue: issue.to_owned(),
    }
}

#[test]
fn an_issue_s_number_starts_the_slug_and_ends_the_name() {
    let mut spaces = recalled(2);
    let issue = "https://github.com/acme/web/issues/123";
    let at = (spaces.new_space(
        &linked("Login timeout", issue),
        Member::at(Path::new("/a")),
        1,
        &no_session,
    ))
    .unwrap();
    let stored = spaces.stored(at).unwrap();
    assert_eq!(stored.name, "123-login-timeout");
    assert_eq!(stored.label(), "Login timeout #123");
    assert_eq!(stored.issue, "github.com/acme/web#123");

    // A tracker's key is kept, and names nothing.
    let at = (spaces.new_space(
        &linked("Billing", "PROJ-7"),
        Member::at(Path::new("/b")),
        1,
        &no_session,
    ))
    .unwrap();
    let stored = spaces.stored(at).unwrap();
    assert_eq!(
        (stored.name.as_str(), stored.label()),
        ("billing", "Billing")
    );
    assert_eq!(stored.issue, "PROJ-7");
}

#[test]
fn a_later_issue_changes_the_name_s_number_unless_renamed() {
    let mut spaces = recalled(2);
    let at = (spaces.new_space(
        &linked("Login", ""),
        Member::at(Path::new("/a")),
        1,
        &no_session,
    ))
    .unwrap();
    let said = spaces.set_issue(at, &Issue::parse("#12"), 2).unwrap();
    assert_eq!(said, "Login #12");
    assert_eq!(spaces.stored(at).unwrap().name, "login", "the slug stays");
    let said = spaces
        .set_issue(at, &Issue::parse("acme/web#13"), 3)
        .unwrap();
    assert_eq!(said, "Login #13");
    let said = spaces.set_issue(at, &Issue::parse(""), 4).unwrap();
    assert_eq!(said, "Login");
    assert_eq!(spaces.stored(at).unwrap().issue, "");

    // Renamed since: its name stays.
    spaces.set_issue(at, &Issue::parse("#14"), 5).unwrap();
    spaces.rename(at, "Sign-in", 6).unwrap();
    let said = spaces.set_issue(at, &Issue::parse("#15"), 7).unwrap();
    assert_eq!(said, "Sign-in");
    assert_eq!(spaces.stored(at).unwrap().issue, "#15");
}
