//! What a git status draws over the blanks of its text in a tiled window (ADR 0355): the icons of
//! its headings and files, and past each counted file's numbers, a slim bar of how large its
//! change is; and the frames around the places of a snippet not yet filled in (ADR 0379).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state and what the
//! status's text was built with.
//!
//! - Only the lines in view are looked at. A bar is drawn only where all of its cells fit past the
//!   numbers, so in a narrow window the numbers stay and the bars go. A line whose numbers follow
//!   its path, too long for the column, has none.
//! - A bar's length is on a square-root scale against the largest change of the status, so that a
//!   change of one line still shows beside one of thousands.

use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_core::display_map::DisplayPoint;
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, cursor_rect};
use oso_core::window::WindowId;
use oso_render::{Face, Icon};

use super::{WindowCells, previews_behind};
use crate::vcs::Built;

/// The cells the longest bar takes, and the blanks between it and the numbers.
const BAR: usize = 12;
const GAP: usize = 2;
/// The least of a part, in eighths of a cell: room for an outline to be seen as one.
const LEAST: u16 = 5;

/// The git statuses the app keeps, each with what its text was built with.
pub(in crate::app) type Statuses = Vec<(BufferId, Arc<Built>)>;

/// What a tiled window draws over the blanks of a git status, or of a session's rows, kept between
/// frames for its room.
#[derive(Default)]
pub(super) struct Shown {
    /// The git status the window shows, whose icons it draws.
    pub(super) built: Option<Arc<Built>>,
    /// The bars of the changes in view.
    pub(super) bars: Vec<(CellRect, [u16; 2])>,
    /// The icons in view of the session the window shows (`signs`).
    pub(super) signs: Vec<(usize, Icon, Face)>,
    /// The icons of the listing the window shows (`listed`).
    pub(super) listing: super::listed::Icons,
    /// Its marks in view that turn, and the spinner's step they show.
    pub(super) turning: Vec<usize>,
    pub(super) step: u8,
    /// The stops not yet reached of a snippet being filled in, none in an agent's frame.
    pub(super) stops: Vec<CellRect>,
}

/// Fills in what each tiled window that shows one of `statuses` draws over its blanks, after
/// [`super::fill`] laid its rows out, and frames a snippet's stops unless the frame is for an agent.
pub(in crate::app::draw) fn fill(
    editor: &Editor,
    (statuses, for_agent): (&Statuses, bool),
    cells: &mut [WindowCells],
) {
    for (cells, (id, _)) in cells.iter_mut().zip(editor.frame().windows()) {
        cells.status.stops.clear();
        if !for_agent && !previews_behind(editor, *id) {
            editor.snippet_cells(*id, &cells.screen, &mut cells.status.stops);
        }
        cells.status.bars.clear();
        cells.status.built = (editor.drawn_window(*id))
            .and_then(|(window, ..)| statuses.iter().find(|(of, _)| *of == window.buffer()))
            .map(|(_, built)| Arc::clone(built));
        if let Some(built) = cells.status.built.clone() {
            bars(editor, *id, &built, cells);
        }
    }
}

/// The bars of the lines of `built`'s text that the window `id` shows.
fn bars(editor: &Editor, id: WindowId, built: &Built, cells: &mut WindowCells) {
    let Some(numbers) = built.numbers else {
        return;
    };
    let Some((_, buffer, regions)) = editor.drawn_window(id) else {
        return;
    };
    let area = regions.text;
    let (display, text) = (buffer.drawn(), buffer.text());
    let WindowCells { screen, status, .. } = cells;
    let mut last = None;
    for row in screen.in_view(area.rows) {
        let line = text.offset_to_point(row.start).row;
        if row.block.is_some() || last.replace(line) == Some(line) {
            continue;
        }
        let Some(parts) = (built.counts_at(line)).and_then(|counts| parts(counts, built.largest))
        else {
            continue;
        };
        // Counts that follow a path too long for the column end past it, or on a later row.
        let end = display.offset_to_display_point(text.line_end(line));
        let start = display.offset_to_display_point(text.line_start(line));
        if end != DisplayPoint::new(start.row, numbers.end()) {
            continue;
        }
        let point = DisplayPoint::new(start.row, numbers.end() + GAP);
        status.bars.extend(
            cursor_rect(area, screen, point, BAR)
                .filter(|cells| cells.columns == BAR)
                .map(|cells| (cells, parts)),
        );
    }
}

/// How long the added and the removed part of a change's bar are, in eighths of a cell, `largest`
/// lines filling its cells with the gap of an eighth between them. None for no change.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a bar is under a hundred eighths long, and a count's last digits change none"
)]
fn parts((added, removed): (u64, u64), largest: u64) -> Option<[u16; 2]> {
    let changed = added.saturating_add(removed);
    if changed == 0 {
        return None;
    }
    let full = (BAR * 8) as f64;
    let share = (changed as f64 / largest.max(changed) as f64).sqrt();
    let long = (full * share).round() as u16;
    Some(match (added, removed) {
        (_, 0) => [long.max(LEAST), 0],
        (0, _) => [0, long.max(LEAST)],
        _ => {
            let both = long.max(2 * LEAST + 1) - 1;
            let part = f64::from(both) * (added as f64 / changed as f64);
            let part = (part.round() as u16).clamp(LEAST, both - LEAST);
            [part, both - part]
        }
    })
}

#[cfg(test)]
mod tests;
