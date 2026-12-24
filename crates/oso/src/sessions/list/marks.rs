//! The marks of sessions' states and the faces they are drawn in (ADR 0121, Q5; ADR 0131,
//! Q5, as amended): one taxonomy for `*Spaces*`, the modeline's marks and the session switches'
//! rows (ADR 0136, as amended), each state with one mark. `*Spaces*` colours fewer of them than
//! the switches do (ADR 0140, "A calm pane, as amended").
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, glyphs and faces out.

use std::ops::Range;

use oso_core::syntax::Highlight;

use crate::sessions::state::State;

/// A state's mark (ADR 0121, Q5): glyphs only, no faces.
pub fn mark(state: State) -> char {
    match state {
        State::NeedsInput(_) => '⚠',
        State::Failed | State::TurnFailed => '✗',
        State::Working => '▶',
        State::ReadyForReview => '◆',
        State::Done => '●',
        State::Idle => '○',
        State::Stopped => '■',
    }
}

/// The mark of the row that starts a new session in the float `claude` opens, beside the
/// sessions' marks (ADR 0333). No state is marked with it: it is drawn as text.
pub const NEW_MARK: char = '+';

/// What `mark` is drawn as where it stands for its state alone, as in the session switches'
/// rows (ADR 0136, as amended): a face of its own for each state, by what it means, but a
/// stopped session's, which is quiet. `None` for a character no state is
/// marked with.
pub fn mark_face(mark: char) -> Option<Highlight> {
    match mark {
        '⚠' => Some(Highlight::SessionAlert),
        '✗' => Some(Highlight::SessionFailed),
        '▶' => Some(Highlight::SessionWorking),
        '◆' => Some(Highlight::SessionReview),
        '●' => Some(Highlight::SessionDone),
        '○' => Some(Highlight::SessionIdle),
        '■' => Some(Highlight::SessionQuiet),
        _ => None,
    }
}

/// What a session's mark is drawn as on its row in `*Spaces*` (ADR 0140, "A calm pane, as
/// amended"): in its state's colour where it waits for the person, failed, works, is to review or
/// is done; quiet where it is idle or stopped.
pub(super) fn loud(state: State) -> Option<Highlight> {
    match state {
        State::ReadyForReview => Some(Highlight::SessionReview),
        State::Done => Some(Highlight::SessionDone),
        _ => rolled(state),
    }
}

/// What a state's mark is drawn as at a heading's right edge, which says what it hides: in a
/// colour only where a session waits for the person, failed or works; quiet where nothing asks
/// for a look; else, `None`, in the text's colour.
pub(super) fn rolled(state: State) -> Option<Highlight> {
    match state {
        State::NeedsInput(_) => Some(Highlight::SessionAlert),
        State::Failed | State::TurnFailed => Some(Highlight::SessionFailed),
        State::Working => Some(Highlight::SessionWorking),
        State::ReadyForReview | State::Done => None,
        State::Idle | State::Stopped => Some(Highlight::SessionQuiet),
    }
}

/// The cells a waiting mark is lit in on the blink's lit beat (ADR 0140, as amended): its own and
/// the space after it, which its image spills into (ADR 0231). The fill and the inverse face
/// both cover them, so that the space is on the mark's ground and the image spills there, as on
/// the other beat, rather than keep to its own cell at the fill's left.
pub(super) const LIT_CELLS: usize = 2;

/// The bytes lit with `mark`, the bytes of a mark of one cell that a space follows: the mark's
/// and those of the space, which is one byte.
pub(super) fn lit_bytes(mark: Range<usize>) -> Range<usize> {
    mark.start..mark.end + LIT_CELLS - 1
}

/// The cells lit of a row whose text is `text` so far and whose mark's bytes end at `mark_end`:
/// the mark's and the space after it, or, where the row `ends` with its text and that keeps no
/// space there, as when the mark is all it shows or a cut's `…` follows it, the mark's alone.
/// The inverse face keeps only what the row does.
pub(super) fn lit_cells(text: &str, mark_end: usize, ends: bool) -> usize {
    let kept = if ends { text.trim_end() } else { text };
    if kept.as_bytes().get(mark_end) == Some(&b' ') {
        LIT_CELLS
    } else {
        1
    }
}
