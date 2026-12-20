//! A native session's buffer's keys carried out (ADR 0165, ADR 0130's design): `TAB` folds the
//! row at point, or the call of an open row of several that point is on, or a finished turn on
//! its line, `C-u TAB` every finished turn (ADR 0200), `RET` opens what a reply writes at point
//! (`visit`, ADR 0198) or shows a call's whole result in `*result: NAME*`, `w` copies a reply's
//! Markdown, and `n`/`p`, `]`/`[` move to the start of a prompt's row or a tool row. The composer's keys and the queue's (step 2) go to `composer` first: from
//! the composer, for the session it is docked under; from the transcript, at point's line. A
//! plan's edit's keys (part 3d) and a card's (step 2e-2) go to `permissions` first.
//!
//! Must not depend on: key presses; the command gave the line point is on, and `Placed` says
//! which row it is in.
//!
//! - `*result: NAME*` is internal, read-only and withheld from agents (B1, as
//!   `*Session explain*`): a result may hold what the session read. One per session, which
//!   `RET` fills again, at the cost of the result's size (at most `wire`'s 1 MiB), on the
//!   person's key; the call it shows already is shown as it is.
//! - Where each call of an open row of several is, `draw` keeps as it draws the row, so a key
//!   finds the call point is on without drawing the row again.

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::{Editor, NativeAction};

use super::{Native, draw};
use crate::app::App;
use crate::app::sessions::show_withheld;
use crate::sessions::native::point::{self, Wanted};
use crate::sessions::native::rows::Kind;
use crate::sessions::worker::SessionKey;

/// Puts `text`, a call's whole result, in the `*result: NAME*` buffer `kept` names, or in a new
/// one, whose long lines wrap until the person truncates them there, and shows it. Whether it
/// showed the text.
fn show_result(editor: &mut Editor, kept: &mut Option<BufferId>, name: &str, text: &str) -> bool {
    let before = *kept;
    let shown = show_withheld(editor, kept, &format!("*result: {name}*"), text);
    if let Some(made) = kept.filter(|_| *kept != before) {
        editor.set_wraps(made, true);
    }
    shown
}

impl App {
    /// Carries out `action` at line `line` of native session buffer `buffer`.
    pub(in crate::app) fn native_key(
        &mut self,
        buffer: BufferId,
        line: usize,
        action: NativeAction,
    ) {
        // Point moved among a grid's pictures (ADR 0325), in a transcript set aside too.
        if let NativeAction::Picture(at) = action {
            return self.native_picture_at_point(buffer, line, at);
        }
        // A transcript set aside while its session runs in the TUI sends nothing (part 4d).
        if self.refuse_aside_key(buffer) {
            return;
        }
        // `RET` in a reply opens what is written there (ADR 0198); anywhere else it is `Open`.
        let (action, visit) = match action {
            NativeAction::Visit(column) => (NativeAction::Open, Some(column)),
            action => (action, None),
        };
        // The `y` to the question before a plan's approval (part 3d), which keeps
        // the session it asked about.
        if action == NativeAction::Confirmed {
            return self.plan_confirmed();
        }
        // The `y` to Remote Control's question, which keeps the session it asked about (ADR 0181).
        if action == NativeAction::RemoteConfirmed {
            return self.remote_confirmed();
        }
        if matches!(
            action,
            NativeAction::RemoteControl | NativeAction::RemoteAddress
        ) {
            let composer = self.composer_session(buffer);
            let key = composer
                .or_else(|| self.hosting.table().by_buffer(buffer).map(|s| s.key))
                .filter(|key| self.hosting.natives.has(*key));
            return match key {
                Some(key) => self.remote_key(key, action, composer.is_some()),
                None => self.editor.message("This buffer holds no native session"),
            };
        }
        // From the transcript or the composer, the session's to-do strip (part 3e).
        // And the thumbnails of its pictures (ADR 0231, step 8).
        if matches!(action, NativeAction::Todo | NativeAction::Pictures) {
            let key = (self.composer_session(buffer))
                .or_else(|| self.hosting.table().by_buffer(buffer).map(|s| s.key))
                .filter(|key| self.hosting.natives.has(*key));
            return match (key, action) {
                (Some(key), NativeAction::Todo) => self.toggle_todo(key),
                (Some(key), _) => self.toggle_thumbnails(key),
                (None, _) => self.editor.message("This buffer holds no native session"),
            };
        }
        // From `*btw: NAME*`, the session whose side questions it shows (ADR 0239).
        if let Some(key) = self.side_session_of(buffer) {
            return self.side_key(key, action);
        }
        // From a call's questions' float, the session it is of (ADR 0310).
        if let Some(key) = self.questions_session(buffer) {
            if !self.questions_key(key, buffer, action) && action == NativeAction::Request {
                self.go_to_request(key);
            }
            return;
        }
        // From the composer, the session it is docked under (step 2).
        if let Some(key) = self.composer_session(buffer) {
            if self.composer_key(key, None, action) {
                return;
            }
            // A letter typed there with nothing written answers a plan's card (ADR 0180); a chord, or
            // a command by name, answers a call alone (ADR 0308).
            if self.take_card_letter(buffer) {
                self.card_key(key, buffer, action);
            } else {
                self.composer_answers(key, buffer, action);
            }
            return;
        }
        // From a plan's edit, the session whose plan it is (part 3d).
        if let Some(key) = self.plan_session(buffer) {
            return self.plan_key(key, action);
        }
        // To what waits, from the transcript or the composer, and from a request's line (ADR 0182).
        if let Some(key) = self.line_session(buffer) {
            if !self.request_key(key, buffer, action) {
                self.composer_key(key, None, action);
            }
            return;
        }
        // From a permission card, the session it asks for (step 2e-2).
        if let Some(key) = self.card_session(buffer) {
            if !self.card_key(key, buffer, action) {
                self.composer_key(key, None, action);
            }
            return;
        }
        self.transcript_key(buffer, line, action, visit);
    }

    /// Carries out `action` at line `line` of native session transcript `buffer`, and `RET`'s
    /// on what a reply writes at byte `visit` of it, if given (ADR 0198).
    fn transcript_key(
        &mut self,
        buffer: BufferId,
        line: usize,
        action: NativeAction,
        visit: Option<usize>,
    ) {
        let key = self.hosting.table().by_buffer(buffer).map(|s| s.key);
        let Some(key) = key.filter(|key| self.hosting.natives.has(*key)) else {
            return self.editor.message("This buffer holds no native session");
        };
        let Some(offset) = self
            .editor
            .buffer(buffer)
            .map(|b| b.text().line_start(line))
        else {
            return;
        };
        if self.composer_key(key, Some(offset), action) {
            return;
        }
        if let Some(column) = visit
            && self.native_visit(key, buffer, line, column)
        {
            return;
        }
        // A picture's label opens its kept file (ADR 0231, step 8).
        if action == NativeAction::Open && self.native_picture(key, offset) {
            return;
        }
        match action {
            NativeAction::Toggle { all } => self.native_toggle(key, offset, all),
            NativeAction::Open => self.native_result(key, offset),
            NativeAction::CopyMarkdown => self.native_copy(key, offset),
            NativeAction::Prompt(count) => self.native_move(key, offset, count, Wanted::Prompt),
            NativeAction::Tool(count) => self.native_move(key, offset, count, Wanted::Tools),
            // The composer's and the queue's, carried out above.
            _ => {}
        }
    }

    /// Folds or unfolds the row, or the call, at `offset`, or the finished turn whose line it is
    /// on, and puts point at its start; with `all`, every finished turn (ADR 0200).
    fn native_toggle(&mut self, key: SessionKey, offset: usize, all: bool) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        if all {
            return self.native_toggle_turns(key, offset);
        }
        if let Some(row) = on_worked(&self.editor, native, offset) {
            let changes = native.rows.toggle_turn(row);
            let buffer = native.buffer;
            draw(&mut self.editor, native, changes);
            let line = worked_line(&self.editor, native, row);
            return self.native_point(buffer, line.unwrap_or(offset));
        }
        let Some((row, slot, start)) = at(native, offset) else {
            return self.editor.message("Nothing folds here");
        };
        let Some(change) = native.rows.toggle(row, slot) else {
            return self.editor.message("This row does not fold");
        };
        let buffer = native.buffer;
        draw(&mut self.editor, native, [change]);
        self.native_point(buffer, start);
    }

    /// Opens every finished turn of session `key`, or with none folded folds them all, and keeps
    /// point on the row it was in, or on the line of the turn that folded it.
    fn native_toggle_turns(&mut self, key: SessionKey, offset: usize) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let row = native.placed.row_at(offset);
        let within = row.map(|row| offset - native.placed.start(row));
        let changes = native.rows.toggle_turns();
        if changes.is_empty() {
            return self.editor.message("No finished turn folds here");
        }
        let buffer = native.buffer;
        draw(&mut self.editor, native, changes);
        let (Some(row), Some(within)) = (row, within) else {
            return;
        };
        let place = match native.rows.turn_of(row) {
            Some(anchor) if native.rows.rows()[row].hidden => {
                worked_line(&self.editor, native, anchor)
            }
            _ => {
                let (start, end) = (native.placed.start(row), native.placed.start(row + 1));
                Some((start + within).min(end))
            }
        };
        if let Some(place) = place {
            self.native_point(buffer, place);
        }
    }

    /// Shows the whole result of the call at `offset` in session `key`'s `*result: NAME*`.
    fn native_result(&mut self, key: SessionKey, offset: usize) {
        let Some(name) = self.hosting.table.get(key).map(|s| s.name.clone()) else {
            return;
        };
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        if on_worked(&self.editor, native, offset).is_some() {
            return self.editor.message("TAB opens the turn");
        }
        let Some((row, slot, _)) = at(native, offset) else {
            return self.editor.message("No tool call here");
        };
        let Some(tool) = native
            .rows
            .rows()
            .get(row)
            .and_then(|row| point::call(row, slot))
        else {
            let several =
                matches!(&native.rows.rows()[row].kind, Kind::Tools(tools) if tools.len() > 1);
            return self.editor.message(if several {
                "RET on one of its calls; TAB opens the row"
            } else {
                "No tool call here"
            });
        };
        // A result once in never changes: the same call's is shown as it is.
        let kept = native.result.filter(|id| self.editor.buffer(*id).is_some());
        if kept.is_some() && native.result_of.as_deref() == Some(tool.id.as_str()) {
            if let Some(id) = kept {
                self.editor.show(id);
            }
            return;
        }
        let Some(text) = point::whole(tool, native.rows.directory()) else {
            return self.editor.message("No result yet");
        };
        let id = tool.id.clone();
        let shown = show_result(&mut self.editor, &mut native.result, &name, &text);
        native.result_of = shown.then_some(id);
    }

    /// Shows `text`, what a request's line shows of its call, in session `key`'s `*result: NAME*`:
    /// no call's result from then on (ADR 0182).
    pub(super) fn show_request_input(&mut self, key: SessionKey, name: &str, text: &str) {
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.result_of = None;
            show_result(&mut self.editor, &mut native.result, name, text);
        }
    }

    /// Copies the Markdown of the reply at `offset`, as it came, to the kill ring and the
    /// clipboard, as `M-w` copies what is shown: only the person's key comes here.
    fn native_copy(&mut self, key: SessionKey, offset: usize) {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        let row = at(native, offset).and_then(|(row, ..)| native.rows.rows().get(row));
        let Some(text) = row.and_then(point::markdown) else {
            return self.editor.message("No reply here");
        };
        let secret = (self.editor.buffer(native.buffer)).is_some_and(Buffer::is_secret);
        self.editor.kill_new(text, secret);
        self.editor.message("Copied the reply's Markdown");
    }

    /// Moves point `count` rows of `wanted` on from `offset`, back if negative.
    fn native_move(&mut self, key: SessionKey, offset: usize, count: isize, wanted: Wanted) {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        let worked = |row| worked_line(&self.editor, native, row);
        let stop = point::step(
            native.rows.rows(),
            &native.placed,
            (offset, count),
            wanted,
            worked,
        );
        let Some(start) = stop else {
            let (what, way) = match wanted {
                Wanted::Prompt => ("message", if count < 0 { "earlier" } else { "later" }),
                Wanted::Tools => ("tool row", if count < 0 { "earlier" } else { "later" }),
            };
            return self.editor.message(format!("No {way} {what}"));
        };
        let buffer = native.buffer;
        self.native_point(buffer, start);
    }

    /// Puts point at `offset` of `buffer`, when the selected window shows it.
    fn native_point(&mut self, buffer: BufferId, offset: usize) {
        if self.editor.window().buffer() != buffer {
            return;
        }
        let offset = offset.min(
            self.editor
                .buffer(buffer)
                .map_or(0, |b: &Buffer| b.text().len()),
        );
        let selections = &mut self.editor.current_mut().0.selections;
        selections.keep_primary();
        selections.move_primary(offset);
        self.editor.follow_cursor();
    }
}

/// Where the line of the finished turn that row `row` ends starts, if it ends one: the row's
/// last line, or the one before the turn's pictures' labels (ADR 0200).
fn worked_line(editor: &Editor, native: &Native, row: usize) -> Option<usize> {
    native.rows.rows().get(row)?.worked.as_ref()?;
    let text = editor.buffer(native.buffer)?.text();
    let pictures = (native.pictures.labels.get(&row).into_iter().flatten())
        .find(|(_, line)| line.of_turn())
        .map(|(range, _)| native.placed.start(row) + range.start);
    let end = match pictures {
        Some(first) => first,
        None => native.placed.start(row + 1),
    }
    .checked_sub(1)?;
    Some(text.line_start(text.offset_to_point(end).row))
}

/// The row whose finished turn's line `offset` is on, if it is on one.
fn on_worked(editor: &Editor, native: &Native, offset: usize) -> Option<usize> {
    let row = native.placed.row_at(offset)?;
    let line = worked_line(editor, native, row)?;
    (offset >= line).then_some(row)
}

/// The row at `offset`, the call of an open row of several that it is on, and where that
/// call, or else the row's first line, starts; none on the blank line before a row.
fn at(native: &Native, offset: usize) -> Option<(usize, Option<usize>, usize)> {
    let row = native.placed.row_at(offset)?;
    let start = native.placed.start(row);
    let first = point::first_line(native.rows.rows(), &native.placed, row);
    if offset < first {
        return None;
    }
    let shown = native.rows.rows().get(row)?;
    let several = matches!(&shown.kind, Kind::Tools(tools) if tools.len() > 1);
    if !several || shown.folded {
        return Some((row, None, first));
    }
    let calls = native.calls.get(&row).map_or(&[][..], Vec::as_slice);
    let slot = point::slot(calls, offset - start);
    let call_start = slot
        .and_then(|slot| calls.iter().find(|(s, _)| *s == slot))
        .map_or(first, |(_, range)| start + range.start);
    Some((row, slot, call_start))
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;

    use serde_json::json;

    use super::super::draw;
    use super::super::markdown::tests::native;
    use super::{on_worked, show_result, worked_line};
    use crate::sessions::native::wire::parse;

    #[test]
    fn a_turn_s_line_is_above_its_pictures_and_tab_on_one_opens_the_turn() {
        let mut editor = Editor::default();
        let mut native = native(editor.add_native_session_buffer("*claude: a*"));
        let _ = native.rows.sent("Show");
        let png = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "AAAA"}});
        let lines = [
            json!({"type": "user", "isReplay": true, "message": {"content": "Show"}}),
            json!({"type": "assistant", "message": {"id": "a", "content": [
                {"type": "tool_use", "id": "t", "name": "Read", "input": {"file_path": "/w/s.png"}},
            ]}}),
            json!({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t", "content": [png]},
            ]}}),
            json!({"type": "assistant", "message": {"id": "b", "content": [
                {"type": "text", "text": "Here."},
            ]}}),
            json!({"type": "result", "subtype": "success", "duration_ms": 1000}),
        ];
        for line in lines {
            let changes = native.rows.apply(parse(line.to_string().as_bytes()));
            draw(&mut editor, &mut native, changes);
        }
        let text = editor.buffer(native.buffer).unwrap().text().to_string();
        let line = text.find("▸ Worked").unwrap();
        let label = text.find("  image · s.png").unwrap();
        assert_eq!(worked_line(&editor, &native, 0), Some(line), "{text}");
        assert_eq!(on_worked(&editor, &native, label), Some(0));
        assert_eq!(on_worked(&editor, &native, line - 1), None);
    }

    #[test]
    fn a_result_wraps_when_made_and_stays_as_the_person_left_it() {
        let mut editor = Editor::default();
        let mut kept = None;
        assert!(show_result(&mut editor, &mut kept, "s", "one"));
        let id = kept.unwrap();
        assert!(editor.buffer(id).unwrap().wraps());
        editor.set_wraps(id, false);
        assert!(show_result(&mut editor, &mut kept, "s", "two"));
        assert_eq!(kept, Some(id));
        assert!(!editor.buffer(id).unwrap().wraps(), "truncated there");
    }
}
