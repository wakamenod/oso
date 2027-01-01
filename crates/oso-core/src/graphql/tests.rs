//! Tests of the GraphQL reader (ADR 0388): schemas, operations, what is being typed, and what an outline lists.
//!
//! Must not depend on: anything but the reader.

use std::time::Duration;

use proptest::prelude::*;

use super::Token::*;
use super::*;
use crate::test_time::costs_its_length;

/// Each piece of `text`, but signs and brackets, with what it is.
fn pieces(text: &str) -> Vec<(&str, Token)> {
    let mut state = State::default();
    let mut out = Vec::new();
    for line in text.split_inclusive('\n') {
        let mut end = 0;
        state.read(line, |range, token| {
            assert!(end <= range.start && range.start < range.end, "{line:?}");
            end = range.end;
            out.push((&line[range], token));
        });
    }
    out.retain(|(_, token)| !matches!(token, Open(_) | Close(_) | Sign));
    out
}

fn listed(text: &str) -> Vec<(&str, &str)> {
    let (mut state, mut open, mut found, mut start) = (State::default(), Vec::new(), Vec::new(), 0);
    for line in text.split_inclusive('\n') {
        state.read_definitions((start, line), &mut open, |one| found.push(one));
        start += line.len();
    }
    found.extend(open);
    found
        .iter()
        .map(|one| (&text[one.name.clone()], &text[one.range.clone()]))
        .collect()
}

#[test]
fn a_type_with_fields() {
    assert_eq!(
        pieces(
            "\"\"\"\nA ship, \\\"\"\" and all.\n\"\"\"\ntype Ship implements Node & Named @key(fields: \"id\") {\n  \"Its name.\"\n  name(upper: Boolean = false, of: [Int!]! = [1, 2]): String! # Or not.\n  crew(by: Order = {age: ASC, at: {x: ON}}): [Sailor!]! @deprecated\n  type: Kind\n}\n"
        ),
        [
            ("\"\"\"", String),
            ("A ship, \\\"\"\" and all.", String),
            ("\"\"\"", String),
            ("type", Definition),
            ("Ship", Defined),
            ("implements", Keyword),
            ("Node", Type),
            ("Named", Type),
            ("@key", Directive),
            ("fields", Argument),
            ("\"id\"", String),
            ("\"Its name.\"", String),
            ("name", Field),
            ("upper", Argument),
            ("Boolean", Type),
            ("false", Constant),
            ("of", Argument),
            ("Int", Type),
            ("1", Number),
            ("2", Number),
            ("String", Type),
            ("# Or not.", Comment),
            ("crew", Field),
            ("by", Argument),
            ("Order", Type),
            ("age", Argument),
            ("ASC", Constant),
            ("at", Argument),
            ("x", Argument),
            ("ON", Constant),
            ("Sailor", Type),
            ("@deprecated", Directive),
            ("type", Field),
            ("Kind", Type),
        ]
    );
}

#[test]
fn the_other_definitions() {
    assert_eq!(
        pieces(
            "schema @a { query: Query }\nscalar Date @specifiedBy(url: \"u\")\nunion Any =\n  | Ship\n  | Crew\nenum Order { ASC DESC @x }\nextend input In { a: Int = -1.5e3 }\ndirective @auth(by: Role = ADMIN) repeatable on OBJECT | FIELD_DEFINITION\ninterface I { a: Int }\n"
        ),
        [
            ("schema", Definition),
            ("@a", Directive),
            ("query", Field),
            ("Query", Type),
            ("scalar", Definition),
            ("Date", Defined),
            ("@specifiedBy", Directive),
            ("url", Argument),
            ("\"u\"", String),
            ("union", Definition),
            ("Any", Defined),
            ("Ship", Type),
            ("Crew", Type),
            ("enum", Definition),
            ("Order", Defined),
            ("ASC", Constant),
            ("DESC", Constant),
            ("@x", Directive),
            ("extend", Definition),
            ("input", Definition),
            ("In", Defined),
            ("a", Field),
            ("Int", Type),
            ("-1.5e3", Number),
            ("directive", Definition),
            ("@auth", Defined),
            ("by", Argument),
            ("Role", Type),
            ("ADMIN", Constant),
            ("repeatable", Keyword),
            ("on", Keyword),
            ("OBJECT", Constant),
            ("FIELD_DEFINITION", Constant),
            ("interface", Definition),
            ("I", Defined),
            ("a", Field),
            ("Int", Type),
        ]
    );
}

#[test]
fn operations() {
    assert_eq!(
        pieces(
            "query Ships($first: Int = 10, $in: [Kind!]) @live {\n  all: ships(first: $first, kind: [A, B], where: {name: \"x\", on: true}) {\n    ...Parts\n    ... on Tug @include(if: $b) { pull }\n    ... @skip(if: false) { on }\n  }\n}\nfragment Parts on Ship { id }\n{ me { id } }\nmutation { go }\n"
        ),
        [
            ("query", Definition),
            ("Ships", Defined),
            ("$first", Variable),
            ("Int", Type),
            ("10", Number),
            ("$in", Variable),
            ("Kind", Type),
            ("@live", Directive),
            ("all", Field),
            ("ships", Field),
            ("first", Argument),
            ("$first", Variable),
            ("kind", Argument),
            ("A", Constant),
            ("B", Constant),
            ("where", Argument),
            ("name", Argument),
            ("\"x\"", String),
            ("on", Argument),
            ("true", Constant),
            ("Parts", Fragment),
            ("on", Keyword),
            ("Tug", Type),
            ("@include", Directive),
            ("if", Argument),
            ("$b", Variable),
            ("pull", Field),
            ("@skip", Directive),
            ("if", Argument),
            ("false", Constant),
            ("on", Field),
            ("fragment", Definition),
            ("Parts", Defined),
            ("on", Keyword),
            ("Ship", Type),
            ("id", Field),
            ("me", Field),
            ("id", Field),
            ("mutation", Definition),
            ("go", Field),
        ]
    );
}

/// One being typed spoils nothing past the next definition at column 0.
#[test]
fn what_is_typed_ends_at_the_next_definition() {
    for typed in [
        "type A {\n  a(b: ",
        "query {\n  a(b: {c: [",
        "union A =",
        "extend",
        "type",
        "type A { a: \"x",
        "directive",
    ] {
        let text = format!("{typed}\ntype Ship {{ name: String }}\n");
        let found = pieces(&text);
        let last = [
            ("type", Definition),
            ("Ship", Defined),
            ("name", Field),
            ("String", Type),
        ];
        assert_eq!(found[found.len() - 4..], last, "{typed:?}");
    }
}

#[test]
fn an_outline_has_the_definitions() {
    let text = "\"\"\"Of \"\"\"\nscalar Date\n\"A.\"\nextend type Ship {\n  a: Int\n}\n{ me }\ndirective @auth(a: Int) on OBJECT\nquery { a { b } }\nenum E {\n  A\n";
    let names: Vec<_> = listed(text).into_iter().map(|(name, _)| name).collect();
    assert_eq!(
        names,
        [
            "scalar Date",
            "extend type Ship",
            "directive @auth",
            "query",
            "enum E"
        ]
    );
    assert_eq!(listed(text)[1].1, "extend type Ship {\n  a: Int\n}");
    assert_eq!(listed(text)[2].1, "directive @auth(a: Int) on OBJECT");
}

/// Each opener that never closes, again and again, on one line and on many.
#[test]
fn a_text_costs_its_length() {
    for part in [
        "a ", "a: ", "\"", "\"\"\"", "{", "(", "[", "a(b: [", "a(b: {", "}", "$", "@a", "...",
        "type ", "type A ", "\\", "é", "|", "-1",
    ] {
        for broken in ["", "\n"] {
            let text = |half: usize| format!("{part}{broken}").repeat(400_000 / part.len() / half);
            costs_its_length(
                Duration::from_secs(2),
                format!("{part:?} {broken:?}"),
                text,
                |text| listed(text).len(),
            );
        }
    }
}

proptest! {
    /// Whatever a text holds, its pieces ascend, are apart and end on characters.
    #[test]
    fn pieces_are_whole_and_in_order(
        parts in prop::collection::vec(prop::sample::select(vec![
            "a", "=", "{", "}", "(", ")", "[", "]", "\"", "\"\"\"", "#", ":", ",", "|", "&", "!", "$", "@", "...", "on ", "type ",
            "\ntype ", "extend ", "directive ", "union ", "1.5", "-", " ", "\n", "é", "\\", "true",
        ]), 0..40)
    ) {
        let text = parts.concat();
        prop_assert!(pieces(&text).len() <= text.len());
        for (name, whole) in listed(&text) {
            prop_assert!(whole.contains(name));
        }
    }
}
