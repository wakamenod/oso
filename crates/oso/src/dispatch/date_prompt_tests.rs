//! Scenario tests of the date prompt through the [`Dispatcher`](super::Dispatcher) (ADR 0193):
//! the calendar's keys write the date they move to, `<` and `>` move a month and type nothing,
//! editing keys type as in any prompt, and `RET` gives the date to what read it.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use oso_core::date::Date;
use oso_core::editor::Editor;
use oso_core::frame::FrameSize;

use super::motion_tests::{at, send};

fn date(year: i64, month: u8, day: u8) -> Date {
    Date::new(year, month, day).unwrap()
}

fn answer(editor: &Editor) -> String {
    let id = editor.prompt().unwrap().buffer();
    editor.buffer(id).unwrap().text().to_string()
}

fn dated(editor: &mut Editor) {
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 120,
    });
    let today = date(2026, 11, 29);
    editor.open_date_prompt("Date: ", today, today).unwrap();
}

#[test]
fn the_calendars_keys_write_the_day_they_move_to() {
    let (mut d, mut editor) = at("abc", &[0]);
    dated(&mut editor);
    for (keys, written) in [
        ("S-<right>", "2026-11-30"),
        ("S-<down>", "2026-12-07"),
        ("M-S-<right>", "2027-01-07"),
        ("<", "2026-12-07"),
        (">", "2027-01-07"),
        ("M-S-<left>", "2026-12-07"),
        ("S-<up>", "2026-11-30"),
        ("S-<left>", "2026-11-29"),
    ] {
        send(&mut d, &mut editor, keys);
        assert_eq!(answer(&editor), written, "{keys}");
        assert_eq!(editor.prompt().unwrap().date(), Some(date_of(written)));
    }
    assert_eq!(
        editor.tiled().1.text().to_string(),
        "abc",
        "nothing typed beneath"
    );
}

fn date_of(text: &str) -> Date {
    let today = date(2026, 11, 29);
    oso_core::date::parse(text, today, today).unwrap()
}

#[test]
fn typed_keys_edit_the_answer_and_the_calendar_follows() {
    let (mut d, mut editor) = at("abc", &[0]);
    dated(&mut editor);
    send(&mut d, &mut editor, "+ 3 d");
    assert_eq!(answer(&editor), "+3d");
    assert_eq!(editor.prompt().unwrap().date(), Some(date(2026, 12, 2)));
    send(&mut d, &mut editor, "x");
    assert_eq!(editor.prompt().unwrap().message(), Some("Not a date"));
    // A key that types nothing still finds it names none.
    send(&mut d, &mut editor, "C-b C-f");
    assert_eq!(editor.prompt().unwrap().message(), Some("Not a date"));
    assert_eq!(editor.prompt().unwrap().date(), Some(date(2026, 12, 2)));
    send(&mut d, &mut editor, "DEL");
    assert_eq!(editor.prompt().unwrap().message(), None);
    // A move starts from the day typed.
    send(&mut d, &mut editor, "S-<right>");
    assert_eq!(answer(&editor), "2026-12-03");
}

#[test]
fn ret_on_no_date_keeps_it_open_and_c_g_closes_it() {
    let (mut d, mut editor) = at("abc", &[0]);
    dated(&mut editor);
    send(&mut d, &mut editor, "q RET");
    assert!(editor.prompt().is_some());
    assert_eq!(editor.prompt().unwrap().message(), Some("Not a date"));
    send(&mut d, &mut editor, "C-g");
    assert!(editor.prompt().is_none());
}

#[cfg(feature = "dev")]
#[test]
fn ret_gives_the_date_to_the_command_that_read_it() {
    let (mut d, mut editor) = at("abc", &[0]);
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 120,
    });
    send(&mut d, &mut editor, "<f33>");
    let prompt = editor.prompt().unwrap();
    let Some(today) = prompt.date() else {
        panic!("not a date prompt");
    };
    assert_eq!(
        prompt.kind(),
        oso_core::minibuffer::Kind::Date {
            default: today,
            today
        }
    );
    send(&mut d, &mut editor, "S-<right> RET");
    assert!(editor.prompt().is_none());
    let next = Date::from_days(today.days() + 1);
    let mut status = oso_core::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    assert_eq!(status.echo, format!("Date: {next}"));
}
