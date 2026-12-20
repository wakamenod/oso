//! A picture's file in the buffer float (ADR 0325): a native session's picture viewer, which
//! shows one kept picture after another in image-mode, in one float.
//!
//! Must not depend on: the host's images or keys; the host opens the files, says which shows, and
//! kills the buffers that were opened for it.
//!
//! - It is the one exception to a float never showing a file's buffer (ADR 0193): a picture's
//!   text is its file's bytes, which nobody reads or edits there. A file that may hold secrets is
//!   refused all the same, and so is one still loading, as it is not judged yet.
//! - Turned to another picture, the float's window stays, and only the buffer it shows changes.

use super::{FloatRefused, Shows};
use crate::buffer::BufferId;
use crate::editor::Editor;
use crate::frame::{Bound, FloatFamily, FloatPlace, Percent, buffer_float_regions};

/// The fewest rows a picture keeps beside its padding; with fewer, it takes the padding's too.
const LEAST_ROWS: usize = 4;

impl Editor {
    /// Shows the image-mode buffer `buffer` in the buffer float at `place`, beside the side window
    /// ([`FloatFamily::Picture`]): in the window of a picture's float open, which turns to it and
    /// moves to `place`, else in place of any float open, as [`Editor::open_buffer_float`] shows a
    /// buffer, and selected unless a prompt or a search is open. Its buffer is withheld from the
    /// agent channel from now on, as every such float's is.
    ///
    /// # Errors
    ///
    /// [`FloatRefused::NoBuffer`] for a buffer that is gone, [`FloatRefused::NotPicture`] for one
    /// not in image-mode, and [`FloatRefused::Secret`] for one that may hold secrets, as a file
    /// not loaded yet may.
    pub fn open_picture_float(
        &mut self,
        buffer: BufferId,
        place: FloatPlace,
    ) -> Result<(), FloatRefused> {
        let Some(shown) = self.buffer_mut(buffer) else {
            return Err(FloatRefused::NoBuffer);
        };
        if !shown.is_image() {
            return Err(FloatRefused::NotPicture);
        }
        if shown.is_secret() {
            return Err(FloatRefused::Secret);
        }
        shown.withhold_from_agents();
        let open = self
            .buffer_float
            .filter(|float| float.shows == Shows::Picture);
        match open.zip(self.buffer_float_index()) {
            Some(float) => self.show_in_open_float(float, buffer, (place, Shows::Picture)),
            None => self.open_float(buffer, place, Shows::Picture, FloatFamily::Picture),
        }
        Ok(())
    }

    /// The most columns and rows of text a picture's float may have in the frame laid out now, so
    /// that its owner fits its pictures to it: with the rows of padding its name, its place and its
    /// keys are on (ADR 0315), but for an anchor of too few rows, as a taller one would lose them.
    pub fn picture_float_room(&self) -> (usize, usize) {
        let all = Bound {
            max: usize::MAX,
            share: Percent::new(100),
            least: 0,
        };
        let place = FloatPlace::Centred {
            columns: all,
            rows: all,
        };
        let inner = buffer_float_regions(self.float_anchor(FloatFamily::Picture), place).inner;
        let padded = inner.rows.checked_sub(2).filter(|&rows| rows >= LEAST_ROWS);
        (inner.columns, padded.unwrap_or(inner.rows))
    }
}

#[cfg(test)]
mod tests;
