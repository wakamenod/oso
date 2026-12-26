//! A done word in the selected window's header under toasts (ADR 0301, ADR 0314, as amended):
//! dim, left of the right group, a blank before it and the gap after it, where the blanks between
//! the groups hold it; or else in place of the project and the space, where that holds it. It
//! never takes the place of the warnings, the pill, the counts, the position or a waiting
//! agent. Where neither holds it, a toast shows it, as other messages.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use oso_core::editor::{Editor, Status};
use oso_core::minibuffer::cells_of;
use oso_render::{Face, Span};

use super::super::Looks;
use super::{
    AT_BETWEEN, BLANKS, GAP, GROUPS, HEADER_SPANS, PageShown, SEGMENTS, Segment, UpdateShown,
    blank, has_header, header, icon, right_cells,
};

/// What a done word is drawn in: dim, as the mode is.
const FACE: Face = Face::Prompt;

/// The group of the right group's segments that says where the window belongs, the project and
/// the space (ADR 0326), whose place a done word takes where the blanks do not hold it.
const BELONGS: u8 = 2;

/// Where a done word goes in a header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Room<'a> {
    /// In the blanks between the groups.
    Between(&'a str),
    /// In place of where the window belongs.
    InPlace,
}

/// The done word `status`' header shows, if `done` lets one show: the echo line's, while it is
/// one and the window is selected.
pub(super) fn word(status: &Status, done: bool) -> Option<&str> {
    (done && status.selected && status.echo_is_done()).then_some(&status.echo[..])
}

/// Where `word` goes in a header whose right group is `segments`, with `blanks` cells for that
/// group and the blanks before it, if anywhere: [`Room::InPlace`] puts it in `segments`.
pub(super) fn make_room<'a>(
    segments: &mut [Segment<'a>; SEGMENTS],
    word: Option<&'a str>,
    blanks: usize,
    plain: Face,
) -> Option<Room<'a>> {
    let word = word?;
    let free = |segments: &[Segment<'a>]| blanks.saturating_sub(right_cells(segments));
    // A blank before it, besides the pill's, and the gap after it.
    if free(segments) >= cells_of(word) + 1 + GAP.len() {
        return Some(Room::Between(word));
    }
    let mut kept: [Option<[Span<'a>; 4]>; SEGMENTS] = std::array::from_fn(|_| None);
    let mut first = true;
    for ((segment, group), kept) in segments.iter_mut().zip(GROUPS).zip(&mut kept) {
        if group != BELONGS {
            continue;
        }
        let mut spans = blank(plain);
        if std::mem::take(&mut first) {
            spans[0] = Span {
                text: word,
                face: FACE,
            };
        }
        *kept = Some(std::mem::replace(&mut segment.spans, spans));
    }
    // Two blanks at least between the groups, as ever.
    if free(segments) >= 1 {
        return Some(Room::InPlace);
    }
    for (segment, kept) in segments.iter_mut().zip(kept) {
        if let Some(spans) = kept {
            segment.spans = spans;
        }
    }
    None
}

/// Fills the `between` blanks of `spans` between the groups, with the done word at their end
/// where `room` puts it there, the gap after it. Returns the blanks left before it, for the
/// hairline.
pub(super) fn fill_between<'a>(
    spans: &mut [Span<'a>; HEADER_SPANS],
    between: usize,
    room: Option<Room<'a>>,
    plain: Face,
) -> usize {
    let span = |text, face| Span { text, face };
    let Some(Room::Between(word)) = room else {
        spans[AT_BETWEEN] = span(&BLANKS[..between.min(BLANKS.len())], plain);
        return between;
    };
    let before = between.saturating_sub(cells_of(word) + GAP.len());
    spans[AT_BETWEEN - 2] = span(&BLANKS[..before.min(BLANKS.len())], plain);
    spans[AT_BETWEEN - 1] = span(word, FACE);
    spans[AT_BETWEEN] = span(GAP, plain);
    before
}

/// Whether a done word may show in a header in a frame drawn with `looks`: under toasts, until
/// its while is over, and while no buffer float holds the keys, where a toast shows it.
pub(in crate::app::draw) fn may_show(editor: &Editor, looks: Looks) -> bool {
    looks.toasts && !looks.done_over && editor.buffer_float_layout().is_none()
}

/// Whether the selected tiled window's header shows `status`' done word in a frame drawn with
/// `looks`, with its review's key and an update's progress, so no toast does: not on a web page, whose header says other
/// things, nor in a window with no header.
pub(in crate::app::draw) fn says_done(
    editor: &Editor,
    status: &Status,
    (help, update): (Option<&str>, Option<&UpdateShown>),
    looks: Looks,
) -> bool {
    if !status.echo_is_done() || !may_show(editor, looks) {
        return false;
    }
    let id = editor.tiled().0.id();
    let windows = editor.frame().windows();
    let Some(window) = windows.iter().find(|(window, _)| *window == id) else {
        return false;
    };
    // As wide as it is drawn: a centred transcript's is over its text (ADR 0327, as amended).
    let place = icon::Place::of(editor, window, !looks.marks_as_text);
    let columns = place.regions.header.columns;
    has_header(&place.regions)
        && PageShown::in_window(editor, id).is_none()
        && header(
            status,
            (help, true, update),
            (columns, place.larger, place.icon),
        )
        .says_done
}
