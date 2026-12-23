//! The places in files that a Flutter app's log names (ADR 0343): `package:app/main.dart:34:12`, a
//! `file:` one, or a path such as `lib/main.dart:34:12`, as a compiler's error has it.
//!
//! Must not depend on: the file system or the host; these are functions over the log's text.
//!
//! - Of a line, only its first [`MAX_LINE`] bytes are read, and one press looks at most
//!   [`MAX_LOOK`] bytes of lines through.

use std::ops::Range;

use oso_core::rope::Rope;

/// The most bytes read of a line.
const MAX_LINE: usize = 4 * 1024;
/// The most bytes of lines that one look goes through.
const MAX_LOOK: usize = 1024 * 1024;
/// What a line counts for besides its bytes.
const LINE_COST: usize = 16;
/// How a Dart file's name ends before its line.
const DART: &str = ".dart:";

/// A place in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Place {
    /// Where it is in its line.
    pub(super) range: Range<usize>,
    /// The file, as written.
    pub(super) name: String,
    /// Both from 1.
    pub(super) line: usize,
    pub(super) column: usize,
}

/// What a look for the next place comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Next {
    /// The next one is at this offset.
    At(usize),
    /// None is near: the look got as far as this offset.
    Far(usize),
    None,
}

/// The places in `line`, in order.
fn places(line: &str) -> Vec<Place> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = line[from..].find(DART) {
        let end = from + at + DART.len() - 1;
        let start = start_of(line, from, end);
        let (row, after) = number(line, end);
        let (column, after) = match row {
            Some(_) => number(line, after),
            None => (None, after),
        };
        if let Some(row) = row
            && start + DART.len() <= end
        {
            found.push(Place {
                range: start..after,
                name: line[start..end].to_owned(),
                line: row,
                column: column.unwrap_or(1),
            });
        }
        from = after.max(end + 1);
    }
    found
}

/// Where the name that ends at `end` starts, at `from` or later.
fn start_of(line: &str, from: usize, end: usize) -> usize {
    let part = |c: char| c.is_whitespace() || "()[]{}<>\"'`,;=".contains(c);
    let word = &line[from..end];
    let word = word.rfind(part).map_or(word, |at| {
        &word[at + word[at..].chars().next().map_or(1, char::len_utf8)..]
    });
    // What is before a scheme is not the name's, nor what is before a colon in one with none.
    let scheme = ["package:", "file:"]
        .iter()
        .filter_map(|s| word.rfind(s))
        .max();
    let at = scheme.or_else(|| word.rfind(':').map(|at| at + 1));
    end - word.len() + at.unwrap_or(0)
}

/// The number after the colon at `at` in `line`, if one is there, and where it ends.
fn number(line: &str, at: usize) -> (Option<usize>, usize) {
    let Some(rest) = line[at..].strip_prefix(':') else {
        return (None, at);
    };
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let number = rest[..digits].parse().ok().filter(|&number| number > 0);
    let end = if number.is_some() {
        at + 1 + digits
    } else {
        at
    };
    (number, end)
}

/// The start of row `row`, where its line ends as read, and its places.
fn row_at(text: &Rope, row: usize) -> (Range<usize>, Vec<Place>) {
    let start = text.line_start(row);
    let end = if row + 1 < text.line_count() {
        text.line_start(row + 1)
    } else {
        text.len()
    };
    let cut = end.min(start + MAX_LINE);
    (start..end, places(&text.slice(start..cut).to_string()))
}

/// The place at `cursor`, else the first one of its line.
pub(super) fn at(text: &Rope, cursor: usize) -> Option<Place> {
    let (range, mut places) = row_at(text, text.offset_to_point(cursor).row);
    let column = cursor.saturating_sub(range.start);
    let at = (places.iter()).position(|place| place.range.contains(&column));
    (!places.is_empty()).then(|| places.swap_remove(at.unwrap_or(0)))
}

/// The first place of the nearest line after `cursor`'s that has one, or before it.
pub(super) fn next(text: &Rope, cursor: usize, forward: bool) -> Next {
    let mut row = text.offset_to_point(cursor).row;
    let mut looked = 0;
    loop {
        let next = if forward {
            Some(row + 1).filter(|&row| row < text.line_count())
        } else {
            row.checked_sub(1)
        };
        let Some(next) = next else {
            return Next::None;
        };
        row = next;
        let (range, places) = row_at(text, row);
        if let Some(place) = places.first() {
            return Next::At(range.start + place.range.start);
        }
        looked += range.len().min(MAX_LINE) + LINE_COST;
        if looked >= MAX_LOOK {
            return Next::Far(range.start);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(line: &str) -> Vec<(String, usize, usize)> {
        (places(line).into_iter())
            .map(|place| (place.name, place.line, place.column))
            .collect()
    }

    #[test]
    fn a_line_names_places_as_dart_and_its_compiler_write_them() {
        for (line, name, row, column) in [
            (
                "#0      _Home.build (package:app/main.dart:34:12)",
                "package:app/main.dart",
                34,
                12,
            ),
            (
                "#1      main (file:///w/app/lib/a%20b.dart:7)",
                "file:///w/app/lib/a%20b.dart",
                7,
                1,
            ),
            (
                "lib/main.dart:3:4: Error: Expected ';'",
                "lib/main.dart",
                3,
                4,
            ),
            (
                "Home:file:///w/lib/home.dart:9:10",
                "file:///w/lib/home.dart",
                9,
                10,
            ),
            ("at 日本/é.dart:1:2", "日本/é.dart", 1, 2),
        ] {
            assert_eq!(named(line), [(name.to_owned(), row, column)], "{line}");
        }
        assert_eq!(named("a.dart:1:2 (b.dart:3:4)").len(), 2);
        for line in [
            "",
            "main.dart: it",
            "x.dart:0:1",
            ".dart:1",
            "a.rs:1:2",
            "x.dart:",
        ] {
            assert!(named(line).is_empty(), "{line}");
        }
    }

    #[test]
    fn the_place_at_the_cursor_is_taken_else_the_first() {
        let text = Rope::from("none\na.dart:1:2 b.dart:3:4 end\n");
        let name = |cursor| at(&text, cursor).map(|place| place.name);
        assert_eq!(name(0), None);
        assert_eq!(name(6).as_deref(), Some("a.dart"));
        assert_eq!(name(18).as_deref(), Some("b.dart"));
        assert_eq!(name(29).as_deref(), Some("a.dart"));
    }

    #[test]
    fn the_next_place_is_another_lines_and_a_look_ends() {
        let text = Rope::from("a.dart:1:2\nx\n  b.dart:3:4 c.dart:5:6\nend");
        assert_eq!(next(&text, 0, true), Next::At(15));
        assert_eq!(next(&text, 15, true), Next::None);
        assert_eq!(next(&text, 30, false), Next::At(0));
        assert_eq!(next(&text, 0, false), Next::None);
        let long = format!("{}a.dart:1:2\n", "words\n".repeat(MAX_LOOK / 6));
        let text = Rope::from(long.as_str());
        let Next::Far(at) = next(&text, 0, true) else {
            panic!("one look goes no further than its bytes");
        };
        assert!(at > 0 && matches!(next(&text, at, true), Next::Far(_) | Next::At(_)));
    }
}
