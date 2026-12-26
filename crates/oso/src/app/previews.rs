//! The window of a file's previews (ADR 0360, steps 3 and 4): which file it lists, which preview is
//! chosen, and the list as the code changes.
//!
//! Must not depend on: processes, threads or the file system: the rows are the definitions the
//! editor has.
//!
//! - One list, of the file `preview-open` was last run in. It is written again only when what it
//!   says changed, and only while a window shows it.
//! - The selection stays in the code. The chosen preview is the one its cursor is in, or in the
//!   annotations of, else the last one; with the list selected, it is the list's row.

use std::time::Instant;

use oso_core::buffer::{Buffer, BufferId};
use oso_core::display_map::Block;
use oso_core::editor::{NamedPreview, PreviewRequest};
use oso_core::motion::WalkBudget;
use oso_core::sexp::{self, Syntax, Table};
use oso_core::window::WindowId;

use super::App;
use super::other_window::{ACROSS, other_or_split};
use choice::Choice;
use picture::{Drawings, Shows};
pub use save::Saved;

mod answer;
mod choice;
mod lines;
mod picture;
mod save;
mod shown;

/// The list, once `preview-open` was run.
#[derive(Default)]
pub(in crate::app) struct Previews {
    list: Option<List>,
}

struct List {
    /// The buffer that shows it, and the file's.
    buffer: BufferId,
    of: BufferId,
    /// The file's name and its language's, for when it is gone.
    name: String,
    language: &'static str,
    /// The file's previews as they were seen last.
    rows: Vec<NamedPreview>,
    choice: Choice,
    /// The file's revision and its cursor in a window, as they were seen last.
    code: Option<(u64, usize)>,
    /// What was written, and the row the cursor was put on.
    written: Option<lines::Page>,
    /// How often it was written: writing takes the picture's block away.
    writes: u64,
    drawings: Drawings,
    /// The block that was set, and the write it was set after.
    block: Option<(Option<Block>, u64)>,
    /// When the chosen one's picture begins to show as old.
    old_at: Option<Instant>,
}

impl App {
    /// After an event: carries out what commands asked of the previews, and brings the list up
    /// to date with the code and the cursor.
    pub(super) fn sync_previews(&mut self) {
        for request in self.editor.take_preview_requests() {
            match request {
                PreviewRequest::Open => self.open_previews(),
                PreviewRequest::Step { forward } => {
                    self.note_previews();
                    if let Some(list) = &mut self.previews.list {
                        list.choice.step(&list.rows, forward);
                        // The cursor's row chooses again only once it moved.
                        list.written = None;
                    }
                }
                PreviewRequest::Visit => {
                    self.note_previews();
                    self.visit_preview();
                }
                PreviewRequest::Refresh => self.refresh_preview(),
                PreviewRequest::SavePicture(path) => self.save_preview(path),
            }
        }
        self.note_previews();
    }

    /// Draws the chosen preview again: nothing draws yet.
    fn refresh_preview(&mut self) {
        if let Some(list) = &self.previews.list {
            let said = format!("{} {}", list.language, lines::NOT_DRAWN);
            self.editor.echo(said);
        }
    }

    /// Lists the selected window's file, beside it.
    fn open_previews(&mut self) {
        let (window, shown) = self.editor.tiled();
        let (of, name) = (window.buffer(), shown.name().to_owned());
        let language = shown.mode().name();
        let there = (self.previews.list.as_ref().map(|list| list.buffer))
            .filter(|buffer| self.editor.buffer(*buffer).is_some());
        let seen = there.is_some_and(|buffer| self.columns_of(buffer).is_some());
        let window = match seen {
            true => None,
            false => match other_or_split(&mut self.editor, Some(ACROSS)) {
                Ok(window) => Some(window),
                Err(_) => {
                    let said = "There is no room for another window";
                    return self.editor.echo(said);
                }
            },
        };
        let buffer = there.unwrap_or_else(|| self.editor.add_previews());
        self.forget_previews();
        self.previews.list = Some(List {
            buffer,
            of,
            name,
            language,
            rows: Vec::new(),
            choice: Choice::default(),
            code: None,
            written: None,
            writes: 0,
            drawings: Drawings::default(),
            block: None,
            old_at: None,
        });
        if let Some(window) = window {
            self.editor.show_in(window, buffer);
        }
        self.request_redraw();
    }

    /// Lets go of the list and of its pictures.
    fn forget_previews(&mut self) {
        if let Some(mut list) = self.previews.list.take() {
            self.forget_pictures(list.drawings.clear());
        }
    }

    /// The columns of the first window that shows `buffer`.
    fn columns_of(&self, buffer: BufferId) -> Option<usize> {
        (self.editor.frame().windows().iter())
            .filter(|(id, regions)| {
                let shows = |window: &oso_core::window::Window| window.buffer() == buffer;
                regions.text.rows > 0
                    && regions.text.columns > 0
                    && self.editor.window_by_id(*id).is_some_and(shows)
            })
            .map(|(_, regions)| regions.text.columns)
            .next()
    }

    /// Reads the file's previews again, chooses, and writes the list if it changed.
    fn note_previews(&mut self) {
        let Some(list) = &self.previews.list else {
            return;
        };
        if self.editor.buffer(list.buffer).is_none() {
            self.forget_previews();
            return;
        }
        let Some(columns) = self.columns_of(list.buffer) else {
            return;
        };
        let editor = &mut self.editor;
        let Some(list) = &mut self.previews.list else {
            return;
        };
        let file = editor.buffer(list.of);
        let state = match (file, editor.named_previews(list.of)) {
            (None, _) => lines::State::Closed,
            (Some(_), None) => lines::State::Unknown,
            (Some(file), Some(rows)) => {
                list.choice.follow(&list.rows, &rows, !file.is_modified());
                list.rows = rows;
                lines::State::Known
            }
        };
        if let Some(file) = file {
            file.name().clone_into(&mut list.name);
        }
        let (window, shown) = editor.tiled();
        let cursor = window.selections.primary().cursor;
        // Keys that ran in one event, as a macro's do, can have moved it and left its window.
        let code = (editor.windows().find(|window| window.buffer() == list.of))
            .zip(file)
            .map(|(window, file)| (file.revision(), window.selections.primary().cursor));
        let moved = (list.code.zip(code))
            .is_some_and(|(before, now)| before.0 == now.0 && before.1 != now.1);
        list.code = code;
        let code = (code.filter(|_| moved).map(|(_, cursor)| cursor))
            .or((window.buffer() == list.of).then_some(cursor));
        if let Some(cursor) = code {
            let at = file.and_then(|file| annotated(file, &list.rows, cursor));
            list.choice.enter(&list.rows, cursor, at.unwrap_or(cursor));
        } else if window.buffer() == list.buffer
            && let Some(written) = &list.written
        {
            let row = shown.text().offset_to_point(cursor).row;
            if row != written.row {
                list.choice.take(&list.rows, row);
            }
        }
        let chosen = list.choice.at();
        if let Some(file) = file {
            list.language = file.mode().name();
        }
        let of = (list.name.as_str(), list.language, state);
        let now = Instant::now();
        let drawing = (list.choice.key()).and_then(|key| list.drawings.get(&key));
        list.old_at = drawing.and_then(|drawing| drawing.old_at(now));
        let shows = drawing.map_or(Shows::Nothing, |drawing| drawing.shows(now));
        let page = lines::page(of, &list.rows, (chosen, shows), columns);
        let row_kept =
            window.buffer() != list.buffer || shown.text().offset_to_point(cursor).row == page.row;
        if list.written.as_ref() == Some(&page) && row_kept {
            return;
        }
        let highlights = page.highlights();
        editor.set_previews(
            list.buffer,
            list.name.as_str(),
            (&page.text, highlights),
            page.row,
        );
        list.written = Some(page);
        list.writes += 1;
        self.request_redraw();
    }

    /// `RET`: goes to the chosen preview, in the window that shows its file, or else in the
    /// other one.
    fn visit_preview(&mut self) {
        let Some(list) = &self.previews.list else {
            return;
        };
        let of = list.of;
        let Some(start) = (list.choice.at())
            .and_then(|at| list.rows.get(at))
            .map(|row| row.start)
        else {
            return self.editor.echo("No preview is chosen");
        };
        if self.editor.buffer(of).is_none() {
            return self.editor.echo("The file is closed");
        }
        let there: Option<WindowId> = (self.editor.windows())
            .find(|window| window.buffer() == of)
            .map(oso_core::window::Window::id);
        let window = match there {
            Some(window) => window,
            None => match other_or_split(&mut self.editor, Some(ACROSS)) {
                Ok(window) => {
                    self.editor.show_in(window, of);
                    window
                }
                Err(_) => {
                    let said = "There is no room for another window";
                    return self.editor.echo(said);
                }
            },
        };
        self.editor.select_window(window);
        self.editor.go_to_preview(start);
        self.request_redraw();
    }
}

/// Where the definition of a preview starts whose annotations, or the comment above them, hold the
/// `cursor` in `file`: a definition starts after them.
fn annotated(file: &Buffer, rows: &[NamedPreview], cursor: usize) -> Option<usize> {
    let next = rows.get(rows.partition_point(|row| row.definition.start <= cursor))?;
    let display = file.display();
    let syntax =
        Syntax::new(&display, file.highlights(), Table::of(file.mode())).with_defuns(file.defuns());
    let own = sexp::defun_bounds(&syntax, next.definition.start, &mut WalkBudget::new())?;
    own.contains(&cursor).then_some(next.definition.start)
}
