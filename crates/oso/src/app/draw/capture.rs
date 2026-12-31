//! A capture of the frame: the frame built again from cells of its own and drawn offscreen,
//! for the dev socket's `screenshot` (ADR 0016) and the agent channel's `picture` (ADR 0259).
//! It never takes the surface's drawable, so frame pacing does not hold it (ADR 0258).
//!
//! Must not depend on: the dev socket or the channel; who asked decides what to do with the
//! pixels. It reads the editor's state as the window's frame does, and takes in nothing: no
//! loads, no terminal snapshots, no gutter fit.

use oso_core::frame::PixelRect;
use oso_render::{Capture, CaptureError, Pane, RenderState};

use super::tiled::Looks;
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

/// Why a frame was not captured.
#[derive(Debug)]
pub(in crate::app) enum NotCaptured {
    /// There is no window, or no surface, yet.
    NoWindow,
    /// The renderer refused it, or the GPU did.
    Capture(CaptureError),
}

impl std::fmt::Display for NotCaptured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoWindow => write!(f, "there is no window yet"),
            Self::Capture(e) => write!(f, "{e}"),
        }
    }
}

impl App {
    /// Draws the frame the window shows again, offscreen, and submits a copy of the pixels
    /// `rect` touches, or of all of them for `None`. Only the GPU submission happens here: wait
    /// on the [`Capture`] away from the UI thread. The window's own cells are left as they are.
    /// The frame is opaque and its text undimmed whatever the window's focus, or drawn as the
    /// window presents it if `as_presented` (ADR 0257, ADR 0260).
    #[cfg(feature = "dev")]
    pub(in crate::app) fn capture_frame(
        &mut self,
        rect: Option<PixelRect>,
        as_presented: bool,
    ) -> Result<Capture, String> {
        self.capture_frame_with(rect, (as_presented, false), |_| ())
            .map(|(capture, ())| capture)
            .map_err(|e| e.to_string())
    }

    /// As [`Self::capture_frame`], with what `look` makes of the frame's panes, which it sees
    /// before the capture: the pane list is the window's own, so the painter keeps what it
    /// cached of each pane (ADR 0259). A picture `for_agent` has no breakpoints (ADR 0371).
    pub(in crate::app) fn capture_frame_with<T>(
        &mut self,
        rect: Option<PixelRect>,
        (as_presented, for_agent): (bool, bool),
        look: impl FnOnce(&[Pane<'_>]) -> T,
    ) -> Result<(Capture, T), NotCaptured> {
        if self.view.is_none() {
            return Err(NotCaptured::NoWindow);
        }
        let cells = &mut Cells::default();
        // The looks the window's frame has: its marks (ADR 0231), cards, edges and dimming (ADR
        // 0298). The flash's beat is left out, and the window is taken as focused, so a capture
        // is the same whether it has the focus or not (ADR 0260).
        cells.looks = Looks::of(&self.configuration, None, true);
        cells.looks.for_agent = for_agent;
        // A done word whose while is over is in no capture either (ADR 0301, as amended).
        cells.looks.done_over = self.done_word.is_over(std::time::Instant::now());
        cells.take_prefix(&self.dispatcher, &self.editor);
        // The keys the float's edge names, as the window's frame has them (ADR 0315).
        cells.take_pulls(self.watch.pulls_shown());
        cells.take_described(self.described.code());
        let picture = self.hosting.natives.viewer_says();
        cells.take_ends_turn(self.hosting.natives.decline_ends_turn(&self.editor));
        (cells.edge_keys).update(&self.editor, &self.dispatcher, picture);
        // What the window's frames keep of the marks of rows below a transcript's view, so a
        // mark is drawn as the window's frame draws it (ADR 0308, as amended).
        if let Some(view) = &self.view {
            cells.below.clone_from(&view.cells.below);
            cells.start = view.cells.start;
        }
        // What a web page's window shows, as the window's frame has it (ADR 0206, B3c).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        {
            self.page_draws(&mut cells.pages);
            self.page_list_icons(cells.float_icons());
            let (count, none) = self.page_list_count();
            cells.take_list_count(count, none);
            // How far an update of oso's is (ADR 0212).
            cells.update = self.update_shown();
        }
        self.gits.drawn_into(&mut cells.statuses);
        self.dired.drawn_into(&mut cells.listed);
        // What the windows that show pictures draw, as the window's frame has them (ADR 0231).
        if let Some(view) = &self.view {
            let grid = view.render_state.pixel_grid();
            self.image_draws(grid, &mut cells.images);
        }
        let mut statuses = Vec::new();
        statuses_into(&self.editor, &mut statuses);
        let open_menu = self.dispatcher.menu();
        let Some(view) = self.view.as_mut() else {
            return Err(NotCaptured::NoWindow);
        };
        let shown = (
            &self.editor,
            &self.terminals.map,
            self.watch.pane_bands(),
            Some(&self.hosting.natives),
        );
        view.with_thumbs_lent(cells, |render_state, cells| {
            cells.with_origins(shown.0, |cells, origins| {
                with_frame(shown, open_menu.as_ref(), &statuses, cells, |panes| {
                    let seen = look(panes);
                    let frame = (panes, origins);
                    let capture = if as_presented {
                        render_state.capture_as_presented(frame, rect)
                    } else {
                        render_state.capture(frame, rect)
                    };
                    capture.map(|capture| (capture, seen))
                })
            })
        })
        .map_err(NotCaptured::Capture)
    }
}
