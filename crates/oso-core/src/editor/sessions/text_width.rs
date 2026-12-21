//! How wide the text of native sessions' transcripts is (ADR 0327): one limit for all of them,
//! in every window, given by the host from `[sessions] text_width`; and whether it stands in the
//! middle of a wider window, from `[sessions] text_align` ("The text's place, as amended").
//!
//! Must not depend on: the configuration; the host gives the width and the place.
//!
//! - A window narrower than the limit wraps at its own edge, as with none, and has no margin.
//! - Centred, a transcript's window has a margin at its left, half of the columns past the text
//!   and its wrap's mark: its gutter, which a transcript has none of otherwise
//!   (`Editor::text_margin`). So the text, what is drawn behind it, its pictures and the
//!   composer's float all move with it, and a click in the margin is in no text.

use super::super::Editor;
use crate::buffer::Buffer;

impl Editor {
    /// The most cells a row of a native session's transcript holds, if there is a limit.
    pub fn session_text_width(&self) -> Option<usize> {
        self.sessions.text_width
    }

    /// Holds the rows of every native session's transcript to `width` cells, those made later
    /// too, or to their windows' with none. The windows that show one keep the text at their top,
    /// and follow its end if they did.
    pub fn set_session_text_width(&mut self, width: Option<usize>) {
        if self.sessions.text_width == width {
            return;
        }
        self.sessions.text_width = width;
        let buffers = self.buffers.iter_mut().map(|(_, buffer)| buffer);
        for transcript in buffers.filter(|buffer| Buffer::is_native_session(buffer)) {
            transcript.set_text_width(width);
        }
        // Each window wraps again, as on a resize.
        self.set_frame_size(self.frame.size());
    }

    /// Whether a transcript's text stands in the middle of a window wider than its limit, rather
    /// than at its left.
    pub fn session_text_centred(&self) -> bool {
        self.sessions.text_centred
    }

    /// Puts every transcript's text in the middle of its windows, or at their left. A window
    /// narrower than the limit, one with no limit and one whose lines do not wrap keep it at the
    /// left.
    pub fn set_session_text_centred(&mut self, centred: bool) {
        if self.sessions.text_centred == centred {
            return;
        }
        self.sessions.text_centred = centred;
        // The margins change, and each window wraps again, as on a resize.
        self.set_frame_size(self.frame.size());
    }
}

#[cfg(test)]
mod tests;
