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
//! - `RET` opens the file the picture was kept as, in the session's private directory, never a
//!   path a message names: a `Read`'s name is only shown. It looks once whether the file is
//!   there, the one touch of the disk here, and says "Picture not kept" if not.
//! - `RET` on a card of a file a `SendUserFile` call sent opens the path the call named, as
//!   `visit` opens a reply's path (ADR 0318); one on another computer opens nothing.
//! - Their thumbnails' blocks are `thumbs`'.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use super::drawing::draw;
use crate::app::App;
use crate::sessions::images;
use crate::sessions::native::point;
use crate::sessions::native::render::{PictureLine, picture_at};
use crate::sessions::native::rows::Kind;
use crate::sessions::native::wire::images::{Image, Source, Why, take_bytes};
use crate::sessions::native::wire::transcript::Said;
use crate::sessions::native::wire::{Event, User};
use crate::sessions::worker::SessionKey;

mod thumbs;

pub(super) use thumbs::set_row_blocks;

/// A picture's name and bytes, to keep.
type File = (String, Arc<[u8]>);

/// A native session's pictures as its transcript shows them.
#[derive(Debug, Default)]
pub(super) struct Pictures {
    /// Each row's label lines, where each is in the row and what it is, as drawn last.
    pub(super) labels: HashMap<usize, Vec<(Range<usize>, PictureLine)>>,
    /// Their thumbnails' blocks (ADR 0231, step 8).
    pub(super) thumbs: thumbs::Fitted,
}

/// The picture of row `at` of `native`'s rows that label line `line`, at byte `within` of it,
/// shows: the person's message's, the result's of the call it is under, or one of the folded
/// turn's whose line the row ends (ADR 0200).
fn image_at(native: &super::Native, at: usize, within: usize, line: PictureLine) -> Option<&Image> {
    let row = native.rows.rows().get(at)?;
    match (line, &row.kind) {
        (PictureLine::Turn(n), _) => Some(&row.worked.as_ref()?.pictures.shown.get(n)?.0),
        (PictureLine::Shown(n), Kind::Pictures(images)) => images.read.get(n),
        (PictureLine::Shown(n), Kind::Tools(tools)) => {
            let slot = (native.calls.get(&at)).and_then(|calls| point::slot(calls, within));
            tools
                .get(slot.unwrap_or(0))?
                .result
                .as_ref()?
                .images
                .read
                .get(n)
        }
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
        if let Event::User(user) = event {
            of_user(user, &mut files);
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
fn of_user(user: &mut User, files: &mut Vec<File>) {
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
    /// kept as beside the session; on `… N more images`, shows them all. Whether it was on one.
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
            PictureLine::Shown(_) | PictureLine::Turn(_) => {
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
        let id = self
            .hosting
            .table()
            .get(key)
            .map(|session| session.id.clone());
        let directory = id
            .zip(images::root())
            .and_then(|(id, root)| images::session_directory(&root, &id));
        let Some(directory) = directory else {
            self.editor
                .message("There is no directory the session's pictures are kept in");
            return true;
        };
        // One look at the disk on a key press: a picture the keeper could not write is not
        // opened as a new, empty file.
        let path = directory.join(&name);
        if !std::fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
            self.editor.message("Picture not kept");
            return true;
        }
        self.select_window_beside();
        (self.editor).request_visit(path, oso_core::load::UNASKED);
        self.serve_files();
        self.editor.message(format!("Opened {name}"));
        true
    }
}
