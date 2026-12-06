//! Tests of what Org hides of its lines (ADR 0244, 2), line by line, as Emacs was seen to show
//! them; the editor's corpus checks whole files.
//!
//! Must not depend on: the editor or the display map.

use super::{Hiding, LINE_LIMIT, Line, conceals, joins, link_target_at};

const ALL: Hiding = Hiding {
    emphasis: true,
    links: true,
    keywords: true,
};

/// What `lines` show, none protected, under `hiding`.
fn shown_as(lines: &[&str], hiding: Hiding) -> Vec<String> {
    let read: Vec<Line<'_>> = lines
        .iter()
        .map(|&text| Line {
            text,
            protected: false,
        })
        .collect();
    shown_lines(&read, hiding)
}

fn shown_lines(lines: &[Line<'_>], hiding: Hiding) -> Vec<String> {
    conceals(lines, hiding)
        .iter()
        .zip(lines)
        .map(|(hidden, line)| {
            let mut shown = String::new();
            let mut at = 0;
            for range in hidden {
                assert!(at <= range.start && range.start < range.end, "{hidden:?}");
                shown.push_str(&line.text[at..range.start]);
                at = range.end;
            }
            shown.push_str(&line.text[at..]);
            shown
        })
        .collect()
}

fn shown(lines: &[&str]) -> Vec<String> {
    shown_as(lines, ALL)
}

#[test]
fn emphasis_hides_its_markers_and_one_inside_another_too() {
    assert_eq!(
        shown(&["Plain *bold*, /italic/, _u_, =verb=, ~code~ and +strike+."]),
        ["Plain bold, italic, u, verb, code and strike."]
    );
    // `/` after `*` opens nothing, as in Emacs; a span inside another hides its markers.
    assert_eq!(
        shown(&["Nested */bi/* and *bold =verb= bold*."]),
        ["Nested /bi/ and bold verb bold."]
    );
    // Inside verbatim and code, emphasis hides as Emacs finds it anew; links show as typed.
    assert_eq!(
        shown(&["Inside =verbatim *in* here= and ~[[t][d]]~ and =*x*= and a*b*c."]),
        ["Inside verbatim in here and [[t][d]] and *x* and a*b*c."]
    );
}

#[test]
fn a_bracket_link_shows_its_description_or_its_target_and_a_plain_one_as_typed() {
    assert_eq!(
        shown(&["A [[t]] and [[t][desc]] and [[f][*b* d]] and https://x.org/y."]),
        ["A t and desc and *b* d and https://x.org/y."]
    );
    assert_eq!(
        shown(&["*bold [[t][link]] bold* and *[[t][d]]*"]),
        ["bold link bold and d"]
    );
}

#[test]
fn a_span_goes_on_to_the_next_line_once_and_not_into_a_heading_or_a_table() {
    assert_eq!(
        shown(&["Starts *one", "two* and /d/ here."]),
        ["Starts one", "two and d here."]
    );
    assert_eq!(shown(&["x *b", "/c/ d* e"]), ["x b", "c d e"]);
    assert_eq!(
        shown(&["Three *lines", "of", "text* no."]),
        ["Three *lines", "of", "text* no."]
    );
    assert_eq!(
        shown(&["Next *open", "* Heading *close*"]),
        ["Next *open", "* Heading close"]
    );
    assert_eq!(
        shown(&["- item *open", "  continued* item"]),
        ["- item open", "  continued item"]
    );
    assert_eq!(
        shown(&["| cell *a | b", "| c* | d |"]),
        ["| cell *a | b", "| c* | d |"]
    );
}

#[test]
fn where_org_hides_and_where_it_does_not() {
    assert_eq!(
        shown(&[
            "** TODO Task *bold* :tag:",
            "| *a* | [[t][c]] | *b | c* |",
            "|----+----+----|",
            ": fixed *not* [[t][d]]",
            "# comment *not* [[t][link]]",
            ":ID: *prop*",
            ":PROPERTIES:",
            "#+begin_quote",
        ]),
        [
            "** TODO Task bold :tag:",
            "| a | c | *b | c* |",
            "|----+----+----|",
            ": fixed *not* [[t][d]]",
            "# comment *not* link",
            ":ID: prop",
            ":PROPERTIES:",
            "#+begin_quote",
        ]
    );
    let protected = Line {
        text: "x = \"*not*\" [[t][d]]",
        protected: true,
    };
    let heading = Line {
        text: "* After *x*",
        protected: true,
    };
    assert_eq!(
        shown_lines(&[protected, heading], ALL),
        ["x = \"*not*\" [[t][d]]", "* After x"]
    );
}

#[test]
fn keywords_hide_their_hash_and_the_documents_info_its_markup() {
    assert_eq!(
        shown(&[
            "#+title: A *bold* [[t][link]]",
            "  #+AUTHOR: *me*",
            "#+caption: A *caption* [[t][link]]",
            "#+RESULTS:",
            "#+begin_src",
        ]),
        [
            "title: A bold link",
            "  AUTHOR: me",
            "caption: A *caption* [[t][link]]",
            "RESULTS:",
            "#+begin_src",
        ]
    );
    let plain = Hiding {
        keywords: false,
        ..ALL
    };
    assert_eq!(
        shown_as(&["#+title: A *bold*", "#+name: x"], plain),
        ["#+title: A bold", "#+name: x"]
    );
}

#[test]
fn each_setting_hides_only_its_own() {
    let line = ["#+title: x", "A *b* [[t][d]]"];
    let emphasis = Hiding {
        emphasis: true,
        ..Hiding::default()
    };
    assert_eq!(shown_as(&line, emphasis), ["#+title: x", "A b [[t][d]]"]);
    let links = Hiding {
        links: true,
        ..Hiding::default()
    };
    assert_eq!(shown_as(&line, links), ["#+title: x", "A *b* d"]);
    assert_eq!(shown_as(&line, Hiding::default()), line);
}

#[test]
fn a_line_past_the_limit_hides_nothing_and_takes_no_span() {
    let long = format!("*a* {}", "x".repeat(LINE_LIMIT));
    let lines = [long.as_str(), "b*"];
    assert_eq!(shown(&lines), [long.clone(), "b*".to_owned()]);
    assert!(!joins(Line {
        text: &long,
        protected: false
    }));
}

#[test]
fn what_joins_is_text_and_items_with_something_on_them() {
    let joining = |text| {
        joins(Line {
            text,
            protected: false,
        })
    };
    assert!(joining("text"));
    assert!(joining("- item"));
    assert!(!joining(""));
    assert!(!joining("* Heading"));
    assert!(!joining("| a |"));
    assert!(!joining(":ID: x"));
    assert!(!joining("#+title: x"));
    assert!(!joins(Line {
        text: "text",
        protected: true
    }));
}

/// The target of the link at each place of `text` read as a line, none protected: the target's
/// text where there is a link, `-` where there is none.
fn targets(text: &str, protected: bool) -> Vec<String> {
    (0..=text.len())
        .map(|at| {
            let line = Line { text, protected };
            link_target_at(line, at).map_or("-".to_owned(), |range| text[range].to_owned())
        })
        .collect()
}

#[test]
fn the_link_at_a_place_is_any_link_org_reads_there_from_its_first_byte_to_its_last() {
    let text = "a [[t][d]] [[u]] b";
    let found = targets(text, false);
    assert_eq!(found[1], "-");
    assert!(found[2..10].iter().all(|target| target == "t"), "{found:?}");
    assert_eq!(found[10], "-", "past its last byte");
    assert!(
        found[11..16].iter().all(|target| target == "u"),
        "{found:?}"
    );
    assert_eq!(found[16], "-");
    // A plain address, a link in emphasis, a comment's and a title's.
    for (line, at, target) in [
        ("see https://example.com/a now", 6, "https://example.com/a"),
        ("*bold [[file:x.org][x]]*", 8, "file:x.org"),
        ("# a comment [[*Heading]]", 14, "*Heading"),
        ("#+title: [[t][d]]", 11, "t"),
        ("** H [[t][d]]", 7, "t"),
        ("| [[t][d]] |", 3, "t"),
    ] {
        let line_of = Line {
            text: line,
            protected: false,
        };
        let found = link_target_at(line_of, at).map(|range| &line[range]);
        assert_eq!(found, Some(target), "{line:?}");
    }
}

#[test]
fn no_link_is_read_in_code_a_protected_block_another_keyword_or_a_long_line() {
    for (line, at) in [
        ("~[[t][d]]~", 3),
        ("=[[t][d]]=", 3),
        ("#+link: [[t][d]]", 10),
        (": [[t][d]]", 4),
    ] {
        let line_of = Line {
            text: line,
            protected: false,
        };
        assert_eq!(link_target_at(line_of, at), None, "{line:?}");
    }
    assert!(targets("[[t][d]]", true).iter().all(|target| target == "-"));
    let long = format!("[[t][d]]{}", "x".repeat(LINE_LIMIT));
    let line = Line {
        text: &long,
        protected: false,
    };
    assert_eq!(link_target_at(line, 2), None);
}
