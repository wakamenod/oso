//! The pictures a native session's messages bring (ADR 0231, step 8): their bytes taken off the
//! stream's events and the earlier turns as they reach the UI thread, for the images' keeper to
//! write; and `RET` on a label line, which opens the kept file beside the session, or shows all
//! of a call's pictures.
//!
//! Must not depend on: how a frame is drawn. The keeper writes the files, and the bytes leave
//! this thread with its job, or for the freer's.
//!
//! - The rows keep the labels only, never a picture's bytes.
//! - A folded turn's pictures are under its line (ADR 0200, as amended): `RET` on one opens it as
//!   any other, and on its `… N more images` opens the turn.
//! - On the label of a grid, `RET` opens the pictures in a viewer over the windows (`viewer`, ADR
//!   0325).
//! - `RET` opens the file the picture was kept as, in the session's private directory, never a
//!   path a message names: a `Read`'s name is only shown. It looks once whether the file is
//!   there, the one touch of the disk here, and says "Picture not kept" if not.
//! - `RET` on a card of a file a `SendUserFile` call sent opens the path the call named, as
//!   `visit` opens a reply's path (ADR 0318); one on another computer opens nothing.
//! - Their thumbnails' blocks are `thumbs`', and where those of several go `grid`'s (ADR 0325).

use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::editor::NativeAction;

use super::drawing::draw;
use crate::app::App;
use crate::sessions::driver::claude::wire::Event;
use crate::sessions::driver::claude::wire::transcript::Said;
use crate::sessions::driver::event::images::{Image, Source, Why, take_bytes};
use crate::sessions::driver::event::incoming::Incoming;
use crate::sessions::images;
use crate::sessions::native::point;
use crate::sessions::native::render::{PictureLine, picture_at, picture_name, read_name};
use crate::sessions::native::rows::Kind;
use crate::sessions::worker::SessionKey;

mod grid;
mod thumbs;
mod viewer;

pub(super) use thumbs::set_row_blocks;
pub(super) use viewer::Viewer;

/// A picture's name and bytes, to keep.
pub(super) type File = (String, Arc<[u8]>);

/// A native session's pictures as its transcript shows them.
#[derive(Debug, Default)]
pub(super) struct Pictures {
    /// Each row's label lines, where each is in the row and what it is, as drawn last.
    pub(super) labels: HashMap<usize, Vec<(Range<usize>, PictureLine)>>,
    /// Their thumbnails' blocks (ADR 0231, step 8).
    pub(super) thumbs: thumbs::Fitted,
}

/// The picture of row `at` of `native`'s rows that label line `line`, at byte `within` of it,
/// shows, or of a grid's the one at point (ADR 0325): the person's message's, the result's of the
/// call it is under, or one of the folded turn's whose line the row ends (ADR 0200).
fn image_at(native: &super::Native, at: usize, within: usize, line: PictureLine) -> Option<&Image> {
    let row = native.rows.rows().get(at)?;
    if line.of_turn() {
        let pictures = &row.worked.as_ref()?.pictures;
        let n = match line.grid() {
            Some(grid) => pictures.at_point.of(&grid),
            None => only(line)?,
        };
        return Some(&pictures.shown.get(n)?.0);
    }
    let images = match &row.kind {
        Kind::Pictures(images) => images,
        Kind::Tools(tools) => {
            let slot = (native.calls.get(&at)).and_then(|calls| point::slot(calls, within));
            &tools.get(slot.unwrap_or(0))?.result.as_ref()?.images
        }
        _ => return None,
    };
    let n = match line.grid() {
        Some(grid) => images.at_point.of(&grid),
        None => only(line)?,
    };
    images.read.get(n)
}

/// The names of the files kept of the pictures whose label is `line`, at byte `within` of row `at`,
/// one or a grid's in the order they came, and which of them is at point. `None` of none kept.
fn files_at(
    native: &super::Native,
    at: usize,
    within: usize,
    line: PictureLine,
) -> Option<(Vec<&str>, usize)> {
    let (of, grid) = match (line.grid(), line.of_turn()) {
        (Some(grid), true) => (PictureLine::Turn as fn(usize) -> PictureLine, grid),
        (Some(grid), false) => (PictureLine::Shown as fn(usize) -> PictureLine, grid),
        (None, _) => {
            let name = image_at(native, at, within, line)?.name.as_deref()?;
            return Some((vec![name], 0));
        }
    };
    let here = image_at(native, at, within, line)?;
    let images: Vec<&Image> = (grid.map(of))
        .map(|line| image_at(native, at, within, line))
        .collect::<Option<_>>()?;
    let on = (images.iter()).position(|image| std::ptr::eq(*image, here))?;
    let files = (images.iter())
        .map(|image| image.name.as_deref())
        .collect::<Option<_>>()?;
    Some((files, on))
}

/// The names the labels give the pictures of the grid whose label is `line`, at byte `within` of
/// row `at`, in the order they came.
fn names_at(
    native: &super::Native,
    at: usize,
    within: usize,
    line: PictureLine,
) -> Option<Vec<String>> {
    let grid = line.grid()?;
    if line.of_turn() {
        let shown = &native.rows.rows().get(at)?.worked.as_ref()?.pictures.shown;
        return (shown.get(grid)?.iter())
            .map(|(image, read)| picture_name(image, read.as_deref().and_then(read_name)))
            .collect();
    }
    grid.map(|n| picture_name(image_at(native, at, within, PictureLine::Shown(n))?, None))
        .collect()
}

/// The picture whose own label `line` is, by its place among those it came with.
const fn only(line: PictureLine) -> Option<usize> {
    match line {
        PictureLine::Shown(n) | PictureLine::Turn(n) => Some(n),
        _ => None,
    }
}

/// The path and the reason of `image`, if it is a card of a file a `SendUserFile` call sent.
fn card(image: &Image) -> Option<(String, Option<Why>)> {
    match (&image.source, &image.sent) {
        (Source::File { why, .. }, Some(sent)) => Some((sent.path.clone(), *why)),
        _ => None,
    }
}

/// Takes the bytes of the pictures `events` bring.
pub(super) fn of_events(events: &mut [Event]) -> Vec<File> {
    let mut files = Vec::new();
    for event in events {
        if let Event::User { message, .. } = event {
            of_user(message, &mut files);
        }
    }
    files
}

/// Takes the bytes of the pictures the earlier turns `said` bring.
pub(super) fn of_past(said: &mut [Said]) -> Vec<File> {
    let mut files = Vec::new();
    for said in said {
        match said {
            Said::User(user) => of_user(user, &mut files),
            Said::Prompt { images, .. } => take_bytes(images, &mut files),
            _ => {}
        }
    }
    files
}

/// Takes the bytes of the pictures of `user` and of its tool results into `files`.
fn of_user(user: &mut Incoming, files: &mut Vec<File>) {
    if let Some(images) = &mut user.images {
        take_bytes(images, files);
    }
    for result in &mut user.results {
        take_bytes(&mut result.images, files);
    }
}

impl App {
    /// Hands `files`, pictures session `key`'s messages brought, to the images' keeper.
    pub(super) fn keep_native_pictures(&mut self, key: SessionKey, files: Vec<File>) {
        if !files.is_empty() {
            self.keep_transcript_pictures(key, files);
        }
    }

    /// `RET` at `offset` of session `key`'s rows: on a picture's label, opens the file it was
    /// kept as beside the session, or on a grid's the viewer at the one at point (ADR 0325); on `… N more images`, shows them all. Whether it was on one.
    pub(super) fn native_picture(&mut self, key: SessionKey, offset: usize) -> bool {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return false;
        };
        let Some(row) = native.placed.row_at(offset) else {
            return false;
        };
        let within = offset - native.placed.start(row);
        let labels = native.pictures.labels.get(&row);
        let Some(line) = labels.and_then(|lines| picture_at(lines, within)) else {
            return false;
        };
        let name = match line {
            PictureLine::More => {
                let slot = (native.calls.get(&row)).and_then(|calls| point::slot(calls, within));
                if let Some(change) = native.rows.show_all_images(row, slot) {
                    draw(&mut self.editor, native, [change]);
                }
                return true;
            }
            // The folded turn opens, each call showing its own (ADR 0200).
            PictureLine::TurnMore => {
                let changes = native.rows.toggle_turn(row);
                draw(&mut self.editor, native, changes);
                return true;
            }
            PictureLine::Shown(_)
            | PictureLine::Turn(_)
            | PictureLine::Grid { .. }
            | PictureLine::TurnGrid { .. } => {
                if let Some(group) = viewer::group_at(native, row, within, line) {
                    self.open_viewer(key, group);
                    return true;
                }
                let image = image_at(native, row, within, line);
                if let Some((path, why)) = image.and_then(card) {
                    let buffer = native.buffer;
                    self.native_visit_sent(key, path, why, buffer);
                    return true;
                }
                image.and_then(|image| image.name.clone())
            }
        };
        let Some(name) = name else {
            self.editor.message("This picture was not kept");
            return true;
        };
        if let Some(path) = self.kept_picture(key, &name) {
            self.open_kept_beside(path, &name);
        }
        true
    }

    /// The path of session `key`'s kept picture `name`, if it is there: says why not otherwise.
    /// One look at the disk on a key press, so that a picture the keeper could not write is not
    /// opened as a new, empty file.
    fn kept_picture(&mut self, key: SessionKey, name: &str) -> Option<PathBuf> {
        let Some(path) = self.kept_path(key, name) else {
            self.editor
                .message("There is no directory the session's pictures are kept in");
            return None;
        };
        if std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
            return Some(path);
        }
        self.editor.message("Picture not kept");
        None
    }

    /// Where session `key`'s picture `name` is kept, if it is.
    fn kept_path(&self, key: SessionKey, name: &str) -> Option<PathBuf> {
        let id = &self.hosting.table().get(key)?.id;
        Some(images::session_directory(&images::root()?, id)?.join(name))
    }

    /// Opens the kept picture at `path`, named `name`, in the window beside.
    fn open_kept_beside(&mut self, path: PathBuf, name: &str) {
        self.select_window_beside();
        (self.editor).request_visit(path, oso_core::load::UNASKED);
        self.serve_files();
        self.editor.message(format!("Opened {name}"));
    }

    /// Point went to picture `at`, counted from the grid's first, of the grid below line `line`
    /// of the transcript `buffer` (ADR 0325): the label there names it. The grid stays as it was
    /// fitted.
    pub(super) fn native_picture_at_point(&mut self, buffer: BufferId, line: usize, at: usize) {
        let natives = &mut self.hosting.natives;
        let native = (natives.map.values_mut())
            .chain(natives.aside.values_mut())
            .find(|native| native.buffer == buffer);
        let offset = (self.editor.buffer(buffer)).map(|shown| shown.text().line_start(line));
        let Some((native, offset)) = native.zip(offset) else {
            return;
        };
        let Some(row) = native.placed.row_at(offset) else {
            return;
        };
        let within = offset - native.placed.start(row);
        let labels = native.pictures.labels.get(&row);
        let line = labels.and_then(|lines| picture_at(lines, within));
        let Some((line, grid)) = line.and_then(|line| Some((line, line.grid()?))) else {
            return;
        };
        let slot = (native.calls.get(&row)).and_then(|calls| point::slot(calls, within));
        let place = (slot, line.of_turn());
        let at = grid.start + at;
        if let Some(change) = native.rows.picture_at_point(row, place, (&grid, at)) {
            let stale = native.pictures.thumbs.stale;
            draw(&mut self.editor, native, [change]);
            native.pictures.thumbs.stale = stale;
            self.request_redraw();
        }
    }

    /// A press put a picture of the grid below line `line` of `buffer`, a transcript, at point
    /// (ADR 0325): its label names it, and it opens as `RET` there would open it.
    pub(in crate::app) fn open_pressed_picture(&mut self, buffer: BufferId, line: usize) {
        // What the press asked: the label's new name, which the picture opens by.
        self.sync_sessions();
        self.native_key(buffer, line, NativeAction::Open);
    }
}
