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

#[test]
fn a_protecting_block_runs_from_its_begin_line_to_past_its_end_or_to_a_heading() {
    let text = "a\n#+begin_src sh\necho\n#+end_src\n#+begin_quote\nq\n#+end_quote\n\
                #+BEGIN_EXAMPLE\nx\n#+END_EXAMPLE\n#+begin_export html\n<b>\n* H\nz\n";
    let rope = Rope::from(text);
    let prefixes = LinePrefixes::new(&rope, PrefixRule::Org);
    let at = |line: &str| text.find(line).unwrap();
    let blocks = prefixes.protecting_blocks(0..text.len());
    assert_eq!(
        blocks,
        [
            at("#+begin_src")..at("#+begin_quote"),
            at("#+BEGIN_EXAMPLE")..at("#+begin_export"),
            // Ended by the heading, which is no line of it.
            at("#+begin_export")..at("* H"),
        ]
    );
    // Only those that meet the range asked for.
    let inside = at("echo")..at("echo") + 1;
    assert_eq!(prefixes.protecting_blocks(inside), [blocks[0].clone()]);
    assert!(
        prefixes
            .protecting_blocks(at("q\n")..at("q\n") + 1)
            .is_empty()
    );
    // A block that ends nowhere opens none, nor any after it.
    let open = "#+begin_src\nx\n#+begin_example\ny\n#+end_example\n";
    let rope = Rope::from(open);
    let prefixes = LinePrefixes::new(&rope, PrefixRule::Org);
    assert!(prefixes.protecting_blocks(0..open.len()).is_empty());
}

/// Text of block lines, headings and text, for the property test of the blocks.
fn block_text() -> impl Strategy<Value = String> {
    let line = prop_oneof![
        Just("#+begin_src sh".to_owned()),
        Just("#+end_src".to_owned()),
        Just("#+BEGIN_EXAMPLE".to_owned()),
        Just("#+end_example".to_owned()),
        Just("#+begin_quote".to_owned()),
        Just("#+end_quote".to_owned()),
        Just("* H".to_owned()),
        Just("text".to_owned()),
        Just(String::new()),
    ];
    proptest::collection::vec(line, 0..16).prop_map(|lines| lines.join("\n"))
}

proptest! {
    /// A line other than a heading is in a block's band past its first line exactly where Org's
    /// fontification protects it, and a range gives the blocks the whole text gives that meet it.
    #[test]
    fn the_blocks_agree_with_what_is_protected(text in block_text(), a in 0..200usize, b in 0..200usize) {
        let rope = Rope::from(text.as_str());
        let prefixes = LinePrefixes::new(&rope, PrefixRule::Org);
        let all = prefixes.protecting_blocks(0..text.len() + 1);
        for row in 0..rope.line_count() {
            let start = rope.line_start(row);
            if text[start..].starts_with("* ") {
                continue;
            }
            let banded = all.iter().any(|block| block.start < start && start < block.end);
            prop_assert_eq!(banded, prefixes.in_protecting_block(start), "line {}", row);
        }
        let (a, b) = (a.min(text.len()), b.min(text.len()));
        let range = a.min(b)..a.max(b) + 1;
        let meeting: Vec<_> = all
            .iter()
            .filter(|block| block.start < range.end && block.end > range.start)
            .cloned()
            .collect();
        prop_assert_eq!(prefixes.protecting_blocks(range), meeting);
    }
}
