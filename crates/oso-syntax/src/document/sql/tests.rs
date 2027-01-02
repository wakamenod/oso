//! Tests of SQL's highlighting and definitions (ADR 0348): each piece in its face, the texts
//! nested in Markdown and Org, edits that give what a fresh read gives, and what they cost.
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use oso_core::syntax::Highlight::{
    Comment, Constant, Function, Keyword, Macro, Property, String as Str, Type,
};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::super::highlight_tests::{assert_plain, assert_runs, highlighted, runs};
use super::super::line_reader::STRIDE;
use super::super::tests::{LONG, apply, cases};
use super::super::{Document, Parsed};
use super::super::{Highlighted, wall};
use super::*;
use crate::language::Language;
use crate::queries::Queries;

const TEXT: &str = "\
-- Users.
CREATE TABLE app.users (
    id bigint PRIMARY KEY,
    name text DEFAULT 'it''s' NOT NULL
);

CREATE FUNCTION f(a int) RETURNS int AS $$
BEGIN
    RETURN count(u.id) FROM users u WHERE a = 42;
END;
$$ LANGUAGE plpgsql;
";

/// The definitions of `document`: what each is, its name and its first and last bytes.
fn definitions(document: &Document) -> Vec<(DefunKind, String, Range<usize>)> {
    let text = document.text.to_string();
    document
        .defuns()
        .iter()
        .map(|defun| {
            let name = text[defun.name.clone()].to_owned();
            (defun.kind, name, defun.range.clone())
        })
        .collect()
}

#[test]
fn each_piece_takes_its_face() {
    let document = highlighted(Language::Sql, TEXT);
    let runs = runs(&document);
    assert_runs(
        &runs,
        &[
            ("-- Users.", Comment),
            ("CREATE", Keyword),
            ("TABLE", Keyword),
            ("users", Function),
            ("bigint", Type),
            ("'it''s'", Str),
            ("NULL", Constant),
            ("$$", Macro),
            ("BEGIN", Keyword),
            ("count", Function),
            ("id", Property),
            ("users", Type),
            ("42", Constant),
        ],
    );
    assert_plain(&runs, ";");
    assert_plain(&runs, "(");
}

#[test]
fn the_definitions_are_the_outline() {
    let document = highlighted(Language::Sql, TEXT);
    let table = TEXT.find("CREATE").unwrap()..TEXT.find(");").unwrap() + 2;
    let function = TEXT.find("CREATE FUNCTION").unwrap()..TEXT.len() - 1;
    assert_eq!(
        definitions(&document),
        [
            (DefunKind::Table, "app.users".into(), table),
            (DefunKind::Function, "f".into(), function),
        ]
    );
}

#[test]
fn a_fence_and_an_org_block_in_sql_are_read() {
    for name in ["sql", "SQLite", "postgresql", "mysql", "plpgsql"] {
        let markdown = format!("> ```{name}\n> SELECT 'a\n> b' FROM t\n> ```\n\nSELECT\n");
        let highlights = runs(&highlighted(Language::Markdown, &markdown));
        assert_runs(
            &highlights,
            &[("SELECT", Keyword), ("'a", Str), ("b'", Str), ("t", Type)],
        );
        let org = format!("#+begin_src {name}\nSELECT 1\n#+end_src\nFROM\n");
        let highlights = runs(&highlighted(Language::Org, &org));
        assert_runs(&highlights, &[("SELECT", Keyword), ("1", Constant)]);
        assert_plain(&highlights, "FROM");
    }
}

/// `copies` statements over some lines each, every one a definition.
fn schema(copies: usize) -> String {
    (0..copies)
        .map(|n| {
            format!(
                "CREATE TABLE t{n} (\n    id bigint, -- its key\n    a text DEFAULT 'x'\n);\n\n"
            )
        })
        .collect()
}

fn edit(document: &mut Document, at: usize, old_len: usize, new: &str) {
    let splice = Splice {
        start: at,
        old_len,
        new_len: new.len(),
    };
    let after = apply(&document.text, &[(splice, new.to_owned())]);
    document.edit(&[splice], &after);
}

fn settle(document: &mut Document) {
    assert_eq!(
        document.highlight(&mut Queries::new(), &[], LONG, wall),
        Highlighted::Done
    );
}

/// How many bytes are to paint again after `document` reads its newest text.
fn to_paint(document: &mut Document) -> usize {
    assert_eq!(document.parse(LONG, wall), Parsed::Done);
    document.pending.ranges().iter().map(Range::len).sum()
}

#[test]
fn a_key_reads_on_to_the_next_point_and_a_comment_to_its_end() {
    let text = schema(2000);
    let mut document = highlighted(Language::Sql, &text);
    let middle = text.find("CREATE TABLE t1000 ").unwrap();
    edit(&mut document, middle, 0, "SELECT 1;\n");
    let painted = to_paint(&mut document);
    assert!(painted <= 3 * STRIDE, "{painted}");
    settle(&mut document);
    edit(&mut document, middle, 0, "/* ");
    let painted = to_paint(&mut document);
    assert!(
        painted >= document.text.len() - middle - STRIDE,
        "{painted}"
    );
    settle(&mut document);
    assert_eq!(document.defuns().iter().count(), 1000);
    edit(&mut document, middle, 3, "");
    settle(&mut document);
    assert_eq!(document.defuns().iter().count(), 2000);
}

#[test]
fn many_edits_leave_no_more_points_than_the_text_needs() {
    let text = schema(1000);
    let mut document = highlighted(Language::Sql, &text);
    for key in 0..400 {
        edit(
            &mut document,
            0,
            0,
            if key % 2 == 0 { "a\n" } else { "'\n" },
        );
        assert_eq!(document.parse(LONG, wall), Parsed::Done);
    }
    let points = document.lines.as_ref().unwrap().points().len();
    let most = document.text.len() / (STRIDE / 2) + 2;
    assert!(points <= most, "{points} of {most}");
}

/// One that nothing ends is as long as its last piece, wherever that is.
#[test]
fn a_definition_open_at_the_end_grows_and_shrinks() {
    let mut document = highlighted(Language::Sql, "CREATE TABLE t\n\n-- a\n\nb");
    let ends = |document: &Document| -> Vec<usize> {
        let ranges = definitions(document).into_iter();
        ranges.map(|(_, _, range)| range.end).collect()
    };
    assert_eq!(ends(&document), [23]);
    edit(&mut document, 22, 1, "");
    settle(&mut document);
    assert_eq!(ends(&document), [14]);
    edit(&mut document, 22, 0, "c");
    settle(&mut document);
    assert_eq!(ends(&document), [23]);
}

/// A pass that stops at every slice gets to the end, and takes the edits that came meanwhile.
#[test]
fn a_pass_goes_on_from_slice_to_slice() {
    let text = schema(3000);
    let mut document = Document::new(Language::Sql, Rope::from(text.as_str()));
    let mut queries = Queries::new();
    let mut slices = 0;
    loop {
        match document.parse(Duration::from_micros(1), wall) {
            Parsed::Paused => {}
            end => break assert_eq!(end, Parsed::Done),
        }
        slices += 1;
        if slices == 5 {
            edit(&mut document, 0, 0, "CREATE VIEW v AS SELECT 1;\n");
        }
        assert!(slices < 1_000_000);
    }
    let done = document.highlight(&mut queries, &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
    let fresh = highlighted(Language::Sql, &document.text.to_string());
    assert_eq!(definitions(&document), definitions(&fresh));
    assert_eq!(runs(&document), runs(&fresh));
}

/// A deletion that starts at a point changes the lines after it, though not the state at it.
#[test]
fn a_deletion_that_starts_at_a_point_is_read_past() {
    let text = schema(600);
    let points = highlighted(Language::Sql, &text);
    let points = points.lines.as_ref().unwrap().points();
    assert!(points.len() > 8);
    for pair in points.windows(2) {
        let mut document = highlighted(Language::Sql, &text);
        // From the point to past the end of the statement it is in, and a blank at the point
        // before it, from which one pass reads up to the deletion.
        let end = pair[1] + text[pair[1]..].find(");").unwrap() + 2;
        edit(&mut document, pair[1], end - pair[1], "");
        edit(&mut document, pair[0], 0, " ");
        settle(&mut document);
        let fresh = highlighted(Language::Sql, &document.text.to_string());
        assert_eq!(runs(&document), runs(&fresh));
        assert_eq!(definitions(&document), definitions(&fresh));
    }
}

/// A pass stops at a point inside a name, of which it has read a part only.
#[test]
fn a_name_over_a_point_stays_whole_through_an_edit_before_it() {
    let lines = "b\n".repeat(STRIDE);
    let mut document = highlighted(Language::Sql, &format!("CREATE TABLE \"{lines}\";"));
    for (at, old_len, new) in [(14, 1, ""), (14, 0, "cc"), (7, 0, " ")] {
        edit(&mut document, at, old_len, new);
        settle(&mut document);
        let fresh = highlighted(Language::Sql, &document.text.to_string());
        assert_eq!(definitions(&document), definitions(&fresh));
    }
}

/// A name goes on in the next line, but not past an empty one: with that one gone, it does.
#[test]
fn a_name_goes_on_past_a_point_once_the_empty_line_before_it_is_gone() {
    let first = format!("CREATE TABLE \"{}\n", "a".repeat(STRIDE - 40));
    let mut document = highlighted(
        Language::Sql,
        &format!("{first}\n{}\";", "b".repeat(STRIDE)),
    );
    let points = document.lines.as_ref().unwrap().points();
    assert!(points.contains(&(first.len() + 1)), "{points:?}");
    edit(&mut document, first.len() - 1, 1, "");
    settle(&mut document);
    let fresh = highlighted(Language::Sql, &document.text.to_string());
    assert_eq!(definitions(&document), definitions(&fresh));
}

/// What edits put in: what opens and closes things, and what ends a statement.
fn pieces() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "",
        "a",
        "'",
        "\"",
        "$$",
        "/*",
        "*/",
        "--",
        "\n",
        ";",
        "(",
        " ",
        "é",
        "CREATE VIEW v AS ",
        "CREATE",
        "BEGIN",
        "END",
        "DELIMITER //\n",
        "//",
        "COPY t FROM stdin;\n",
        "\\.\n",
        ";\n",
        "CREATE FUNCTION g() ",
        "CREATE TABLE s.t (a int);\n",
    ]);
    prop::collection::vec(piece, 0..4).prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(cases(96))]

    /// After any edits, one after another or many at once, the highlights and the definitions
    /// are what a fresh read gives.
    #[test]
    fn edits_give_what_a_fresh_read_gives(
        batches in prop::collection::vec(
            (prop::collection::vec((0..12_000usize, 0..60usize, pieces()), 1..4), any::<bool>()),
            1..6,
        ),
    ) {
        let mut document = highlighted(Language::Sql, &format!("{TEXT}{}", schema(120)));
        for (edits, parse) in batches {
            let text = document.text.clone();
            let mut batch: Vec<(Splice, String)> = Vec::new();
            let mut places: Vec<_> = edits;
            places.sort_by_key(|(at, ..)| *at);
            for (at, old_len, new) in places {
                let start = text.clip_offset(at.min(text.len()), Bias::Left);
                let end = text.clip_offset((start + old_len).min(text.len()), Bias::Left);
                let past = batch.last().map_or(0, |(last, _)| last.start + last.old_len + 1);
                if start >= past && start <= end {
                    let splice = Splice { start, old_len: end - start, new_len: new.len() };
                    batch.push((splice, new));
                }
            }
            let after = apply(&text, &batch);
            let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
            document.edit(&splices, &after);
            // Some batches come before the last is read.
            if parse {
                settle(&mut document);
            }
        }
        settle(&mut document);
        let fresh = highlighted(Language::Sql, &document.text.to_string());
        prop_assert_eq!(runs(&document), runs(&fresh));
        prop_assert_eq!(definitions(&document), definitions(&fresh));
        let points = document.lines.as_ref().unwrap().points();
        prop_assert!(points.is_sorted_by(|a, b| a < b));
    }
}
