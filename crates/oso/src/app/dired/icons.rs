//! The icons of the listings' rows (ADR 0355): which listings a frame draws them in, and when a change
//! of `[ui] marks` lists a listing again, with room for them or without.
//!
//! Must not depend on: key presses. Which icon a row has is said where it is drawn.

use std::sync::Arc;

use oso_core::buffer::BufferId;

use super::{App, Listings};
use crate::app::draw::Listed;

impl Listings {
    /// Fills `out` with the listings whose rows have room for icons, for a frame.
    pub(in crate::app) fn drawn_into(&self, out: &mut Vec<Listed>) {
        out.clear();
        out.extend(self.by_buffer.iter().filter_map(|(id, listing)| {
            Some(Listed {
                buffer: *id,
                rows: Arc::clone(&listing.rows),
                header_lines: listing.header_lines,
                icon_column: listing.icon_column?,
            })
        }));
    }
}

impl App {
    /// Lists again each listing asked for before marks became pictures or text, as its rows have
    /// room for icons or have not: once new settings are in force. One whose names are edited is
    /// listed once that ends.
    pub(in crate::app) fn fit_listings(&mut self) {
        let icons = self.configuration.marks_as_images();
        let unfit: Vec<BufferId> = (self.dired.by_buffer.iter())
            .filter(|(_, listing)| listing.icons != icons)
            .map(|(id, _)| *id)
            .collect();
        for id in unfit {
            self.list_again(id);
        }
    }
}
