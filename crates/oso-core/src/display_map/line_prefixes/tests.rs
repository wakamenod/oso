//! Tests that each line's prefixes are those Org 9.8's `org-indent-mode` gives it: every
//! record of `corpus.txt`, which `corpus.el` printed from `emacs -Q --batch` for generated
//! documents, and after its random edits, those of a fresh pass, which Org's own refresh does
//! not always give (ADR 0237).
//!
//! Must not depend on: `buffer`, `editor` or anything that runs.

use proptest::prelude::*;

use super::*;
use crate::display_map::{DisplayMap, LinePrefix, TabWidth};

const CORPUS: &str = include_str!("corpus.txt");

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Each row's prefixes as a record writes them: `LINE/WRAP`, a `*` after a heading's.
fn parse(record: &str) -> Vec<(LinePrefix, bool)> {
    record
        .split(' ')
        .map(|pair| {
            let (first, rest) = pair.split_once('/').unwrap();
            let heading = first.ends_with('*');
            let first = first.trim_end_matches('*').parse().unwrap();
            let rest = rest.trim_end_matches('*').parse().unwrap();
            (LinePrefix { first, rest }, heading)
        })
        .collect()
}

/// The display map of `text` with Org's prefixes, at Emacs's tab width.
fn map_of(rope: &Rope) -> DisplayMap {
    let mut map = DisplayMap::new(rope, TabWidth::new(8));
    map.set_prefix_rule(rope, PrefixRule::Org);
    map
}

/// Each row's prefixes and whether it is a heading's, as oso gives them.
fn prefixes(map: &DisplayMap) -> Vec<(LinePrefix, bool)> {
    let display = map.snapshot();
    (0..display.row_count())
        .map(|line| {
            let start = display.display_point_to_offset(DisplayPoint::new(line, 0), Bias::Left);
            let prefix = display.line_prefix(line);
            // A level 1 heading's prefix is empty, so no star marks it.
            (prefix, map.prefixes.level_at(start).1 && prefix.first > 0)
        })
        .collect()
}

/// The rows of `want` that `got` differs from, written for a failure.
fn differs(text: &str, got: &[(LinePrefix, bool)], want: &[(LinePrefix, bool)]) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let rows: Vec<String> = (0..want.len().max(got.len()))
        .filter(|&row| got.get(row) != want.get(row))
        .take(5)
        .map(|row| {
            format!(
                "row {row} {:?}: want {:?}, got {:?}",
                lines.get(row),
                want.get(row),
                got.get(row)
            )
        })
        .collect();
    (!rows.is_empty()).then(|| format!("{text:?}\n  {}", rows.join("\n  ")))
}

use crate::display_map::DisplayPoint;

#[test]
fn every_line_takes_the_prefixes_org_indent_mode_gives_it() {
    let (mut cases, mut wrong) = (0, Vec::new());
    let mut doc: Option<(Rope, DisplayMap)> = None;
    for line in CORPUS.lines() {
        let (kind, rest) = line.split_once(' ').unwrap_or((line, ""));
        match kind {
            "doc" => {
                let rope = Rope::from(unescape(rest).as_str());
                let map = map_of(&rope);
                doc = Some((rope, map));
            }
            "lines" | "fresh" => {
                let (rope, map) = doc.as_ref().unwrap();
                let want = parse(rest);
                let got = prefixes(map);
                cases += want.len();
                if let Some(diff) = differs(&rope.to_string(), &got, &want) {
                    wrong.push(format!("{kind}: {diff}"));
                }
                if kind == "fresh" {
                    // The runs an edit left are those a fresh pass gives.
                    let fresh = LinePrefixes::new(rope, PrefixRule::Org);
                    assert_eq!(map.prefixes.runs(), fresh.runs(), "{:?}", rope.to_string());
                }
            }
            "edit" => {
                let (rope, map) = doc.as_mut().unwrap();
                let mut words = rest.splitn(3, ' ');
                let at: usize = words.next().unwrap().parse().unwrap();
                let delete: usize = words.next().unwrap().parse().unwrap();
                let text = unescape(words.next().unwrap_or(""));
                let start = rope.char_to_offset(at);
                let end = rope.char_to_offset(at + delete);
                let edit = rope.replace(start..end, &text);
                map.sync(rope, &edit);
            }
            _ => {}
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {cases} records differ, the first:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(5)].join("\n")
    );
    assert!(cases > 10_000, "{cases} rows");
}

/// Text of lines that are headings, items and plain text, for the property test.
fn org_text() -> impl Strategy<Value = String> {
    let line = prop_oneof![
        Just("* A".to_owned()),
        Just("*** B".to_owned()),
        Just("** ".to_owned()),
        Just("*".to_owned()),
        Just("- item".to_owned()),
        Just("  text".to_owned()),
        Just(String::new()),
        "[ *a\t-]{0,6}",
    ];
    proptest::collection::vec(line, 0..12).prop_map(|lines| lines.join("\n"))
}

proptest! {
    /// After any edits, the runs are those of a fresh pass over the text.
    #[test]
    fn edits_keep_the_runs_a_fresh_pass_gives(
        text in org_text(),
        edits in proptest::collection::vec((any::<prop::sample::Index>(), 0..6usize, "[ *a\n-]{0,5}"), 1..8),
    ) {
        let mut rope = Rope::from(text.as_str());
        let mut prefixes = LinePrefixes::new(&rope, PrefixRule::Org);
        for (at, delete, insert) in edits {
            let start = rope.clip_offset(at.index(rope.len() + 1), Bias::Left);
            let end = rope.clip_offset((start + delete).min(rope.len()), Bias::Left);
            let edit = rope.replace(start..end, &insert);
            prefixes.sync(&rope, &edit);
            prop_assert_eq!(prefixes.runs(), LinePrefixes::new(&rope, PrefixRule::Org).runs());
        }
    }
}

#[test]
fn without_a_rule_no_line_has_a_prefix_and_nothing_is_read() {
    let rope = Rope::from("* A\nbody\n");
    let map = DisplayMap::new(&rope, TabWidth::new(8));
    let display = map.snapshot();
    assert_eq!(display.line_prefix(1), LinePrefix::default());
    assert!(LinePrefixes::new(&rope, PrefixRule::None).runs().is_empty());
}
