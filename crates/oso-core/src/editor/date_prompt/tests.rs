//! Tests of the date prompt on the editor (ADR 0193): what its calendar follows, what its keys
//! write, what it gives, and where it floats.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use super::super::Editor;
use crate::buffer::{Buffer, Replacement};
use crate::date::Date;
use crate::frame::FrameSize;
use crate::minibuffer::{CALENDAR_ROWS, Kind, Outcome, PromptError};

fn date(year: i64, month: u8, day: u8) -> Date {
    Date::new(year, month, day).unwrap()
}

/// A Sunday.
fn today() -> Date {
    date(2026, 11, 29)
}

fn editor() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", "text\n"));
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 120,
    });
    editor
}

fn open(editor: &mut Editor, default: Date) {
    editor
        .open_date_prompt("Schedule: ", default, today())
        .unwrap();
}

/// Types `text` at the end of the answer, and ends the command, as a key would.
fn type_in(editor: &mut Editor, text: &str) {
    let id = editor.prompt().unwrap().buffer();
    let end = editor.buffer(id).unwrap().text().len();
    editor
        .apply_edits(
            id,
            &[Replacement {
                range: end..end,
                text,
            }],
        )
        .unwrap();
    editor.match_completion();
}

fn answer(editor: &Editor) -> String {
    let id = editor.prompt().unwrap().buffer();
    editor.buffer(id).unwrap().text().to_string()
}

#[test]
fn it_opens_on_the_default_with_nothing_typed() {
    let mut editor = editor();
    let default = date(2026, 12, 3);
    open(&mut editor, default);
    let prompt = editor.prompt().unwrap();
    assert_eq!(
        prompt.kind(),
        Kind::Date {
            default,
            today: today()
        }
    );
    assert_eq!(prompt.date(), Some(default));
    assert_eq!(prompt.label(), "Schedule: ");
    assert_eq!(answer(&editor), "");
    assert_eq!(prompt.kind().history(), None);
}

#[test]
fn a_date_prompt_opened_as_any_prompt_is_the_same() {
    let mut editor = editor();
    let default = date(2026, 12, 3);
    let kind = Kind::Date {
        default,
        today: today(),
    };
    editor.open_prompt("Schedule: ", kind).unwrap();
    assert_eq!(editor.prompt().unwrap().date(), Some(default));
    editor.move_date(1, 0).unwrap();
    assert_eq!(answer(&editor), "2026-12-04");
}

#[test]
fn it_floats_at_the_completion_floats_place_with_a_calendar_under_the_answer() {
    let mut editor = editor();
    open(&mut editor, today());
    let layout = editor.prompt_layout().unwrap().clone();
    let regions = layout.regions;
    assert_eq!(regions.candidates.rows, CALENDAR_ROWS);
    assert_eq!(regions.candidates.row, regions.inner.row + 1);
    assert_eq!(regions.inner.rows, 1, "the answer's row");
    // 62% of the text area's columns, centred, as a completion's.
    let text = editor.frame().tiled();
    assert_eq!(regions.outer.columns, text.columns * 62 / 100);
    assert_eq!(
        regions.outer.column - text.column,
        (text.columns - regions.outer.columns) / 2
    );
    assert_eq!(layout.label_cells.row, regions.inner.row);
    assert!(layout.input.column >= layout.label_cells.column + 10);
    assert_eq!(layout.count.columns, 0, "no count");
    assert_eq!(regions.preview.columns, 0);
}

#[test]
fn the_calendar_follows_what_is_typed() {
    let mut editor = editor();
    open(&mut editor, today());
    type_in(&mut editor, "+3d");
    assert_eq!(editor.prompt().unwrap().date(), Some(date(2026, 12, 2)));
    assert_eq!(editor.prompt().unwrap().message(), None);
}

#[test]
fn input_that_names_no_date_says_so_and_keeps_the_calendar() {
    let mut editor = editor();
    open(&mut editor, today());
    type_in(&mut editor, "12-3");
    type_in(&mut editor, "x");
    let prompt = editor.prompt().unwrap();
    assert_eq!(prompt.date(), Some(date(2026, 12, 3)));
    assert_eq!(prompt.message(), Some("Not a date"));
    // Back to a date, the message goes.
    let id = prompt.buffer();
    let end = editor.buffer(id).unwrap().text().len();
    editor
        .apply_edits(
            id,
            &[Replacement {
                range: end - 1..end,
                text: "",
            }],
        )
        .unwrap();
    editor.match_completion();
    assert_eq!(editor.prompt().unwrap().message(), None);
}

#[test]
fn it_says_so_again_after_a_key_that_leaves_the_answer_as_it_was() {
    let mut editor = editor();
    open(&mut editor, today());
    type_in(&mut editor, "x");
    // The next key clears the message; a cursor's move changes nothing typed.
    editor.clear_prompt_message();
    editor.match_completion();
    assert_eq!(editor.prompt().unwrap().message(), Some("Not a date"));
    // And once it names one, nothing is said.
    editor.move_date(1, 0).unwrap();
    editor.clear_prompt_message();
    editor.match_completion();
    assert_eq!(editor.prompt().unwrap().message(), None);
}

#[test]
fn a_long_input_names_no_date() {
    let mut editor = editor();
    open(&mut editor, today());
    // Spaces around a date are taken, so only the bound keeps this from being read.
    type_in(&mut editor, &format!("{}fri", " ".repeat(100_000)));
    let prompt = editor.prompt().unwrap();
    assert_eq!(prompt.date(), Some(today()));
    assert_eq!(prompt.message(), Some("Not a date"));
    assert_eq!(editor.submit_prompt(), Err(PromptError::Invalid));
}

#[test]
fn a_move_writes_the_date_into_the_answer() {
    let mut editor = editor();
    open(&mut editor, date(2026, 1, 31));
    editor.move_date(1, 0).unwrap();
    assert_eq!(answer(&editor), "2026-02-01");
    assert_eq!(editor.prompt().unwrap().date(), Some(date(2026, 2, 1)));
    editor.move_date(-7, 0).unwrap();
    assert_eq!(answer(&editor), "2026-01-25");
    editor.move_date(0, 1).unwrap();
    assert_eq!(answer(&editor), "2026-02-25");
    // The cursor ends at the end of what was written.
    let (window, _) = editor.current();
    assert_eq!(window.selections.primary().cursor, "2026-02-25".len());
    editor.match_completion();
    assert_eq!(editor.prompt().unwrap().date(), Some(date(2026, 2, 25)));
}

#[test]
fn a_month_on_from_the_last_of_a_month_takes_the_shorter_months_last() {
    let mut editor = editor();
    open(&mut editor, date(2026, 1, 31));
    editor.move_date(0, 1).unwrap();
    assert_eq!(answer(&editor), "2026-02-28");
}

#[test]
fn a_move_starts_from_what_the_input_named() {
    let mut editor = editor();
    open(&mut editor, today());
    type_in(&mut editor, "fri");
    editor.move_date(1, 0).unwrap();
    assert_eq!(answer(&editor), "2026-12-05");
}

#[test]
fn moves_stop_at_the_four_digit_years() {
    let mut editor = editor();
    open(&mut editor, date(9999, 12, 30));
    editor.move_date(7, 0).unwrap();
    assert_eq!(answer(&editor), "9999-12-31");
    editor.move_date(0, 1).unwrap();
    assert_eq!(answer(&editor), "9999-12-31");
    editor.move_date(i64::MIN, 0).unwrap();
    assert_eq!(answer(&editor), "0001-01-01");
    editor.move_date(0, i64::MAX).unwrap();
    assert_eq!(answer(&editor), "9999-12-31");
}

#[test]
fn a_move_needs_a_date_prompt() {
    let mut editor = editor();
    assert_eq!(editor.move_date(1, 0), Err(PromptError::NoPrompt));
    editor
        .open_prompt("Go to line: ", Kind::Number { history: None })
        .unwrap();
    assert_eq!(editor.move_date(1, 0), Err(PromptError::NoPrompt));
    assert_eq!(answer(&editor), "");
}

fn given(editor: &mut Editor) -> Option<String> {
    match editor.take_prompt_outcome() {
        Some(Outcome::Answered { text, .. }) => Some(text),
        _ => None,
    }
}

#[test]
fn ret_gives_the_date_named_as_year_month_day() {
    let mut editor = editor();
    open(&mut editor, date(2026, 12, 3));
    editor.submit_prompt().unwrap();
    assert!(editor.prompt().is_none());
    assert_eq!(given(&mut editor).as_deref(), Some("2026-12-03"));
    open(&mut editor, today());
    type_in(&mut editor, " fri ");
    editor.submit_prompt().unwrap();
    assert_eq!(given(&mut editor).as_deref(), Some("2026-12-04"));
}

#[test]
fn ret_on_what_names_no_date_keeps_the_prompt_and_says_so() {
    let mut editor = editor();
    open(&mut editor, today());
    type_in(&mut editor, "2026-02-30");
    assert_eq!(editor.submit_prompt(), Err(PromptError::Invalid));
    let prompt = editor.prompt().unwrap();
    assert_eq!(prompt.message(), Some("Not a date"));
    assert!(given(&mut editor).is_none());
}

#[test]
fn it_keeps_no_history() {
    let mut editor = editor();
    open(&mut editor, today());
    type_in(&mut editor, "+1d");
    editor.submit_prompt().unwrap();
    open(&mut editor, today());
    assert_eq!(editor.walk_history(true), Err(PromptError::NoHistory));
}

#[test]
fn c_g_closes_it() {
    let mut editor = editor();
    open(&mut editor, today());
    assert_eq!(editor.quit(), super::super::Quit::Prompt);
    assert!(editor.prompt().is_none());
    assert!(given(&mut editor).is_none());
}

#[test]
fn a_small_frame_gives_up_calendar_rows_first() {
    let mut editor = editor();
    editor.set_frame_size(FrameSize {
        rows: 6,
        columns: 60,
    });
    open(&mut editor, today());
    let regions = editor.prompt_layout().unwrap().regions;
    assert_eq!(regions.inner.rows, 1);
    assert!(regions.candidates.rows < CALENDAR_ROWS);
    let text = editor.frame().tiled();
    assert!(regions.outer.rows <= text.rows);
}

#[test]
fn the_utc_offset_is_the_hosts() {
    let mut editor = editor();
    assert_eq!(editor.utc_offset(), None);
    editor.set_utc_offset(Some(9 * 3600));
    assert_eq!(editor.utc_offset(), Some(9 * 3600));
}
