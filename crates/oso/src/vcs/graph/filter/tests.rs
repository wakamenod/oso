//! A graph's filters: what each takes and refuses, the arguments in their order with each value
//! joined to its option, a date from its day's start or end, when the graph draws one lane, the
//! badges, and what a row marks; with a property over any text.
//!
//! Must not depend on: git, the file system or the app.

use oso_core::editor::GraphFilters;
use proptest::prelude::*;

use super::{
    MAX_MARKS, MAX_VALUE, Matcher, args, badges, check_date, check_text, one_lane, searches_changes,
};

fn every() -> GraphFilters {
    GraphFilters {
        message: Some("fix".into()),
        invert: true,
        author: Some("Ada".into()),
        pickaxe: Some("needle".into()),
        diff: Some("fn .*\\(".into()),
        since: Some("2026-01-02".into()),
        until: Some("2 weeks ago".into()),
        no_merges: true,
        ignore_case: true,
    }
}

#[test]
fn a_text_is_taken_or_refused_and_nothing_clears_it() {
    assert_eq!(check_text(""), Ok(None));
    assert_eq!(check_text("   "), Ok(None));
    assert_eq!(
        check_text("-x"),
        Ok(Some("-x".into())),
        "a leading dash is a value"
    );
    assert_eq!(
        check_text(" a b "),
        Ok(Some(" a b ".into())),
        "spaces are kept"
    );
    let long = "a".repeat(MAX_VALUE);
    assert_eq!(check_text(&long), Ok(Some(long.clone())));
    assert!(check_text(&format!("{long}a")).is_err());
    for bad in [
        "a\nb",
        "a\u{1b}[31m",
        "x\0y",
        "a\tb",
        "a\u{202E}b",
        "\u{2066}a",
    ] {
        assert!(check_text(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_date_is_a_day_or_a_count_back_and_nothing_else() {
    assert_eq!(check_date(" "), Ok(None));
    assert_eq!(check_date("2026-01-02"), Ok(Some("2026-01-02".into())));
    assert_eq!(check_date(" 2024-02-29 "), Ok(Some("2024-02-29".into())));
    assert_eq!(check_date("1 day ago"), Ok(Some("1 day ago".into())));
    assert_eq!(check_date("2 Weeks AGO"), Ok(Some("2 weeks ago".into())));
    assert_eq!(check_date("3 month ago"), Ok(Some("3 months ago".into())));
    assert_eq!(check_date("10 years ago"), Ok(Some("10 years ago".into())));
    for bad in [
        "2026-02-30",
        "2025-02-29",
        "2026-1-2",
        "26-01-02",
        "2026-01-02-03",
        "yesterday",
        "last week",
        "0 days ago",
        "10000 days ago",
        "-1 days ago",
        "+1 days ago",
        "2 hours ago",
        "2 weeks",
        "2 weeks ago now",
        "2026-01-02 12:00",
    ] {
        assert!(check_date(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn each_value_is_joined_to_its_option_in_a_fixed_order() {
    assert_eq!(
        args(&GraphFilters::default()).unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(
        args(&every()).unwrap(),
        [
            "--extended-regexp",
            "--regexp-ignore-case",
            "--grep=fix",
            "--invert-grep",
            "--author=Ada",
            "-Sneedle",
            "-Gfn .*\\(",
            "--since=2026-01-02 00:00:00",
            "--until=2 weeks ago",
            "--no-merges",
        ]
    );
    let dashed = GraphFilters {
        message: Some("--output=/tmp/x".into()),
        pickaxe: Some("-x".into()),
        ..GraphFilters::default()
    };
    assert_eq!(
        args(&dashed).unwrap(),
        ["--extended-regexp", "--grep=--output=/tmp/x", "-S-x"]
    );
}

#[test]
fn a_day_goes_to_git_from_its_start_or_to_its_end() {
    let day = GraphFilters {
        since: Some("2026-01-02".into()),
        until: Some("2026-01-02".into()),
        ..GraphFilters::default()
    };
    assert_eq!(
        args(&day).unwrap(),
        ["--since=2026-01-02 00:00:00", "--until=2026-01-02 23:59:59"]
    );
}

#[test]
fn a_switch_with_nothing_to_act_on_gives_git_nothing() {
    let alone = GraphFilters {
        invert: true,
        ignore_case: true,
        ..GraphFilters::default()
    };
    assert_eq!(args(&alone).unwrap(), Vec::<String>::new());
    let pickaxe = GraphFilters {
        pickaxe: Some("x".into()),
        ignore_case: true,
        ..GraphFilters::default()
    };
    assert_eq!(args(&pickaxe).unwrap(), ["--regexp-ignore-case", "-Sx"]);
}

#[test]
fn a_value_set_past_the_checks_is_refused_before_git_sees_it() {
    for bad in [
        GraphFilters {
            message: Some("a\nb".into()),
            ..GraphFilters::default()
        },
        GraphFilters {
            author: Some(String::new()),
            ..GraphFilters::default()
        },
        GraphFilters {
            since: Some("yesterday".into()),
            ..GraphFilters::default()
        },
        GraphFilters {
            until: Some("2 Weeks ago".into()),
            ..GraphFilters::default()
        },
    ] {
        assert!(args(&bad).is_err(), "{bad:?}");
    }
}

#[test]
fn what_hides_a_commits_parents_draws_one_lane_and_dates_keep_them() {
    assert!(!one_lane(&GraphFilters::default()));
    let dates = GraphFilters {
        since: Some("2026-01-02".into()),
        until: Some("1 day ago".into()),
        ignore_case: true,
        ..GraphFilters::default()
    };
    assert!(!one_lane(&dates));
    assert!(one_lane(&every()));
    let merges = GraphFilters {
        no_merges: true,
        ..GraphFilters::default()
    };
    assert!(one_lane(&merges));
    assert!(!searches_changes(&dates));
    assert!(searches_changes(&every()));
}

#[test]
fn the_badges_name_each_filter_and_cut_a_long_value() {
    let badges_of = |filters: &GraphFilters| badges(filters);
    assert!(badges_of(&GraphFilters::default()).is_empty());
    assert_eq!(
        badges_of(&every()),
        [
            ("message not", "fix".to_owned()),
            ("author", "Ada".to_owned()),
            ("-S", "needle".to_owned()),
            ("-G", "fn .*\\(".to_owned()),
            ("since", "2026-01-02".to_owned()),
            ("until", "2 weeks ago".to_owned()),
            ("no merges", String::new()),
            ("ignore case", String::new()),
        ]
    );
    let long = GraphFilters {
        author: Some("a".repeat(50)),
        invert: true,
        ..GraphFilters::default()
    };
    let shown = badges_of(&long);
    assert_eq!(shown[0].1, format!("{}…", "a".repeat(40)));
    assert_eq!(shown[1], ("inverted", String::new()));
}

/// The range from `start` to `end`.
fn range((start, end): (usize, usize)) -> std::ops::Range<usize> {
    start..end
}

#[test]
fn a_row_marks_what_the_message_and_the_author_match() {
    let filters = GraphFilters {
        message: Some("fi[xX]".into()),
        author: Some("^Ad".into()),
        ..GraphFilters::default()
    };
    let matcher = Matcher::new(&filters);
    assert_eq!(matcher.in_subject(b"fix a fiX and FIX"), [0..3, 6..9]);
    assert_eq!(matcher.in_author(b"Ada Ad"), [(0, 2)].map(range));
    let ignoring = Matcher::new(&GraphFilters {
        ignore_case: true,
        ..filters.clone()
    });
    assert_eq!(ignoring.in_subject(b"FIX"), [(0, 3)].map(range));
    let inverted = Matcher::new(&GraphFilters {
        invert: true,
        ..filters
    });
    assert!(inverted.in_subject(b"fix").is_empty());
    assert_eq!(inverted.in_author(b"Ada"), [(0, 2)].map(range));
}

#[test]
fn a_pattern_the_regex_crate_cannot_read_marks_nothing() {
    for pattern in ["a(", "\\1", "q*"] {
        let matcher = Matcher::new(&GraphFilters {
            message: Some(pattern.into()),
            ..GraphFilters::default()
        });
        assert!(matcher.in_subject(b"a( x \\1").is_empty(), "{pattern}");
    }
    let matcher = Matcher::new(&GraphFilters {
        message: Some("a".into()),
        ..GraphFilters::default()
    });
    assert!(matcher.in_subject(b"a\xffa").is_empty(), "not UTF-8");
    assert_eq!(matcher.in_subject(&[b'a'; 100]).len(), MAX_MARKS);
}

proptest! {
    #[test]
    fn no_value_reads_as_an_option_or_holds_a_control_character(
        message in any::<String>(),
        author in any::<String>(),
        pickaxe in any::<String>(),
        since in any::<String>(),
    ) {
        // A value is set as a command sets it: only once its check takes it.
        let filters = GraphFilters {
            message: check_text(&message).ok().flatten(),
            author: check_text(&author).ok().flatten(),
            pickaxe: check_text(&pickaxe).ok().flatten(),
            since: check_date(&since).ok().flatten(),
            ..GraphFilters::default()
        };
        let words = args(&filters).unwrap();
        let options = [
            "--extended-regexp",
            "--grep=",
            "--author=",
            "-S",
            "--since=",
        ];
        for word in &words {
            prop_assert!(options.iter().any(|option| word.starts_with(option)), "{word:?}");
            prop_assert!(!word.chars().any(char::is_control), "{word:?}");
        }
        prop_assert_eq!(words.len(), usize::from(filters.message.is_some() || filters.author.is_some())
            + [&filters.message, &filters.author, &filters.pickaxe, &filters.since]
                .iter()
                .filter(|value| value.is_some())
                .count());
    }
}
