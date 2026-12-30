//! Tests of an item's lines as they go in: their indentation, and the stops that move with them.
//!
//! Must not depend on: the editor; these call the function alone.

use super::*;
use crate::indent::Style;

fn spaces(size: u32) -> Settings {
    Settings::new(size, Style::Spaces, 8).unwrap()
}

/// `marked` indented past `column`, with a `|` at each stop before and after.
fn shown(marked: &str, column: usize, settings: Settings) -> String {
    let mut stops: Places = Vec::new();
    for (index, _) in marked.match_indices('|') {
        let at = index - stops.len();
        stops.push(std::iter::once(at..at).collect());
    }
    let text = marked.replace('|', "");
    let (mut out, moved) = indented(&text, &stops, (column, settings, false)).unwrap();
    for place in moved.concat().iter().rev() {
        assert_eq!(place.start, place.end);
        out.insert(place.start, '|');
    }
    out
}

#[test]
fn the_lines_after_the_first_take_the_line_s_indentation_and_a_tab_is_a_level() {
    for (marked, column, after) in [
        ("while (|) {\n|\n}", 4, "while (|) {\n    |\n    }"),
        ("a\n\tb|\n\t\tc\n  d", 2, "a\n      b|\n          c\n    d"),
        ("a\n\n \nb", 4, "a\n\n\n    b"),
        ("a|\n|", 4, "a|\n    |"),
        ("a\n", 4, "a\n"),
        ("|a\n \t|b", 0, "|a\n     |b"),
        ("日|\n日|", 1, "日|\n 日|"),
    ] {
        assert_eq!(shown(marked, column, spaces(4)), after, "{marked:?}");
    }
    let tabs = Settings::new(4, Style::Tabs, 4).unwrap();
    assert_eq!(shown("a {\n\t|\n}", 4, tabs), "a {\n\t\t|\n\t}");
}

#[test]
fn a_stop_with_text_over_lines_keeps_all_of_it() {
    let text = "a(\n\tb\n)";
    let stops: Places = vec![std::iter::once(2..5).collect()];
    let (out, moved) = indented(text, &stops, (2, spaces(4), false)).unwrap();
    assert_eq!(out, "a(\n      b\n  )");
    assert_eq!(&out[moved[0][0].clone()], "\n      b");
}

#[test]
fn one_line_or_more_than_the_bound_goes_in_as_it_is() {
    assert!(indented("while () {}", &[], (4, spaces(4), false)).is_none());
    // Each line but the first takes 8 blanks, a letter and a break.
    let lines = (INDENTED_BYTES_MAX - 2) / 10;
    let rest = INDENTED_BYTES_MAX - 2 - 10 * lines;
    let text = |more: usize| format!("{}\n{}", "a".repeat(1 + rest + more), "b\n".repeat(lines));
    let (out, _) = indented(&text(0), &[], (8, spaces(4), false)).unwrap();
    assert_eq!(out.len(), INDENTED_BYTES_MAX, "at the bound");
    assert!(
        indented(&text(1), &[], (8, spaces(4), false)).is_none(),
        "past it"
    );
}

#[test]
fn a_blank_line_that_is_indented_later_has_no_blanks_until_then() {
    let stops: Places = vec![std::iter::once(5..5).collect()];
    let (out, moved) = indented("a {\n\t\n}\n", &stops, (4, spaces(4), true)).unwrap();
    assert_eq!(out, "a {\n\n    }\n");
    assert_eq!(moved, [std::iter::once(4..4).collect::<Vec<_>>()]);
}

/// `marked` indented past column 2 by levels of 4, each stop of it between `«` and `»`.
fn with_texts(marked: &str, later: bool) -> String {
    let (mut text, mut stops) = (String::new(), Places::new());
    for part in marked.split('«') {
        let (stop, rest) = part.split_once('»').unwrap_or(("", part));
        if part.contains('»') {
            stops.push(std::iter::once(text.len()..text.len() + stop.len()).collect());
        }
        text.push_str(stop);
        text.push_str(rest);
    }
    let (mut out, moved) = indented(&text, &stops, (2, spaces(4), later)).unwrap();
    for place in moved.concat().iter().rev() {
        out.insert(place.end, '»');
        out.insert(place.start, '«');
    }
    out
}

#[test]
fn a_body_s_text_with_no_indentation_goes_one_level_in() {
    for (marked, after) in [
        (
            "do {\n«body»\n}while («»)",
            "do {\n      «body»\n  }while («»)",
        ),
        (
            "try {\n«a»\n} catch («b») {\n«c»\n}",
            "try {\n      «a»\n  } catch («b») {\n      «c»\n  }",
        ),
        ("do { \n«body» \n}", "do { \n      «body» \n  }"),
        ("do {\n«body»", "do {\n      «body»"),
    ] {
        assert_eq!(with_texts(marked, true), after, "{marked:?}");
    }
    // Where no line is indented as the cursor comes, none is here.
    assert_eq!(with_texts("do {\n«body»\n}", false), "do {\n  «body»\n  }");
}

#[test]
fn a_line_that_is_no_body_s_text_stays_where_the_server_put_it() {
    for (marked, after) in [
        // A label, a directive, a closer and plain text, with a stop or without.
        ("a {\n«case»:\n}", "a {\n  «case»:\n  }"),
        ("a {\npublic:\n}", "a {\n  public:\n  }"),
        ("a {\n#if «x»\n}", "a {\n  #if «x»\n  }"),
        ("a {\n#endif\n}", "a {\n  #endif\n  }"),
        ("a {\n}«»", "a {\n  }«»"),
        ("a {\n} «b»", "a {\n  } «b»"),
        // Its own indentation.
        ("a {\n  «b»\n}", "a {\n    «b»\n  }"),
        ("a {\n\t«b»\n}", "a {\n      «b»\n  }"),
        // Not right after a `{`.
        ("a\n«b»\n}", "a\n  «b»\n  }"),
        ("a {\nb\n«c»\n}", "a {\n  b\n  «c»\n  }"),
        ("a {\n\n«c»\n}", "a {\n\n  «c»\n  }"),
        // An empty one, which the cursor's coming indents.
        ("a {\n«»\n}", "a {\n«»\n  }"),
    ] {
        assert_eq!(with_texts(marked, true), after, "{marked:?}");
    }
}
