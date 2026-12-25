//! What the echo area says of a command that did not do what was asked (ADR 0301, as amended).
//!
//! Must not depend on: `app` or winit.

use oso_core::command::CommandError;
use oso_core::editor::Editor;

/// Says why: only what went wrong looks like an error, as a refusal is an answer.
pub(super) fn say_why(editor: &mut Editor, error: &CommandError) {
    if error.is_failure() {
        editor.error(error.message());
    } else {
        editor.message(error.message());
    }
}
