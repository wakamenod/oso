//! Tests of a buffer shown as a table (ADR 0384, step 3).
//!
//! Must not depend on: `window`, `editor`, or threads: a measure runs here in the test.

use proptest::prelude::*;

use super::*;
use crate::buffer::{Mode, Replacement};
use crate::display_map::{DisplayPoint, row_clusters};
use crate::undo::Opening;

fn buffer(text: &str, separator: Separator) -> Buffer {
    let mut buffer = Buffer::from_text("t", text);
    assert!(buffer.set_mode(Mode::Csv));
    assert!(buffer.choose_separator(Some(separator)));
    buffer
}

fn measured(text: &str, separator: Separator) -> Buffer {
    let mut buffer = buffer(text, separator);
    measure_now(&mut buffer);
    buffer
}

fn measure_now(buffer: &mut Buffer) {
    let text = buffer.take_unmeasured().unwrap();
    let columns = measure(&text);
    assert!(buffer.take_measured(&text, columns));
    assert!(buffer.take_unmeasured().is_none(), "once");
}

/// The lines as they are drawn, all lined up.
fn drawn(buffer: &mut Buffer) -> Vec<String> {
    let lines = buffer.text().line_count();
    buffer.line_up(&one(0..lines), &[]);
    rows(buffer)
}

fn rows(buffer: &Buffer) -> Vec<String> {
    let display = buffer.drawn();
    (0..display.row_count())
        .map(|row| {
            let mut text = String::new();
            row_clusters(
                &display,
                DisplayPoint::new(row, 0),
                None,
                false,
                |cluster, _| {
                    cluster.for_each_run(|run| {
                        text.push_str(run.text);
                        if run.text == " " {
                            text.push_str(&" ".repeat(run.cells - 1));
                        }
                    });
                    std::ops::ControlFlow::Continue(())
                },
            );
            text
        })
        .collect()
}

/// One range of lines.
fn one(lines: Range<usize>) -> Vec<Range<usize>> {
    Vec::from([lines])
}

const TEA: &str = "店舗,商品,数量\n渋谷店,\"紅茶, 缶\",12\n,tea,3\n横浜駅前店,,1980\n";

#[test]
fn fields_are_lined_up_by_cells_with_numbers_at_the_right() {
    let mut buffer = measured(TEA, Separator::Comma);
    assert_eq!(
        drawn(&mut buffer),
        [
            "店舗      │商品      │数量",
            "渋谷店    │\"紅茶, 缶\"│  12",
            "          │tea       │   3",
            "横浜駅前店│          │1980",
            "",
        ]
    );
    // The text, and the view of it that everything but drawing reads, have none of it.
    assert_eq!(buffer.text().to_string(), TEA);
    assert!(!buffer.display().has_padding());
}

#[test]
fn a_first_column_of_numbers_and_an_empty_first_field_start_with_blanks() {
    let mut buffer = measured("n;a\n1;x\n;y\n1200;z\n", Separator::Semicolon);
    assert_eq!(
        drawn(&mut buffer)[..4],
        ["   n│a", "   1│x", "    │y", "1200│z"]
    );
}

#[test]
fn a_tab_takes_one_cell_after_every_field() {
    let mut buffer = measured("a\tb\tc\n1\tlonger than a stop\t3\n\t\tx\n", Separator::Tab);
    let rows = drawn(&mut buffer);
    let bars = |row: &str| -> Vec<usize> {
        row.match_indices('│')
            .map(|(at, _)| row[..at].chars().count())
            .collect()
    };
    assert_eq!(bars(&rows[0]), [7, 31]);
    assert_eq!(bars(&rows[1]), [7, 31]);
    assert_eq!(bars(&rows[2]), [7, 31]);
}

/// The lines as drawn with cursors at `cursors`.
fn drawn_with(buffer: &mut Buffer, cursors: &[usize]) -> Vec<String> {
    let lines = buffer.text().line_count();
    buffer.line_up(&one(0..lines), cursors);
    rows(buffer)
}

#[test]
fn a_field_too_wide_is_cut_and_whole_while_it_holds_a_cursor() {
    let long = "x".repeat(MOST_CELLS + 7);
    let text = format!("a,b\n{long},1\nc,2\n{},3\n", "y".repeat(MOST_CELLS));
    let mut buffer = measured(&text, Separator::Comma);
    let cut = format!("{}…│1", "x".repeat(MOST_CELLS - 1));
    let rows = drawn(&mut buffer);
    assert_eq!(rows[1], cut);
    assert_eq!(rows[2], format!("c{}│2", " ".repeat(MOST_CELLS - 1)));
    assert_eq!(
        rows[3],
        format!("{}│3", "y".repeat(MOST_CELLS)),
        "just fits"
    );
    let end = 4 + long.len();
    for (cursor, open) in [
        (3, false),
        (4, true),
        (30, true),
        (end, true),
        (end + 1, false),
    ] {
        let rows = drawn_with(&mut buffer, &[cursor]);
        let whole = format!("{long}│1");
        assert_eq!(rows[1], if open { &whole } else { &cut }[..], "{cursor}");
        assert_eq!(rows[2], format!("c{}│2", " ".repeat(MOST_CELLS - 1)));
    }
    // What reads the text has all of it.
    assert_eq!(buffer.text().to_string(), text);
    assert_eq!(
        buffer.display().offset_to_display_point(end).column,
        long.len()
    );
}

#[test]
fn a_cut_keeps_its_column_where_a_wide_character_does_not_fit() {
    let long = "茶".repeat(30);
    let mut buffer = measured(&format!("a,b\n{long},1\n{long}\n"), Separator::Comma);
    let rows = drawn(&mut buffer);
    assert_eq!(rows[1], format!("{}… │1", "茶".repeat(19)));
    assert_eq!(rows[2], format!("{}…", "茶".repeat(19)));
}

#[test]
fn each_line_of_a_field_is_cut_by_itself_and_all_open_together() {
    let (one, two) = ("x".repeat(60), "y".repeat(50));
    let text = format!("a,b\n1,\"{one}\n{two}\nz\n{two}\",3\n");
    let mut buffer = measured(&text, Separator::Comma);
    let cut = |c: &str| format!("{}…", c.repeat(MOST_CELLS - 1));
    let closed = [
        format!("1│\"{}…", "x".repeat(MOST_CELLS - 2)),
        cut("y"),
        "z".to_owned(),
        // Its end is where the column's is.
        format!("{}  │3", cut("y")),
    ];
    assert_eq!(drawn(&mut buffer)[1..5], closed);
    let z = text.find("\nz").unwrap() + 1;
    let open = drawn_with(&mut buffer, &[z]);
    assert_eq!(
        open[1..4],
        [format!("1│\"{one}"), two.clone(), "z".to_owned()]
    );
    assert_eq!(open[4], format!("{two}\"│3"));
    assert_eq!(drawn_with(&mut buffer, &[0])[1..5], closed);
}

/// What an edit wrote in a cut is never hidden by it, before the line is lined up again either.
#[test]
fn an_edit_in_what_is_hidden_drops_the_cut() {
    let long = "x".repeat(60);
    for (range, put) in [
        (50..50, "n"),
        (50..52, ""),
        (63..64, "\n"),
        (43..44, "q"),
        (60..70, ""),
    ] {
        let text = format!("a,b\n{long},1\nc,2\n{long},3\n");
        let mut buffer = measured(&text, Separator::Comma);
        let _ = drawn(&mut buffer);
        change(&mut buffer, range.clone(), put);
        let display = buffer.drawn();
        let kept = (0..display.row_count())
            .flat_map(|row| display.clusters(DisplayPoint::new(row, 0)))
            .filter(|cluster| cluster.kind == crate::display_map::CellKind::Cut);
        assert_eq!(kept.count(), 1, "the other row's alone: {range:?} {put:?}");
        let after = drawn(&mut buffer);
        buffer.table.lines.clear();
        assert_eq!(after, drawn(&mut buffer));
    }
}

#[test]
fn a_field_with_line_breaks_goes_on_at_the_edge_and_the_next_is_in_its_column() {
    let mut buffer = measured("a,b,c\n1,\"x\nyy\",z\n", Separator::Comma);
    let rows = drawn(&mut buffer);
    assert_eq!(rows[1], "1│\"x");
    assert_eq!(rows[0], "a│b │c");
    assert_eq!(rows[2], "yy\" │z");
}

fn change(buffer: &mut Buffer, range: Range<usize>, text: &str) {
    let staged = buffer
        .stage_edits(&[Replacement { range, text }])
        .unwrap()
        .unwrap();
    buffer.commit_edit(staged, Opening::New(None), None);
}

/// No column gets narrower, and no column of numbers turns, while the text is edited.
#[test]
fn typing_widens_a_column_and_never_narrows_or_turns_one() {
    let mut buffer = measured("n,a\n12,x\n7,y\n", Separator::Comma);
    assert_eq!(drawn(&mut buffer)[2], " 7│y");
    let mut edit = |range: Range<usize>, text: &str| {
        change(&mut buffer, range, text);
        drawn(&mut buffer)
    };
    // A minus alone is no number yet, and stays where a number would be.
    assert_eq!(edit(9..10, "-"), [" n│a", "12│x", " -│y", ""]);
    assert_eq!(edit(9..10, "-700"), ["   n│a", "  12│x", "-700│y", ""]);
    assert_eq!(edit(9..13, "7"), ["   n│a", "  12│x", "   7│y", ""]);
    // Shown anew, it is measured afresh.
    buffer.show_as_table(true);
    measure_now(&mut buffer);
    assert_eq!(drawn(&mut buffer)[2], " 7│y");
}

/// A key does one row again, and leaves what shows on the others as it was.
#[test]
fn a_key_lines_up_its_own_row_alone_and_a_line_break_all() {
    let text = format!("a,b\n{}", "xx,1\n".repeat(30));
    let mut buffer = measured(&text, Separator::Comma);
    let all = one(0..31);
    buffer.line_up(&all, &[]);
    change(&mut buffer, 24..24, "y");
    assert_eq!(buffer.table.lines, [0..5, 6..31]);
    buffer.line_up(&all, &[]);
    assert_eq!(rows(&buffer)[5], "yxx│1");
    assert_eq!(
        rows(&buffer)[6],
        "xx │1",
        "wider now, and so are the others"
    );
    // A quote or a line break changes how the lines after are read, and the first line how all are.
    for (at, put) in [(24, "\""), (24, "\n"), (1, "z")] {
        buffer.line_up(&all, &[]);
        change(&mut buffer, at..at, put);
        assert_ne!(buffer.table.revision, buffer.revision, "{put:?}");
    }
}

/// A quote opens a field only at its start, so what is typed or taken before one changes how all the lines
/// after are read, though no quote was typed.
#[test]
fn a_key_before_a_quote_lines_up_the_lines_after_it_too() {
    for (text, at, put) in [
        // The quote opens the rest of the text, and no more once a digit is before it.
        ("a,b\nc,d\n\",\n,\n,1,\n", 8..8, "1"),
        // It is a character, and opens one once a comma is before it, or nothing.
        ("a,b\nc,d\n1\",\n,\n,1,\n", 9..9, ","),
        ("a,b\nc,d\n1\",\n,\n,1,\n", 8..9, ""),
        // And one that closed its field closes it no more.
        ("a,b\nc,d\n\"x\",1\n,\n,1,\n", 8..9, ""),
    ] {
        let mut buffer = measured(text, Separator::Comma);
        let _ = drawn(&mut buffer);
        change(&mut buffer, at, put);
        let shown = drawn(&mut buffer);
        buffer.table.lines.clear();
        assert_eq!(shown, drawn(&mut buffer), "{text:?} {put:?}");
    }
}

/// A key in a line with quotes that changes nothing for the lines after does its own row alone.
#[test]
fn a_key_in_a_quoted_field_lines_up_its_own_row_alone() {
    let text = format!("a,b\n{}", "\"xx\",1\n".repeat(30));
    let mut buffer = measured(&text, Separator::Comma);
    buffer.line_up(&one(0..31), &[]);
    change(&mut buffer, 21..21, "y");
    assert_eq!(buffer.table.lines, [0..3, 4..31]);
}

#[test]
fn before_the_measure_the_lines_in_view_say_how_wide_and_the_rest_may_widen_once() {
    let text = "a,b\n1,x\n20000,y\n";
    let mut buffer = buffer(text, Separator::Comma);
    buffer.line_up(&one(0..2), &[]);
    assert_eq!(rows(&buffer)[..3], ["a│b", "1│x", "20000,y"]);
    measure_now(&mut buffer);
    buffer.line_up(&one(0..2), &[]);
    assert_eq!(rows(&buffer)[..2], ["    a│b", "    1│x"]);
}

#[test]
fn as_written_wrapped_or_secret_there_is_no_table() {
    let mut buffer = measured(TEA, Separator::Comma);
    let _ = drawn(&mut buffer);
    buffer.show_as_table(false);
    assert_eq!(drawn(&mut buffer)[1], "渋谷店,\"紅茶, 缶\",12");
    assert!(!buffer.drawn().has_padding());
    buffer.show_as_table(true);
    assert!(drawn(&mut buffer)[1].contains('│'));
    buffer.set_wraps(true);
    assert_eq!(drawn(&mut buffer)[1], "渋谷店,\"紅茶, 缶\",12");
    buffer.set_wraps(false);
    assert!(buffer.choose_separator(None));
    assert!(!buffer.shows_table() && buffer.take_unmeasured().is_none());
}

proptest! {
    /// The measure of the whole text knows each column as lining every line up does.
    #[test]
    fn a_measure_agrees_with_what_the_lines_say(text in "([a1 茶\"-]{0,4}[,\n]){0,20}") {
        let mut by_lines = buffer(&text, Separator::Comma);
        let Some(unmeasured) = by_lines.take_unmeasured() else {
            return Ok(());
        };
        let lines = by_lines.text().line_count();
        by_lines.line_up(&one(0..lines), &[]);
        let mut columns = measure(&unmeasured);
        let most = columns.len().max(by_lines.table.columns.len());
        columns.resize(most, Column::default());
        by_lines.table.columns.resize(most, Column::default());
        prop_assert_eq!(columns, by_lines.table.columns);
    }

    /// However a text is padded, each offset is found again from where it shows.
    #[test]
    fn offsets_and_points_of_a_padded_text_agree(text in "([a1茶]{0,3}[,\n]){0,12}") {
        let mut buffer = measured(&format!("a,b\n{text}"), Separator::Comma);
        let _ = drawn(&mut buffer);
        let display = buffer.drawn();
        for (at, _) in buffer.text().to_string().char_indices() {
            let point = display.offset_to_display_point(at);
            prop_assert_eq!(display.display_point_to_offset(point, crate::sum_tree::Bias::Left), at);
            let cursor = display.offset_to_cursor_point(at);
            prop_assert!(cursor <= point);
            prop_assert_eq!(display.display_point_to_offset(cursor, crate::sum_tree::Bias::Left), at);
        }
    }

    /// As the next one, with fields that are cut and cursors that go in and out of them.
    #[test]
    fn cut_bit_by_bit_a_text_shows_as_one_cut_at_once(
        parts in prop::collection::vec(0usize..9, 4..30),
        steps in prop::collection::vec(
            (0usize..12, 1usize..6, 0usize..400, 0usize..60, 0usize..10, 0usize..400),
            1..8,
        ),
    ) {
        let (long, wide) = ("x".repeat(45), "茶".repeat(23));
        let part = |k: usize| ["a", "1", "茶", ",", ",", "\"", "\n", &long, &wide, ""][k];
        let text: String = parts.iter().map(|&k| part(k)).collect();
        let mut buffer = measured(&format!("a,b\n{text}"), Separator::Comma);
        let clip = |buffer: &Buffer, at: usize| {
            let text = buffer.text();
            text.clip_offset(at.min(text.len()), crate::sum_tree::Bias::Left)
        };
        let mut cursor = 0;
        for (start, len, at, taken, put, next) in steps {
            let count = buffer.text().line_count();
            let start = start.min(count - 1);
            cursor = clip(&buffer, cursor);
            buffer.line_up(&one(start..(start + len).min(count)), &[cursor]);
            let taken = clip(&buffer, at)..clip(&buffer, at + taken);
            if !(taken.is_empty() && part(put).is_empty()) {
                change(&mut buffer, taken, part(put));
            }
            cursor = next;
        }
        cursor = clip(&buffer, cursor);
        let bit_by_bit = drawn_with(&mut buffer, &[cursor]);
        let display = buffer.drawn();
        for (at, _) in buffer.text().to_string().char_indices() {
            let point = display.offset_to_display_point(at);
            let found = display.display_point_to_offset(point, crate::sum_tree::Bias::Left);
            prop_assert!(found <= at);
            prop_assert_eq!(display.offset_to_display_point(found), point);
        }
        // Asked for one after another they are where each is by itself, also going back.
        let mut points = crate::display_map::Points::new(&display);
        let asked = (0..=display.len()).chain([parts.len(), 0, 9]);
        for (k, at) in asked.enumerate() {
            let at = buffer.text().clip_offset(at.min(display.len()), crate::sum_tree::Bias::Left);
            let end = k % 2 == 1;
            let alone = match end {
                true => display.offset_to_end_point(at),
                false => display.offset_to_display_point(at),
            };
            prop_assert_eq!(points.of(at, end), alone, "{} {}", at, end);
        }
        buffer.table.lines.clear();
        prop_assert_eq!(&bit_by_bit, &drawn_with(&mut buffer, &[cursor]));
    }

    /// Lined up bit by bit, with edits between, a text shows as one lined up at once whose columns are as
    /// wide. The texts and the edits are rich in what parts fields and rows, as what an edit changes for the
    /// lines after it hangs on that.
    #[test]
    fn lining_up_bit_by_bit_gives_what_all_at_once_does(
        text in "([a1茶]{0,2}[,\"\n]){4,30}",
        steps in prop::collection::vec(
            (0usize..12, 1usize..6, 0usize..80, 0usize..4, "[a1,,\"\"\n]{0,2}"),
            1..8,
        ),
    ) {
        let mut buffer = measured(&format!("a,b\n{text}"), Separator::Comma);
        for (start, len, at, taken, put) in steps {
            let count = buffer.text().line_count();
            let start = start.min(count - 1);
            buffer.line_up(&one(start..(start + len).min(count)), &[]);
            let clip = |at: usize| {
                let text = buffer.text();
                text.clip_offset(at.min(text.len()), crate::sum_tree::Bias::Left)
            };
            let taken = clip(at)..clip(at + taken);
            if !(taken.is_empty() && put.is_empty()) {
                change(&mut buffer, taken, &put);
            }
        }
        let bit_by_bit = drawn(&mut buffer);
        let columns = buffer.table.columns.clone();
        buffer.table.lines.clear();
        prop_assert_eq!(&bit_by_bit, &drawn(&mut buffer));
        prop_assert_eq!(columns, buffer.table.columns);
    }
}
