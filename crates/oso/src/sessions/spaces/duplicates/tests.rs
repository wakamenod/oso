//! A space's duplicates: the same issue in an open or closed space, an open space's slug
//! but for a `-N`, and the spaces `*Spaces*` names as sharing an issue.
//!
//! Must not depend on: the app, threads or processes.

use std::path::Path;

use oso_core::buffer::Buffer;
use oso_core::editor::Editor;

use super::*;
use crate::sessions::spaces::edit::Naming;
use crate::sessions::spaces::{Member, SpaceId};

fn spaces() -> Spaces {
    let mut spaces = Spaces::default();
    let ids = (1..=6).map(|n| SpaceId::from_random([n; 16])).collect();
    spaces.recall(Vec::new(), ids, false);
    spaces
}

fn editor() -> Editor {
    Editor::with_buffer(Buffer::from_text("a.rs", "a\n"))
}

fn make(spaces: &mut Spaces, text: &str, issue: &str, root: &str) -> usize {
    let naming = Naming {
        description: text.to_owned(),
        display: text.to_owned(),
        slug: text.to_owned(),
        issue: issue.to_owned(),
    };
    (spaces.new_space(&naming, Member::at(Path::new(root)), 1, &|_| false)).unwrap()
}

#[test]
fn the_same_issue_is_a_duplicate_open_or_closed() {
    let mut spaces = spaces();
    let login = make(&mut spaces, "Login", "acme/web#12", "/a");
    let found = spaces.duplicate_of("https://github.com/acme/web/issues/12", Some("other"), None);
    let found = found.expect("the same issue");
    assert_eq!(
        (found.label.as_str(), found.open, found.why),
        ("Login #12", true, Why::Issue)
    );
    assert_eq!(found.state(), "open");
    assert_eq!(
        spaces.duplicate_of("acme/web#13", Some("other"), None),
        None
    );
    assert_eq!(
        spaces.duplicate_of("", Some("other"), None),
        None,
        "no issue, no duplicate by it"
    );

    spaces.archive(&mut editor(), login, 2).unwrap();
    let closed = spaces
        .duplicate_of("acme/web#12", Some("other"), None)
        .unwrap();
    assert_eq!((closed.open, closed.state()), (false, "closed"));
}

#[test]
fn an_open_slug_but_for_its_suffix_is_a_duplicate() {
    let mut spaces = spaces();
    let at = make(&mut spaces, "Fix login", "", "/a");
    assert_eq!(spaces.stored(at).unwrap().name, "fix-login");
    let found = spaces.duplicate_of("", Some("fix-login"), None).unwrap();
    assert_eq!(found.why, Why::Slug);
    assert!(spaces.duplicate_of("", Some("fix-login-3"), None).is_some());
    assert_eq!(
        spaces.duplicate_of("", Some("fix-login"), Some(at)),
        None,
        "not itself"
    );
    assert_eq!(spaces.duplicate_of("", Some("fix-logout"), None), None);
    spaces.archive(&mut editor(), at, 2).unwrap();
    assert_eq!(
        spaces.duplicate_of("", Some("fix-login"), None),
        None,
        "only an open one's slug"
    );
}

#[test]
fn a_new_space_from_words_with_none_is_compared_by_its_issue_only() {
    let mut spaces = spaces();
    make(&mut spaces, "oso", "", "/oso");
    make(&mut spaces, "Fix login", "", "/oso");
    // No ASCII word: the slug would be the repository's name, which says nothing of the work.
    assert_eq!(
        spaces.duplicate_of_new("ログイン画面を直す", "", "oso"),
        None,
        "no slug question from the repository's name"
    );
    let found = spaces.duplicate_of_new("Fix login", "", "oso").unwrap();
    assert_eq!((found.label.as_str(), found.why), ("Fix login", Why::Slug));
    let found = spaces.duplicate_of_new("oso", "", "web").unwrap();
    assert_eq!(
        found.why,
        Why::Slug,
        "words that name the repository still count"
    );

    make(&mut spaces, "Login", "acme/web#12", "/oso");
    let found = (spaces.duplicate_of_new("ログイン画面を直す", "acme/web#12", "oso")).unwrap();
    assert_eq!((found.label.as_str(), found.why), ("Login #12", Why::Issue));
    assert_eq!(
        spaces.duplicate_of_new("ログイン画面を直す", "acme/web#13", "oso"),
        None,
        "another issue's number before the repository's name is no slug either"
    );
}

#[test]
fn a_suffix_is_a_dash_and_a_number_from_two() {
    assert_eq!(unsuffixed("fix-login-2"), "fix-login");
    assert_eq!(unsuffixed("fix-login-12"), "fix-login");
    assert_eq!(unsuffixed("fix-login-1"), "fix-login-1");
    assert_eq!(unsuffixed("fix-login"), "fix-login");
    assert_eq!(unsuffixed("12"), "12");
    assert_eq!(unsuffixed("-2"), "-2");
}

#[test]
fn spaces_sharing_an_issue_name_each_other() {
    let mut spaces = spaces();
    let a = make(&mut spaces, "Login", "acme/web#12", "/a");
    let b = make(&mut spaces, "Login again", "acme/web#12", "/b");
    let c = make(&mut spaces, "Other", "PROJ-1", "/c");
    assert_eq!(spaces.sharing_issue(a), vec!["Login again #12".to_owned()]);
    assert_eq!(spaces.sharing_issue(b), vec!["Login #12".to_owned()]);
    assert!(spaces.sharing_issue(c).is_empty());
}

#[test]
fn the_question_and_the_refusal_name_the_space_and_its_state() {
    let twin = |why, open| Duplicate {
        id: SpaceId::from_random([9; 16]),
        label: "Fix login #12".into(),
        open,
        why,
    };
    assert_eq!(
        question(&twin(Why::Issue, true)),
        "Space \"Fix login #12\" already has this issue (open): y makes another, n enters it"
    );
    assert_eq!(
        question(&twin(Why::Slug, true)),
        "Space \"Fix login #12\" (open) differs from the new one's name only by a -N: y makes another, n enters it"
    );
    assert_eq!(
        refusal(&twin(Why::Issue, false)),
        "space \"Fix login #12\" (closed) already has this issue: use it, or ask the person with duplicate: true"
    );
    assert_eq!(
        refusal(&twin(Why::Slug, true)),
        "an open space \"Fix login #12\" differs from the new one's name only by a -N: use it, or ask the person with duplicate: true"
    );
    assert_eq!(
        in_question(&twin(Why::Issue, false)),
        "; a duplicate of space \"Fix login #12\" (closed)"
    );
}
