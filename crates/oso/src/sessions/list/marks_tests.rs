//! Each state's mark and its face in `*Spaces*` and a session switch's rows (ADR 0131, as
//! amended): one face a state, by what it means.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data.

use oso_core::syntax::Highlight;

use super::marks::{loud, mark, mark_face, rolled};
use super::tests::ASK;
use crate::sessions::state::State;

/// Each state's mark alone, as a session switch's row has it, says a face of its own, by what
/// the state means (ADR 0131, as amended).
#[test]
fn each_state_has_a_face_of_its_own_and_its_mark_alone_says_it() {
    let states = [
        ASK,
        State::Failed,
        State::Working,
        State::ReadyForReview,
        State::Done,
        State::Idle,
        State::Stopped,
    ];
    assert_eq!(
        states.map(|state| mark_face(mark(state)).unwrap()),
        [
            Highlight::SessionAlert,
            Highlight::SessionFailed,
            Highlight::SessionWorking,
            Highlight::SessionReview,
            Highlight::SessionDone,
            Highlight::SessionIdle,
            Highlight::SessionQuiet,
        ]
    );
    // A row of `*Spaces*` leaves only idle and stopped quiet; a heading's right edge colours
    // only what waits, failed or works (ADR 0140, as amended).
    let quiet = Some(Highlight::SessionQuiet);
    assert_eq!(
        states.map(loud),
        [
            Some(Highlight::SessionAlert),
            Some(Highlight::SessionFailed),
            Some(Highlight::SessionWorking),
            Some(Highlight::SessionReview),
            Some(Highlight::SessionDone),
            quiet,
            quiet,
        ]
    );
    assert_eq!(
        states.map(rolled),
        [
            Some(Highlight::SessionAlert),
            Some(Highlight::SessionFailed),
            Some(Highlight::SessionWorking),
            None,
            None,
            quiet,
            quiet,
        ]
    );
    // A failed turn's session looks as a failed one's.
    let (turn, ended) = (State::TurnFailed, State::Failed);
    assert_eq!(
        (mark(turn), loud(turn), rolled(turn)),
        (mark(ended), loud(ended), rolled(ended))
    );
}
