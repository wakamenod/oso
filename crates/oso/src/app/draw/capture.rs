//! A capture of the frame: the frame built again from cells of its own and drawn offscreen,
//! for the dev socket's `screenshot` (ADR 0016) and the agent channel's `picture` (ADR 0259).
//! It never takes the surface's drawable, so frame pacing does not hold it (ADR 0258).
//!
//! Must not depend on: the dev socket or the channel; who asked decides what to do with the
//! pixels. It reads the editor's state as the window's frame does, and takes in nothing: no
//! loads, no terminal snapshots, no gutter fit.

use oso_core::frame::PixelRect;
use oso_render::{Capture, RenderState};

use super::{App, Cells, View, statuses_into, with_frame};

impl View {
    /// Runs `capture` with the renderer and `cells`, lending `cells` the thumbnails the window's
    /// frame has while it runs: a capture's frame, built from cells of its own, shows them as
    /// the window does.
    fn with_thumbs_lent<R>(
        &mut self,
        cells: &mut Cells,
        capture: impl FnOnce(&mut RenderState, &mut Cells) -> R,
    ) -> R {
        std::mem::swap(&mut self.cells.thumbs, &mut cells.thumbs);
        let result = capture(&mut self.render_state, cells);
        std::mem::swap(&mut self.cells.thumbs, &mut cells.thumbs);
        result
    }
}

impl App {
    /// Draws the frame the window shows again, offscreen, and submits a copy of the pixels
    /// `rect` touches, or of all of them for `None`. Only the GPU submission happens here: wait
    /// on the [`Capture`] away from the UI thread. The window's own cells are left as they are.
    /// The frame is opaque and its text undimmed whatever the window's focus, or drawn as the
    /// window presents it if `as_presented` (ADR 0257, ADR 0260).
    #[cfg_attr(
        not(feature = "dev"),
        expect(dead_code, reason = "the channel's picture calls it (ADR 0259, PR C)")
    )]
    pub(in crate::app) fn capture_frame(
        &mut self,
        rect: Option<PixelRect>,
        as_presented: bool,
    ) -> Result<Capture, String> {
        if self.view.is_none() {
            return Err("there is no window yet".into());
        }
        let cells = &mut Cells::default();
        // Marks as the window draws them (ADR 0231); the flash's beat is left out.
        cells.looks.marks_as_text = !self.configuration.marks_as_images();
        // What a web page's window shows, as the window's frame has it (ADR 0206, B3c).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        {
            self.page_draws(&mut cells.pages);
            self.page_list_icons(cells.float_icons());
        }
        // What the windows that show pictures draw, as the window's frame has them (ADR 0231).
        if let Some(view) = &self.view {
            let grid = view.render_state.pixel_grid();
            self.image_draws(grid, &mut cells.images);
        }
        let mut statuses = Vec::new();
        statuses_into(&self.editor, &mut statuses);
        let open_menu = self.dispatcher.menu();
        let Some(view) = self.view.as_mut() else {
            return Err("there is no window yet".into());
        };
        let shown = (
            &self.editor,
            &self.terminals.map,
            self.watch.pane_bands(),
            Some(&self.hosting.natives),
        );
        view.with_thumbs_lent(cells, |render_state, cells| {
            with_frame(shown, open_menu.as_ref(), &statuses, cells, |panes| {
                if as_presented {
                    render_state.capture_as_presented(panes, rect)
                } else {
                    render_state.capture(panes, rect)
                }
            })
        })
        .map_err(|e| e.to_string())
    }
}
