//! The thumbnails over a native session's transcript's blocks (ADR 0231, step 8; ADR 0250):
//! each tiled window's screen row that is a thumbnail's block, one a block (ADR 0246), takes its
//! picture at the column its key says, cut to the window; a grid's block (ADR 0325) takes the
//! tiles its buffer keeps under its key, those in view; and which thumbnails a frame showed, for
//! the host to ask their pixels after it.
//!
//! Must not depend on: the view helper, the transcript's rows or key presses: a block's key is
//! all a frame reads of it, and the host gives the pictures.

use std::collections::HashMap;
use std::ops::Range;

use oso_core::buffer::{BufferId, PictureGrid};
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, PixelGrid};
use oso_core::window::WindowId;
use oso_render::{Pane, PaneContent, PaneImage, PaneRows, RowPicture, RowTile};

use super::images::ImageShows;
use super::tiled::{Part, WindowCells, pane_id};
use crate::app::App;

/// The ids a thumbnail's picture takes, and the keys of its blocks, apart from image-mode's
/// views' (`1 << 62`) and the web pages' icons' (`1 << 63`).
pub(in crate::app) const THUMB_IDS: u64 = 1 << 61;

/// The keys of the blocks that hold a grid of thumbnails.
const GRID_IDS: u64 = THUMB_IDS | (1 << 60);

/// Where a block's key keeps the column its thumbnail starts at.
const COLUMN_SHIFT: u32 = 48;

/// A thumbnail's picture, decoded, how it is turned and flipped to show, and the size it shows
/// at after it is turned: its fit, which may be larger than its pixels, as an Org buffer's
/// inline images are enlarged (ADR 0246, PR 8).
pub(in crate::app) struct ThumbDrawn {
    pub(in crate::app) image: PaneImage,
    pub(in crate::app) turns: u8,
    pub(in crate::app) flipped: bool,
    pub(in crate::app) shown: (u32, u32),
    /// How far it is faded, from 0 for none: a preview's old picture (ADR 0360).
    pub(in crate::app) faded: f32,
}

/// The text of a tiled window that shows a buffer, its width and height in device pixels, a
/// cell's width and a line's height of its text, and the scale of logical pixels to them. A
/// transcript's is as high as what its composer leaves while its draft is empty (ADR 0200, "A
/// picture above the composer, as amended").
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) struct Room {
    pub(in crate::app) width: f32,
    pub(in crate::app) height: f32,
    pub(in crate::app) cell: f32,
    pub(in crate::app) line: f32,
    pub(in crate::app) scale: f32,
}

/// The room of the widest tiled window that shows `buffer`, if one does.
pub(in crate::app) fn room_of(
    editor: &Editor,
    grid: PixelGrid,
    scale: f32,
    buffer: BufferId,
) -> Option<Room> {
    rooms_of(editor, grid, scale, buffer).map(|[widest, _]| widest)
}

/// The rooms of the widest and the narrowest tiled window that show `buffer`, if any does.
pub(in crate::app) fn rooms_of(
    editor: &Editor,
    grid: PixelGrid,
    scale: f32,
    buffer: BufferId,
) -> Option<[Room; 2]> {
    let ([x0, y0], [x1, y1]) = (grid.cell(0, 0), grid.cell(1, 1));
    let shows = |id| (editor.windows()).any(|each| each.id() == id && each.buffer() == buffer);
    (editor.frame().windows().iter())
        .filter(|(id, _)| shows(*id))
        .map(|(id, regions)| {
            let under = editor.empty_composer_rows(*id);
            let text = grid.rect(CellRect {
                rows: regions.text.rows.saturating_sub(under),
                ..regions.text
            });
            let room = Room {
                width: text.width,
                height: text.height,
                cell: x1 - x0,
                line: y1 - y0,
                scale,
            };
            [room; 2]
        })
        .reduce(|[widest, narrowest], [each, _]| {
            [
                if each.width > widest.width {
                    each
                } else {
                    widest
                },
                if each.width < narrowest.width {
                    each
                } else {
                    narrowest
                },
            ]
        })
}

/// The key of the block below thumbnail `serial`'s label, whose picture starts at `column`.
pub(in crate::app) fn block_key(serial: u64, column: usize) -> u64 {
    let column = u64::try_from(column.min(usize::from(u8::MAX))).unwrap_or(0);
    THUMB_IDS | (column << COLUMN_SHIFT) | (serial & ((1 << COLUMN_SHIFT) - 1))
}

/// The key of the block of a grid whose first thumbnail is `serial` (ADR 0325).
pub(in crate::app) const fn grid_key(serial: u64) -> u64 {
    GRID_IDS | (serial & ((1 << COLUMN_SHIFT) - 1))
}

/// The thumbnail a block's `key` holds, and the column it starts at, if it holds one.
fn of_key(key: u64) -> Option<(u64, usize)> {
    if key & !((1 << (COLUMN_SHIFT + 8)) - 1) != THUMB_IDS {
        return None;
    }
    let column = usize::try_from((key >> COLUMN_SHIFT) & 0xff).unwrap_or(0);
    Some((key & ((1 << COLUMN_SHIFT) - 1), column))
}

/// A picture of no pixels, for a tile whose picture has none yet, or never will.
pub(super) struct NoPixels(PaneImage);

impl Default for NoPixels {
    fn default() -> Self {
        Self(PaneImage {
            id: THUMB_IDS,
            version: 0,
            keep: false,
            width: 0,
            height: 0,
            pixels: std::sync::Arc::from([]),
        })
    }
}

/// The pictures over the tiled windows' screens, in `cells`, as `drawn` gives them, into
/// `pictures`, with each window's among them into `placed`; and the thumbnails whose blocks
/// show, or whose tiles do, drawn or not, into `seen`. A tile with no pixels shows empty.
pub(super) fn row_pictures<'a>(
    editor: &Editor,
    cells: &[WindowCells],
    (drawn, none): (&'a HashMap<u64, ThumbDrawn>, &'a NoPixels),
    (pictures, placed): (&mut Vec<RowPicture<'a>>, &mut Vec<(WindowId, Range<usize>)>),
    seen: &mut Vec<u64>,
) {
    pictures.clear();
    placed.clear();
    seen.clear();
    for (cells, (window, regions)) in cells.iter().zip(editor.frame().windows()) {
        let start = pictures.len();
        let height = u32::try_from(regions.text.rows)
            .unwrap_or(u32::MAX)
            .saturating_mul(editor.frame().cell_height());
        for (at, row) in cells.screen.rows().iter().enumerate() {
            let Some(key) = row.block.map(|block| block.key) else {
                continue;
            };
            if let Some((grid, here)) = grid_below(editor, *window, (key, row.line)) {
                // The pixels of the block in view.
                let above = cells.screen.vscroll().saturating_sub(row.top);
                let below = (height + cells.screen.vscroll()).saturating_sub(row.top);
                let tiles = (grid.tiles.iter().enumerate())
                    .filter(|(_, tile)| tile.top < below && above < tile.top + tile.height);
                for (n, tile) in tiles {
                    if let Some(serial) = tile.picture.filter(|serial| !seen.contains(serial)) {
                        seen.push(serial);
                    }
                    let thumb = tile.picture.and_then(|serial| drawn.get(&serial));
                    let (width, height) = thumb.map_or((0, 0), |thumb| thumb.shown);
                    pictures.push(RowPicture {
                        row: at,
                        column: grid.column,
                        image: thumb.map_or(&none.0, |thumb| &thumb.image),
                        width,
                        height,
                        turns: thumb.map_or(0, |thumb| thumb.turns),
                        flipped: thumb.is_some_and(|thumb| thumb.flipped),
                        tile: Some(RowTile {
                            left: tile.left,
                            top: tile.top,
                            width: tile.width,
                            height: tile.height,
                            marked: here && n == grid.at,
                        }),
                        faded: 0.0,
                    });
                }
                continue;
            }
            let Some((serial, column)) = of_key(key) else {
                continue;
            };
            if !seen.contains(&serial) {
                seen.push(serial);
            }
            if let Some(thumb) = drawn.get(&serial) {
                let (width, height) = thumb.shown;
                pictures.push(RowPicture {
                    row: at,
                    column,
                    image: &thumb.image,
                    width,
                    height,
                    turns: thumb.turns,
                    flipped: thumb.flipped,
                    tile: None,
                    faded: thumb.faded,
                });
            }
        }
        if pictures.len() > start {
            placed.push((*window, start..pictures.len()));
        }
    }
}

/// The grid in the block `key` below display line `line` of `window`'s buffer, if it holds one
/// (ADR 0325), and whether the window's point is on that line, its label's.
fn grid_below(
    editor: &Editor,
    window: WindowId,
    (key, line): (u64, usize),
) -> Option<(&PictureGrid, bool)> {
    let window = editor.window_by_id(window)?;
    let buffer = editor.buffer(window.buffer())?;
    let grid = buffer.picture_grid(key)?;
    let cursor = window.selections.primary().cursor;
    let here = buffer.display().offset_to_display_point(cursor).row == line;
    Some((grid, here))
}

/// Gives each window's text pane in `list` its pictures, as `placed` says which of `pictures`.
pub(super) fn show<'a>(
    pictures: &'a [RowPicture<'a>],
    placed: &[(WindowId, Range<usize>)],
    list: &mut [Pane<'a>],
) {
    for (window, range) in placed {
        let id = pane_id(*window, Part::Text);
        let pane = list.iter_mut().find(|pane| pane.id == id);
        if let Some(Pane {
            rows: PaneRows::Grid,
            content: PaneContent::Text(view),
            ..
        }) = pane
        {
            view.pictures = pictures.get(range.clone()).unwrap_or_default();
        }
    }
}

impl App {
    /// Before a frame: fits the transcripts' thumbnails and the inline images of Org and
    /// Markdown buffers (ADR 0246, PR 8), sets their blocks, and gives the frame
    /// those with pixels, within what image-mode's pictures leave of the frame's budget.
    pub(super) fn give_thumb_draws(&mut self) {
        self.sync_thumbnails();
        self.sync_transcripts_room();
        self.sync_spaces_room();
        // A picture that came leaves a request under it where it was (ADR 0353).
        self.fit_rooms_above();
        self.sync_inline_images();
        self.fit_preview();
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let shown = (view.cells.images.iter())
            .map(|drawn| match &drawn.shows {
                ImageShows::Picture(picture, ..) => picture.pixels.len() as u64,
                ImageShows::Line(_) => 0,
                #[cfg(target_os = "macos")]
                ImageShows::Device(device) => device.bytes(),
            })
            .sum();
        let mut thumbs = std::mem::take(&mut view.cells.thumbs);
        self.thumb_draws(shown, &mut thumbs);
        self.fade_preview(&mut thumbs);
        if let Some(view) = self.view.as_mut() {
            view.cells.thumbs = thumbs;
        }
    }

    /// After a frame: asks for the pixels of the thumbnails it showed.
    pub(super) fn take_thumbs_seen(&mut self) {
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let mut seen = std::mem::take(&mut view.cells.thumbs_seen);
        // A preview's new picture is decoded before it takes the old one's place.
        seen.extend(self.coming_preview());
        self.thumbs_seen(&seen);
        if let Some(view) = self.view.as_mut() {
            view.cells.thumbs_seen = seen;
        }
    }
}

#[cfg(test)]
mod tests;
