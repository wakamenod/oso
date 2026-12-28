//! The chosen preview's picture below the list (ADR 0360, step 5): fitted to the window as an
//! inline image is, and faded while it is old.
//!
//! Must not depend on: a decoder, processes or the file system: `images` has the picture's file
//! read by the view helper, in its sandbox.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use oso_core::display_map::Block;

use super::List;
use super::picture::{Drawn, Folder, Key, Picture, Shows};
use crate::app::App;
use crate::app::draw::{Room, ThumbDrawn, block_key, room_of};
use crate::app::inline_images::InlineSize;

/// How far an old picture is faded: it shows at 40% of its strength (the author, 2026-12-25).
const OLD_FADED: f32 = 0.6;
/// The column a picture starts at, the rows' own.
const COLUMN: usize = 1;
/// The least of the window's height a picture may take; past the window, it scrolls.
const LEAST: f32 = 0.4;

impl List {
    /// The line that the picture stands below.
    fn under(&self) -> usize {
        (self.written.as_ref()).map_or(self.rows.len(), super::lines::Page::last)
    }
}

impl App {
    /// The drawing of the preview `key` gave `drawn`, in `folder`.
    pub(super) fn preview_drawn(&mut self, key: Key, drawn: Drawn, folder: Option<Arc<Folder>>) {
        let Some(list) = &mut self.previews.list else {
            return;
        };
        let (read, gone) = list.drawings.drew(key, drawn, folder);
        self.read_picture(read, gone);
    }

    /// The drawing of the preview `key` goes on, and gave the picture at `path`, to be checked.
    pub(super) fn preview_checks(&mut self, key: Key, path: PathBuf, folder: Arc<Folder>) {
        let list = self.previews.list.as_mut();
        if let Some((read, gone)) = list.and_then(|list| list.drawings.checks(key, path, folder)) {
            self.read_picture(Some(read), gone);
        }
    }

    fn read_picture(&mut self, read: Option<Picture>, gone: Vec<Picture>) {
        self.forget_pictures(gone);
        if let Some(picture) = read {
            self.want_inline(picture.owner, vec![picture.path]);
        }
    }

    pub(super) fn forget_pictures(&mut self, gone: Vec<Picture>) {
        for picture in gone {
            self.images.forget_inline(picture.owner);
        }
    }

    /// Before a frame: puts the chosen preview's new picture in the old one's place once it is
    /// decoded, and sets the block of the one that shows.
    pub(in crate::app) fn fit_preview(&mut self) {
        let (Some(view), Some(list)) = (self.view.as_ref(), self.previews.list.as_ref()) else {
            return;
        };
        let grid = view.render_state.pixel_grid();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a scale factor fits an f32"
        )]
        let scale = view.window.scale_factor() as f32;
        let (buffer, key) = (list.buffer, list.choice.key());
        let Some(room) = room_of(&self.editor, grid, scale, buffer) else {
            return;
        };
        let rows = list.under();
        if let Some(key) = &key {
            self.take_coming(key, (room, rows));
        }
        let Some(list) = &mut self.previews.list else {
            return;
        };
        // The new one may have taken a reason's place.
        let rows = list.under();
        let picture = (key.as_ref())
            .and_then(|key| list.drawings.get(key))
            .and_then(super::picture::Drawing::shown);
        let block = picture.and_then(|picture| {
            let size = self.images.inline_size(picture.owner, &picture.path);
            let InlineSize::Read { serial, size } = size else {
                return None;
            };
            let shown = fit(size, room, rows)?;
            self.images.fit_thumb(serial, shown);
            Some(Block {
                // The row that says what the picture is, or the last of a reason.
                line: rows,
                height: shown.1,
                key: block_key(serial, COLUMN),
            })
        });
        let now = (block, list.writes);
        if list.block != Some(now) {
            list.block = Some(now);
            self.editor
                .set_blocks(buffer, 0..usize::MAX, block.as_slice());
        }
    }

    /// Fits the new picture of `key`, so that it is decoded, and shows it once it is.
    fn take_coming(&mut self, key: &Key, (room, rows): (Room, usize)) {
        let Some(list) = &mut self.previews.list else {
            return;
        };
        let Some(coming) = list.drawings.get(key).and_then(|d| d.coming()).cloned() else {
            return;
        };
        let fitted = match self.images.inline_size(coming.owner, &coming.path) {
            InlineSize::Unasked | InlineSize::Waiting => return,
            InlineSize::Failed => None,
            // One of a single pixel is what a drawing that failed leaves.
            InlineSize::Read { size: (1, 1), .. } => None,
            InlineSize::Read { serial, size } => fit(size, room, rows).map(|fit| (serial, fit)),
        };
        let Some(drawing) = list.drawings.get_mut(key) else {
            return;
        };
        let gone: Vec<Picture> = match fitted {
            None => drawing.unreadable().into_iter().flatten().collect(),
            Some((serial, shown)) => {
                self.images.fit_thumb(serial, shown);
                if !self.images.inline_decoded(coming.owner, &coming.path) {
                    return;
                }
                drawing.arrived().into_iter().collect()
            }
        };
        self.forget_pictures(gone);
        self.note_previews(false);
    }

    /// The thumbnail of the chosen preview's new picture, to be decoded before it shows.
    pub(in crate::app) fn coming_preview(&self) -> Option<u64> {
        let list = self.previews.list.as_ref()?;
        self.columns_of(list.buffer)?;
        let coming = list.drawings.get(&list.choice.key()?)?.coming()?;
        match self.images.inline_size(coming.owner, &coming.path) {
            InlineSize::Read { serial, .. } => Some(serial),
            _ => None,
        }
    }

    /// Fades the chosen preview's picture among `thumbs` while it is old.
    pub(in crate::app) fn fade_preview(&self, thumbs: &mut HashMap<u64, ThumbDrawn>) {
        let Some(list) = &self.previews.list else {
            return;
        };
        let drawing = (list.choice.key()).and_then(|key| list.drawings.get(&key));
        let is_old = |shows| matches!(shows, Shows::Old | Shows::Stale | Shows::Failed(_));
        let Some(drawing) = drawing.filter(|d| is_old(d.shows(self.look(list)))) else {
            return;
        };
        let size = (drawing.shown()).map(|p| self.images.inline_size(p.owner, &p.path));
        if let Some(InlineSize::Read { serial, .. }) = size
            && let Some(thumb) = thumbs.get_mut(&serial)
        {
            thumb.faded = OLD_FADED;
        }
    }

    /// When the chosen preview's picture begins to show as old.
    pub(super) fn old_deadline(&self) -> Option<Instant> {
        let list = self.previews.list.as_ref()?;
        self.columns_of(list.buffer)?;
        list.old_at
    }

    /// Shows it as old once its time came.
    pub(super) fn old_due(&mut self) {
        if (self.old_deadline()).is_some_and(|at| at <= Instant::now()) {
            self.note_previews(false);
            self.request_redraw();
        }
    }
}

/// The size a picture of `size` pixels shows at below `rows` rows in `room`, in device pixels: its
/// own, or smaller to fit the width and what the rows leave of the height, which is taken for at
/// least [`LEAST`] of it.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a picture's sides and a window's pixels fit an f32, and the results are whole, \
              positive and at most the picture's"
)]
fn fit((width, height): (u32, u32), room: Room, rows: usize) -> Option<(u32, u32)> {
    let across = room.width - 2.0 * room.cell;
    // The row that says what it is, and a free one below it.
    let down = (room.height - (rows as f32 + 2.0) * room.line).max(LEAST * room.height);
    if width == 0 || height == 0 || across < 1.0 || down < 1.0 {
        return None;
    }
    let (width, height) = (width as f32, height as f32);
    let ratio = (across / width).min(down / height).min(1.0);
    let side = |pixels: f32| (pixels * ratio).floor().max(1.0) as u32;
    Some((side(width), side(height)))
}

#[cfg(test)]
mod tests {
    use super::{Room, fit};

    #[test]
    fn a_picture_fits_below_the_rows_and_is_never_enlarged() {
        let room = Room {
            width: 820.0,
            height: 1000.0,
            cell: 10.0,
            line: 20.0,
            scale: 2.0,
        };
        assert_eq!(fit((1080, 176), room, 3), Some((800, 130)), "to the width");
        assert_eq!(fit((1080, 2340), room, 3), Some((415, 900)), "to the rest");
        assert_eq!(fit((60, 40), room, 3), Some((60, 40)), "a small one");
        let many = fit((1080, 2340), room, 60);
        assert_eq!(many, Some((184, 400)), "with rows past the window");
        assert_eq!(fit((0, 40), room, 3), None);
        let narrow = Room {
            width: 20.0,
            ..room
        };
        assert_eq!(fit((60, 40), narrow, 3), None);
    }
}
