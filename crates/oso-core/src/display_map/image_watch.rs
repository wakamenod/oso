//! What a buffer whose inline images show reads again (ADR 0246, PR 8): the text its edits
//! made or changed since the host last read its links, following the edits since, and whether
//! a Markdown line is fenced code, where no link is read.
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state.

use std::ops::Range;

use super::conceal_map::ConcealWatch;
use super::{DisplayMap, DisplaySnapshot};

impl DisplayMap {
    /// Watches the edits for the inline images, or no longer. Turned on, the whole text of
    /// `len` bytes is to read. O(1). Off, as nearly every buffer is, it holds nothing.
    pub(crate) fn watch_images(&mut self, on: bool, len: usize) {
        self.image_watch = on.then(|| {
            let mut watch = Box::new(ConcealWatch::new(true));
            watch.dirty(0..len);
            watch
        });
    }

    /// Whether the inline images' edits are watched.
    pub(crate) fn images_watched(&self) -> bool {
        self.image_watch.is_some()
    }

    /// The ranges of text edits made or changed since the last call, in order and apart.
    pub(crate) fn take_image_dirt(&mut self) -> Vec<Range<usize>> {
        (self.image_watch.as_mut()).map_or_else(Vec::new, |watch| watch.take().0)
    }
}

impl DisplaySnapshot {
    /// Whether the line that starts at `start` is fenced code in a Markdown buffer whose
    /// headings are read (ADR 0246, PR 7); false in any other. O(log n).
    pub(crate) fn in_fenced_code(&self, start: usize) -> bool {
        self.markdown.in_code_at(start)
    }
}
