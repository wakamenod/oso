//! Inline images in Org and Markdown buffers (ADR 0246, PR 8), as the author's Emacs shows them
//! with `org-toggle-inline-images` and `markdown-toggle-inline-images`: before each frame, a
//! block below each line whose link names a local picture, as tall as the picture shows, which
//! the transcripts' path draws (ADR 0231, step 8).
//!
//! Must not depend on: the view helper, a decoder or the disk. A picture's size and pixels come
//! through `images`, whose opener opens its file off the UI thread and whose helper reads it in
//! its sandbox; this resolves paths and sets blocks.
//!
//! - Only lines a window shows ask a picture's size, so that a file is read only once its block
//!   would show. Lines edited out of view are set again from the sizes already read, while the
//!   buffer has blocks; with none, only the lines in view are read.
//! - Sizes, as the author's Emacs: Org's are 500 logical pixels wide
//!   (`org-image-actual-width`), small ones enlarged; Markdown's at their own size, a pixel of
//!   the picture a logical pixel, at most 700 wide (`markdown-max-image-size`). Both are at most
//!   the widest window's text column, where Emacs cuts a wider one at the window's edge. The
//!   height is to scale, at most a block's tallest.
//! - A picture whose size or pixels could not be read, or that is missing, has no block.
//! - Paths: a relative one from the buffer's file's directory, none in a buffer with no file;
//!   `~/` from the home directory; an absolute one as it is.
//! - Turned off, the buffer gone or no longer allowed, its blocks go and its pictures are
//!   forgotten, so that turning them on again reads the files anew.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use oso_core::buffer::{BufferId, Mode};
use oso_core::display_map::{Block, MAX_BLOCK_HEIGHT};
use oso_core::editor::Editor;
use oso_core::frame::PixelGrid;

use super::App;
use super::draw::{Room, block_key, room_of};

/// How wide an Org buffer's picture shows, in logical pixels: the author's
/// `org-image-actual-width`.
const ORG_WIDTH: f32 = 500.0;

/// The widest a Markdown buffer's picture shows, in logical pixels: the author's
/// `markdown-max-image-size`.
const MARKDOWN_WIDTH: f32 = 700.0;

/// What is known of an inline image's picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(any(unix, windows)),
    expect(
        dead_code,
        reason = "no picture is read where the view helper has no client yet"
    )
)]
pub(in crate::app) enum InlineSize {
    /// Its size was never asked.
    Unasked,
    Waiting,
    /// Its thumbnail's serial, and its size as shown, after it is turned.
    Read {
        serial: u64,
        size: (u32, u32),
    },
    /// Its size or its pixels could not be read, or it is not shown on this system.
    Failed,
}

/// What each buffer whose inline images are on had when its blocks were set last.
#[derive(Debug, Default)]
pub(in crate::app) struct InlineImages {
    buffers: HashMap<BufferId, Seen>,
}

/// What a buffer's blocks were set from: they are set again when any of it changes.
#[derive(Debug, Default, PartialEq)]
struct Seen {
    room: Option<Room>,
    /// The host's count of sizes and pixels read or failed.
    changed: u64,
    revision: u64,
    folds: u64,
    /// The buffer lines its windows show.
    shown: Vec<Range<usize>>,
}

/// The owner of buffer `id`'s inline images among the thumbnails.
fn owner(id: BufferId) -> u64 {
    id.get() + 1
}

impl App {
    /// Before a frame: sets the blocks of each buffer whose inline images are on, and takes
    /// away those of a buffer whose images went off.
    pub(in crate::app) fn sync_inline_images(&mut self) {
        let Some(view) = self.view.as_ref() else {
            return;
        };
        let grid = view.render_state.pixel_grid();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a scale factor fits an f32"
        )]
        let scale = view.window.scale_factor() as f32;
        let on: Vec<BufferId> = (self.editor.buffers())
            .map(|(id, _)| id)
            .filter(|id| self.editor.inline_images(*id))
            .collect();
        let gone: Vec<BufferId> = (self.inline_images.buffers.keys())
            .filter(|id| !on.contains(id))
            .copied()
            .collect();
        for id in gone {
            self.inline_images.buffers.remove(&id);
            self.images.forget_inline(owner(id));
            if let Some(lines) = self.editor.buffer(id).map(|b| b.text().line_count()) {
                self.editor.set_blocks(id, 0..lines + 1, &[]);
            }
        }
        for id in on {
            self.sync_inline_buffer(id, grid, scale);
        }
    }

    /// Sets the blocks of buffer `id`'s lines that edits touched and of those its windows
    /// show, and asks the sizes of the pictures shown whose sizes were never asked. Nothing
    /// while no tiled window shows it: the lines edited wait.
    fn sync_inline_buffer(&mut self, id: BufferId, grid: PixelGrid, scale: f32) {
        if !self.inline_images.buffers.contains_key(&id) {
            // Turned on anew: its files are read again.
            self.images.forget_inline(owner(id));
        }
        let Some(room) = room_of(&self.editor, grid, scale, id) else {
            return;
        };
        let Some(buffer) = self.editor.buffer(id) else {
            return;
        };
        let display = buffer.display();
        let seen = Seen {
            room: Some(room),
            changed: self.images.thumbs_changed(),
            revision: buffer.revision(),
            folds: display.fold_revision(),
            shown: shown_lines(&self.editor, id),
        };
        let mode = buffer.mode();
        let directory = (buffer.path().and_then(Path::parent)).map(Path::to_path_buf);
        let has_blocks = display.has_blocks();
        let mut dirty = self.editor.take_image_lines(id);
        if !has_blocks {
            // Lines out of view can only take blocks away, or set them from sizes read for
            // blocks shown before: with none, those in view are enough, and turning images on
            // in a large file reads none of the lines out of view.
            dirty.clear();
        }
        if dirty.is_empty() && self.inline_images.buffers.get(&id) == Some(&seen) {
            return;
        }
        let shown = seen.shown.clone();
        self.inline_images.buffers.insert(id, seen);
        let home = super::home();
        let places = Places {
            directory: directory.as_deref(),
            home: home.as_deref(),
        };
        let mut wanted = Vec::new();
        let ranges = (dirty.into_iter().map(|lines| (lines, false)))
            .chain(shown.into_iter().map(|lines| (lines, true)));
        for (lines, ask) in ranges {
            let blocks = self.inline_blocks(id, lines.clone(), (mode, room), places, &mut {
                |path: PathBuf| {
                    if ask && !wanted.contains(&path) {
                        wanted.push(path);
                    }
                }
            });
            self.editor.set_blocks(id, lines, &blocks);
        }
        // The first shown is read first: each path wanted goes before those waiting.
        wanted.reverse();
        self.want_inline(owner(id), wanted);
    }

    /// The blocks below buffer lines `lines` of `id`: on each, the first link whose picture's
    /// size is read and fits, as `mode` and `room` say; each picture whose size was never asked
    /// goes to `unasked`.
    fn inline_blocks(
        &mut self,
        id: BufferId,
        lines: Range<usize>,
        (mode, room): (Mode, Room),
        places: Places<'_>,
        unasked: &mut impl FnMut(PathBuf),
    ) -> Vec<Block> {
        let mut blocks: Vec<Block> = Vec::new();
        for link in self.editor.image_links(id, lines) {
            if blocks.last().is_some_and(|block| block.line == link.line) {
                continue;
            }
            let Some(path) = resolve(&link.target, places) else {
                continue;
            };
            match self.images.inline_size(owner(id), &path) {
                InlineSize::Read { serial, size } => {
                    if let Some((shown, height)) = fit(size, mode, room) {
                        self.images.fit_thumb(serial, shown);
                        blocks.push(Block {
                            line: link.line,
                            height,
                            key: block_key(serial, 0),
                        });
                    }
                }
                InlineSize::Unasked => unasked(path),
                InlineSize::Waiting | InlineSize::Failed => {}
            }
        }
        blocks
    }
}

/// The buffer lines of `id` the tiled windows that show it show, in order and apart.
fn shown_lines(editor: &Editor, id: BufferId) -> Vec<Range<usize>> {
    let Some(buffer) = editor.buffer(id) else {
        return Vec::new();
    };
    let (text, display) = (buffer.text(), buffer.display());
    let row = |at: usize| text.offset_to_point(at.min(text.len())).row;
    let mut lines: Vec<Range<usize>> = (editor.frame().windows().iter())
        .filter_map(|(shown, _)| editor.windows().find(|window| window.id() == *shown))
        .filter(|window| window.buffer() == id)
        .map(|window| {
            let bytes = window.shown_bytes(&display);
            row(bytes.start)..row(bytes.end) + 1
        })
        .collect();
    lines.sort_by_key(|lines| lines.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(lines.len());
    for span in lines {
        match merged.last_mut() {
            Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
            _ => merged.push(span),
        }
    }
    merged
}

/// Where a link's path is read from: the buffer's file's directory and the home directory.
#[derive(Clone, Copy)]
struct Places<'a> {
    directory: Option<&'a Path>,
    home: Option<&'a Path>,
}

/// The file a link's path names: `~/` from the home directory, an absolute one as it is, else
/// from the buffer's file's directory. None for `~` alone or another's home, or a relative
/// path in a buffer with no file.
fn resolve(target: &str, places: Places<'_>) -> Option<PathBuf> {
    if let Some(rest) = target.strip_prefix("~/") {
        return Some(places.home?.join(rest));
    }
    if target.starts_with('~') {
        return None;
    }
    let path = Path::new(target);
    match path.is_absolute() {
        true => Some(path.to_path_buf()),
        false => Some(places.directory?.join(path)),
    }
}

/// The size a picture of `size` pixels shows at in `room`'s device pixels, as `mode` sizes it,
/// and the height of its block: none where no pixel fits.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a picture's sides and a window's pixels fit an f32, and the results are whole, \
              positive and at most a block's tallest"
)]
fn fit((width, height): (u32, u32), mode: Mode, room: Room) -> Option<((u32, u32), u32)> {
    let column = room.width - room.cell;
    if width == 0 || height == 0 || column < 1.0 {
        return None;
    }
    let (width, height) = (width as f32, height as f32);
    let shown_width = match mode {
        Mode::Org => ORG_WIDTH * room.scale,
        _ => (width * room.scale).min(MARKDOWN_WIDTH * room.scale),
    }
    .min(column);
    let ratio = shown_width / width;
    let shown = (
        (width * ratio).floor().max(1.0),
        (height * ratio).floor().max(1.0),
    );
    let block = shown.1.min(MAX_BLOCK_HEIGHT as f32);
    Some(((shown.0 as u32, shown.1 as u32), block as u32))
}

#[cfg(test)]
mod tests;
