//! Tests of a table's rows in a buffer of their own (ADR 0384, step 7): what is asked and shown, the way back to a
//! row through edits, and what is refused or given up.
//!
//! Must not depend on: `command` or `keymap`; the host's thread is run here in place.

use proptest::prelude::*;

use super::*;
use crate::buffer::{Mode, Replacement};
use crate::csv::Separator;
use crate::display_map::{DisplayPoint, row_clusters};
use crate::editor::edit_tests::{cursors, set_at, text};
use crate::editor::{Gutter, VisualAids};
use crate::window::ViewSize;

const SALES: &str = "shop,who,sales\nKobe,Abe,300\nOsaka,Mori,1200\nNara,Abe,45\nKyoto,Mori,300\n";

/// An editor showing `marked` as a table, with a cursor at the `@` mark, which is taken out.
fn editor_at(marked: &str) -> (Editor, BufferId) {
    let at = marked.find('@').unwrap();
    let mut buffer = Buffer::from_text("sales.csv", &marked.replace('@', ""));
    assert!(buffer.set_mode(Mode::Csv));
    assert!(buffer.choose_separator(Some(Separator::Comma)));
    buffer.set_wraps(false);
    let mut editor = Editor::with_buffer(buffer);
    editor.set_visual_aids(VisualAids {
        line_numbers: true,
        ..VisualAids::default()
    });
    editor.set_view_size(ViewSize::new(12, 80));
    editor.windows[0].selections = set_at(&[at]);
    editor.follow_cursor();
    let id = editor.window().buffer();
    (editor, id)
}

/// Does what the lists ask for, as the host does, of which the newest counts for each list, and lines up what shows.
fn work(editor: &mut Editor) {
    let mut asks = editor.take_list_asks();
    while let Some((list, ask)) = asks.pop() {
        asks.retain(|(other, _)| *other != list);
        if let Some(ask) = ask {
            editor.rows_listed(list, ask.run(&|| false));
        }
    }
    editor.follow_cursor();
    editor.line_up_tables();
}

/// Runs `command` as one of the person's, and what it asks for.
fn run<R>(editor: &mut Editor, command: impl FnOnce(&mut Editor) -> R) -> R {
    editor.begin_undo_group();
    let out = command(editor);
    editor.end_undo_group();
    work(editor);
    out
}

fn sort(editor: &mut Editor) {
    assert_eq!(run(editor, Editor::sort_rows), Ok(()));
}

fn filter(editor: &mut Editor, words: &str) {
    assert_eq!(run(editor, |editor| editor.filter_rows(words)), Ok(()));
}

/// The first field of each row of the selected list, with a `@` before the one that has the cursor.
fn firsts(editor: &Editor) -> String {
    let (window, buffer) = editor.current();
    assert!(buffer.is_table_list() && buffer.read_only().is_some());
    let cursor = buffer.text().offset_to_point(cursors(window)[0]).row;
    let text = buffer.text().to_string();
    let rows = text.lines().enumerate().skip(1).map(|(line, row)| {
        let mark = if line == cursor { "@" } else { "" };
        format!("{mark}{}", row.split(',').next().unwrap())
    });
    rows.collect::<Vec<_>>().join(" ")
}

fn note(editor: &Editor) -> &str {
    editor.current().1.mode_note()
}

fn go_to(editor: &mut Editor, what: &str) {
    let at = editor.current().1.text().to_string().find(what).unwrap();
    let selected = editor.selected;
    editor.windows[selected].selections = set_at(&[at]);
}

fn gutter(editor: &Editor) -> String {
    let mut gutter = Gutter::default();
    editor.gutter_into(editor.tiled().0.id(), &editor.screen_now(), &mut gutter);
    let rows: Vec<&str> = gutter.rows().map(|(text, _)| text.trim()).collect();
    rows.join(" ")
}

/// Writes `text` over `range` in `buffer`, as an edit in another window.
fn write(editor: &mut Editor, buffer: BufferId, range: std::ops::Range<usize>, text: &str) {
    let edit = Replacement { range, text };
    editor.begin_undo_group();
    editor.apply_edits(buffer, &[edit]).unwrap();
    editor.end_undo_group();
}

#[test]
fn a_table_is_listed_by_the_column_at_the_cursor() {
    let (mut editor, table) = editor_at(&SALES.replace("Nara,Abe,45", "Nara,Abe,@45"));
    sort(&mut editor);
    let name = editor.current().1.name().to_owned();
    assert_eq!(name, "*Table: sales.csv*");
    assert_eq!(firsts(&editor), "@Nara Kobe Kyoto Osaka");
    assert_eq!(note(&editor), "sales ↑ · 4 rows");
    assert_eq!(text(&editor, table), SALES, "the file keeps its order");
    assert_eq!(gutter(&editor), "1 4 2 5 3 ", "the file's line numbers");
    // Down, and then as the file has them; the cursor stays on its row.
    sort(&mut editor);
    assert_eq!(firsts(&editor), "Osaka Kobe Kyoto @Nara");
    assert_eq!(note(&editor), "sales ↓ · 4 rows");
    sort(&mut editor);
    assert_eq!(firsts(&editor), "Kobe Osaka @Nara Kyoto");
    assert_eq!(note(&editor), "4 rows");
}

/// From the names a list keeps the cursor there, so that the same key turns the order round.
#[test]
fn a_cursor_at_a_name_stays_at_it() {
    let (mut editor, _) = editor_at(&SALES.replace("sales", "sa@les"));
    for noted in ["sales ↑ · 4 rows", "sales ↓ · 4 rows", "4 rows"] {
        sort(&mut editor);
        assert_eq!((note(&editor), cursors(editor.window())), (noted, vec![11]));
    }
}

/// The columns are lined up before the cursor is followed: a table that fits is not moved aside.
#[test]
fn a_list_that_fits_is_not_moved_aside() {
    let long = "x".repeat(200);
    let text = format!("a,b,c\n{long},1,@2\ny,1,1\n");
    let (mut editor, _) = editor_at(&text);
    for _ in 0..2 {
        sort(&mut editor);
        assert_eq!(editor.window().scroll().left, 0);
    }
}

#[test]
fn rows_that_are_equal_keep_the_order_of_the_column_before() {
    let (mut editor, _) = editor_at(&SALES.replace("Kobe,", "@Kobe,"));
    sort(&mut editor);
    assert_eq!(firsts(&editor), "@Kobe Kyoto Nara Osaka");
    go_to(&mut editor, "Abe");
    sort(&mut editor);
    assert_eq!(firsts(&editor), "@Kobe Nara Kyoto Osaka");
    assert_eq!(note(&editor), "who ↑, shop ↑ · 4 rows");
    // A column sorted by before counts most again, and only once.
    go_to(&mut editor, "Kobe");
    sort(&mut editor);
    assert_eq!(note(&editor), "shop ↑, who ↑ · 4 rows");
}

#[test]
fn words_leave_rows_out_and_more_words_leave_out_more() {
    let (mut editor, _) = editor_at(&SALES.replace("Kyoto", "@Kyoto"));
    filter(&mut editor, " sales=300 ");
    assert_eq!(firsts(&editor), "Kobe @Kyoto");
    assert_eq!(note(&editor), "sales=300 · 2 of 4 rows");
    filter(&mut editor, "!mori");
    assert_eq!(firsts(&editor), "@Kobe", "its row is not there: the first");
    let marked = |editor: &Editor| {
        let (window, buffer) = editor.current();
        buffer.text().to_string()[cursors(window)[0]..].to_owned()
    };
    go_to(&mut editor, "300");
    filter(&mut editor, "");
    filter(&mut editor, "!300");
    assert_eq!(marked(&editor), "1200\nNara,Abe,45\n", "in the same column");
    filter(&mut editor, "");
    go_to(&mut editor, "Kobe");
    filter(&mut editor, "sales=300 !mori");
    assert_eq!(note(&editor), "sales=300 !mori · 1 of 4 rows");
    go_to(&mut editor, "300");
    sort(&mut editor);
    assert_eq!(note(&editor), "sales ↑ · sales=300 !mori · 1 of 4 rows");
    filter(&mut editor, "");
    assert_eq!(firsts(&editor), "Nara @Kobe Kyoto Osaka");
    assert_eq!(
        run(&mut editor, |editor| editor.filter_rows(" ")),
        Err(ListFailed::NoWords)
    );
    filter(&mut editor, "nothing");
    assert_eq!(firsts(&editor), "");
    assert_eq!(note(&editor), "sales ↑ · nothing · 0 of 4 rows");
}

/// It leads to the same place of the same row, after edits before it and an undo too, and not once the row changed.
#[test]
fn a_row_leads_back_through_the_edits_since() {
    let (mut editor, table) = editor_at(&SALES.replace("Nara,Abe,45", "Nara,Abe,@45"));
    sort(&mut editor);
    let list = editor.window().buffer();
    let back = |editor: &mut Editor| {
        editor.show(list);
        go_to(editor, "be,45");
        let went = run(editor, Editor::visit_row);
        let at = (editor.window().buffer() == table)
            .then(|| text(editor, table)[cursors(editor.window())[0]..].to_owned());
        (went, at.map(|rest| rest.lines().next().unwrap().to_owned()))
    };
    let there = (Ok(()), Some("be,45".to_owned()));
    assert_eq!(back(&mut editor), there);
    write(&mut editor, table, 15..15, "Sakai,Abe,1\n");
    assert_eq!(back(&mut editor), there);
    editor.show(list);
    assert_eq!(note(&editor), "sales ↑ · 4 rows · the table changed, g");
    let nara = text(&editor, table).find("Nara").unwrap();
    write(&mut editor, table, nara..nara, "Otsu,Abe,2\n");
    assert_eq!(back(&mut editor), there, "a row typed right before it");
    let nara = text(&editor, table).find("Nara").unwrap();
    write(&mut editor, table, nara..nara + 1, "n");
    assert_eq!(back(&mut editor), (Err(ListFailed::Changed), None));
    assert_eq!(firsts(&editor), "@Nara Kobe Kyoto Osaka", "the list stays");
    assert_eq!(run(&mut editor, Editor::list_rows_again), Ok(()));
    assert_eq!(firsts(&editor), "Sakai Otsu @nara Kobe Kyoto Osaka");
    assert_eq!(note(&editor), "sales ↑ · 6 rows");
    assert_eq!(back(&mut editor), there);
    // The names lead to the names.
    editor.show(list);
    go_to(&mut editor, "who");
    assert_eq!(run(&mut editor, Editor::visit_row), Ok(()));
    assert_eq!(cursors(editor.window()), [5]);
    editor.kill_buffer(table);
    editor.show(list);
    assert_eq!(run(&mut editor, Editor::visit_row), Err(ListFailed::Closed));
    assert_eq!(
        run(&mut editor, Editor::list_rows_again),
        Err(ListFailed::Closed)
    );
    go_to(&mut editor, "Abe");
    sort(&mut editor);
    assert_eq!(note(&editor), "who ↑, sales ↑ · 6 rows");
}

#[test]
fn a_text_whose_edits_are_not_known_leads_back_to_nothing() {
    let (mut editor, table) = editor_at(&SALES.replace("Kobe", "@Kobe"));
    sort(&mut editor);
    editor.lists_follow(table, None);
    assert!(note(&editor).ends_with("the table changed, g"));
    assert_eq!(
        run(&mut editor, Editor::visit_row),
        Err(ListFailed::ReadAgain)
    );
    assert_eq!(run(&mut editor, Editor::list_rows_again), Ok(()));
    assert_eq!(run(&mut editor, Editor::visit_row), Ok(()));
}

/// The arrow is drawn after the name alone, in the column's room, and the text has none.
#[test]
fn an_arrow_shows_at_the_name_of_the_column_sorted_by() {
    let (mut editor, _) = editor_at(&SALES.replace("Nara,Abe,45", "Nara,Abe,@45"));
    let drawn = |editor: &Editor| {
        let display = editor.current().1.drawn();
        let row = |row| {
            let (mut text, start) = (String::new(), DisplayPoint::new(row, 0));
            row_clusters(&display, start, None, false, |cluster, _| {
                cluster.for_each_run(|run| {
                    text.push_str(run.text);
                    if run.text == " " {
                        text.push_str(&" ".repeat(run.cells - 1));
                    }
                });
                std::ops::ControlFlow::Continue(())
            });
            text
        };
        [0, 1, 2].map(row)
    };
    sort(&mut editor);
    assert_eq!(
        drawn(&editor),
        [
            "shop │who │sales ↑",
            "Nara │Abe │     45",
            "Kobe │Abe │    300"
        ]
    );
    go_to(&mut editor, "shop");
    sort(&mut editor);
    sort(&mut editor);
    assert_eq!(
        drawn(&editor),
        [
            "shop ↓│who │  sales",
            "Osaka │Mori│   1200",
            "Nara  │Abe │     45"
        ]
    );
    assert!(!editor.current().1.text().to_string().contains('↓'));
}

/// What is asked while work goes on takes the place of it, and what came of that is not shown.
#[test]
fn the_newest_order_counts_and_a_stopped_one_leaves_no_trace() {
    let (mut editor, table) = editor_at(&SALES.replace("Kobe", "@Kobe"));
    assert_eq!(editor.sort_rows(), Ok(()));
    let list = editor.window().buffer();
    assert_eq!(
        (text(&editor, list), note(&editor)),
        (String::new(), "listing…")
    );
    assert_eq!(editor.visit_row(), Err(ListFailed::NoList));
    // Before there is any row, it goes again, and the table is back.
    assert!(editor.stop_listing() && !editor.stop_listing());
    assert_eq!(editor.window().buffer(), table);
    assert!(editor.buffer(list).is_none());
    let asks = editor.take_list_asks();
    assert!(
        asks.last()
            .is_some_and(|(of, ask)| *of == list && ask.is_none())
    );
    sort(&mut editor);
    assert_eq!(editor.sort_rows(), Ok(()));
    let first = editor.take_list_asks().pop().unwrap();
    assert_eq!(
        editor.filter_rows("mori"),
        Ok(()),
        "over the order asked for"
    );
    work(&mut editor);
    assert_eq!(note(&editor), "shop ↓ · mori · 2 of 4 rows");
    let late = first.1.unwrap().run(&|| false);
    editor.rows_listed(first.0, late);
    assert_eq!(firsts(&editor), "@Osaka Kyoto");
    // A failure, or C-g, leaves what shows and what is asked next as they were.
    assert_eq!(editor.filter_rows("abe"), Ok(()));
    assert!(editor.stop_listing());
    assert_eq!(note(&editor), "shop ↓ · mori · 2 of 4 rows");
    filter(&mut editor, "!osaka");
    assert_eq!(note(&editor), "shop ↓ · mori !osaka · 1 of 4 rows");
}

#[test]
fn what_is_no_table_has_no_list() {
    let (mut editor, table) = editor_at("a@,b\n");
    assert_eq!(
        run(&mut editor, Editor::list_rows_again),
        Err(ListFailed::NoList)
    );
    assert_eq!(run(&mut editor, Editor::visit_row), Err(ListFailed::NoList));
    assert_eq!(
        run(&mut editor, |editor| editor.filter_rows("")),
        Err(ListFailed::NoWords)
    );
    editor.buffer_mut(table).unwrap().treat_as_secret();
    assert_eq!(
        run(&mut editor, Editor::sort_rows),
        Err(ListFailed::NoColumns)
    );
    assert_eq!(
        run(&mut editor, |editor| editor.filter_rows("a")),
        Err(ListFailed::NoColumns)
    );
    assert_eq!(editor.window().buffer(), table);
}

/// A table edited while its rows are read is listed as it was when asked, which the header says, and its rows lead
/// back through those edits.
#[test]
fn an_edit_while_the_rows_are_read_is_said_and_followed() {
    let (mut editor, table) = editor_at(&SALES.replace("Nara,Abe,45", "Nara,Abe,@45"));
    assert_eq!(editor.sort_rows(), Ok(()));
    write(&mut editor, table, 15..15, "Sakai,Abe,1\n");
    work(&mut editor);
    assert_eq!(firsts(&editor), "@Nara Kobe Kyoto Osaka");
    assert_eq!(note(&editor), "sales ↑ · 4 rows · the table changed, g");
    assert_eq!(run(&mut editor, Editor::visit_row), Ok(()));
    let at = cursors(editor.window())[0];
    assert!(text(&editor, table)[at..].starts_with("45\nKyoto"));
}

/// What keeps a table from agents keeps its list, whose name says nothing of the text.
#[test]
fn a_list_takes_what_keeps_its_table_from_agents() {
    let (mut editor, table) = editor_at(&SALES.replace("Kobe", "@Kobe"));
    sort(&mut editor);
    let list = editor.current().1;
    assert!(!list.withheld_from_agents() && !list.kept_from_agent_changes());
    // Since the list was made, too.
    let buffer = editor.buffer_mut(table).unwrap();
    buffer.withhold_from_agents();
    buffer.keep_from_agent_changes();
    sort(&mut editor);
    let list = editor.current().1;
    assert!(list.withheld_from_agents() && list.kept_from_agent_changes());
    assert_eq!(list.name(), "*Table: sales.csv*");
}

proptest! {
    /// Whatever is done to a table after it was listed, each row that leads back does to one of the same bytes, and a
    /// row that no edit touched does lead back.
    #[test]
    fn rows_lead_back_to_the_same_bytes(
        rows in prop::collection::vec("[ab1]{1,2},[0-9]{1,2}", 1..6),
        edits in prop::collection::vec((0usize..40, 0usize..4, "[a1,\n]{0,3}"), 0..4),
        column in 0usize..2,
    ) {
        let source = format!("n,m\n{}\n", rows.join("\n"));
        let at = if column == 0 { "@n,m" } else { "n,@m" };
        let (mut editor, table) = editor_at(&source.replacen("n,m", at, 1));
        sort(&mut editor);
        let list = editor.window().buffer();
        let listed = text(&editor, list);
        for (start, len, with) in &edits {
            let held = text(&editor, table).len();
            let start = start % (held + 1);
            write(&mut editor, table, start..(start + len).min(held), with);
        }
        let now = text(&editor, table);
        let mut line = 4;
        for row in listed.lines().skip(1) {
            editor.show(list);
            editor.windows[editor.selected].selections = set_at(&[line]);
            if run(&mut editor, Editor::visit_row) == Ok(()) {
                let at = cursors(editor.window())[0];
                prop_assert!(now[at..].starts_with(row));
                prop_assert!(at == 0 || now.as_bytes()[at - 1] == b'\n');
            } else {
                prop_assert!(!edits.is_empty());
            }
            line += row.len() + 1;
        }
    }
}
