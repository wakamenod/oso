//! The window opened, with its renderer and what the first frame needs, and the renderer's fonts
//! loaded.
//!
//! Must not depend on: how a frame is built.

use std::time::Instant;

use oso_render::Redraw;

use super::{App, Cells, View};
use crate::app::shell::Loop;
use crate::text;

impl View {
    /// Opens the window and sets up its renderer, with `font` at the window's scale.
    fn open(event_loop: &Loop<'_>, font: text::Font) -> Self {
        let started = Instant::now();
        let window = event_loop.open_window();
        let (width, height) = window.inner_size();
        // With a scaled line's font, which its rows are drawn in (ADR 0246).
        let font = font.at(window.scale_factor());
        let (base, scaled, font_used) = text::load_both(&font);
        let render_state = window.start_renderer(width, height, (base, scaled));
        // Under `ControlFlow::Wait` nothing is drawn until requested, and
        // not every platform sends an initial resize or redraw.
        window.request_redraw();
        let still = window.reduces_motion();
        Self {
            window,
            render_state,
            font,
            font_used,
            started: Some(started),
            cells: Cells::default(),
            theme: None,
            dark: true,
            still,
        }
    }

    /// Draws with `font` from the next frame on.
    pub(in crate::app) fn load_font(&mut self, font: text::Font) -> Redraw {
        let (base, scaled, used) = text::load_both(&font);
        self.font = font;
        self.font_used = used;
        self.render_state.set_text_system(base, scaled)
    }
}

impl App {
    /// Opens the window, unless it is open already.
    pub(in crate::app) fn open_window(&mut self, event_loop: &Loop<'_>) {
        let _busy = self.emergency.busy(crate::emergency::Phase::Start);
        if self.view.is_none() {
            if let Some(started) = self.started {
                log::debug!("resumed {:?} after start", started.elapsed());
            }
            self.view = Some(View::open(event_loop, self.font_at(1.0)));
            // Before the first frame, so that it is drawn in the remembered theme.
            self.take_remembered_theme();
            // A read done by the first frame applies before it (ADR 0108).
            self.configuration_reported();
            self.sync_font();
            self.sync_theme();
            // At once: it costs under 1 µs and does not slow the first frame.
            self.sync_ime(event_loop);
            self.sync_secure_input();
            // A focus change before the window opened found no view to apply to (ADR 0257).
            self.apply_translucency();
            self.update_frame_size();
            // Content that loaded while the window opened shows in the
            // first frame.
            self.poll_loads();
        }
    }
}
