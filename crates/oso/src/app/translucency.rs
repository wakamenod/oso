//! The background while the window is unfocused (ADR 0257): translucent at
//! `[ui] unfocused_translucency`, so that what is behind the window shows, and opaque again on
//! focus, before the next frame. The window and the renderer change together.
//!
//! Must not depend on: key presses or how a frame is laid out; only the window's focus and the
//! setting decide.

use super::App;

impl App {
    /// oso's window got the focus or lost it.
    pub(super) fn window_focus_changed(&mut self, focused: bool) {
        self.terminals.focused = focused;
        self.note_window_in_front(focused);
        // Before the next frame, so that focus draws opaque at once (ADR 0257).
        self.apply_translucency();
        // The card in use's edge is the focused one only while oso has the focus (ADR 0298).
        self.request_redraw();
    }

    /// Makes the background translucent while the window is unfocused, at the strength in
    /// force, or opaque while focused. Called at each change of focus, after a look applied the
    /// settings, so that a new strength applies at once while unfocused, and when the window
    /// opens. Does nothing before the window is open.
    pub(super) fn apply_translucency(&mut self) {
        let alpha = background_alpha(
            self.terminals.focused,
            self.configuration.unfocused_translucency(),
        );
        let Some(view) = &mut self.view else {
            return;
        };
        let was = view.render_state.background_alpha() < 1.0;
        let redraw = view.render_state.set_background_alpha(alpha);
        // From what the renderer took: a surface with no translucent mode stays opaque, and so
        // does the window then.
        let translucent = view.render_state.background_alpha() < 1.0;
        if translucent != was {
            view.window.set_translucent(translucent);
            // In another alpha mode.
            view.window.surface_configured();
        }
        view.redraw_if(redraw);
    }
}

/// The background's alpha: 1 while `focused`, else `1 - translucency`. Only on macOS, the one
/// system checked; elsewhere it stays 1.
fn background_alpha(focused: bool, translucency: f32) -> f32 {
    if focused || !cfg!(target_os = "macos") {
        1.0
    } else {
        1.0 - translucency.clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::background_alpha;

    #[test]
    fn focused_is_opaque_whatever_the_setting() {
        assert_eq!(background_alpha(true, 0.4), 1.0);
        assert_eq!(background_alpha(true, 0.0), 1.0);
    }

    #[test]
    fn unfocused_with_the_setting_off_is_opaque() {
        assert_eq!(background_alpha(false, 0.0), 1.0);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn unfocused_is_translucent_at_the_setting() {
        assert!((background_alpha(false, 0.4) - 0.6).abs() < 1e-6);
        assert!((background_alpha(false, 0.9) - 0.1).abs() < 1e-6);
    }

    #[test]
    #[cfg(not(target_os = "macos"))]
    fn other_systems_stay_opaque_unfocused() {
        assert_eq!(background_alpha(false, 0.4), 1.0);
    }
}
