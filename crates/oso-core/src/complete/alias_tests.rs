//! Tests of a candidate's alias, the name it is also matched by and never draws: a session's
//! buffer's name under the name `*Spaces*` gives it (ADR 0136).
//!
//! Must not depend on: `editor` or `minibuffer`; these run on strings alone.

use super::{Candidate, Query};

fn candidate(text: &str) -> Candidate {
    Candidate::new(text, "", "")
}

/// A candidate's alias is matched as its text is, never drawn nor highlighted: a session's
/// buffer's name under the name `*Spaces*` gives it (ADR 0136).
#[test]
fn an_alias_is_matched_but_neither_drawn_nor_highlighted() {
    let session = candidate("proj").also_matching("*claude: proj*");
    assert_eq!(session.text(), "proj");
    for typed in ["proj", "*claude: proj*", "claude"] {
        assert!(Query::parse(typed).matches(&session), "{typed}");
    }
    assert!(!Query::parse("other").matches(&session));
    assert!(
        !Query::parse("CLAUDE").matches(&session),
        "smart case, as for any text"
    );
    let mut lit = Vec::new();
    Query::parse("claude").highlights(&session, &mut lit);
    assert!(lit.is_empty(), "nothing of the text is lit for the alias");
    assert!(
        Query::parse("cla").matches(&session.duplicate()),
        "a copy keeps it"
    );
    // A narrowing query still matches by it.
    let before = Query::parse("cla");
    assert!(Query::parse("claude").matches_after(&session, &before));
}

/// An alias typed whole is an exact match, shown first, as a session's buffer's name picks its
/// row over another whose alias it matches as an expression (ADR 0136).
#[test]
fn an_alias_typed_whole_shows_first() {
    let items: Vec<Candidate> = vec![
        candidate("proj-2").also_matching("*claude: proj-2*"),
        candidate("proj").also_matching("*claude: proj*"),
    ];
    let matches = [0, 1];
    assert_eq!(
        super::merge::exact_in(&items, &matches, Some("*claude: proj*")),
        Some(1)
    );
    assert_eq!(
        super::merge::exact_in(&items, &matches, Some("proj")),
        Some(1)
    );
    assert_eq!(super::merge::exact_in(&items, &matches, Some("pro")), None);
}
