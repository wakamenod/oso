//! The note of a header with too little room for all of it, cut at its end (ADR 0300).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::display_map::text_clusters;
use oso_core::minibuffer::cells_of;
use oso_render::{Face, Span};

use super::{CUT, NOTE_AT, SEGMENT_SPANS, SEGMENTS, Segment, again, blank};

/// Cuts the note among `segments` to its room, or drops it with room for less than a cell of it and
/// the cut. `free` says the cells a row with the segments it is given leaves.
pub(super) fn cut_note<'a>(
    segments: &mut [Segment<'a>; SEGMENTS],
    plain: Face,
    free: impl Fn(&[Segment<'a>]) -> usize,
) {
    let note = std::mem::replace(&mut segments[NOTE_AT].spans, blank(plain));
    if note.iter().all(|span| span.text.is_empty()) {
        return;
    }
    // With a cell in its place, so that what parts it from the others counts.
    segments[NOTE_AT].spans[0] = Span {
        text: CUT,
        face: plain,
    };
    let room = free(segments) + cells_of(CUT);
    segments[NOTE_AT].spans = if room >= 2 {
        cut(&note, room, plain)
    } else {
        blank(plain)
    };
}

/// `note`'s spans cut at their end to `room` cells, [`CUT`] last, a cluster whole.
fn cut<'a>(
    note: &[Span<'a>; SEGMENT_SPANS],
    room: usize,
    plain: Face,
) -> [Span<'a>; SEGMENT_SPANS] {
    let mut left = room - 1;
    let mut spans = blank(plain);
    for (at, span) in note.iter().enumerate() {
        let cells = cells_of(span.text);
        if cells <= left {
            spans[at] = again(span);
            left -= cells;
            continue;
        }
        let end = (text_clusters(span.text, 0))
            .take_while(|cluster| cluster.column + cluster.cells <= left)
            .last()
            .map_or(0, |cluster| cluster.offset + cluster.text.len());
        spans[at] = Span {
            text: &span.text[..end],
            face: span.face,
        };
        spans[(at + 1).min(SEGMENT_SPANS - 1)] = Span {
            text: CUT,
            face: plain,
        };
        break;
    }
    spans
}
