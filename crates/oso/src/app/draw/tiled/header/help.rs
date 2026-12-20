//! The key a review's header names for the list of its keys (ADR 0314, as amended).
//!
//! Must not depend on: key presses or commands; the key is worked out before a frame.

use oso_render::{Face, Span};

use super::{HELP, Segment, blank};

/// The key that lists a review's keys, as `? keys`, if there is one.
pub(super) fn help_key(help: Option<&str>, plain: Face) -> Segment<'_> {
    let mut spans = blank(plain);
    if let Some(key) = help {
        spans[0] = Span {
            text: key,
            face: Face::MenuKeyStay,
        };
        spans[1] = Span {
            text: " keys",
            face: Face::Prompt,
        };
    }
    Segment { spans, rank: HELP }
}
