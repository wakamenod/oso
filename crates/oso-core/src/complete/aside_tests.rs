//! Tests of a candidate's aside, a text in a column of its own that input matches as it matches
//! the text: a session's repository in `space-session-switch` (ADR 0332).
//!
//! Must not depend on: `editor` or `minibuffer`; these run on strings alone.

use super::{Candidate, Query};

fn session(name: &str, repository: &str) -> Candidate {
    Candidate::new(name, "", "done · Fixed the parser")
        .with_aside(repository)
        .also_matching(format!("*claude: {name}*"))
}

fn matches(typed: &str, candidate: &Candidate) -> bool {
    Query::parse(typed).matches(candidate)
}

#[test]
fn each_word_is_found_in_the_text_or_the_aside() {
    let parser = session("rain-parser", "weather");
    let chart = session("rain-chart", "weather-site");
    assert_eq!(parser.aside(), Some("weather"));
    for typed in ["rain", "weather", "we rain", "rain we", "^wea", "~wthr"] {
        assert!(matches(typed, &parser), "{typed}");
    }
    assert!(matches("site", &chart) && !matches("site", &parser));
    // Not a word that runs across the two.
    assert!(!matches("parserweather", &parser));
    // A word that must not match is in neither.
    assert!(!matches("!site", &chart) && matches("!site", &parser));
    // Nor does its buffer's name let it through.
    assert!(!matches("claude !site", &chart) && matches("claude !site", &parser));
    assert!(matches("claude site", &chart));
    assert!(!matches("!rain", &parser));
    // `&` matches the annotation alone, as before.
    assert!(matches("&parser", &parser) && !matches("&weather", &parser));
    // The buffer's name still picks it, and a copy keeps the aside.
    assert!(matches("*claude: rain-parser*", &parser));
    assert!(matches("we rain", &parser.duplicate()));
}

#[test]
fn what_matched_in_the_aside_is_found_apart_from_the_text() {
    let chart = session("rain-chart", "weather-site");
    let query = Query::parse("site rain");
    let mut found = Vec::new();
    query.highlights(&chart, &mut found);
    assert_eq!((found.len(), found.first()), (1, Some(&(0..4))));
    query.aside_highlights(&chart, &mut found);
    assert_eq!((found.len(), found.first()), (1, Some(&(8..12))));
    // A candidate with none finds nothing there.
    query.aside_highlights(&Candidate::new("rain", "", ""), &mut found);
    assert!(found.is_empty());
}

#[test]
fn a_narrowing_query_matches_the_aside_too_and_an_empty_one_adds_nothing() {
    let parser = session("rain-parser", "weather");
    assert!(Query::parse("we rain").matches_after(&parser, &Query::parse("we")));
    assert!(!Query::parse("we site").matches_after(&parser, &Query::parse("we")));
    let plain = Candidate::new("rain", "", "").with_aside("");
    assert_eq!(plain.aside(), None);
}
