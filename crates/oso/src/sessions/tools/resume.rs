//! What an orchestrator's `session_resume` may resume (ADR 0153).
//!
//! Must not depend on: the app or threads; the rules are plain data and functions.

/// What `session_resume` knows of the session it would resume (ADR 0153).
#[derive(Clone, Copy, Debug, Default)]
pub struct Resumable {
    /// It is the calling session.
    pub caller: bool,
    /// Its `claude` runs, or is being started.
    pub runs: bool,
    /// The person archived it.
    pub archived: bool,
    /// It is an orchestrator of the space, current or earlier: the person's to resume.
    pub orchestrator: bool,
    /// Its terminal buffer is there, which the resume runs in again.
    pub buffer: bool,
}

/// Whether an orchestrator's `session_resume` may resume a session of its space, or why not:
/// only a stopped or failed one, not archived, that is no orchestrator and still has its
/// buffer, and never the caller (ADR 0153).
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
    if session.archived {
        return Err("that session is archived; only the person resumes it");
    }
    if session.orchestrator {
        return Err("that is an orchestrator of your space; only the person resumes it");
    }
    if !session.buffer {
        return Err("that session's buffer is gone; only the person resumes it");
    }
    Ok(())
}
