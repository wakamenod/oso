//! The marks of sessions' states and the faces they are drawn in (ADR 0121, Q5; ADR 0131,
//! Q5, as amended): one taxonomy for `*Spaces*`, the modeline's marks and the session switches'
//! rows (ADR 0136, as amended), each state with one mark. `*Spaces*` colours fewer of them than
//! the switches do (ADR 0140, "A calm pane, as amended").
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

/// What a state's mark is drawn as in `*Spaces*` (ADR 0140, "A calm pane, as amended"): in a
/// colour only where a session waits for the person, failed or works; quiet where nothing asks
/// for a look; else, `None`, in the text's colour.
pub(super) fn loud(state: State) -> Option<Highlight> {
    match state {
        State::NeedsInput(_) => Some(Highlight::SessionAlert),
        State::Failed => Some(Highlight::SessionFailed),
        State::Working => Some(Highlight::SessionWorking),
        State::ReadyForReview | State::Done => None,
        State::Idle | State::Stopped => Some(Highlight::SessionQuiet),
    }
}
