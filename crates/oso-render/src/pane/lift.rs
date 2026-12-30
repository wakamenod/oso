//! How much of a pane shows, and how far below its place, while the float it is part of opens or
//! a toast goes (ADR 0299, "Motion, as amended").
//!
//! Must not depend on: `atlas`, `cells`, `grid`, `rows`, `scene`, `shape`, `text` or the
//! GPU.

/// How a pane is drawn while its float moves: everything it draws as faint as `opacity` says, and
/// `down` points below its place. Its cells, and so what a click or a page's view meets, stay
/// where they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lift {
    /// From 0, nothing shows, to 1, drawn as it is.
    pub opacity: f32,
    /// In points, drawn on whole pixels.
    pub down: f32,
    /// How far the light has gone that runs once round the edge of the pane's panel, as a composer
    /// is shown: from 0 to 1, where it has left. `None` for no light.
    pub light: Option<f32>,
}

impl Lift {
    /// In its place, drawn as it is.
    pub const NONE: Self = Self {
        opacity: 1.0,
        down: 0.0,
        light: None,
    };
}

impl Default for Lift {
    fn default() -> Self {
        Self::NONE
    }
}
