//! A native session's to-do strip in the app (ADR 0165, part 3e; ADR 0170's `Strip` dock):
//! `*todo: NAME*`, docked between the session's transcript and its composer, above its request's line,
//! while the session's list has an item. Its text is `sessions::native::todo`'s, folded to one
//! line or opened by `C-c C-t` to at most six rows; this docks it at its window's width.
//!
//! Must not depend on: key presses or how a frame is drawn; the stream's events give the list,
//! and `native-session-todo` asks to open or fold it.
//!
//! - The buffer is internal, read-only and withheld from agents, as the request's line is: what it shows
//!   is what the session's calls say.
//! - It is drawn again when its list changes, when it opens or folds, and when its window's
//!   width changes, as its rows are cut at it; text the same as drawn last is not written
//!   again, and a frame is asked for only while a window shows the session.
//! - A resumed session's list is empty until its next to-do call (the author's Q-E2 (a)); a
//!   tier-1 interrupt's resume keeps it, as the turn goes on, if in a new process.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::Editor;
use oso_core::syntax::Highlights;
use oso_core::window::DockSlot;

use super::UNSHOWN_WIDTH;
use crate::app::App;
use crate::sessions::native::todo::{Strip, Todo};
use crate::sessions::worker::SessionKey;

/// A native session's to-do list and its strip.
#[derive(Debug, Default)]
pub(super) struct TodoStrip {
    pub(super) list: Todo,
    /// Its `*todo: NAME*`, once its list had an item.
    pub(super) buffer: Option<BufferId>,
    /// `C-c C-t` opened it.
    open: bool,
    /// The width it was drawn at, while it is docked, and what it showed.
    drawn: Option<(usize, Strip)>,
    /// A tier-1 interrupt resumes the session: its list stays.
    keep: bool,
}

impl App {
    /// Session `key`'s strip drawn as its list is now: docked while the list has an item, and
    /// taken away once it has none, point going to the composer if it was there, or the
    /// transcript if that is hidden.
    pub(super) fn draw_todo(&mut self, key: SessionKey) {
        let width = self.todo_width(key);
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let (transcript, strip) = (native.buffer, &mut native.todo);
        let shown = (self.editor.windows()).any(|window| window.buffer() == transcript);
        if !strip.list.shows() {
            strip.open = false;
            strip.drawn = None;
            let Some(buffer) = strip.buffer else {
                return;
            };
            let was_in = self.editor.window().buffer() == buffer;
            self.editor.set_dock(transcript, DockSlot::Strip, None);
            self.editor.set_internal_text(buffer, "");
            if was_in {
                self.composer_back(key);
            }
            if shown {
                self.request_redraw();
            }
            return;
        }
        let text = match strip.open {
            true => strip.list.opened(width),
            false => strip.list.folded(width),
        };
        let same = (strip.drawn.as_ref()).is_some_and(|drawn| *drawn == (width, text.clone()));
        let kept = strip.buffer.filter(|&id| self.editor.buffer(id).is_some());
        if same && kept.is_some() {
            return;
        }
        let Some(buffer) = self.todo_buffer(key) else {
            return;
        };
        write(&mut self.editor, buffer, &text);
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.todo.drawn = Some((width, text));
        }
        self.editor
            .set_dock(transcript, DockSlot::Strip, Some(buffer));
        if shown {
            self.request_redraw();
        }
    }

    /// After each sync: each strip docked whose window's width changed is drawn at the new
    /// width.
    pub(in crate::app) fn sync_todo_strips(&mut self) {
        let resized: Vec<SessionKey> = (self.hosting.natives.map.iter())
            .filter_map(|(key, native)| Some((*key, native.todo.drawn.as_ref()?.0)))
            .filter(|&(key, width)| self.todo_width(key) != width)
            .map(|(key, _)| key)
            .collect();
        for key in resized {
            self.draw_todo(key);
        }
    }

    /// `C-c C-t` in session `key`'s transcript or composer: its strip opens, or folds back.
    pub(super) fn toggle_todo(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        if !native.todo.list.shows() {
            return self.editor.message("This session has no to-do list");
        }
        native.todo.open = !native.todo.open;
        self.draw_todo(key);
    }

    /// Session `key` resumes: its list is empty until its next to-do call (Q-E2 (a)), unless
    /// a tier-1 interrupt resumes it ([`App::keep_todo`]).
    pub(super) fn clear_todo(&mut self, key: SessionKey) {
        let cleared = (self.hosting.natives.map.get_mut(&key))
            .is_some_and(|native| !native.todo.keep && native.todo.list.clear());
        if cleared {
            self.draw_todo(key);
        }
    }

    /// Whether session `key`'s list stays across the resume that follows, as a tier-1
    /// interrupt's does: the turn goes on, if in a new process.
    pub(super) fn keep_todo(&mut self, key: SessionKey, keep: bool) {
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.todo.keep = keep;
        }
    }

    /// The width session `key`'s strip is drawn at: its window's, else its transcript's
    /// whole, as the strip has no gutter (ADR 0170), less the column a row keeps for the wrap
    /// mark, so that a row as wide as the window does not wrap to two.
    fn todo_width(&self, key: SessionKey) -> usize {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return UNSHOWN_WIDTH;
        };
        let columns = match self.editor.dock_window(native.buffer, DockSlot::Strip) {
            Some(docked) => (self.editor.regions(docked)).map(|regions| regions.text.columns),
            None => (self.editor.windows())
                .find(|window| window.buffer() == native.buffer)
                .and_then(|window| self.editor.regions(window.id()))
                .map(|regions| regions.area().columns),
        };
        columns.map_or(UNSHOWN_WIDTH, |columns| columns.saturating_sub(1))
    }

    /// Session `key`'s strip's buffer, made the first time.
    fn todo_buffer(&mut self, key: SessionKey) -> Option<BufferId> {
        let native = self.hosting.natives.map.get(&key)?;
        if let Some(id) = native
            .todo
            .buffer
            .filter(|&id| self.editor.buffer(id).is_some())
        {
            return Some(id);
        }
        let name = self.hosting.table.get(key).map_or("", |s| s.name.as_str());
        let id = strip_buffer(&mut self.editor, name);
        self.hosting.natives.map.get_mut(&key)?.todo.buffer = Some(id);
        Some(id)
    }
}

/// Session `name`'s strip's buffer, empty: of a mode of its own, whose faces are the host's.
fn strip_buffer(editor: &mut Editor, name: &str) -> BufferId {
    let id = editor.add_internal_buffer(format!("*todo: {name}*"), Mode::Todo);
    if let Some(buffer) = editor.buffer_mut(id) {
        buffer.withhold_from_agents();
    }
    id
}

/// Puts `shown` in strip `id`, with its faces.
fn write(editor: &mut Editor, id: BufferId, shown: &Strip) {
    editor.set_internal_text(id, &shown.text);
    let mut highlights = Highlights::new(shown.text.len());
    for (range, face) in &shown.faces {
        highlights.replace(range.clone(), [(range.len(), Some(face.highlight()))]);
    }
    let _ = editor.set_internal_highlights(id, highlights);
}

#[cfg(test)]
mod tests {
    use oso_core::syntax::Highlight;

    use super::*;
    use crate::sessions::native::render::Face;

    /// Its faces are in the buffer a frame draws, each where the strip has it.
    #[test]
    fn a_strip_is_drawn_in_its_faces() {
        let mut editor = Editor::default();
        let id = strip_buffer(&mut editor, "s");
        let shown = Strip {
            text: "▸ Tasks (0/1)  [/] go".into(),
            faces: vec![(17..20, Face::Working), (21..23, Face::Working)],
        };
        write(&mut editor, id, &shown);
        let buffer = editor.buffer(id).unwrap();
        let highlights = buffer.highlights().expect("the strip's faces");
        let runs: Vec<_> = highlights.runs(0..shown.text.len()).collect();
        let working = Some(Highlight::SessionWorking);
        assert_eq!(
            runs,
            [
                (0..17, None),
                (17..20, working),
                (20..21, None),
                (21..23, working)
            ]
        );
        assert!(buffer.is_internal() && buffer.withheld_from_agents());
    }
}
