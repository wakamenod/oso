//! What every pane of a frame draws alike, which the app sets each frame, and which marks a
//! window draws as images (ADR 0097, ADR 0231).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_render::Sprites;

use super::WindowCells;
use crate::app::configuration::Configuration;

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
    /// `[ui] messages = "toast"`: a message shows as a toast, not on the echo row (ADR 0301).
    pub(in crate::app) toasts: bool,
    /// Whether oso's window has the keyboard's focus: while it has not, every edge is the
    /// inactive one (ADR 0298).
    pub(in crate::app) focused: bool,
    /// The echo line's done word has shown its while, so it is drawn nowhere until the next
    /// (ADR 0301, as amended).
    pub(in crate::app) done_over: bool,
    /// The frame is a picture for an agent, which shows no breakpoint (ADR 0371).
    pub(in crate::app) for_agent: bool,
}

impl Looks {
    /// What `configuration` has every pane of a frame draw alike, with the cursor flash's
    /// `flash` and whether oso's window is `focused`. The window's frames and its captures both
    /// take theirs here, so a capture draws the cards, edges and dimming the window draws
    /// (ADR 0298).
    pub(in crate::app) fn of(
        configuration: &Configuration,
        flash: Option<f32>,
        focused: bool,
    ) -> Self {
        Self {
            flash,
            marks_as_text: !configuration.marks_as_images(),
            inactive_dim: configuration.inactive_dim(),
            pane_cards: configuration.pane_cards(),
            toasts: configuration.toasts(),
            focused,
            done_over: false,
            for_agent: false,
        }
    }
}

/// Which marks the window of `cells` draws as images (ADR 0231): a fold's placeholder in every
/// buffer, those `*Spaces*` placed, a git status's icons and bars, a session's icons and marks, and a
/// listing's icons (ADR 0355), each in its window; none with `[ui] marks = "text"`.
pub(super) fn sprites(as_text: bool, cells: &WindowCells) -> Sprites<'_> {
    if as_text {
        return Sprites {
            stops: &cells.status.stops,
            ..Sprites::default()
        };
    }
    Sprites {
        placeholders: true,
        marks: &cells.marks,
        turning: &cells.status.turning,
        step: cells.status.step,
        boxes: &[],
        icons: match cells.status.built.as_deref() {
            Some(built) => &built.icons,
            None if !cells.status.listing.shown.is_empty() => &cells.status.listing.shown,
            None => &cells.status.signs,
        },
        changes: &cells.status.bars,
        stops: &cells.status.stops,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_takes_the_configuration_s_cards_dimming_and_marks() {
        let configuration = Configuration::new(&[]);
        let looks = Looks::of(&configuration, Some(0.5), false);
        assert!(looks.pane_cards, "cards are on by default");
        assert!(
            (looks.inactive_dim - 0.12).abs() < 1e-6,
            "{}",
            looks.inactive_dim
        );
        assert!(!looks.marks_as_text, "marks draw as images by default");
        assert_eq!((looks.flash, looks.focused), (Some(0.5), false));
    }
}
