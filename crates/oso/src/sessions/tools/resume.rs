//! What an orchestrator's `session_resume` may resume, and what it says of one it brings back
//! from the archive (ADR 0153, "Archived sessions, as amended").
//!
//! Must not depend on: the app or threads; the rules are plain data and functions.

use super::quoted;

/// What `session_resume` knows of the session it would resume (ADR 0153).
#[derive(Clone, Copy, Debug, Default)]
pub struct Resumable {
    /// It is the calling session.
    pub caller: bool,
    /// Its `claude` runs, or is being started.
    pub runs: bool,
    /// It is archived, by whoever: the record does not say who archived it.
    pub archived: bool,
    /// A session that is not archived has its name now.
    pub name_taken: bool,
    /// It is an orchestrator of the space, current or earlier: the person's to resume.
    pub orchestrator: bool,
    /// Its buffer is there, which the resume runs in again; an archived one gets a new one.
    pub buffer: bool,
}

/// Whether an orchestrator's `session_resume` may resume a session of its space, or why not:
/// only a stopped or failed one that is no orchestrator and still has its buffer, and never
/// the caller (ADR 0153). An archived one is brought back, in a new buffer if its own closed,
/// unless another session has its name now.
///
/// # Errors
///
/// Why it is refused, for the agent.
pub fn resumable(session: Resumable) -> Result<(), &'static str> {
    if session.caller {
        return Err("that is your own session");
    }
    if session.runs {
        return Err("that session runs already");
    }
    if session.orchestrator {
        return Err("that is an orchestrator of your space; only the person resumes it");
    }
    if session.archived && session.name_taken {
        return Err(
            "that session is archived, and another session has its name now: rename one of them first",
        );
    }
    if !session.buffer && !session.archived {
        return Err("that session's buffer is gone; only the person resumes it");
    }
    Ok(())
}

/// The question of a `session_resume` that brings back an archived session.
pub fn bring_back_question(caller: &str, name: &str, directory: &str) -> String {
    format!(
        "let session {} bring back archived session {} and resume it in {}?",
        quoted(caller),
        quoted(name),
        quoted(directory)
    )
}

/// `question`, a `session_resume`'s, of a session on opencode; `own` where opencode's own rules decide what it
/// asks, by the person's setting (ADR 0341, step 9.3).
pub fn on_opencode(question: String, own: bool) -> String {
    let own = if own {
        " It runs under opencode's own rules."
    } else {
        ""
    };
    format!("{question} It runs on opencode.{own}")
}

/// What the echo area says once a `session_resume` brought an archived session back, with or
/// without asking.
pub fn brought_back(caller: &str, name: &str, directory: &str, unasked: bool) -> String {
    format!(
        "session {} brought back archived session {} and is resuming it in {}{}",
        quoted(caller),
        quoted(name),
        quoted(directory),
        if unasked { ", without asking" } else { "" }
    )
}
