//! A PDF search's match kept clear of its prompt's float (ADR 0231, step 6b-2): where the float
//! hides the current match, or comes within half a row of it, the page scrolls up or down the
//! least that shows the match above or below it, half a row apart; where no scroll can, the float goes low, at the tiled area's bottom, for the rest
//! of the search, if that shows the match (ADR 0241, as amended).
//!
//! Must not depend on: the finder's walk or the pages' texts; it reads where the current match
//! is and where the float is.

use oso_core::frame::PixelRect;

use super::Found;
use crate::app::App;

impl App {
    /// Shows the current match of the search, in the PDF's view `view`, clear of its prompt's
    /// float, once the match is revealed and the prompt is the innermost.
    pub(super) fn clear_found(&mut self, view: usize) {
        let Some(search) = &self.images.kept.searches.search else {
            return;
        };
        let finder = &search.finder;
        let area = finder
            .current
            .filter(|_| !finder.reveal)
            .and_then(|(page, at)| {
                let (_, found) = finder.found.iter().find(|(each, _)| *each == page)?;
                found.get(at).map(Found::start)
            });
        let innermost = self.editor.prompt().map(|prompt| prompt.id()) == Some(search.prompt);
        let (Some(area), true) = (area, innermost) else {
            return;
        };
        let (prompt, low) = (search.prompt, search.low);
        let Some(hidden) = self.float_over(view) else {
            return;
        };
        if self.images.pdfs[view].clear_of(area, hidden) || low {
            return;
        }
        // Low once, for the rest of the search, so that it does not move at each match; where
        // it hides the match there too, as in a frame of few rows, it stays where prompts open.
        if let Some(search) = &mut self.images.kept.searches.search {
            search.low = true;
        }
        self.editor.set_prompt_low(prompt, true);
        let hides = self
            .float_over(view)
            .is_some_and(|hidden| self.images.pdfs[view].hides(area, hidden));
        if hides {
            self.editor.set_prompt_low(prompt, false);
        }
    }

    /// The part of the text area of the window of the PDF's view `view` the innermost prompt's
    /// float covers, with half a row above and below it, so that a match shows apart from it,
    /// in pixels from the area's top left: left, top, right and bottom; None if it covers none
    /// of it.
    fn float_over(&self, view: usize) -> Option<[u32; 4]> {
        let grid = self.view.as_ref()?.render_state.pixel_grid();
        let floats = crate::app::cards::point_grid(&self.editor, grid);
        let float = floats.rect(self.editor.prompt_layout()?.regions.outer);
        let float = apart(float, grid.cell(1, 0)[1] - grid.cell(0, 0)[1]);
        let window = self.images.pdfs[view].window;
        let frame = self.editor.frame();
        let (_, regions) = frame.windows().iter().find(|(each, _)| *each == window)?;
        covered(frame.grid_of(grid, regions.text).rect(regions.text), float)
    }
}

/// `float` with half a row of `row` pixels above and below it.
fn apart(float: PixelRect, row: f32) -> PixelRect {
    PixelRect {
        y: float.y - row / 2.0,
        height: float.height + row,
        ..float
    }
}

/// The part of `area` `float` covers, in whole pixels from `area`'s top left: left, top, right
/// and bottom; None if none.
fn covered(area: PixelRect, float: PixelRect) -> Option<[u32; 4]> {
    let side = |at: f32, from: f32, most: f32| {
        // Within 0 and the area's size, whole.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "within 0 and the area's size, whole"
        )]
        let at = (at - from).clamp(0.0, most).round() as u32;
        at
    };
    let x = |at| side(at, area.x, area.width);
    let y = |at| side(at, area.y, area.height);
    let [left, top] = [x(float.x), y(float.y)];
    let [right, bottom] = [x(float.x + float.width), y(float.y + float.height)];
    (left < right && top < bottom).then_some([left, top, right, bottom])
}

#[cfg(test)]
mod tests {
    use oso_core::frame::PixelRect;

    use super::{apart, covered};

    fn rect(x: f32, y: f32, width: f32, height: f32) -> PixelRect {
        PixelRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_float_covers_its_part_of_a_window_s_text_area_from_the_area_s_top_left() {
        let area = rect(10.0, 20.0, 800.0, 600.0);
        assert_eq!(
            covered(area, rect(170.0, 120.0, 480.0, 80.0)),
            Some([160, 100, 640, 180])
        );
        // Past the area's edges, cut to them.
        assert_eq!(
            covered(area, rect(0.0, 500.0, 900.0, 300.0)),
            Some([0, 480, 800, 600])
        );
        // Over another window: none.
        assert_eq!(covered(area, rect(10.0, 700.0, 800.0, 80.0)), None);
    }

    #[test]
    fn a_match_keeps_half_a_row_from_the_float() {
        let float = apart(rect(170.0, 120.0, 480.0, 80.0), 16.0);
        assert_eq!(float, rect(170.0, 112.0, 480.0, 96.0));
        let area = rect(10.0, 20.0, 800.0, 600.0);
        assert_eq!(covered(area, float), Some([160, 92, 640, 188]));
    }
}
