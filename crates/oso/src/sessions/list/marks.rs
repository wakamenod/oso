//! The marks of sessions' states and the faces they are drawn in (ADR 0121, Q5; ADR 0131,
//! Q5): one taxonomy for `*Spaces*`, the modeline's marks and the session switches' rows
//! (ADR 0136, as amended), each state with one mark and one face.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, glyphs and faces out.

use oso_core::syntax::Highlight;

use crate::sessions::state::State;

/// A state's mark (ADR 0121, Q5): glyphs only, no faces.
pub fn mark(state: State) -> char {
    match state {
        State::NeedsInput(_) => '⚠',
        State::Failed => '✗',
        State::Working => '▶',
        State::ReadyForReview => '◆',
        State::Done => '●',
        State::Idle => '○',
        State::Stopped => '■',
    }
}

/// What `mark` is drawn as where it stands for its state alone, as in the session switches'
/// rows (ADR 0136, as amended): its state's [`face`]. `None` for a character no state is
/// marked with.
pub fn mark_face(mark: char) -> Option<Highlight> {
    match mark {
        '⚠' | '✗' => Some(Highlight::SessionAlert),
        '▶' => Some(Highlight::SessionWorking),
        '◆' | '●' => Some(Highlight::SessionDone),
        '○' | '■' => Some(Highlight::SessionQuiet),
        _ => None,
    }
}

/// What a state's mark is drawn as (ADR 0131, Q5): the person's attention, work under way,
/// work to look at, or nothing to do.
pub fn face(state: State) -> Highlight {
    match state {
        State::NeedsInput(_) | State::Failed => Highlight::SessionAlert,
        State::Working => Highlight::SessionWorking,
        State::ReadyForReview | State::Done => Highlight::SessionDone,
        State::Idle | State::Stopped => Highlight::SessionQuiet,
    }
}
