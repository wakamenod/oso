//! The window of a file's previews (ADR 0360, steps 3 and 4): which file it lists, which preview is
//! chosen, and the list as the code changes.
//!
//! Must not depend on: processes, threads or the file system: the rows are the definitions the
//! editor has, and `draws` says when one is drawn.
//!
//! - One list, of the file `preview-open` was last run in. It is written again only when what it
//!   says changed, and only while a window shows it.
//! - The selection stays in the code. The chosen preview is the one its cursor is in, or in the
//!   annotations of, else the last one; with the list selected, it is the list's row.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use oso_core::buffer::{Buffer, BufferId, FileStamp};
use oso_core::display_map::Block;
use oso_core::editor::{NamedPreview, PreviewRequest};
use oso_core::motion::WalkBudget;
use oso_core::sexp::{self, Syntax, Table};
use oso_core::syntax::Defuns;
use oso_core::window::WindowId;

use super::App;
use super::other_window::{ACROSS, other_or_split};
use choice::Choice;
use draws::Draws;
use picture::{As, Drawings, Id, On, Shows};
pub(super) use swift::sweep_after_start;
#[cfg(not(unix))]
use {none as compose, none as waiting};

#[cfg(target_os = "macos")]
mod again;
#[cfg(unix)]
mod answer;
mod asks;
#[cfg(target_os = "macos")]
mod build;
#[cfg(target_os = "macos")]
mod build_dir;
mod choice;
#[cfg(unix)]
mod compose;
#[cfg(target_os = "macos")]
mod copies;
#[cfg(target_os = "macos")]
mod copy;
#[cfg(target_os = "macos")]
mod drawing;
mod draws;
#[cfg(target_os = "macos")]
mod family;
mod learned;
mod lines;
mod names;
#[cfg(not(unix))]
mod none;
mod own;
mod owns;
#[cfg(target_os = "macos")]
mod phone;
mod picture;
#[cfg(unix)]
mod pictures;
#[cfg(target_os = "macos")]
mod quick;
mod save;
#[cfg(target_os = "macos")]
mod scheme;
mod search;
#[cfg(target_os = "macos")]
mod shelf;
mod shown;
#[cfg(target_os = "macos")]
mod simulator;
#[cfg(target_os = "macos")]
mod steps;
#[cfg_attr(not(target_os = "macos"), path = "previews/none_swift.rs")]
mod swift;
#[cfg(unix)]
mod waiting;

/// What a thread of the previews did.
#[derive(Debug)]
pub struct Done(What);

#[derive(Debug)]
enum What {
    Saved(save::Saved),
    Looked(asks::Looked),
    Drew(draws::Drew),
    Told(draws::Told),
    Searched(owns::Searched),
    #[cfg(target_os = "macos")]
    Deleted(simulator::Deleted),
    #[cfg(target_os = "macos")]
    Models(simulator::models::Listed),
}

/// The list, once `preview-open` was run.
#[derive(Default)]
pub(in crate::app) struct Previews {
    list: Option<List>,
    draws: Draws,
    #[cfg(target_os = "macos")]
    simulator: simulator::Simulator,
}

struct List {
    /// The buffer that shows it, and the file's.
    buffer: BufferId,
    of: BufferId,
    /// The file's name, for when it is gone.
    name: String,
    /// The file's previews as they were seen last, and what they were read from: its revision, its
    /// definitions, the project's own annotations, and whether it was saved.
    rows: Vec<NamedPreview>,
    rows_of: Option<(u64, Defuns, u64, bool)>,
    choice: Choice,
    /// The project's own annotations that the file's functions have.
    owns: owns::Owns,
    /// What a Swift file is built with, once the person agreed to it.
    target: Option<Arc<swift::Target>>,
    /// Why its project cannot be built for a drawing.
    why_not: Option<String>,
    /// What is known of the file.
    state: lines::State,
    /// The file's revision and its cursor in a window, as they were seen last.
    code: Option<(u64, usize)>,
    /// The number of the state of the files on disk, as far as oso sees them change, and what was
    /// there of the list's own when it was looked at last.
    disk: u64,
    stamp: Option<(Option<FileStamp>, bool)>,
    /// What was written, and the row the cursor was put on.
    written: Option<lines::Page>,
    /// How often it was written: writing takes the picture's block away.
    writes: u64,
    drawings: Drawings,
    /// What the person asked for: dark ones, or the whole screen, and as on the Mac or the iPhone.
    wants: picture::Kind,
    on: On,
    /// The iPhone's with the largest text size.
    large: bool,
    /// The iPhone or iPad that the person picked.
    model: Option<Picked>,
    /// The iPad's in landscape.
    wide: bool,
    /// The block that was set, and the write it was set after.
    block: Option<(Option<Block>, u64)>,
    /// When the chosen one's picture begins to show as old.
    old_at: Option<Instant>,
}

/// An iPhone or iPad that the person picked.
struct Picked {
    /// Its place among the models.
    at: usize,
    name: String,
    is_ipad: bool,
}

impl List {
    /// The chosen preview, on the device it is shown as on.
    fn chosen(&self) -> Option<Id> {
        Some((self.shown_as(), self.choice.key()?))
    }

    /// How its previews are drawn. The Mac has no text size, and only an iPad is shown in landscape.
    fn shown_as(&self) -> As {
        let model = self.model.as_ref().filter(|_| self.on == On::IPhone);
        As {
            on: self.on,
            large: self.large && self.on == On::IPhone,
            model: model.map(|model| model.at),
            wide: self.wide && model.is_some_and(|model| model.is_ipad),
        }
    }
}

impl App {
    /// After an event: carries out what commands asked of the previews, and brings the list up
    /// to date with the code and the cursor.
    pub(super) fn sync_previews(&mut self) {
        for request in self.editor.take_preview_requests() {
            match request {
                PreviewRequest::Open => self.open_previews(),
                PreviewRequest::Step { forward } => {
                    self.note_previews(true);
                    if let Some(list) = &mut self.previews.list {
                        let before = list.choice.key();
                        list.choice.step(&list.rows, forward);
                        // The cursor's row chooses again only once it moved.
                        list.written = None;
                        if list.choice.key() != before {
                            self.preview_chosen();
                        }
                    }
                }
                PreviewRequest::Visit => {
                    self.note_previews(true);
                    self.visit_preview();
                }
                PreviewRequest::Dark => self.turn_previews(true),
                PreviewRequest::WholeScreen => self.turn_previews(false),
                PreviewRequest::IPhone => self.turn_iphone(),
                PreviewRequest::TextSize => self.turn_text_size(),
                PreviewRequest::Landscape => self.turn_landscape(),
                PreviewRequest::Models => self.look_for_models(),
                PreviewRequest::Model(name) => self.use_model(&name),
                PreviewRequest::Refresh => {
                    if let Some(list) = &mut self.previews.list {
                        list.owns.look_again();
                    }
                    self.draw_or_ask();
                }
                PreviewRequest::Draw => self.agree_to_draw(None),
                PreviewRequest::Scheme(scheme) => self.agree_to_draw(Some(&scheme)),
                PreviewRequest::Stop => self.stop_drawing(),
                PreviewRequest::SavePicture(path) => self.save_preview(path),
                #[cfg(target_os = "macos")]
                PreviewRequest::DeleteSimulator => self.ask_to_delete_simulator(),
                #[cfg(target_os = "macos")]
                PreviewRequest::ConfirmDeleteSimulator => self.delete_simulator(),
                #[cfg(target_os = "macos")]
                PreviewRequest::MakeSimulator => self.make_simulator(),
                #[cfg(not(target_os = "macos"))]
                PreviewRequest::DeleteSimulator
                | PreviewRequest::ConfirmDeleteSimulator
                | PreviewRequest::MakeSimulator => {}
            }
        }
        self.note_previews(true);
    }

    /// After what no key or click of the person's did, as an agent's request: what it moved or
    /// changed chooses, but draws nothing.
    pub(super) fn sync_previews_unasked(&mut self) {
        self.note_previews(false);
    }

    /// A thread did something.
    pub(super) fn preview_done(&mut self, Done(done): Done) {
        match done {
            What::Saved(saved) => self.preview_saved(&saved),
            What::Looked(looked) => self.preview_looked(looked),
            What::Drew(drew) => self.preview_drew(drew),
            What::Told(told) => self.preview_told(told),
            What::Searched(searched) => self.owns_searched(searched),
            #[cfg(target_os = "macos")]
            What::Deleted(deleted) => self.simulator_deleted(deleted),
            #[cfg(target_os = "macos")]
            What::Models(listed) => self.models_listed(listed),
        }
    }

    /// Lists the selected window's file, beside it.
    fn open_previews(&mut self) {
        let (window, shown) = self.editor.tiled();
        let (of, name) = (window.buffer(), shown.name().to_owned());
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
            rows: Vec::new(),
            rows_of: None,
            choice: Choice::default(),
            owns: owns::Owns::default(),
            target: None,
            why_not: None,
            state: lines::State::Unknown,
            code: None,
            disk: 0,
            stamp: None,
            written: None,
            writes: 0,
            drawings: Drawings::default(),
            wants: picture::Kind::default(),
            on: On::default(),
            large: false,
            model: None,
            wide: false,
            block: None,
            old_at: None,
        });
        if let Some(window) = window {
            self.editor.show_in(window, buffer);
        }
        self.draw_or_ask();
        self.request_redraw();
    }

    /// Lets go of the list and of its pictures.
    fn forget_previews(&mut self) {
        if let Some(mut list) = self.previews.list.take() {
            list.owns.stop();
            self.forget_pictures(list.drawings.clear());
            self.stop_drawing();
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

    /// Reads the file's previews again, chooses, and writes the list if it changed. With `person`,
    /// a preview the cursor went to is drawn.
    fn note_previews(&mut self, person: bool) {
        let there = (self.previews.list.as_ref())
            .map(|list| list.buffer)
            .filter(|buffer| self.editor.buffer(*buffer).is_some());
        if there.is_none() {
            self.forget_previews();
        }
        // A window that just opened is not laid out yet, and is no hidden one.
        let seen = there.is_some_and(|there| self.editor.windows().any(|w| w.buffer() == there));
        self.sync_drawing(seen);
        match &mut self.previews.list {
            Some(list) if !seen => list.owns.stop(),
            _ => self.sync_owns(),
        }
        if let Some(columns) = there.and_then(|buffer| self.columns_of(buffer)) {
            if self.choose_by_cursor() && person {
                self.preview_chosen();
            }
            self.write_previews(columns);
        }
    }

    /// Reads the file's previews again and chooses. Returns whether a move of the cursor chose
    /// another one.
    fn choose_by_cursor(&mut self) -> bool {
        let editor = &mut self.editor;
        let Some(list) = &mut self.previews.list else {
            return false;
        };
        let file = editor.buffer(list.of);
        let of = file.and_then(|file| {
            let saved = !file.is_modified();
            let version = list.owns.version();
            Some((file.revision(), file.defuns()?.clone(), version, saved))
        });
        list.state = match (file, of) {
            (None, _) => lines::State::Closed,
            (Some(_), None) => lines::State::Unknown,
            (Some(file), Some(of)) => {
                if list.rows_of.as_ref() != Some(&of) {
                    let rows = editor.named_previews(list.of, &list.owns.previews);
                    let rows = rows.unwrap_or_default();
                    (list.choice).follow(&list.rows, &rows, !file.is_modified());
                    list.rows = rows;
                    list.rows_of = Some(of);
                }
                match list.owns.searches() {
                    true => lines::State::Searched,
                    false if list.owns.cut() => lines::State::Cut,
                    false => lines::State::Known,
                }
            }
        };
        if let Some(file) = file {
            file.name().clone_into(&mut list.name);
            let stamp = (
                file.baseline().and_then(|base| base.file),
                file.changed_on_disk(),
            );
            if list
                .stamp
                .replace(stamp)
                .is_some_and(|before| before != stamp)
            {
                list.disk += 1;
            }
        }
        let before = list.choice.key();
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
        let mut by_cursor = moved;
        if let Some(cursor) = code {
            let at = file.and_then(|file| annotated(file, &list.rows, cursor));
            list.choice.enter(&list.rows, cursor, at.unwrap_or(cursor));
        } else if window.buffer() == list.buffer
            && let Some(written) = &list.written
        {
            let row = shown.text().offset_to_point(cursor).row;
            if row != written.row {
                list.choice.take(&list.rows, row);
                by_cursor = true;
            }
        }
        by_cursor && list.choice.key() != before
    }

    /// Writes the list for a window of `columns`, if it changed.
    fn write_previews(&mut self, columns: usize) {
        let Some(list) = &self.previews.list else {
            return;
        };
        let (undrawn, look) = (self.undrawn(list), self.look(list));
        let drawn_as = (list.shown_as(), !self.is_iphone_only(list));
        let editor = &mut self.editor;
        let Some(list) = &mut self.previews.list else {
            return;
        };
        let (window, shown) = editor.tiled();
        let cursor = window.selections.primary().cursor;
        let mut drawing = (list.chosen()).and_then(|id| list.drawings.get_mut(&id));
        if let Some(drawing) = &mut drawing {
            drawing.note(look);
        }
        list.old_at = drawing
            .as_ref()
            .and_then(|drawing| drawing.old_at(look.now));
        let nothing = match &list.why_not {
            _ if look.wanted => Shows::Drawing,
            Some(why) => Shows::Failed(why),
            None => Shows::Nothing,
        };
        let shows = drawing
            .as_ref()
            .map_or(nothing, |drawing| drawing.shows(look));
        let of = (list.name.as_str(), list.state);
        let chosen = (list.choice.at(), shows, undrawn);
        let mut page = lines::page(of, &list.rows, chosen, columns);
        let picture = drawing.as_ref().and_then(|drawing| drawing.shown());
        let kind = picture.map(|picture| picture.kind).unwrap_or_default();
        let model = list.model.as_ref().map(|model| model.name.as_str());
        let changing = picture.is_some_and(picture::Picture::was_changing);
        let kind = (kind, changing);
        page.is_of((drawn_as.0, model, drawn_as.1), kind, shows, columns);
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

/// Where `file` really is, links followed. Its project's root is a real place too, and what is found
/// below it; `path` is as the person opened the file.
fn real_place(file: &Buffer) -> Option<&Path> {
    let real = file.baseline().map(|baseline| baseline.location.as_path());
    real.or(file.path())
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
