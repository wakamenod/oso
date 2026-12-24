//! The title of a call's questions on the first row of their float, inside its frame (ADR 0353).
//!
//! Must not depend on: key presses or commands; a frame only reads the words it is given.

use oso_core::frame::FloatRegions;
use oso_render::{Face, Span};

use super::super::float::inside;
use super::{Edges, cells, row_of};

impl<'a> Edges<'a> {
    /// Its title, `asked`, on the first row inside the frame at `regions`, and none on its edge: none
    /// where the float has no row of padding for it.
    pub(super) fn title_inside(&mut self, asked: &'a str, regions: &FloatRegions) {
        self.title = [Span {
            text: asked,
            face: Face::RequestTitle,
        }];
        let columns = cells(&self.title);
        self.first = inside::title_row(regions)
            .filter(|_| columns > 0)
            .map(|row| row_of(regions.inner, row, regions.inner.column, columns));
        self.asked = true;
    }
}
