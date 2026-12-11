//! A terminal's copy's looks in the window that shows it (ADR 0268, step 2): the runs its
//! terminal keeps for it, as the frame's cells in view, a line's end that keeps its background
//! out to the text area's right edge (S2-2).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::buffer::Mode;
use oso_core::display_map::DisplayPoint;
use oso_core::editor::Editor;
use oso_core::frame::{self, CellRect};
use oso_core::sum_tree::Bias;
use oso_core::window::{Screen, WindowId};
use oso_render::GridCell;

use crate::terminal::hosted::Terminals;

/// The frame's cells of a window's copy's looks, kept from frame to frame for their room.
#[derive(Default)]
pub(in crate::app::draw) struct CopyLooks {
    pub(in crate::app::draw) cells: Vec<(CellRect, GridCell)>,
    /// One run's cells, as they are worked out.
    run: Vec<CellRect>,
}

impl CopyLooks {
    /// Fills in the looks of the window `id`, as `screen` shows it, if it shows a terminal's
    /// copy, and empties them otherwise.
    pub(super) fn fill(
        &mut self,
        (editor, terminals): (&Editor, &Terminals),
        (id, screen): (WindowId, &Screen),
    ) {
        self.cells.clear();
        let Some((window, buffer, regions)) = editor.drawn_window(id) else {
            return;
        };
        let runs = (buffer.mode() == Mode::TerminalCopy)
            .then(|| terminals.copy_looks(window.buffer()))
            .flatten();
        let (Some(runs), Some(first), Some(last)) =
            (runs, screen.rows().first(), screen.rows().last())
        else {
            return;
        };
        let display = buffer.display();
        let offset = |line, column| {
            display.display_point_to_offset(DisplayPoint::new(line, column), Bias::Left)
        };
        // Only the runs in view are looked at: from the first row's start to the last's end.
        let (start, end) = (offset(first.line, 0), offset(last.line, usize::MAX));
        let text = regions.text;
        let right = text.column + text.columns;
        let from = runs.partition_point(|run| run.end <= start);
        for run in runs[from..].iter().take_while(|run| run.start <= end) {
            self.run.clear();
            let range = run.range();
            let ranges = std::slice::from_ref(&range);
            frame::match_cells(text, screen, &display, ranges, &mut self.run);
            let count = self.run.len();
            for (i, &cells) in self.run.iter().enumerate() {
                let cells = if run.to_end && i + 1 == count {
                    CellRect {
                        columns: right.saturating_sub(cells.column),
                        ..cells
                    }
                } else {
                    cells
                };
                self.cells.push((cells, run.look));
            }
        }
    }
}
