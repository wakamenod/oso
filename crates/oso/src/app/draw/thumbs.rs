//! The thumbnails over a native session's transcript's blocks (ADR 0231, step 8; ADR 0250):
//! each tiled window's screen rows that are a thumbnail's block take its picture, from the
//! block's first row, at the column its key says, cut to the rows in view; and which thumbnails
//! a frame showed, for the host to ask their pixels after it.
//!
//! Must not depend on: the view helper, the transcript's rows or key presses: a block's key is
//! all a frame reads of it, and the host gives the pictures.

use std::collections::HashMap;
use std::ops::Range;

use oso_core::editor::Editor;
use oso_core::window::WindowId;
use oso_render::{Pane, PaneContent, PaneImage, PaneRows, RowPicture};

use super::images::ImageShows;
use super::tiled::{Part, WindowCells, pane_id};
use crate::app::App;

/// The ids a thumbnail's picture takes, and the keys of its blocks, apart from image-mode's
/// views' (`1 << 62`) and the web pages' icons' (`1 << 63`).
pub(in crate::app) const THUMB_IDS: u64 = 1 << 61;

/// Where a block's key keeps the column its thumbnail starts at.
const COLUMN_SHIFT: u32 = 48;

/// A thumbnail's picture, decoded, and how it is turned and flipped to show.
pub(in crate::app) struct ThumbDrawn {
    pub(in crate::app) image: PaneImage,
    pub(in crate::app) turns: u8,
    pub(in crate::app) flipped: bool,
}

/// The key of the block below thumbnail `serial`'s label, whose picture starts at `column`.
pub(in crate::app) fn block_key(serial: u64, column: usize) -> u64 {
    let column = u64::try_from(column.min(usize::from(u8::MAX))).unwrap_or(0);
    THUMB_IDS | (column << COLUMN_SHIFT) | (serial & ((1 << COLUMN_SHIFT) - 1))
}

/// The thumbnail a block's `key` holds, and the column it starts at, if it holds one.
fn of_key(key: u64) -> Option<(u64, usize)> {
    if key & !((1 << (COLUMN_SHIFT + 8)) - 1) != THUMB_IDS {
        return None;
    }
    let column = usize::try_from((key >> COLUMN_SHIFT) & 0xff).unwrap_or(0);
    Some((key & ((1 << COLUMN_SHIFT) - 1), column))
}

/// The pictures over the tiled windows' screens, in `cells`, as `drawn` gives them, into
/// `pictures`, with each window's among them into `placed`; and the thumbnails whose blocks
/// show, drawn or not, into `seen`.
pub(super) fn row_pictures<'a>(
    editor: &Editor,
    cells: &[WindowCells],
    drawn: &'a HashMap<u64, ThumbDrawn>,
    (pictures, placed): (&mut Vec<RowPicture<'a>>, &mut Vec<(WindowId, Range<usize>)>),
    seen: &mut Vec<u64>,
) {
    pictures.clear();
    placed.clear();
    seen.clear();
    for (cells, (window, _)) in cells.iter().zip(editor.frame().windows()) {
        let start = pictures.len();
        let rows = cells.screen.rows();
        let mut at = 0;
        while let Some(row) = rows.get(at) {
            let Some((block, (serial, column))) =
                (row.block).and_then(|block| Some((block, of_key(block.key)?)))
            else {
                at += 1;
                continue;
            };
            let covers = (rows[at..].iter())
                .take_while(|each| each.block.is_some_and(|other| other.key == block.key))
                .count();
            if !seen.contains(&serial) {
                seen.push(serial);
            }
            if let Some(thumb) = drawn.get(&serial) {
                let (width, height) = match thumb.turns % 2 {
                    1 => (thumb.image.height, thumb.image.width),
                    _ => (thumb.image.width, thumb.image.height),
                };
                pictures.push(RowPicture {
                    row: at,
                    rows: covers,
                    above: usize::try_from(block.row).unwrap_or(0),
                    column,
                    image: &thumb.image,
                    width,
                    height,
                    turns: thumb.turns,
                    flipped: thumb.flipped,
                });
            }
            at += covers.max(1);
        }
        if pictures.len() > start {
            placed.push((*window, start..pictures.len()));
        }
    }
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

#[cfg(feature = "dev")]
impl super::View {
    /// Runs `capture` with the renderer and `cells`, lending `cells` the thumbnails the window's
    /// frame has while it runs: a screenshot's frame, built from cells of its own, shows them as
    /// the window does.
    pub(in crate::app) fn with_thumbs_lent<R>(
        &mut self,
        cells: &mut super::Cells,
        capture: impl FnOnce(&mut oso_render::RenderState, &mut super::Cells) -> R,
    ) -> R {
        std::mem::swap(&mut self.cells.thumbs, &mut cells.thumbs);
        let result = capture(&mut self.render_state, cells);
        std::mem::swap(&mut self.cells.thumbs, &mut cells.thumbs);
        result
    }
}

impl App {
    /// Before a frame: fits the transcripts' thumbnails, sets their blocks, and gives the frame
    /// those with pixels, within what image-mode's pictures leave of the frame's budget.
    pub(super) fn give_thumb_draws(&mut self) {
        self.sync_thumbnails();
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let shown = (view.cells.images.iter())
            .map(|drawn| match &drawn.shows {
                ImageShows::Picture(picture, ..) => picture.pixels.len() as u64,
                ImageShows::Line(_) => 0,
            })
            .sum();
        let mut thumbs = std::mem::take(&mut view.cells.thumbs);
        self.thumb_draws(shown, &mut thumbs);
        if let Some(view) = self.view.as_mut() {
            view.cells.thumbs = thumbs;
        }
    }

    /// After a frame: asks for the pixels of the thumbnails it showed.
    pub(super) fn take_thumbs_seen(&mut self) {
        let Some(view) = self.view.as_mut() else {
            return;
        };
        let seen = std::mem::take(&mut view.cells.thumbs_seen);
        self.thumbs_seen(&seen);
        if let Some(view) = self.view.as_mut() {
            view.cells.thumbs_seen = seen;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{THUMB_IDS, block_key, of_key};

    #[test]
    fn a_blocks_key_says_its_thumbnail_and_column_and_no_other_key_does() {
        assert_eq!(of_key(block_key(7, 4)), Some((7, 4)));
        assert_eq!(of_key(block_key(0, 3)), Some((0, 3)));
        assert_eq!(of_key(block_key(5, 1000)), Some((5, 255)));
        // A view's picture, a page's icon, a block of another mode's.
        assert_eq!(of_key(1 << 62), None);
        assert_eq!(of_key(1 << 63), None);
        assert_eq!(of_key(12), None);
        assert_eq!(of_key(THUMB_IDS | (1 << 60)), None);
    }
}
