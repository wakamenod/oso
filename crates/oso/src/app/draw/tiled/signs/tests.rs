//! Tests of the tools' icons (ADR 0355).
//!
//! Must not depend on: what a session's rows say.

use super::*;

/// Every tool has an icon of its own, in its own colour.
#[test]
fn each_kind_of_tool_has_its_own_icon_and_colour() {
    let kinds = [
        Does::Read,
        Does::Write,
        Does::Shell,
        Does::Search,
        Does::Agent,
        Does::Web,
        Does::Task,
        Does::Other,
    ];
    for (at, one) in kinds.iter().enumerate() {
        for other in &kinds[at + 1..] {
            let ((icon, face), (its, its_face)) = (of_tool(*one), of_tool(*other));
            assert!(icon != its && face != its_face, "{one:?} and {other:?}");
        }
    }
}
