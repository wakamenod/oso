//! `space_close`'s rules (ADR 0219): which of a space's sessions keep it open when an agent
//! closes it, and what is said. An agent's close asks no one, as the person's `space-reopen`
//! undoes it, so it holds a session that runs to `session_archive`'s rule for a stop (ADR
//! 0179): settled on screen, and idle by Claude Code's registry, read off the UI thread.
//!
//! Must not depend on: `app`, threads or the disk.

use super::archive::NotIdle;
use super::quoted;

/// How a running session of the space stands, for an agent's close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Its screen says idle, done or ready for review, and its process is `pid`: Claude
    /// Code's registry is read for it next.
    Settled { pid: u32 },
    /// It works, needs input, or was not judged yet.
    Busy,
    /// Its terminal's input box holds text: the person's draft, which a stop would lose.
    Drafting,
    /// Its terminal's view is scrolled back, so its input box cannot be read (ADR 0248).
    ScrolledBack,
    /// Its `claude` is being started.
    Starting,
    /// oso hung it up already, and it has not ended yet.
    Stopping,
    /// oso does not know its process, so its registry entry cannot be read.
    NoProcess,
}

/// Why a settled session whose terminal is scrolled back keeps its space open, or its
/// worktree: the view shows its history, not its input box, so a draft there cannot be read
/// (ADR 0248). The person scrolls it to the bottom.
pub const SCROLLED_BACK: &str = "is scrolled back, so oso cannot read its input box";

/// Why session `name`, standing as `standing`, keeps `space` open, if it does.
pub fn keeps_open(name: &str, space: &str, standing: Standing) -> Option<String> {
    let (name, space) = (quoted(name), quoted(space));
    let why = match standing {
        Standing::Settled { .. } => return None,
        Standing::Busy => format!("session {name} of space {space} is working or needs input"),
        Standing::Drafting => format!("session {name} of space {space} has text in its input box"),
        Standing::ScrolledBack => format!("session {name} of space {space} {SCROLLED_BACK}"),
        Standing::Starting => format!("session {name} of space {space} is starting"),
        Standing::Stopping => format!("session {name} of space {space} is being stopped"),
        Standing::NoProcess => format!("oso does not know the process of session {name}"),
    };
    Some(format!("{why}; the space stays open"))
}

/// Why session `name`, whose registry entry says `not`, keeps `space` open.
pub fn registry_keeps_open(name: &str, space: &str, not: NotIdle) -> String {
    format!(
        "session {} of space {}: {}; the space stays open",
        quoted(name),
        quoted(space),
        not.why()
    )
}

/// What the echo area says of a space agent `caller` closed, `after` its own turn ended, and of
/// the `pages` only it had, which closed with it (ADR 0253).
pub fn closed_said(caller: &str, space: &str, after: bool, pages: usize) -> String {
    let when = if after { " after its turn" } else { "" };
    format!(
        "session {} closed space {}{when}{}; space-reopen opens it again",
        quoted(caller),
        quoted(space),
        pages_said(pages)
    )
}

/// What a space's close adds of the web pages it closed, `pages`, those only it had
/// (ADR 0253): nothing for none.
pub fn pages_said(pages: usize) -> String {
    match pages {
        0 => String::new(),
        1 => "; 1 web page only it had is closed".to_owned(),
        n => format!("; {n} web pages only it had are closed"),
    }
}

/// What the echo area says when agent `caller`, a session of `space`, asks to close it: it
/// closes once the caller's turn ends.
pub fn close_waits_said(caller: &str, space: &str) -> String {
    format!(
        "session {} closes space {} once its turn ends",
        quoted(caller),
        quoted(space)
    )
}

/// What the echo area says of agent `caller`'s close of `space` that waited for its turn and
/// was dropped, `why`.
pub fn close_dropped_said(caller: &str, space: &str, why: &str) -> String {
    format!(
        "session {}'s close of space {} was dropped: {why}",
        quoted(caller),
        quoted(space)
    )
}

/// What a close that waits for the caller's turn tells the agent.
pub const WAITS_NOTE: &str = "The space closes once this turn of yours ends: end your turn now. \
     Then every session of the space, yours too, is checked again as now and stopped with the \
     space; one that works then, or a background shell still running in yours or another, keeps \
     it open, and the echo area says so. The close is dropped if your turn has not ended within \
     10 minutes, if your session stops or leaves the space first, if the person turns the agent \
     channel off, or if oso restarts.";

#[cfg(test)]
mod tests;
