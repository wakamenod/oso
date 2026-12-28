//! The tests of a review's filter: every word must match, by path or comment, with smart case,
//! and no `!` word may; and the files hidden by hand.
//!
//! Must not depend on: anything outside the review.

use proptest::prelude::*;

use super::*;

#[test]
fn every_word_must_match_the_path_or_a_comment() {
    let filter = Filter::new("  src  todo ").unwrap();
    assert_eq!(filter.text(), "src  todo");
    assert!(filter.matches(b"src/a.rs", &["a todo here"]));
    assert!(!filter.matches(b"src/a.rs", &["nothing"]));
    assert!(!filter.matches(b"lib/a.rs", &["todo"]));
    assert!(filter.matches(b"src/todo.rs", &[]));
    assert!(Filter::new("   ").is_none(), "no word shows every file");
    assert!(Filter::new("").is_none());
}

#[test]
fn a_word_with_an_upper_case_letter_matches_as_typed() {
    let lower = Filter::new("readme").unwrap();
    assert!(lower.matches(b"README.md", &[]));
    let upper = Filter::new("README").unwrap();
    assert!(upper.matches(b"README.md", &[]));
    assert!(!upper.matches(b"readme.md", &[]));
    assert!(!upper.matches(b"a.rs", &["see readme"]));
    // Beyond ASCII too.
    assert!(
        Filter::new("ärger")
            .unwrap()
            .matches(b"\xc3\x84rger.txt", &[])
    );
    assert!(
        !Filter::new("Ärger")
            .unwrap()
            .matches(b"\xc3\xa4rger.txt", &[])
    );
}

#[test]
fn a_path_that_is_not_utf_8_is_matched_by_what_it_says() {
    let filter = Filter::new("caf").unwrap();
    assert!(filter.matches(b"caf\xe9.txt", &[]));
    assert!(!Filter::new("café").unwrap().matches(b"caf\xe9.txt", &[]));
}

#[test]
fn a_long_text_is_cut_at_a_character() {
    let long = "é".repeat(MAX_FILTER_BYTES);
    let filter = Filter::new(&long).unwrap();
    assert!(filter.text().len() <= MAX_FILTER_BYTES);
    assert!(filter.text().chars().all(|c| c == 'é'));
}

proptest! {
    /// The filter agrees with a plain reading of its rule.
    #[test]
    fn the_filter_is_the_rule(
        words in proptest::collection::vec("!?[a-cA-C]{1,2}", 1..4),
        path in "[a-cA-C/]{0,8}",
        comments in proptest::collection::vec("[a-cA-C ]{0,8}", 0..3),
    ) {
        let filter = Filter::new(&words.join(" ")).unwrap();
        let comments: Vec<&str> = comments.iter().map(String::as_str).collect();
        let found = |word: &str| {
            let found = |text: &str| if word.chars().any(char::is_uppercase) {
                text.contains(word)
            } else {
                text.to_lowercase().contains(&word.to_lowercase())
            };
            found(&path) || comments.iter().any(|comment| found(comment))
        };
        let expected = words.iter().all(|word| match word.strip_prefix('!') {
            Some(out) => !found(out),
            None => found(word),
        });
        prop_assert_eq!(filter.matches(path.as_bytes(), &comments), expected);
    }
}

#[test]
fn a_word_after_a_bang_leaves_out_the_files_it_matches() {
    let filter = Filter::new("src !test").unwrap();
    assert!(filter.matches(b"src/a.rs", &["fine"]));
    assert!(!filter.matches(b"src/a_test.rs", &[]), "by the path");
    assert!(
        !filter.matches(b"src/a.rs", &["needs a test"]),
        "by a comment"
    );
    assert!(!filter.matches(b"lib/a.rs", &[]), "`src` must still match");
    // Alone, it shows every file it does not match.
    let out = Filter::new("!test").unwrap();
    assert!(out.matches(b"a.rs", &[]));
    assert!(!out.matches(b"tests/a.rs", &[]));
    assert_eq!(out.text(), "!test");
    // A second `!` is a literal one.
    let bang = Filter::new("!!x").unwrap();
    assert!(!bang.matches(b"a!x.rs", &[]));
    assert!(bang.matches(b"x.rs", &[]));
}

#[test]
fn a_bang_word_has_smart_case_and_a_bare_bang_is_no_word() {
    let lower = Filter::new("!readme").unwrap();
    assert!(!lower.matches(b"README.md", &[]));
    let upper = Filter::new("!README").unwrap();
    assert!(!upper.matches(b"README.md", &[]));
    assert!(upper.matches(b"readme.md", &[]));
    assert!(Filter::new("!").is_none(), "a bare `!` is no word");
    assert!(Filter::new(" ! ! ").is_none());
    let filter = Filter::new("a ! b").unwrap();
    assert!(
        filter.matches(b"a/b", &[]),
        "the bare `!` leaves nothing out"
    );
    assert!(!filter.matches(b"a", &[]));
    // A bare `!` counts toward no word's limit.
    let many: Vec<String> = (0..MAX_WORDS).map(|n| format!("w{n}")).collect();
    let text = format!("! {} !w0", many.join(" "));
    let filter = Filter::new(&text).unwrap();
    assert!(filter.matches(many.join("/").as_bytes(), &[]), "{text}");
}

#[test]
fn hidden_files_toggle_and_keep_to_their_limits() {
    let mut hidden = Hidden::default();
    assert!(hidden.is_empty());
    assert_eq!(hidden.toggle(b"b.rs"), Some(true));
    assert_eq!(hidden.toggle(b"a.rs"), Some(true));
    assert!(hidden.contains(b"a.rs"));
    let kept = hidden.clone();
    assert_eq!(hidden.toggle(b"a.rs"), Some(false));
    assert!(!hidden.contains(b"a.rs"));
    assert!(kept.contains(b"a.rs"), "a clone keeps its paths");
    assert_ne!(kept, hidden);
    assert_eq!(hidden.len(), 1);
    let paths: Vec<&[u8]> = kept.iter().collect();
    assert_eq!(paths, [b"a.rs".as_slice(), b"b.rs"]);
    // The count's limit.
    let mut full = Hidden::new((0..MAX_HIDDEN + 3).map(|n| format!("{n}").into_bytes().into()));
    assert_eq!(full.len(), MAX_HIDDEN);
    assert_eq!(full.toggle(b"more"), None);
    assert!(!full.contains(b"more"));
    assert_eq!(
        full.toggle(b"0"),
        Some(false),
        "showing one again is never refused"
    );
    // The bytes' limit.
    let long = vec![b'x'; MAX_HIDDEN_BYTES - 1];
    let mut wide = Hidden::new([long.clone().into(), long.into(), Box::from(*b"yy")]);
    assert_eq!(wide.len(), 1, "the same path once, and none past the bytes");
    assert_eq!(wide.toggle(b"yy"), None);
    assert_eq!(wide.toggle(b"y"), Some(true));
}

#[test]
fn a_word_is_a_literal_and_words_past_the_most_are_left_out() {
    let filter = Filter::new("a.b (x").unwrap();
    assert!(filter.matches(b"a.b/(x", &[]));
    assert!(!filter.matches(b"a.b", &[]), "both words must match");
    assert!(!filter.matches(b"axb/(x", &[]), "`.` stands for itself");
    let many: Vec<String> = (0..MAX_WORDS + 5).map(|n| format!("w{n}")).collect();
    let filter = Filter::new(&many.join(" ")).unwrap();
    let kept = many[..MAX_WORDS].join("/");
    assert!(
        filter.matches(kept.as_bytes(), &[]),
        "the words after are left out"
    );
    assert_eq!(filter.text(), many.join(" "), "the text stays as typed");
}

#[test]
fn found_says_where_each_word_is_and_never_a_word_after_a_bang() {
    let filter = Filter::new("har みなと !map").unwrap();
    let text = "Harbour みなと map har";
    let found: Vec<&str> = filter.found(text).map(|at| &text[at]).collect();
    assert_eq!(found, ["Har", "har", "みなと"]);
    assert_eq!(filter.found("nothing").count(), 0);
}
