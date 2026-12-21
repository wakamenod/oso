//! The fonts the window draws with: loaded in the families `[ui] font` names (ADR 0337), for the
//! text's size and line height in force and the display's scale, and loaded again when one of
//! them changes (ADR 0324). What is wrong with the families named is said once.
//!
//! Must not depend on: key presses or commands; a command changes the editor's size, and this
//! follows it.

use super::App;
use crate::config::Look;
use crate::text::Font;

impl App {
    /// `[ui] font_size`, with `line_height`, which the fonts follow once this event ends
    /// (`sync_font`). A new size replaces a zoom, but not the one a restart handed over
    /// (ADR 0324).
    pub(super) fn apply_text_size(&mut self, look: Look) {
        let zoomed = look.handed_over.then(|| self.editor.zoomed_text_size());
        (self.editor).configure_text_size(self.configuration.font().1);
        if let Some(size) = zoomed.flatten() {
            self.editor.zoom_text_to(Some(size));
        }
    }

    /// The font in force for a window at `scale`: `[ui] font`'s families, the size zoomed to,
    /// else `[ui] font_size`, and `[ui] line_height`.
    pub(super) fn font_at(&self, scale: f64) -> Font {
        let (families, _, line_height) = self.configuration.font();
        Font::new(families, self.editor.text_size(), line_height, scale)
    }

    /// Reloads the font for a display with another scale. The surface still has
    /// the old display's pixels, so cells counted now would give a frame of the
    /// wrong size for one event, and a taller one moves the view. The editor learns
    /// the size from the `Resized` that follows, or from `draw_frame` if none does; the cells'
    /// pixels at once, which place a window's rows and find a click's (ADR 0246).
    pub(super) fn set_scale(&mut self, scale_factor: f64) {
        let font = self.font_at(scale_factor);
        if let Some(view) = &mut self.view {
            let redraw = view.load_font(font);
            view.redraw_if(redraw);
            self.editor.set_pixel_grid(view.render_state.pixel_grid());
        }
    }

    /// Follows the families, the text's size and line height: where one changed since the fonts
    /// were loaded, loads them again, and lays the frame out on the new cells, of which the
    /// window holds another count. Called after every event, before what places pages and sizes
    /// terminals by the cells, and costs a comparison when none changed. Does nothing before the
    /// window is open.
    pub(super) fn sync_font(&mut self) {
        let Some(view) = &self.view else {
            return;
        };
        // At the scale loaded for: a new one comes with its event (`set_scale`).
        let font = self.font_at(view.font.scale());
        if font != view.font {
            if let Some(view) = &mut self.view {
                let redraw = view.load_font(font);
                view.redraw_if(redraw);
            }
            self.update_frame_size();
        }
        self.say_font();
    }

    /// Says what is wrong with the families `[ui] font` names, once the fonts loaded in them:
    /// once for each value it takes, and not again at a zoom or a display's scale (ADR 0337).
    fn say_font(&mut self) {
        let Some(view) = &mut self.view else {
            return;
        };
        if view.font_said == view.font.families {
            return;
        }
        view.font_said = view.font.families.clone();
        if let Some(said) = crate::text::said(&view.font.families, &view.font_used) {
            log::info!("{said}");
            self.editor.message(said);
        }
    }
}
