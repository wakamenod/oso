//! What every pane of a frame draws alike, which the app sets each frame, and which marks a
//! window draws as images (ADR 0097, ADR 0231).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_render::Sprites;

/// What every pane of a frame draws alike, which the app sets each frame.
#[derive(Debug, Clone, Copy, Default)]
pub(in crate::app) struct Looks {
    /// The cursor flash's strength in this frame, from the app's clock (ADR 0097).
    pub(in crate::app) flash: Option<f32>,
    /// `[ui] marks = "text"`: marks draw as their characters (ADR 0231).
    pub(in crate::app) marks_as_text: bool,
    /// `[ui] inactive_dim`: how far a window not in use is dimmed, 0 for none (ADR 0298).
    pub(in crate::app) inactive_dim: f32,
    /// `[ui] pane_cards`: each tiled window is a card with an edge, and no divider parts side
    /// by side windows (ADR 0298).
    pub(in crate::app) pane_cards: bool,
    /// Whether oso's window has the keyboard's focus: while it has not, every edge is the
    /// inactive one (ADR 0298).
    pub(in crate::app) focused: bool,
}

/// Which marks a window draws as images (ADR 0231): a fold's placeholder in every buffer, and
/// `marks`, the bytes of those `*Spaces*` placed, in its window; none with `[ui] marks =
/// "text"`.
pub(super) fn sprites(as_text: bool, marks: &[usize]) -> Sprites<'_> {
    if as_text {
        return Sprites::default();
    }
    Sprites {
        placeholders: true,
        marks,
    }
}
