//! Tests of where the parts of a row that picks a file or a buffer go, at every width
//! (ADR 0330).
//!
//! Must not depend on: `editor`, `command` or `keymap`; these place text in cells.

use std::sync::Arc;

use super::{PickedRows, Tone};
use crate::complete::{Candidate, Candidates, Picked, Query};
use crate::minibuffer::{CUT, cells_of, cut_middle};

/// The row of `candidate` in a list of it alone, `columns` cells wide, and what of it is in the
/// match's tone.
fn row(candidate: Candidate, input: &str, columns: usize) -> (String, String) {
    let candidates = Candidates::in_given_order(Arc::from([candidate]));
    let rows = PickedRows::of(&candidates, 18, columns).unwrap();
    let query = Query::parse(input);
    let pieces = rows.pieces(candidates.get(0).unwrap(), &query).unwrap();
    let (mut text, mut lit) = (String::new(), String::new());
    for piece in pieces {
        let used = cells_of(&text);
        assert!(piece.column >= used, "{text:?} then {piece:?}");
        text.push_str(&" ".repeat(piece.column - used));
        text.push_str(piece.text);
        if piece.tone == Tone::Match {
            lit.push_str(piece.text);
        }
    }
    assert!(cells_of(&text) <= columns, "{text:?} in {columns}");
    (text, lit)
}

fn drawn(candidate: Candidate, columns: usize) -> String {
    row(candidate, "", columns).0
}

fn buffer(name: &str, place: &str) -> Candidate {
    Candidate::picked(name, "Rust", Picked::fact(place))
}

#[test]
fn facts_share_a_column_after_the_longest_name_and_its_state() {
    let modified = Picked::fact("weather/src/forecast").with_state("●");
    let candidates = Candidates::in_given_order(Arc::from([
        Candidate::picked("parser.rs", "", modified),
        buffer("todo.md", "~/notes"),
    ]));
    let rows = PickedRows::of(&candidates, 18, 56).unwrap();
    let columns = |place: usize| -> Vec<(usize, String)> {
        let candidate = candidates.get(place).unwrap();
        let pieces = rows.pieces(candidate, &Query::default()).unwrap();
        pieces
            .iter()
            .map(|piece| (piece.column, piece.text.to_owned()))
            .collect()
    };
    let at = |column: usize, text: &str| (column, text.to_owned());
    assert_eq!(
        columns(0),
        [
            at(0, "parser.rs"),
            at(10, "●"),
            at(13, "weather/src/forecast")
        ]
    );
    assert_eq!(columns(1), [at(0, "todo.md"), at(13, "~/notes")]);
    // Another list's rows are placed as they were (ADR 0076).
    let other = Candidates::in_given_order(Arc::from([Candidate::new("undo", "C-z", "Undo")]));
    assert!(PickedRows::of(&other, 18, 56).is_none());
}

#[test]
fn a_narrow_row_cuts_the_place_in_its_middle_then_the_name() {
    let place = "atlas/crates/renderer/src/tiles/projection/web_mercator/tests";
    let long = || buffer("antimeridian_crossing.rs", place);
    assert_eq!(
        drawn(long(), 56),
        "antimeridian_crossing.rs  atlas/crates/re…mercator/tests"
    );
    assert_eq!(
        drawn(long(), 42),
        "antimeridian_crossing.rs  atlas/cr…r/tests"
    );
    assert_eq!(drawn(long(), 36), "antimerid…ssing.rs  atlas/cr…r/tests");
}

#[test]
fn a_long_name_in_wide_characters_leaves_its_place_and_its_end() {
    let name = "二〇二六年度気象観測計画の見直しに関する打ち合わせの議事録と次回までの宿題.md";
    assert!(cells_of(name) > 56);
    let text = drawn(buffer(name, "weather/議事録"), 56);
    assert!(
        text.starts_with("二〇二六年度") && text.contains(CUT),
        "{text:?}"
    );
    assert!(text.ends_with(".md  weather/議事録"), "{text:?}");
}

#[test]
fn what_decides_something_is_never_cut_for_a_name_or_a_place() {
    let page = || {
        let name = "*web: a-host-with-a-very-long-name.weather.printer.example*";
        let picked = Picked::fact("web page")
            .with_state("●")
            .with_word("not secure");
        Candidate::picked(name, "Page  web page", picked).saying("may hold secrets")
    };
    for columns in 40..120 {
        let text = drawn(page(), columns);
        assert!(text.contains(" ●  "), "{columns}: {text:?}");
        assert!(
            text.ends_with(" · not secure · may hold secrets"),
            "{columns}: {text:?}"
        );
    }
}

#[test]
fn a_site_in_a_name_shows_whole_or_not_at_all_at_every_width() {
    const SITE: &str = "bank.example.evil.example";
    let name = format!("*web: {SITE}*<2>");
    let page = || {
        let picked = Picked::fact("web page").with_word("not secure");
        Candidate::picked(name.as_str(), "", picked)
    };
    for columns in 0..80 {
        let (text, lit) = row(page(), "evil", columns);
        let whole = text.contains(SITE);
        assert!(
            whole || !text.contains("bank") && !text.contains("evil"),
            "{text:?}"
        );
        if columns >= 40 {
            assert!(
                whole || text.starts_with("*web: …*<2>"),
                "{columns}: {text:?}"
            );
            assert_eq!(lit, if whole { "evil" } else { CUT });
            // As a header of as many cells says it.
            let shown = text.split("  ").next().unwrap();
            let cut = cut_middle(&name, cells_of(shown));
            let header = cut.map(|(start, end)| format!("{start}{CUT}{end}"));
            assert_eq!(shown, header.as_ref().unwrap_or(&name));
        }
    }
    assert!(drawn(page(), 58).contains(SITE));
}

#[test]
fn open_goes_before_the_place_is_cut_unless_it_is_what_matched() {
    let recent = || {
        let picked = Picked::place(7).with_word_giving_way("open");
        Candidate::picked("~/work/weather/src/forecast/parser.rs", "", picked)
    };
    assert_eq!(
        drawn(recent(), 60),
        "parser.rs  weather/src/forecast · open"
    );
    assert_eq!(
        drawn(recent(), 38),
        "parser.rs  weather/src/forecast · open"
    );
    assert_eq!(drawn(recent(), 37), "parser.rs  weather/src/forecast");
    let (text, lit) = row(recent(), "&open", 37);
    assert_eq!(
        (text.as_str(), lit.as_str()),
        ("parser.rs  weather/s…/forecast · open", "open")
    );
}

/// A file's row: its age, and its size in the third column.
fn file(name: &str, age: &str, size: &str) -> Candidate {
    Candidate::picked(name, "", Picked::fact(age).whole().with_third(size))
}

/// The rows of `candidates` in one list of `columns` cells.
fn rows(candidates: Vec<Candidate>, columns: usize) -> Vec<String> {
    let candidates = Candidates::in_given_order(candidates.into());
    let rows = PickedRows::of(&candidates, 18, columns).unwrap();
    (candidates.shown(18))
        .map(|(_, candidate)| {
            let mut text = String::new();
            for piece in rows.pieces(candidate, &Query::default()).unwrap() {
                text.push_str(&" ".repeat(piece.column - cells_of(&text)));
                text.push_str(piece.text);
            }
            assert!(cells_of(&text) <= columns, "{text:?} in {columns}");
            text
        })
        .collect()
}

#[test]
fn sizes_end_in_a_third_column_which_a_row_without_one_runs_past() {
    let leads = "→ ../../shared/stations/of/the/north";
    let list = || {
        vec![
            Candidate::named("src/", ""),
            Candidate::picked(
                "LICENSE",
                "",
                Picked::fact("1 year ago")
                    .whole()
                    .with_state("%")
                    .with_third("1.0k"),
            ),
            file("build.sh", "2 months ago", "10"),
            Candidate::picked("stations/", "", Picked::fact(leads)),
        ]
    };
    assert_eq!(
        rows(list(), 60),
        [
            "src/",
            "LICENSE %  1 year ago    1.0k",
            "build.sh   2 months ago    10",
            "stations/  → ../../shared/stations/of/the/north",
        ]
    );
    // The column goes from every row where it would cut the ages, and not before.
    assert_eq!(rows(list(), 29)[1..3], rows(list(), 60)[1..3]);
    assert_eq!(rows(list(), 28)[2], "build.sh   2 months ago");
}

#[test]
fn a_long_name_loses_its_size_then_its_age_before_it_is_cut() {
    let list = || {
        vec![
            file("the-minutes-of-the-meeting.md", "3 days ago", "1.5k"),
            file("a.md", "now", "12"),
        ]
    };
    let at = |columns| rows(list(), columns).swap_remove(0);
    assert_eq!(at(60), "the-minutes-of-the-meeting.md  3 days ago  1.5k");
    assert_eq!(at(46), "the-minutes-of-the-meeting.md  3 days ago");
    assert_eq!(at(40), "the-minutes-of-the-meeting.md");
    assert_eq!(at(29), "the-minutes-of-the-meeting.md");
    assert_eq!(at(24), "the-minutes-…-meeting.md");
    // What the age and the size say is not given up for a directory that tells rows apart.
    let found = Picked::fact("Desktop/notes/").with_third("3 days ago  1.5k");
    let found = || {
        vec![Candidate::picked(
            "todo.md",
            "Desktop/notes/",
            found.clone(),
        )]
    };
    assert_eq!(
        rows(found(), 60),
        ["todo.md  Desktop/notes/  3 days ago  1.5k"]
    );
    assert_eq!(rows(found(), 30), ["todo.md  Desktop/notes/"]);
}

#[test]
fn a_path_and_a_name_with_a_fact_need_no_parts_of_their_own() {
    let path = || Candidate::path("src/forecast/mod.rs");
    assert_eq!(drawn(path(), 60), "mod.rs  src/forecast");
    assert_eq!(drawn(Candidate::path("LICENSE"), 60), "LICENSE");
    assert_eq!(
        drawn(Candidate::path("LICENSE-of-the-fonts.txt"), 12),
        "LICENS…s.txt"
    );
    assert_eq!(
        row(path(), "cast/mod", 60),
        ("mod.rs  src/forecast/".into(), "modcast/".into())
    );
    let named = || Candidate::named("a.txt", "Desktop/");
    assert_eq!(drawn(named(), 60), "a.txt  Desktop/");
    assert_eq!(row(named(), "&desk", 60).1, "Desk");
    // Each still says what it is told to as well.
    let secret = path().saying("may hold secrets");
    assert_eq!(drawn(secret, 60), "mod.rs  src/forecast · may hold secrets");
}

#[test]
fn a_cut_with_a_match_under_it_is_in_the_matchs_tone() {
    let place = "atlas/crates/renderer/src/tiles/projection/web_mercator/tests";
    let path = format!("{place}/antimeridian_crossing.rs");
    let row = |input| {
        row(
            Candidate::picked(path.as_str(), "", Picked::place(0)),
            input,
            56,
        )
        .1
    };
    assert_eq!(row("projection"), CUT);
    assert_eq!(row("crossing"), "crossing");
    assert_eq!(row("tests"), "tests");
    assert_eq!(row(""), "");
}

#[test]
fn control_and_bidi_characters_take_the_cells_of_the_escapes_drawn() {
    // The renderer draws each as an escape or a boxed label, so what follows starts past those
    // cells, and nothing moves or turns round (security.md, T3).
    let (name, to) = ("a\u{202e}b\n.md", "../\u{2066}c\r\u{1b}");
    let link = || {
        Candidate::picked(
            name,
            "",
            Picked::fact(format!("→ {to}")).with_word("missing"),
        )
    };
    let candidates = Candidates::in_given_order(vec![link()].into());
    assert!(cells_of(name) > name.chars().count() && cells_of(to) > to.chars().count());
    for columns in 0..100 {
        let rows = PickedRows::of(&candidates, 18, columns).unwrap();
        let link = link();
        let pieces = rows.pieces(&link, &Query::default()).unwrap();
        let mut end = 0;
        for piece in &pieces {
            assert!(piece.column >= end, "{columns}: {pieces:?}");
            end = piece.column + cells_of(piece.text);
        }
        assert!(end <= columns, "{columns}: {pieces:?}");
        if columns == 99 {
            assert_eq!(pieces[1].column, cells_of(name) + 2);
            assert_eq!(
                pieces
                    .iter()
                    .map(|piece| piece.text)
                    .collect::<String>()
                    .matches(to)
                    .count(),
                1
            );
        }
    }
}

proptest::proptest! {
    /// A row fits its cells at any width, and in 40 cells or more a match shows on it: what
    /// matched, or the `…` that stands for it (ADR 0330).
    #[test]
    fn prop_a_row_fits_and_shows_that_it_matched(
        path in "~/([a-z日 \u{202e}\n]{1,14}/){0,6}[a-z日·\u{202e}\u{200b}\r\t]{1,40}(\\.[a-z]{1,4})?",
        from in 0usize..30,
        input in "&?[a-z日/]{1,3}( &?[a-z]{1,2})?",
        state in proptest::sample::select(vec!["", "●", "%"]),
        word in proptest::sample::select(vec![
            "", "open", "not open", "not secure", "certificate refused · may hold secrets",
        ]),
        gives_way: bool,
        names: bool,
        third in proptest::sample::select(vec!["", "12", "3 days ago  1.5k"]),
        whole: bool,
        columns in 0usize..130,
    ) {
        let picked = if names { Picked::fact("weather/src") } else { Picked::place(from) };
        let picked = picked.with_state(state).with_third(third);
        let picked = if whole && names { picked.whole() } else { picked };
        let picked = if gives_way {
            picked.with_word_giving_way(word)
        } else {
            picked.with_word(word)
        };
        let said = if names { format!("*  Rust  {path}") } else { String::new() };
        let candidate = || Candidate::picked(path.as_str(), &said, picked.clone());
        let matches = Query::parse(&input).matches(&candidate());
        let (text, lit) = row(candidate(), &input, columns);
        if matches && columns >= 40 {
            proptest::prop_assert!(!lit.is_empty(), "{:?} in {:?}", input, text);
        }
        if columns >= 40 && !state.is_empty() {
            proptest::prop_assert!(text.contains(state), "{:?}", text);
        }
    }
}

#[test]
fn a_fact_kept_in_its_column_cuts_a_longer_name_at_its_end() {
    let age = || Picked::fact("3h").whole().in_column();
    let candidates = Candidates::in_given_order(Arc::from([
        Candidate::picked("Explain the forecast cache layout in full", "", age()),
        Candidate::picked("rain-ui", "", age()),
    ]));
    let rows = PickedRows::of(&candidates, 18, 40).unwrap();
    let drawn = |place: usize| -> Vec<(usize, String)> {
        let candidate = candidates.get(place).unwrap();
        (rows.pieces(candidate, &Query::default()).unwrap().iter())
            .map(|piece| (piece.column, piece.text.to_owned()))
            .collect()
    };
    // Both ages start at the column the rows share, halfway across; the long name ends before it.
    assert_eq!(
        drawn(0),
        [
            (0, "Explain the forec".to_owned()),
            (17, CUT.to_owned()),
            (20, "3h".to_owned())
        ]
    );
    assert_eq!(drawn(1), [(0, "rain-ui".to_owned()), (20, "3h".to_owned())]);
}
