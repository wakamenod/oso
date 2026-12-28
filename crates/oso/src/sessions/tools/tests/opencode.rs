//! What a question says of a session on opencode (ADR 0341).
//!
//! Must not depend on: the app or threads; a question is a plain function over text.

use super::super::{on_opencode, resume_question};

/// The question of a resume on opencode says so, and whose rules hold there where they are not oso's.
#[test]
fn a_resume_on_opencode_says_so_and_whose_rules_hold() {
    let question = || resume_question("fix-login", "api", "/r");
    assert_eq!(
        on_opencode(question(), false),
        "let session \"fix-login\" resume session \"api\" in \"/r\"? It runs on opencode."
    );
    assert_eq!(
        on_opencode(question(), true),
        "let session \"fix-login\" resume session \"api\" in \"/r\"? It runs on opencode. It runs under \
         opencode's own rules."
    );
}
