//! The tests of the task list's text: its lines, their looks, its fixed height and what a list
//! of a thousand costs (ADR 0191, E3; ADR 0193).
//!
//! Must not depend on: the editor or processes; the lists are written by hand.

use oso_core::display_map::text_clusters;

use super::super::api::Id;
use super::super::list::tests::{lists, project, task};
use super::super::list::{Lists, View};
use super::{Drawn, Look, Size, draw};

/// 2026-11-29 12:00:00 UTC.
const NOW: i64 = 1_795_953_600;

const WIDE: Size = Size {
    columns: 100,
    rows: 29,
};

fn cells(text: &str) -> usize {
    text_clusters(text, 0).map(|cluster| cluster.cells).sum()
}

fn lines(drawn: &Drawn) -> Vec<&str> {
    drawn.text.split('\n').collect()
}

/// The looks over the first `needle` in the text, from its first byte.
fn looks_at(drawn: &Drawn, needle: &str) -> Vec<Look> {
    let at = drawn
        .text
        .find(needle)
        .unwrap_or_else(|| panic!("no {needle:?} in\n{}", drawn.text));
    (drawn.looks.iter())
        .filter(|(range, _)| range.contains(&at))
        .map(|(_, look)| *look)
        .collect()
}

/// A row as the list writes it: its marks, its title in 48 cells, two blanks, its side in 20.
fn row(current: bool, working: bool, title: &str, side: &str) -> String {
    let mark = if current { '›' } else { ' ' };
    let work = if working { '▶' } else { ' ' };
    format!("{mark} {work} {title:<48}  {side:<20}")
}

fn small() -> Lists {
    let mut lists = lists([2, 1, 0, 0, 0, 0], 1);
    lists.tasks[0][1].working = true;
    lists
}

#[test]
fn a_list_is_written_as_enghi_el_s_posframe() {
    let lists = small();
    let view = View::new(&lists);
    let drawn = draw(&lists, &view, WIDE, NOW);
    let mut expected = vec![
        String::new(),
        "Inbox 2 · Next 1 · Waiting 0 · Scheduled 0 · Later 0 · Someday 0 · Projects 1".into(),
        String::new(),
        row(true, false, "task 101", ""),
        row(false, true, "task 102", ""),
    ];
    expected.extend(std::iter::repeat_n(String::new(), 13));
    expected.extend([
        String::new(),
        "─".repeat(74),
        " Move to          Finish      Task          View".into(),
        "  n  Next          d  Done     .  Start      RET  Details".into(),
        "  p  Project       S  Skip     t  Rename     o    Open URL".into(),
        "  l  Later         x  Drop     f  File".into(),
        "  w  Waiting".into(),
        "  s  Scheduled".into(),
        "  m  Someday".into(),
        String::new(),
        "  j/k  Move    Tab  List    g  Refresh    q  Quit".into(),
    ]);
    assert_eq!(lines(&drawn), expected);
    // The cursor is at the chosen row's start.
    assert_eq!(drawn.cursor, drawn.text.find("›   task 101").unwrap());
}

#[test]
fn its_looks_are_enghi_el_s_faces() {
    let lists = small();
    let view = View::new(&lists);
    let drawn = draw(&lists, &view, WIDE, NOW);
    assert_eq!(looks_at(&drawn, "Inbox 2"), [Look::Strong]);
    assert_eq!(looks_at(&drawn, "Next 1"), [Look::Quiet]);
    assert_eq!(looks_at(&drawn, " · "), [Look::Quiet]);
    // The chosen row is lit whole, to its last cell, and looks no other way; a working task's
    // mark looks as one.
    let chosen = row(true, false, "task 101", "");
    let at = drawn.text.find(&chosen).unwrap();
    assert!(
        (drawn.looks.iter())
            .any(|(range, look)| *look == Look::Current && *range == (at..at + chosen.len())),
        "{:?}",
        drawn.looks
    );
    assert_eq!(looks_at(&drawn, "task 101"), [Look::Current]);
    assert_eq!(looks_at(&drawn, "▶"), [Look::Working]);
    assert_eq!(looks_at(&drawn, "task 102"), []);
    assert_eq!(looks_at(&drawn, "Move to"), [Look::Heading]);
    assert_eq!(looks_at(&drawn, " RET "), [Look::Key]);
    assert_eq!(looks_at(&drawn, " j/k "), [Look::Key]);
    assert_eq!(looks_at(&drawn, "Refresh"), [Look::Quiet]);
    assert_eq!(looks_at(&drawn, "─"), [Look::Quiet]);
    // Looks are in order and never overlap but for the chosen row's.
    for pair in drawn.looks.windows(2) {
        assert!(pair[0].0.start <= pair[1].0.start, "{:?}", drawn.looks);
    }
}

#[test]
fn the_side_column_says_what_each_list_waits_on() {
    let mut lists = lists([2, 3, 1, 1, 0, 0], 3);
    lists.tasks[0][0].created_at = "2026-11-29 01:00:00".into();
    lists.tasks[0][1].created_at = "2026-11-26 10:00:00".into();
    lists.tasks[1][0].project_title = "Move house".into();
    lists.tasks[1][1].area = "Home".into();
    lists.tasks[1][2].project_title = "x".repeat(30);
    lists.tasks[2][0].waiting_for = "Sato".into();
    lists.tasks[3][0].scheduled_on = "2026-12-03".into();
    lists.projects[0].area = "Work".into();
    lists.stalled.insert(Id::of(2).unwrap());
    let mut view = View::new(&lists);
    let drawn = draw(&lists, &view, WIDE, NOW);
    assert!(drawn.text.contains(&row(true, false, "task 101", "today")));
    assert!(
        drawn
            .text
            .contains(&row(false, false, "task 102", "3 d. ago"))
    );
    assert_eq!(looks_at(&drawn, "3 d. ago"), [Look::Quiet]);
    view.turn(&lists, false);
    let drawn = draw(&lists, &view, WIDE, NOW);
    assert!(
        drawn
            .text
            .contains(&row(true, false, "task 201", "Move house"))
    );
    assert!(drawn.text.contains(&row(false, false, "task 202", "Home")));
    let cut = format!("{}…", "x".repeat(19));
    assert!(drawn.text.contains(&row(false, false, "task 203", &cut)));
    view.turn(&lists, false);
    let drawn = draw(&lists, &view, WIDE, NOW);
    assert!(drawn.text.contains(&row(true, false, "task 301", "Sato")));
    view.turn(&lists, false);
    let drawn = draw(&lists, &view, WIDE, NOW);
    assert!(
        drawn
            .text
            .contains(&row(true, false, "task 401", "2026-12-03"))
    );
    for _ in 0..4 {
        view.turn(&lists, true);
    }
    let drawn = draw(&lists, &view, WIDE, NOW);
    assert!(drawn.text.contains(&row(true, false, "project 1", "Work")));
    assert!(
        drawn
            .text
            .contains(&row(false, false, "project 2", "no next"))
    );
    assert!(drawn.text.contains(&row(false, false, "project 3", "")));
    assert_eq!(looks_at(&drawn, "no next"), [Look::Alert]);
    // The projects' keys are theirs, `m` among them (E5).
    assert!(drawn.text.contains(" Status"), "{}", drawn.text);
    assert!(drawn.text.contains("m  Someday"), "{}", drawn.text);
    assert!(!drawn.text.contains("s  Scheduled"), "{}", drawn.text);
    assert!(!drawn.text.contains("Move to"), "{}", drawn.text);
}

#[test]
fn a_long_list_scrolls_with_the_chosen_row_near_the_middle() {
    let lists = lists([40, 0, 0, 0, 0, 0], 0);
    let mut view = View::new(&lists);
    for _ in 0..20 {
        view.down(&lists);
    }
    let drawn = draw(&lists, &view, WIDE, NOW);
    let lines = lines(&drawn);
    assert_eq!(lines[2], "   ↑ 13 more");
    assert_eq!(lines[3], row(false, false, "task 114", ""));
    assert_eq!(lines[10], row(true, false, "task 121", ""));
    assert_eq!(lines[17], row(false, false, "task 128", ""));
    assert_eq!(lines[18], "   ↓ 12 more");
    assert_eq!(looks_at(&drawn, "↑ 13 more"), [Look::Quiet]);
    // At the end, the last rows fill the window.
    for _ in 0..30 {
        view.down(&lists);
    }
    let drawn = draw(&lists, &view, WIDE, NOW);
    let lines = super::tests::lines(&drawn);
    assert_eq!(lines[2], "   ↑ 25 more");
    assert_eq!(lines[17], row(true, false, "task 140", ""));
    assert_eq!(lines[18], "");
}

#[test]
fn its_height_is_fixed_whichever_list_shows() {
    let lists = lists([40, 0, 3, 0, 0, 0], 2);
    let mut view = View::new(&lists);
    let mut heights = Vec::new();
    for _ in 0..7 {
        let drawn = draw(&lists, &view, WIDE, NOW);
        heights.push(lines(&drawn).len());
        view.turn(&lists, false);
    }
    assert!(heights.iter().all(|&h| h == heights[0]), "{heights:?}");
    assert!(heights[0] <= WIDE.rows, "{heights:?}");
    // An empty list says so, on the row the cursor goes to.
    view.tab = 1;
    let drawn = draw(&lists, &view, WIDE, NOW);
    assert_eq!(lines(&drawn)[3], "   (empty)");
    assert_eq!(looks_at(&drawn, "(empty)"), [Look::Quiet]);
    assert_eq!(drawn.cursor, drawn.text.find("   (empty)").unwrap());
}

#[test]
fn a_shorter_float_shows_fewer_rows_and_keeps_the_keys() {
    let lists = lists([40, 0, 0, 0, 0, 0], 0);
    let view = View::new(&lists);
    let size = Size {
        columns: 100,
        rows: 20,
    };
    let drawn = draw(&lists, &view, size, NOW);
    let lines = lines(&drawn);
    assert_eq!(lines.len(), 20);
    assert_eq!(lines[8], row(false, false, "task 106", ""));
    assert_eq!(lines[9], "   ↓ 34 more");
    assert!(lines[19].contains("Quit"), "{lines:?}");
    // However few its rows, a row is shown, at the narrowest a float is.
    for rows in 0..12 {
        let drawn = draw(&lists, &view, Size { columns: 40, rows }, NOW);
        assert!(drawn.text.contains("task 101"), "{rows}");
    }
}

#[test]
fn every_line_fits_the_float_s_columns_by_cells() {
    let mut lists = lists([3, 0, 0, 0, 0, 0], 0);
    lists.tasks[0][0].title = "日本語のとても長い題名".repeat(10);
    lists.tasks[0][1].title = "👩‍👩‍👧".repeat(40);
    let mut view = View::new(&lists);
    view.last = Some("→ Someday: ".to_owned() + &"長".repeat(200));
    for columns in [40, 61, 74, 100] {
        let size = Size { columns, rows: 28 };
        let drawn = draw(&lists, &view, size, NOW);
        for line in lines(&drawn) {
            assert!(cells(line) <= columns, "{columns}: {line:?}");
        }
        assert!(lines(&drawn)[0].ends_with('…'), "{columns}");
    }
    // At the full width, a cut title still takes its 48 cells, so the side column lines up.
    let drawn = draw(&lists, &view, WIDE, NOW);
    let lines = lines(&drawn);
    assert_eq!(cells(lines[3]), 74);
    assert_eq!(cells(lines[4]), 74);
    assert!(lines[3].contains('…'));
}

#[test]
fn a_thousand_rows_a_list_cost_what_fifteen_do() {
    let mut lists = lists([1000; 6], 1000);
    for tasks in &mut lists.tasks {
        for task in tasks.iter_mut() {
            task.title = "長".repeat(500);
        }
    }
    let mut view = View::new(&lists);
    for _ in 0..500 {
        view.down(&lists);
    }
    let drawn = draw(&lists, &view, WIDE, NOW);
    // Only the rows shown are written: some 28 lines of at most 100 cells.
    assert!(drawn.text.len() < 28 * 100 * 4, "{}", drawn.text.len());
    assert!(drawn.looks.len() < 100, "{}", drawn.looks.len());
    assert!(drawn.text.contains("Inbox 1000 · Next 1000"));
    let _ = (task(1), project(1));
}

#[test]
fn the_projects_list_shows_its_own_keys_in_the_same_room() {
    let lists = small();
    let mut view = View::new(&lists);
    view.tab = 6;
    let drawn = draw(&lists, &view, WIDE, NOW);
    let lines = lines(&drawn);
    let rule = lines.iter().position(|line| line.starts_with('─')).unwrap();
    assert_eq!(
        lines[rule + 1..rule + 5],
        [
            " Project         Status         View",
            "  a  Add next     d  Done        RET  Details",
            "  t  Rename       m  Someday     o    Open URL",
            "                  x  Drop",
        ]
    );
    // The room of the tasks' taller table is kept, so the float keeps its size.
    assert_eq!(lines.len(), lines_of_tasks());
}

/// How many lines the Inbox of `small` is drawn in.
fn lines_of_tasks() -> usize {
    let lists = small();
    lines(&draw(&lists, &View::new(&lists), WIDE, NOW)).len()
}
