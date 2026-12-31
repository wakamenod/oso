//! The icons of a directory listing's rows (ADR 0134, ADR 0355), drawn over the blanks before each
//! name in a window that shows one.
//!
//! Must not depend on: key presses, commands or the disk; a frame only reads the editor's state and
//! the listing's row table, never a name in the text.
//!
//! - Only the rows near the view are looked at: those of the whole blocks of [`BLOCK`] lines that the
//!   view touches. The renderer shapes a window's rows again when its icons change, so icons of
//!   exactly the rows in view would do that on every line scrolled, and these on one in hundreds.

use std::ops::Range;
use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_render::{Face, Icon};

use super::WindowCells;
use crate::app::draw::icons::of_listed;
use crate::dired::Row;

/// The lines of a block.
const BLOCK: usize = 256;

/// A listing whose rows have icons, as the host gives it for a frame.
pub(in crate::app) struct Listed {
    pub(in crate::app) buffer: BufferId,
    /// What each line names, the first on line `header_lines`.
    pub(in crate::app) rows: Arc<[Row]>,
    pub(in crate::app) header_lines: usize,
    /// The column of the blanks an icon is drawn over.
    pub(in crate::app) icon_column: usize,
}

/// The icons a window draws in a listing, kept between frames.
#[derive(Default)]
pub(super) struct Icons {
    /// What they are of: the buffer, its text's revision, and the lines. The rows change only with
    /// the text.
    of: Option<(BufferId, u64, Range<usize>)>,
    pub(super) shown: Vec<(usize, Icon, Face)>,
}

/// Fills in the icons of each tiled window that shows one of `listed`, after [`super::fill`] laid its
/// rows out.
pub(in crate::app::draw) fn fill(editor: &Editor, listed: &[Listed], cells: &mut [WindowCells]) {
    for (cells, (id, regions)) in cells.iter_mut().zip(editor.frame().windows()) {
        let WindowCells { screen, status, .. } = cells;
        let icons = &mut status.listing;
        let shown = editor.drawn_window(*id).and_then(|(window, buffer, _)| {
            let of = listed.iter().find(|of| of.buffer == window.buffer())?;
            Some((buffer, of))
        });
        let rows = screen.in_view(regions.text.rows);
        let (Some((buffer, listed)), Some(first), Some(last)) = (shown, rows.first(), rows.last())
        else {
            icons.of = None;
            icons.shown.clear();
            continue;
        };
        let text = buffer.text();
        let line = |offset| text.offset_to_point(offset).row;
        let lines = blocks(line(first.start)..line(last.start) + 1);
        let of = Some((listed.buffer, buffer.revision(), lines.clone()));
        if icons.of == of {
            continue;
        }
        icons.of = of;
        icons.shown.clear();
        let header = listed.header_lines;
        let end = lines.end.min(header + listed.rows.len());
        for line in lines.start.max(header)..end {
            let (icon, face) = of_listed(&listed.rows[line - header]);
            let at = text.line_start(line) + listed.icon_column;
            icons.shown.push((at, icon, face));
        }
    }
}

/// The lines of the whole blocks that `lines` touch.
fn blocks(lines: Range<usize>) -> Range<usize> {
    lines.start / BLOCK * BLOCK..lines.end.next_multiple_of(BLOCK)
}

#[cfg(test)]
mod tests;
