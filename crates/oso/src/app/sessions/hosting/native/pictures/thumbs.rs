//! A native session's pictures fitted to its transcript (ADR 0231, step 8; ADR 0200, as
//! amended): below each kept picture's label line, a block exactly as tall as its picture (ADR
//! 0246) in the widest tiled window that shows the transcript, at a size a person reads: a
//! picture's pixel to a logical pixel, as a browser shows it, but at most as wide as that
//! window's text past the label's column (Q1) and as tall as its text above the composer but two
//! lines, to scale (ADR 0200, "A picture above the composer, as amended").
//! A picture taller than it is wide is held lower, by its width over its height, down to
//! [`TALL_FLOOR`] of the window's text (ADR 0200, "A tall picture, as amended").
//!
//! Must not depend on: the view helper or how a frame is drawn. The host gives each picture's
//! size; this sets blocks, and their keys say which picture each one holds.
//!
//! - Blocks are the buffer's, so every window shows the same rows; a narrower window cuts its
//!   picture at the right edge.
//! - Several pictures with one label share a block (ADR 0325), which `grid` arranges for the
//!   narrowest window that shows the transcript, so that none hides a whole picture. It is set
//!   once the size of each is known, or known not to be had.
//! - A row drawn again loses its blocks with its line breaks, and sets them again at once from
//!   what was fitted last. A size read, a window's new width, a new scale or a new label fits
//!   them again before the next frame, and only the rows whose blocks changed are set.
//! - Turned off (`C-c C-x C-v`), no block is set and the labels stay.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use oso_core::buffer::PictureGrid;
use oso_core::display_map::{Block, MAX_BLOCK_HEIGHT};
use oso_core::editor::Editor;

use super::super::{Native, room};
use super::grid::arranged;
use crate::app::App;
use crate::app::draw::{Room, block_key, grid_key, rooms_of};
use crate::app::images::Images;
use crate::sessions::images;
use crate::sessions::native::render::{PictureLine, TURN_COLUMN};
use crate::sessions::native::rows::{Kind, RowChange};
use crate::sessions::worker::SessionKey;

/// The lines of its window a picture leaves: its label's and one more.
pub(super) const LINES_LEFT: f32 = 2.0;

/// The share of its window's text a picture taller than it is wide may always be as tall as,
/// however tall it is.
const TALL_FLOOR: f32 = 0.4;

/// What a transcript's thumbnails were fitted to, and the blocks that came of it.
#[derive(Debug, Default)]
pub(in super::super) struct Fitted {
    /// Turned off with `C-c C-x C-v`.
    off: bool,
    /// The widest window's room, and the narrowest's.
    rooms: Option<[Room; 2]>,
    /// The host's count of sizes read, when they were fitted.
    changed: u64,
    /// A row with labels was drawn since.
    pub(in super::super) stale: bool,
    /// Each kept picture's block that has a label of its own, by its file's name, and each
    /// grid's, by its first's (ADR 0325): its key and its height in physical pixels.
    blocks: Blocks,
}

/// The cell column picture label line `line` of a row of kind `kind` starts its text at, and its
/// thumbnail too: under a folded turn's line, the person's message's text, or a call's.
const fn column_of(kind: &Kind, line: PictureLine) -> usize {
    match (line, kind) {
        _ if line.of_turn() => TURN_COLUMN,
        (_, Kind::Pictures(_)) => 2,
        _ => 4,
    }
}

/// What has a block below a label line of a row: one picture, or a grid of several.
struct Under<'a> {
    /// Where the label starts in its row.
    start: usize,
    column: usize,
    /// The kept files' names, in the order they came: one, or a grid's.
    files: Vec<&'a str>,
    /// Which of them is at point.
    at: usize,
}

/// What has a block below each of row `at`'s label lines.
fn kept_on(native: &Native, at: usize) -> Vec<Under<'_>> {
    let Some(labels) = native.pictures.labels.get(&at) else {
        return Vec::new();
    };
    let Some(row) = native.rows.rows().get(at) else {
        return Vec::new();
    };
    (labels.iter())
        .filter_map(|(range, line)| {
            let (files, at) = super::files_at(native, at, range.start, *line)?;
            Some(Under {
                start: range.start,
                column: column_of(&row.kind, *line),
                files,
                at,
            })
        })
        .collect()
}

/// Sets the blocks of row `at`'s pictures below their labels, as they were fitted last, none while
/// turned off, and a message's room (ADR 0354), in place of the row's blocks. A reply has no
/// picture: its headings' room stays.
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
    let mut blocks = room::of_message(native, at, lines.start);
    let pictures = (kept.iter()).filter_map(|under| {
        let (key, height) = *fitted.blocks.get(*under.files.first()?)?;
        Some(Block {
            line: line(range.start + under.start),
            height,
            key,
        })
    });
    blocks.extend(pictures);
    let reply =
        matches!(native.rows.rows().get(at), Some(row) if matches!(row.kind, Kind::Reply { .. }));
    if !reply {
        editor.set_blocks(native.buffer, lines, &blocks);
    }
    room::set_beside(editor, native, at);
}

/// The size a picture of `size` shows at from `column` in `room`, as shown, and the height in
/// physical pixels of its block: a picture's pixel to a logical pixel, within the window's text
/// past `column` and its height but [`LINES_LEFT`] lines, to scale; none where no pixel fits.
/// A picture taller than it is wide is held to that height times its width over its height, but
/// may always be [`TALL_FLOOR`] of the window's text tall: `min(R−2L, max(0.4·R, (R−2L)·w/h))`.
/// Its pixels are decoded at most at their own size, and enlarged as they are drawn.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a picture's sides, a column and a window's pixels fit an f32, and the results are \
              whole, positive and at most a picture's side times the scale or a block's tallest"
)]
fn fit((width, height): (u32, u32), column: usize, room: Room) -> Option<((u32, u32), u32)> {
    let room_width = room.width - (column + 1) as f32 * room.cell;
    let text_height = room.height - LINES_LEFT * room.line;
    if width == 0 || height == 0 || room_width < 1.0 || text_height < 1.0 {
        return None;
    }
    let tall = (TALL_FLOOR * room.height).max(text_height * width as f32 / height as f32);
    let room_height = text_height.min(tall);
    let (width, height) = (width as f32 * room.scale, height as f32 * room.scale);
    let scale = (room_width / width).min(room_height / height).min(1.0);
    let shown = (
        (width * scale).floor().max(1.0),
        (height * scale).floor().max(1.0),
    );
    let block = shown.1.min(MAX_BLOCK_HEIGHT as f32);
    Some(((shown.0 as u32, shown.1 as u32), block as u32))
}

/// The blocks of the transcripts' pictures, as [`Fitted`] keeps them.
type Blocks = HashMap<String, (u64, u32)>;

/// Fits `native`'s pictures, kept in `directory`, to the widest and the narrowest window's
/// `rooms`: the blocks, and what is in each grid's, by its key. A picture alone is fitted to the
/// widest, and a grid to the narrowest, once every size in it was read, or could not be.
fn fit_all(
    images: &mut Images,
    native: &Native,
    directory: &Path,
    [widest, narrowest]: [Room; 2],
) -> (Blocks, HashMap<u64, PictureGrid>) {
    let (mut blocks, mut grids) = (HashMap::new(), HashMap::new());
    for under in (native.pictures.labels.keys()).flat_map(|at| kept_on(native, *at)) {
        let sizes: Option<Vec<_>> = (under.files.iter())
            .map(|name| images.thumb_size(&directory.join(name)))
            .collect();
        let (Some(sizes), Some(first)) = (sizes, under.files.first()) else {
            continue;
        };
        if let [(serial, size)] = sizes[..] {
            if let Some((shown, height)) = size.and_then(|size| fit(size, under.column, widest)) {
                images.fit_thumb(serial, shown);
                let key = block_key(serial, under.column);
                blocks.insert((*first).to_owned(), (key, height));
            }
            continue;
        }
        if let Some((tiles, height)) = arranged(&sizes, under.column, narrowest) {
            for (tile, shown) in &tiles {
                if let (Some(serial), Some(shown)) = (tile.picture, shown) {
                    images.fit_thumb(serial, *shown);
                }
            }
            let key = grid_key(sizes[0].0);
            blocks.insert((*first).to_owned(), (key, height));
            let grid = PictureGrid {
                column: under.column,
                tiles: tiles.into_iter().map(|(tile, _)| tile).collect(),
                at: under.at,
            };
            grids.insert(key, grid);
        }
    }
    (blocks, grids)
}

/// The rows whose blocks change from `old` to `new`: those with a picture whose block did.
fn rows_changed(native: &Native, old: &Blocks, new: &Blocks) -> Vec<usize> {
    let mut rows: Vec<usize> = (native.pictures.labels.keys().copied())
        .filter(|at| {
            (kept_on(native, *at)
                .iter()
                .filter_map(|under| under.files.first()))
            .any(|name| old.get(*name) != new.get(*name))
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
            let Some(rooms) = rooms_of(&self.editor, grid, scale, native.buffer) else {
                continue;
            };
            let fitted = &native.pictures.thumbs;
            if fitted.rooms == Some(rooms) && fitted.changed == changed && !fitted.stale {
                continue;
            }
            let (blocks, grids) = fit_all(&mut self.images, native, &directory, rooms);
            let rows = rows_changed(native, &native.pictures.thumbs.blocks, &blocks);
            let fitted = &mut native.pictures.thumbs;
            (fitted.rooms, fitted.changed, fitted.stale) = (Some(rooms), changed, false);
            fitted.blocks = blocks;
            self.editor.set_picture_grids(native.buffer, grids);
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
        self.editor.done(match off {
            true => "Pictures' thumbnails off",
            false => "Pictures' thumbnails on",
        });
        self.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;
    use serde_json::json;

    use super::super::super::draw;
    use super::super::super::markdown::tests::native;
    use super::{Room, fit, set_row_blocks};
    use crate::sessions::driver::claude::wire::parse;

    const ROOM: Room = Room {
        width: 800.0,
        height: 1000.0,
        cell: 10.0,
        line: 20.0,
        scale: 2.0,
    };

    #[test]
    fn a_picture_shows_a_pixel_to_a_logical_pixel_within_the_window_s_text_but_two_lines() {
        // Small: a pixel to a logical pixel, two device pixels at a scale of 2, as a browser
        // shows it, its block exactly as tall.
        assert_eq!(fit((64, 37), 4, ROOM), Some(((128, 74), 74)));
        assert_eq!(fit((40, 1), 4, ROOM), Some(((80, 2), 2)));
        // Wide: as wide as the text past its column and a cell, to scale.
        assert_eq!(fit((1500, 300), 4, ROOM), Some(((750, 150), 150)));
        // A screenshot of a 2x screen: as wide as the text, its words as large as they were.
        assert_eq!(fit((1500, 900), 4, ROOM), Some(((750, 450), 450)));
        // As tall as wide: as tall as the window's text but two lines, 960 of 1000 device
        // pixels, where it is not as wide as the text first.
        assert_eq!(fit((600, 600), 4, ROOM), Some(((750, 750), 750)));
        let wide = Room {
            width: 2000.0,
            ..ROOM
        };
        assert_eq!(fit((2000, 2000), 0, wide), Some(((960, 960), 960)));
        // Five times as tall as wide: two fifths of the window's text, 400 of 1000.
        assert_eq!(fit((400, 2000), 4, ROOM), Some(((80, 400), 400)));
        // A 1x mockup: twice its pixels, within the window.
        assert_eq!(fit((300, 200), 4, ROOM), Some(((600, 400), 400)));
        // None for no room or no pixels.
        assert_eq!(fit((10, 10), 80, ROOM), None);
        assert_eq!(fit((0, 10), 4, ROOM), None);
        let low = Room {
            height: 40.0,
            ..ROOM
        };
        assert_eq!(fit((10, 10), 4, low), None);
    }

    #[test]
    fn a_tall_picture_is_held_lower_by_its_width_over_its_height_but_never_below_two_fifths() {
        // The room the proposal's examples were worked in: a 2x screen, text 1400 by 1700
        // device pixels, a line 40 tall, so the window's text but two lines is 1620.
        let room = Room {
            width: 1400.0,
            height: 1700.0,
            cell: 16.0,
            line: 40.0,
            scale: 2.0,
        };
        // 1:5 holds to two fifths of the text, 680; before, the text but two lines, 324×1620.
        assert_eq!(fit((600, 3000), 4, room), Some(((136, 680), 680)));
        // 1:2, as a phone's screen: 1620 times a half, 810; before, 810×1620.
        assert_eq!(fit((800, 1600), 4, room), Some(((405, 810), 810)));
        // 5:6: 1620 times five sixths, 1350; before, as wide as the text, 1320×1584.
        assert_eq!(fit((1000, 1200), 4, room), Some(((1125, 1350), 1350)));
        // Wide or square, as before: as wide as the text past its column.
        assert_eq!(fit((3000, 600), 4, room), Some(((1320, 264), 264)));
        assert_eq!(fit((2880, 1800), 4, room), Some(((1320, 825), 825)));
        // Small and tall: never enlarged past a pixel to a logical pixel.
        assert_eq!(fit((30, 150), 4, room), Some(((60, 300), 300)));
        // A short window: never taller than its text but two lines, though two fifths of it
        // would be more.
        let short = Room {
            height: 120.0,
            ..room
        };
        assert_eq!(fit((100, 1000), 4, short), Some(((4, 40), 40)));
        // No step at the square: one a pixel taller than wide is two pixels lower, not cut to
        // two fifths.
        let wide = Room {
            width: 4000.0,
            ..room
        };
        assert_eq!(fit((1000, 1000), 4, wide), Some(((1620, 1620), 1620)));
        assert_eq!(fit((1000, 1001), 4, wide), Some(((1616, 1618), 1618)));
    }

    /// A message with a picture has its room (ADR 0354) between its words and the picture's label,
    /// with the pictures on, off and on again.
    #[test]
    fn a_messages_room_and_its_pictures_block_are_on_two_lines() {
        let mut editor = Editor::default();
        let id = editor.add_native_session_buffer("*claude: s*");
        editor.show(id);
        let mut native = native(id);
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNgAAAAAgABSK+kcQAAAABJRU5ErkJggg==";
        let image = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": png}});
        let line = json!({"type": "user", "isReplay": true, "uuid": "u1", "message": {"content": [
            {"type": "text", "text": "Look"}, image]}});
        let _ = native.rows.sent("Look");
        let changes = native.rows.apply(parse(line.to_string().as_bytes()));
        draw(&mut editor, &mut native, changes);
        let text = editor.buffer(id).unwrap().text().to_string();
        let at = *native.pictures.labels.keys().next().expect("a label");
        let name = super::kept_on(&native, at)[0].files[0].to_owned();
        native.pictures.thumbs.blocks.insert(name, (7, 90));
        let heights = |editor: &Editor| -> Vec<u32> {
            let display = editor.buffer(id).unwrap().display();
            (0..text.lines().count())
                .map(|line| display.block_height_below(line))
                .collect()
        };
        assert_eq!(text.lines().count(), 2, "{text}");
        assert!(text.starts_with("〉Look\n"), "{text}");
        for (off, wanted) in [(false, [3, 90]), (true, [3, 0]), (false, [3, 90])] {
            native.pictures.thumbs.off = off;
            for row in 0..native.rows.rows().len() {
                set_row_blocks(&mut editor, &native, row);
            }
            assert_eq!(heights(&editor), wanted);
        }
    }
}
