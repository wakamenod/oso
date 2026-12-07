//! A native session's thumbnails fitted to its transcript (ADR 0231, step 8): below each kept
//! picture's label line, a block as tall as the whole rows its thumbnail takes in the widest tiled
//! window that shows the transcript: at most 400 logical pixels tall, and as wide as that
//! window's text past the label's column, to scale, never enlarged (Q1).
//!
//! Must not depend on: the view helper or how a frame is drawn. The host gives each picture's
//! size; this sets blocks, and their keys say which picture each one holds.
//!
//! - Blocks are the buffer's, so every window shows the same rows; a narrower window cuts its
//!   picture at the right edge.
//! - A row drawn again loses its blocks with its line breaks, and sets them again at once from
//!   what was fitted last. A size read, a window's new width, a new scale or a new label fits
//!   them again before the next frame, and only the rows whose blocks changed are set.
//! - Turned off (`C-c C-x C-v`), no block is set and the labels stay.

use std::collections::HashMap;
use std::path::PathBuf;

use oso_core::buffer::BufferId;
use oso_core::display_map::{Block, MAX_BLOCK_HEIGHT};
use oso_core::editor::Editor;
use oso_core::frame::PixelGrid;

use super::super::Native;
use crate::app::App;
use crate::app::draw::block_key;
use crate::sessions::images;
use crate::sessions::native::render::PictureLine;
use crate::sessions::native::rows::{Kind, RowChange};
use crate::sessions::worker::SessionKey;

/// The tallest a thumbnail shows, in logical pixels.
const MAX_HEIGHT: f32 = 400.0;

/// What a transcript's thumbnails were fitted to, and the blocks that came of it.
#[derive(Debug, Default)]
pub(in super::super) struct Fitted {
    /// Turned off with `C-c C-x C-v`.
    off: bool,
    room: Option<Room>,
    /// The host's count of sizes read, when they were fitted.
    changed: u64,
    /// A row with labels was drawn since.
    pub(in super::super) stale: bool,
    /// Each kept picture's block, by its file's name: its thumbnail's serial, its column and
    /// its height in physical pixels.
    blocks: HashMap<String, (u64, usize, u32)>,
}

/// The widest tiled window's text that shows a transcript, in device pixels, a cell of its text,
/// and the scale of logical pixels to them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Room {
    width: f32,
    cell: (f32, f32),
    scale: f32,
}

/// The cell column a picture's label line of row kind `kind` starts its text at, and its
/// thumbnail too: under the person's message's text, or a call's.
const fn column_of(kind: &Kind) -> usize {
    match kind {
        Kind::Pictures(_) => 3,
        _ => 4,
    }
}

/// Each kept picture's name on row `at`'s label lines, with its label's start in the row and
/// its column.
fn kept_on(native: &Native, at: usize) -> Vec<(usize, &str, usize)> {
    let Some(labels) = native.pictures.labels.get(&at) else {
        return Vec::new();
    };
    let Some(row) = native.rows.rows().get(at) else {
        return Vec::new();
    };
    let column = column_of(&row.kind);
    (labels.iter())
        .filter_map(|(range, line)| {
            let PictureLine::Shown(n) = line else {
                return None;
            };
            let image = super::images_at(native, at, range.start)?.read.get(*n)?;
            Some((range.start, image.name.as_deref()?, column))
        })
        .collect()
}

/// Sets the blocks of row `at`'s pictures below their labels, as they were fitted last, in
/// place of the row's blocks: none while turned off.
pub(in super::super) fn set_row_blocks(editor: &mut Editor, native: &Native, at: usize) {
    let Some(range) = native.placed.range(RowChange::Changed(at), |_, _| 0) else {
        return;
    };
    let fitted = &native.pictures.thumbs;
    let kept = match fitted.off {
        true => Vec::new(),
        false => kept_on(native, at),
    };
    let Some(text) = editor
        .buffer(native.buffer)
        .map(oso_core::buffer::Buffer::text)
    else {
        return;
    };
    let line = |offset: usize| text.offset_to_point(offset.min(text.len())).row;
    let lines = line(range.start)..line(range.end);
    let blocks: Vec<Block> = (kept.iter())
        .filter_map(|(start, name, _)| {
            let (serial, column, height) = *fitted.blocks.get(*name)?;
            Some(Block {
                line: line(range.start + start),
                height,
                key: block_key(serial, column),
            })
        })
        .collect();
    editor.set_blocks(native.buffer, lines, &blocks);
}

/// The room of the widest tiled window that shows `buffer`, if one does.
fn room_of(editor: &Editor, grid: PixelGrid, scale: f32, buffer: BufferId) -> Option<Room> {
    let shows = |id| (editor.windows()).any(|each| each.id() == id && each.buffer() == buffer);
    let width = (editor.frame().windows().iter())
        .filter(|(id, _)| shows(*id))
        .map(|(_, regions)| grid.rect(regions.text).width)
        .reduce(f32::max)?;
    let ([x0, y0], [x1, y1]) = (grid.cell(0, 0), grid.cell(1, 1));
    Some(Room {
        width,
        cell: (x1 - x0, y1 - y0),
        scale,
    })
}

/// The size a picture of `size` shows at from `column` in `room`, as shown, and the height in
/// physical pixels of its block: the whole rows it reaches; none where no pixel fits.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a picture's sides, a column and a window's pixels fit an f32, and the results are \
              whole, positive and at most a picture's side or a block's tallest"
)]
fn fit((width, height): (u32, u32), column: usize, room: Room) -> Option<((u32, u32), u32)> {
    let room_width = room.width - (column + 1) as f32 * room.cell.0;
    let room_height = MAX_HEIGHT * room.scale;
    if width == 0 || height == 0 || room_width < 1.0 || room.cell.1 <= 0.0 {
        return None;
    }
    let (width, height) = (width as f32, height as f32);
    let scale = (room_width / width).min(room_height / height).min(1.0);
    let shown = (
        (width * scale).floor().max(1.0),
        (height * scale).floor().max(1.0),
    );
    let rows = (shown.1 / room.cell.1).ceil().max(1.0);
    let height = (rows * room.cell.1).round().min(MAX_BLOCK_HEIGHT as f32);
    Some(((shown.0 as u32, shown.1 as u32), height as u32))
}

/// The rows whose blocks change from `old` to `new`: those with a picture whose block did.
fn rows_changed(
    native: &Native,
    old: &HashMap<String, (u64, usize, u32)>,
    new: &HashMap<String, (u64, usize, u32)>,
) -> Vec<usize> {
    let mut rows: Vec<usize> = (native.pictures.labels.keys().copied())
        .filter(|at| {
            (kept_on(native, *at).iter()).any(|(_, name, _)| old.get(*name) != new.get(*name))
        })
        .collect();
    rows.sort_unstable();
    rows
}

impl App {
    /// Before a frame: fits each native session's thumbnails again where a size was read, its
    /// widest window's width or the scale changed, or a row with labels was drawn, and sets
    /// the blocks that changed.
    pub(in crate::app) fn sync_thumbnails(&mut self) {
        let Some(view) = self.view.as_ref() else {
            return;
        };
        let grid = view.render_state.pixel_grid();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a scale factor fits an f32"
        )]
        let scale = view.window.scale_factor() as f32;
        let changed = self.images.thumbs_changed();
        let root = images::root();
        let directories: Vec<(SessionKey, PathBuf)> = (self.hosting.natives.map.keys())
            .filter_map(|key| {
                let id = &self.hosting.table().get(*key)?.id;
                Some((*key, images::session_directory(root.as_ref()?, id)?))
            })
            .collect();
        for (key, directory) in directories {
            let Some(native) = self.hosting.natives.map.get_mut(&key) else {
                continue;
            };
            let Some(room) = room_of(&self.editor, grid, scale, native.buffer) else {
                continue;
            };
            let fitted = &native.pictures.thumbs;
            if fitted.room == Some(room) && fitted.changed == changed && !fitted.stale {
                continue;
            }
            let mut blocks = HashMap::new();
            for at in native.pictures.labels.keys() {
                for (_, name, column) in kept_on(native, *at) {
                    let size = self.images.thumb_size(&directory.join(name));
                    let Some((serial, (shown, height))) =
                        size.and_then(|(serial, size)| Some((serial, fit(size, column, room)?)))
                    else {
                        continue;
                    };
                    self.images.fit_thumb(serial, shown);
                    blocks.insert(name.to_owned(), (serial, column, height));
                }
            }
            let rows = rows_changed(native, &native.pictures.thumbs.blocks, &blocks);
            let fitted = &mut native.pictures.thumbs;
            (fitted.room, fitted.changed, fitted.stale) = (Some(room), changed, false);
            fitted.blocks = blocks;
            for at in rows {
                set_row_blocks(&mut self.editor, native, at);
            }
        }
    }

    /// `C-c C-x C-v`: turns session `key`'s thumbnails off, or back on.
    pub(in crate::app) fn toggle_thumbnails(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let off = !native.pictures.thumbs.off;
        native.pictures.thumbs.off = off;
        let mut rows: Vec<usize> = native.pictures.labels.keys().copied().collect();
        rows.sort_unstable();
        for at in rows {
            set_row_blocks(&mut self.editor, native, at);
        }
        self.editor.message(match off {
            true => "Pictures' thumbnails off",
            false => "Pictures' thumbnails on",
        });
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::{Room, fit};

    const ROOM: Room = Room {
        width: 800.0,
        cell: (10.0, 20.0),
        scale: 2.0,
    };

    #[test]
    fn a_thumbnail_fits_the_window_past_its_column_and_400_logical_pixels_never_enlarged() {
        // Small: as it is, in the whole rows it reaches.
        assert_eq!(fit((64, 48), 4, ROOM), Some(((64, 48), 60)));
        // Wide: as wide as the text past its column and a cell, to scale.
        assert_eq!(fit((1500, 300), 4, ROOM), Some(((750, 150), 160)));
        // Tall: 400 logical pixels, 800 at a scale of 2.
        assert_eq!(fit((400, 2000), 4, ROOM), Some(((160, 800), 800)));
        // More than 255 rows of a short cell, and none for no room or no pixels.
        let tiny = Room {
            cell: (10.0, 2.0),
            ..ROOM
        };
        assert_eq!(fit((100, 800), 4, tiny), Some(((100, 800), 800)));
        assert_eq!(fit((10, 10), 80, ROOM), None);
        assert_eq!(fit((0, 10), 4, ROOM), None);
    }
}
