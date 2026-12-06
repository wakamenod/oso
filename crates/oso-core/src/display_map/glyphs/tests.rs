//! Tests that an Org buffer's stars and bullets are drawn as the glyphs org-modern draws: every
//! record of `corpus.txt`, which `corpus.el` printed from `emacs -Q --batch` for generated
//! documents, with `org-indent-mode` on and off; that a glyph never moves a cell; and that after
//! edits the glyphs are a fresh pass's (ADR 0240). And that a table's bars and separators and
//! a rule's dashes are drawn where org-modern draws them, every record of `tables.txt`, which
//! `tables.el` printed.
//!
//! Must not depend on: `buffer`, `editor` or anything that runs.

use std::ops::ControlFlow;

use proptest::prelude::*;

use super::*;
use crate::display_map::{TabWidth, row_clusters};

const CORPUS: &str = include_str!("corpus.txt");
const TABLES: &str = include_str!("tables.txt");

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

/// The display map of `rope` with glyphs, and prefixes if `indented`, at Emacs's tab width.
fn map_of(rope: &Rope, indented: bool) -> DisplayMap {
    let mut map = DisplayMap::new(rope, TabWidth::new(8));
    if indented {
        map.set_prefix_rule(rope, PrefixRule::Org);
    }
    map.set_glyphs(rope, true);
    map
}

/// A cluster as drawn: its offset, column, cells, text and kind.
type Drawn = (usize, usize, usize, String, CellKind);

/// The clusters of each display line as they are drawn.
fn drawn(display: &DisplaySnapshot) -> Vec<Vec<Drawn>> {
    (0..display.row_count())
        .map(|line| {
            let mut out = Vec::new();
            row_clusters(
                display,
                DisplayPoint::new(line, 0),
                None,
                false,
                |cluster, _| {
                    let at = (cluster.offset, cluster.column, cluster.cells);
                    out.push((at.0, at.1, at.2, cluster.text.to_owned(), cluster.kind));
                    ControlFlow::Continue(())
                },
            );
            out
        })
        .collect()
}

/// The glyphs of `text` as a record writes them: `LINE:AT=GLYPH,…`, AT a character's index in
/// its line, `_` a blank.
fn glyphs(text: &str, display: &DisplaySnapshot) -> String {
    let mut lines = Vec::new();
    for (line, clusters) in drawn(display).into_iter().enumerate() {
        let start = display.display_point_to_offset(DisplayPoint::new(line, 0), Bias::Left);
        let found: Vec<String> = clusters
            .iter()
            .filter(|cluster| matches!(cluster.4, CellKind::Glyph { .. }))
            // A table's and a rule's are `tables.txt`'s.
            .filter(|cluster| !"│├┼┤─".contains(cluster.3.as_str()))
            .map(|(offset, _, _, glyph, _)| {
                let at = text[start..*offset].chars().count();
                format!("{at}={}", if glyph == " " { "_" } else { glyph })
            })
            .collect();
        if !found.is_empty() {
            lines.push(format!("{line}:{}", found.join(",")));
        }
    }
    lines.join(" ")
}

#[test]
fn every_star_and_bullet_is_drawn_as_org_modern_draws_it() {
    let mut records = CORPUS.lines();
    let mut documents = 0;
    while let Some(doc) = records.next() {
        let text = unescape(doc.strip_prefix("doc ").expect("a document"));
        let rope = Rope::from(text.as_str());
        for (name, indented) in [("indented ", true), ("plain ", false)] {
            let wanted = records
                .next()
                .and_then(|r| r.strip_prefix(name))
                .expect(name);
            let display = map_of(&rope, indented).snapshot();
            assert_eq!(glyphs(&text, &display), wanted, "{name}{text:?}");
        }
        documents += 1;
    }
    assert!(documents > 400, "{documents} documents");
}

#[test]
fn a_level_bullet_takes_its_titles_face_and_hidden_stars_their_own() {
    let rope = Rope::from("*** Three\n");
    let display = map_of(&rope, false).snapshot();
    let kinds: Vec<_> = drawn(&display)[0]
        .iter()
        .take(4)
        .map(|cluster| (cluster.3.clone(), cluster.4))
        .collect();
    let glyph = |text: &str, faced_at| (text.to_owned(), CellKind::Glyph { faced_at });
    assert_eq!(
        kinds,
        [
            glyph(" ", 0),
            glyph(" ", 1),
            glyph("◈", 3),
            (" ".to_owned(), CellKind::Text)
        ]
    );
}

#[test]
fn without_glyphs_nothing_is_replaced_and_nothing_is_read() {
    let rope = Rope::from("* A\n- item\n");
    let map = DisplayMap::new(&rope, TabWidth::new(8));
    let display = map.snapshot();
    assert_eq!(display.line_glyphs(0), LineGlyphs::None);
    assert_eq!(glyphs("* A\n- item\n", &display), "");
}

#[test]
fn a_hidden_star_draws_no_whitespace_mark() {
    let rope = Rope::from("** Two\n");
    let display = map_of(&rope, false).snapshot();
    let mut marked = Vec::new();
    row_clusters(
        &display,
        DisplayPoint::new(0, 0),
        None,
        true,
        |cluster, _| {
            marked.push(cluster.whitespace);
            ControlFlow::Continue(())
        },
    );
    assert_eq!(
        &marked[..3],
        [false, false, true],
        "the stars, then the space"
    );
}

/// What `glyph`, drawn over `typed` on a line that is a rule's if `rule`, stands for in a
/// record of `tables.txt`; `None` for no table's or rule's glyph.
fn kind(glyph: &str, typed: char, rule: bool) -> Option<&'static str> {
    match glyph {
        "│" | "├" | "┼" | "┤" => Some("B"),
        "─" if matches!(typed, '|' | '+') => Some("1"),
        "─" if rule => Some("_"),
        "─" => Some("w"),
        _ => None,
    }
}

/// The table and rule glyphs of `text` as a record of `tables.txt` writes them.
fn cells(text: &str, display: &DisplaySnapshot) -> String {
    let mut lines = Vec::new();
    for (line, clusters) in drawn(display).into_iter().enumerate() {
        let start = display.display_point_to_offset(DisplayPoint::new(line, 0), Bias::Left);
        let end = text[start..].find('\n').map_or(text.len(), |at| start + at);
        let dashes = text[start..end].trim_start_matches([' ', '\t']);
        let rule = !dashes.is_empty() && dashes.bytes().all(|byte| byte == b'-');
        let found: Vec<String> = clusters
            .iter()
            .filter(|cluster| matches!(cluster.4, CellKind::Glyph { .. }))
            .filter_map(|(offset, _, _, glyph, _)| {
                let kind = kind(glyph, text[*offset..].chars().next()?, rule)?;
                Some(format!("{}={kind}", text[start..*offset].chars().count()))
            })
            .collect();
        if !found.is_empty() {
            lines.push(format!("{line}:{}", found.join(",")));
        }
    }
    lines.join(" ")
}

#[test]
fn every_table_bar_and_rule_is_drawn_where_org_modern_draws_one() {
    let mut records = TABLES.lines();
    let mut documents = 0;
    while let Some(doc) = records.next() {
        let text = unescape(doc.strip_prefix("doc ").expect("a document"));
        let wanted = records
            .next()
            .and_then(|record| record.strip_prefix("cells "))
            .expect("cells");
        let rope = Rope::from(text.as_str());
        let display = map_of(&rope, false).snapshot();
        assert_eq!(cells(&text, &display), wanted, "{text:?}");
        documents += 1;
    }
    assert!(documents > 400, "{documents} documents");
}

#[test]
fn a_table_is_drawn_in_box_drawing_and_its_last_separator_as_a_line() {
    let text = "|---+---|\n| a | b |\n  |-+-|\n|--|\n-----\n";
    let display = map_of(&Rope::from(text), false).snapshot();
    let rows: Vec<String> = drawn(&display)
        .iter()
        .map(|line| line.iter().map(|cluster| cluster.3.as_str()).collect())
        .collect();
    assert_eq!(
        rows,
        ["├───┼───┤", "│ a │ b │", "──├─+─┤", "────", "─────", ""],
        "a separator a row follows has its bars, the last one none; the `+` is no bar, as the \
         dash before it went with the `|`"
    );
}

#[test]
fn a_row_past_the_longest_line_read_is_drawn_as_typed() {
    let fits = format!("| {} |\n", "a".repeat(tables::MOST_LINE - 4));
    let long = format!("| {} |\n", "a".repeat(tables::MOST_LINE));
    for (text, bars) in [(fits, 2), (long, 0)] {
        let display = map_of(&Rope::from(text.as_str()), false).snapshot();
        let drawn = drawn(&display)[0]
            .iter()
            .filter(|cluster| cluster.3 == "│")
            .count();
        assert_eq!(drawn, bars, "{} bytes", text.len());
    }
}

fn org_text() -> impl Strategy<Value = String> {
    let line = prop_oneof![
        Just("* A".to_owned()),
        Just("*** B".to_owned()),
        Just("- item".to_owned()),
        Just("  * star".to_owned()),
        Just("\t+ plus".to_owned()),
        Just("#+begin_src sh".to_owned()),
        Just("#+end_src".to_owned()),
        Just("#+begin_example".to_owned()),
        Just("#+end_example".to_owned()),
        Just("| a | b |".to_owned()),
        Just("|---+---|".to_owned()),
        Just("-----".to_owned()),
        Just(String::new()),
        "[ *a\t+#|-]{0,6}",
    ];
    proptest::collection::vec(line, 0..12).prop_map(|lines| lines.join("\n"))
}

proptest! {
    /// Glyphs move no cell: each line's clusters take the columns and cells they take as
    /// typed, and only stars and bullets change.
    #[test]
    fn glyphs_take_the_cells_of_what_they_stand_for(text in org_text(), indented: bool) {
        let rope = Rope::from(text.as_str());
        let typed = drawn(&DisplayMap::new(&rope, TabWidth::new(8)).snapshot());
        let shown = drawn(&map_of(&rope, indented).snapshot());
        prop_assert_eq!(typed.len(), shown.len());
        for (typed, shown) in typed.iter().zip(&shown) {
            prop_assert_eq!(typed.len(), shown.len());
            for (typed, shown) in typed.iter().zip(shown) {
                prop_assert_eq!((typed.0, typed.1, typed.2), (shown.0, shown.1, shown.2));
                if typed.3 != shown.3 {
                    let separator = typed.3 != "\t";
                    prop_assert!(separator, "a tab is never drawn as a glyph");
                    let glyph = matches!(shown.4, CellKind::Glyph { .. });
                    prop_assert!(glyph);
                }
            }
        }
    }

    /// After any edits, the glyphs are those of a fresh pass over the text.
    #[test]
    fn edits_keep_the_glyphs_a_fresh_pass_gives(
        text in org_text(),
        edits in proptest::collection::vec(
            (any::<prop::sample::Index>(), 0..6usize, "[ *a\n#+_-]{0,5}"),
            1..8,
        ),
        indented: bool,
    ) {
        let mut rope = Rope::from(text.as_str());
        let mut map = map_of(&rope, indented);
        for (at, delete, insert) in edits {
            let start = rope.clip_offset(at.index(rope.len() + 1), Bias::Left);
            let end = rope.clip_offset((start + delete).min(rope.len()), Bias::Left);
            let edit = rope.replace(start..end, &insert);
            map.sync(&rope, &edit);
            let text = rope.to_string();
            prop_assert_eq!(
                glyphs(&text, &map.snapshot()),
                glyphs(&text, &map_of(&rope, indented).snapshot())
            );
        }
    }
}
