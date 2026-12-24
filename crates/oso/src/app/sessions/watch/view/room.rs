//! The room in `*Spaces*` (ADR 0354, step 6): [`POINTS`] between two groups, below the last line
//! of the one above, where the list says so.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! - Each is a block (ADR 0250), of no text and no line, so that point, a search and what an agent
//!   reads never meet it.
//! - The list's text is set whole each time it changes, as at each of the spinner's frames, and its
//!   blocks go with it: they are set again in the same step, before point and the scroll are.
//! - Another scale of the window's sets them again before the next frame.

use oso_core::buffer::BufferId;
use oso_core::display_map::Block;
use oso_core::editor::Editor;

use crate::app::App;
use crate::app::draw::BARE_ROOM;

/// The room between two groups, in points.
const POINTS: f64 = 8.0;

/// The rooms `*Spaces*` has: the lines each is below, and how tall one is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::app::sessions::watch) struct Rooms {
    pub(super) below: Vec<usize>,
    /// In physical pixels. 0 before the first frame.
    height: u32,
}

impl Rooms {
    /// Those below the lines `below`, as tall as these.
    pub(super) fn at(&self, below: Vec<usize>) -> Self {
        Self {
            below,
            height: self.height,
        }
    }

    /// Those of a window at `scale`, physical pixels to a point.
    pub(super) fn scaled(&self, scale: f64) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a few points times a scale factor"
        )]
        let height = (POINTS * scale).round().max(1.0) as u32;
        Self {
            below: self.below.clone(),
            height,
        }
    }

    /// Sets them in `buffer`, the list's, in place of those it has.
    pub(super) fn set(&self, editor: &mut Editor, buffer: BufferId) {
        let Some(lines) = editor.buffer(buffer).map(|list| list.text().line_count()) else {
            return;
        };
        let blocks: Vec<Block> = (self.below.iter())
            .map(|&line| Block {
                line,
                height: self.height,
                key: BARE_ROOM,
            })
            .collect();
        editor.set_blocks(buffer, 0..lines, &blocks);
    }
}

impl App {
    /// Before a frame: sets the room in `*Spaces*` again if the window's scale is another.
    pub(in crate::app) fn sync_spaces_room(&mut self) {
        let (Some(view), Some(buffer)) = (self.view.as_ref(), self.watch.view.buffer) else {
            return;
        };
        let rooms = self.watch.view.rooms.scaled(view.window.scale_factor());
        if rooms != self.watch.view.rooms {
            rooms.set(&mut self.editor, buffer);
            self.watch.view.rooms = rooms;
        }
    }
}
