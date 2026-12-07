//! The two text systems a frame is shaped and rasterized with (ADR 0246): the base font's, and
//! a scaled line's, the same family loaded larger, whose glyphs a scaled row draws.
//!
//! Must not depend on: `scene`, `paint` or a font backend.

use oso_platform::text::{CellMetrics, TextSystem};

/// The base text system and a scaled line's, as a frame borrows them.
pub(crate) struct TextSystems<'a> {
    pub(crate) base: &'a mut dyn TextSystem,
    pub(crate) scaled: &'a mut dyn TextSystem,
}

impl TextSystems<'_> {
    /// The system that shapes and rasterizes a row: a scaled line's if `scaled`.
    pub(crate) fn of(&mut self, scaled: bool) -> &mut dyn TextSystem {
        match scaled {
            true => &mut *self.scaled,
            false => &mut *self.base,
        }
    }

    /// The base cells, and a scaled line's.
    pub(crate) fn metrics(&self) -> (CellMetrics, CellMetrics) {
        (self.base.metrics(), self.scaled.metrics())
    }
}
