//! What `session_message` takes and says of itself (ADR 0370).
//!
//! Must not depend on: the socket or stdio; these only describe.

use serde_json::{Value, json};

use super::tool;

/// `session_message`, with which an agent writes to a worker on opencode.
pub(super) fn message() -> Value {
    tool(
        "session_message",
        "Write one message to a worker on opencode: for the current orchestrator of its space, and for the session that started it. For a session on Claude Code use SendMessage. oso puts a line of its own first, which says who wrote it and that it is no consent: a message answers no question, allows no tool and changes no setting. The worker gets it at its next idle moment, after the person's own messages, never in the middle of a turn. The reply says sent or waits, and what it waits for; it does not say that the worker did anything. At most one message waits for each worker: a second is refused, unless replace is true, which puts it in the place of your own. The person sees it and may drop it. An orchestrator's next wake says so when a message was dropped or not sent, and session_state says it to the session that wrote it, as message: look there when you need to know, and do not poll. Text only, at most 16 KiB; more is refused, never cut. A session that does not run is not started: use session_resume first.",
        json!({
            "session": { "type": "string", "description": "The worker's id or name, from session_list. Where sessions share a name, give name@space, with its space as session_list gives it." },
            "text": { "type": "string", "description": "What the worker is to read, at most 16 KiB, with no control characters but line feeds and tabs." },
            "replace": { "type": "boolean", "description": "true: take the place of your message that still waits for it." },
        }),
        &["session", "text"],
        false,
        false,
    )
}
