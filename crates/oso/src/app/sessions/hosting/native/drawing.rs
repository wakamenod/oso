//! How a native session's transcript is drawn (ADR 0165): each row that changed where it is, and
//! what stands after the rows, put a part at a time: the messages being sent, the queue's and the
//! block of the call that waits, one tail (ADR 0182). A row with pictures sets its thumbnails'
//! blocks again once drawn, as drawing it took them with its line breaks (ADR 0231, step 8), and a
//! message and a heading their room, and a title its size (ADR 0354).
//!
//! Must not depend on: key presses or how a frame is drawn; the rows and the tail say what stands
//! where.

use std::ops::Range;

use oso_core::buffer::Buffer;
use oso_core::editor::Editor;

use super::pictures::set_row_blocks;
use super::{Native, room, sending};
use crate::sessions::native::render;
use crate::sessions::native::rows::RowChange;
use crate::sessions::native::tail::{Part, Run};

/// Draws each of `changes` in the session's buffer, in their rows' order, where `Placed` says
/// each row is: rows that changed one after another in one change of the buffer, as a turn that
/// folds or opens (ADR 0200). Whether the messages being sent were drawn too, as without a row
/// that changed.
pub(super) fn draw(
    editor: &mut Editor,
    native: &mut Native,
    changes: impl IntoIterator<Item = RowChange>,
) -> bool {
    let changes: Vec<RowChange> = changes.into_iter().collect();
    if !changes.is_empty() {
        sending::before_rows(editor, native);
    }
    let mut at = 0;
    while let Some(&change) = changes.get(at) {
        let first = change.row();
        let run = (changes[at..].iter().enumerate())
            .take_while(|(next, change)| **change == RowChange::Changed(first + next))
            .count();
        let drawn = if run > 1 {
            draw_run(editor, native, first..first + run)
        } else {
            draw_one(editor, native, change)
        };
        if !drawn {
            return false;
        }
        at += run.max(1);
    }
    sending::sync(editor, native)
}

/// Draws `change` where its row is. Whether the buffer is there.
fn draw_one(editor: &mut Editor, native: &mut Native, change: RowChange) -> bool {
    let at = change.row();
    let Some(row) = native.rows.rows().get(at) else {
        return true;
    };
    // A folded row draws nothing, from any line (ADR 0200).
    let change = match change {
        RowChange::Grew { .. } if row.hidden => RowChange::Changed(at),
        change => change,
    };
    let Some(text) = editor.buffer(native.buffer).map(Buffer::text) else {
        return false;
    };
    let range = native.placed.range(change, |start, lines| {
        let first = text.offset_to_point(start).row;
        text.line_start(first + lines)
    });
    let Some(range) = range else {
        return true;
    };
    let grew = matches!(change, RowChange::Grew { .. });
    let rendered = match change {
        RowChange::Grew { at, .. } => render::tail(row, at, native.rows.width()),
        RowChange::Added(_) | RowChange::Changed(_) => {
            render::render(row, native.rows.directory(), native.rows.width())
        }
    };
    kept_drawn(native, at, &rendered, grew);
    let runs = rendered.runs();
    editor.replace_native_rows(native.buffer, range.clone(), &rendered.text, &runs);
    let drawn = range.start..range.start + rendered.text.len();
    native.placed.put(at, range, rendered.text.len());
    let start = native.placed.start(at);
    room::set_titles(editor, native, (start, drawn), &rendered.titles);
    room::set_below_headings(editor, native, at, &rendered.headings);
    set_row_blocks(editor, native, at);
    debug_assert_eq!(
        editor.buffer(native.buffer).map(|b| b.text().len()),
        Some(native.placed.end() + native.tail.len())
    );
    true
}

/// Draws rows `rows`, each of which changed, in one change of the buffer. Whether the buffer is
/// there.
fn draw_run(editor: &mut Editor, native: &mut Native, rows: Range<usize>) -> bool {
    if editor.buffer(native.buffer).is_none() {
        return false;
    }
    let last = native
        .placed
        .range(RowChange::Changed(rows.end - 1), |_, _| 0);
    let (Some(last), true) = (last, rows.end <= native.rows.rows().len()) else {
        // Not all drawn: each where it is.
        return rows
            .map(RowChange::Changed)
            .all(|change| draw_one(editor, native, change));
    };
    let range = native.placed.start(rows.start)..last.end;
    let (mut text, mut runs, mut lengths) = (String::new(), Vec::new(), Vec::new());
    let mut headings = Vec::new();
    for at in rows.clone() {
        let row = &native.rows.rows()[at];
        let rendered = render::render(row, native.rows.directory(), native.rows.width());
        kept_drawn(native, at, &rendered, false);
        let row_runs = rendered.runs();
        // Each row's runs end at its last face: the rest of it is plain.
        let covered: usize = row_runs.iter().map(|(length, _)| length).sum();
        runs.extend(row_runs);
        if rendered.text.len() > covered {
            runs.push((rendered.text.len() - covered, None));
        }
        text.push_str(&rendered.text);
        lengths.push(rendered.text.len());
        headings.push((rendered.headings, rendered.titles));
    }
    editor.replace_native_rows(native.buffer, range.clone(), &text, &runs);
    native.placed.put_run(rows.start, range, &lengths);
    for (at, (headings, titles)) in rows.zip(headings) {
        room::set_titles_of(editor, native, at, &titles);
        room::set_below_headings(editor, native, at, &headings);
        set_row_blocks(editor, native, at);
    }
    debug_assert_eq!(
        editor.buffer(native.buffer).map(|b| b.text().len()),
        Some(native.placed.end() + native.tail.len())
    );
    true
}

/// Keeps what drawing row `at` as `rendered` says: its calls' places, what its width changes,
/// and that a whole reply is to be highlighted again (part 2g).
fn kept_drawn(native: &mut Native, at: usize, rendered: &render::Rendered, grew: bool) {
    if !grew {
        keep_places(native, at, rendered);
    }
    (native.widths).drawn(at, rendered, grew, native.rows.width());
    native.markdown.drawn(at);
}

/// Keeps where each call of row `at` and each picture's label is in it, as `rendered` says.
pub(super) fn keep_places(native: &mut Native, at: usize, rendered: &render::Rendered) {
    if rendered.calls.is_empty() {
        native.calls.remove(&at);
    } else {
        native.calls.insert(at, rendered.calls.clone());
    }
    if rendered.pictures.is_empty() {
        native.pictures.labels.remove(&at);
    } else {
        native.pictures.labels.insert(at, rendered.pictures.clone());
        // Its thumbnails are fitted before the next frame (ADR 0231, step 8).
        native.pictures.thumbs.stale = true;
    }
}

/// Puts `text`, in `runs`, as `part` of what stands after the session's rows. Whether it changed.
pub(super) fn put_tail(
    editor: &mut Editor,
    native: &mut Native,
    part: Part,
    text: String,
    runs: Vec<Run>,
) -> bool {
    let start = native.placed.end();
    let Some(place) = native.tail.put(part, text, runs) else {
        return false;
    };
    let (text, runs) = native.tail.text(part);
    let range = start + place.start..start + place.end;
    editor.replace_native_rows(native.buffer, range, text, runs);
    debug_assert_eq!(
        editor.buffer(native.buffer).map(|b| b.text().len()),
        Some(start + native.tail.len())
    );
    true
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;
    use serde_json::json;

    use super::super::Native;
    use super::super::markdown::tests::native;
    use super::draw;
    use crate::sessions::driver::claude::wire::parse;
    use crate::sessions::native::render::render;

    /// What the rows render to, one after another, and what the buffer holds of them.
    fn both(editor: &Editor, native: &Native) -> (String, String) {
        let rows = native.rows.rows().iter();
        let whole = rows.map(|row| render(row, native.rows.directory(), native.rows.width()).text);
        let text = editor.buffer(native.buffer).unwrap().text().to_string();
        (whole.collect(), text[..native.placed.end()].to_owned())
    }

    #[test]
    fn a_turn_that_folds_or_opens_is_drawn_in_one_change_as_its_rows_render() {
        let mut editor = Editor::default();
        let mut native = native(editor.add_native_session_buffer("*claude: a*"));
        let _ = native.rows.sent("Go");
        let mut lines =
            vec![json!({"type": "user", "isReplay": true, "message": {"content": "Go"}})];
        for id in ["a", "b", "c"] {
            lines.push(
                json!({"type": "assistant", "message": {"id": id, "content": [
                    {"type": "text", "text": format!("On {id}.")},
                    {"type": "tool_use", "id": id, "name": "Bash", "input": {"command": "ls"}},
                ]}}),
            );
            lines.push(json!({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": id, "content": "ok"},
            ]}}));
        }
        lines.push(
            json!({"type": "assistant", "message": {"id": "d", "content": [
                {"type": "text", "text": "Done."},
            ]}}),
        );
        lines.push(json!({"type": "result", "subtype": "success", "duration_ms": 3000}));
        for line in lines {
            let changes = native.rows.apply(parse(line.to_string().as_bytes()));
            draw(&mut editor, &mut native, changes);
        }
        let (whole, drawn) = both(&editor, &native);
        assert_eq!(drawn, whole);
        // Its replies stay in sight between its folded calls (ADR 0200, "Every reply stays").
        assert!(
            drawn.contains(
                "▸ Worked 3.0 s · 3 tools (Bash 3)\n\n  On a.\n\n  On b.\n\n  On c.\n\n  Done."
            ),
            "{drawn}"
        );
        assert!(!drawn.contains("$ Bash"), "{drawn}");
        let changes = native.rows.toggle_turn(0);
        draw(&mut editor, &mut native, changes);
        let (whole, drawn) = both(&editor, &native);
        assert_eq!(drawn, whole);
        assert!(drawn.contains("On a.\n\n▸ $ Bash"), "{drawn}");
        let changes = native.rows.toggle_turns();
        draw(&mut editor, &mut native, changes);
        let (whole, drawn) = both(&editor, &native);
        assert_eq!(drawn, whole);
        assert!(!drawn.contains("$ Bash"), "{drawn}");
    }
}
