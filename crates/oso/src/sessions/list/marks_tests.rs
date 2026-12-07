//! Each state's mark and its face in `*Spaces*` and a session switch's rows (ADR 0131, as
//! amended): one face a state, by what it means.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data.

use oso_core::syntax::Highlight;

use super::marks::{face, mark, mark_face};
use super::tests::ASK;
use crate::sessions::state::State;

/// Each state's mark has a face of its own, by what the state means (ADR 0131, as amended), and
/// the mark alone, as a session switch's row has it, says that face.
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
    let faces = states.map(face);
    assert_eq!(
        faces,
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
    for (state, face) in states.into_iter().zip(faces) {
        assert_eq!(mark_face(mark(state)), Some(face), "{state:?}");
    }
}
