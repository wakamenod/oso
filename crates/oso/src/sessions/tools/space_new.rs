//! The rules of an agent's `space_new` (ADR 0265): its row of the table, whether one more space
//! may be made, its limits, and what the person's question, `?` and the echo area say.
//!
//! Must not depend on: the app or threads; the rules are plain data and functions.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use oso_core::command::Reach;

use super::{Asks, Tool, quoted};
use crate::sessions::driver::Driver;
use crate::sessions::identity::SessionId;

/// Any hosted session makes a space over a repository's main checkout, as the person's
/// `space-new` does, behind what the person does: asked as `space_add_repo` is, and its
/// orchestrator starts as a session the caller started (ADR 0265).
pub const TOOL: Tool = Tool {
    name: "space_new",
    reach: Reach::Change,
    asks: Asks::UnlessAllowed,
    destructive: false,
    outside: false,
    starts: true,
};

/// The most spaces one caller makes in any [`WINDOW`] (Q4).
pub const SPACES_AN_HOUR: usize = 2;
/// The window [`SPACES_AN_HOUR`] counts in.
pub const WINDOW: Duration = Duration::from_secs(60 * 60);
/// The most open spaces made by agents (Q4).
pub const MOST_OPEN: usize = 4;

/// What `?` shows of a new space, after the question and the description.
pub const DETAILS: &str = "The space is made behind what you do: the space in front and its \
windows stay. Its orchestrator, a new claude, starts in the space's own directory, with the \
repository to read once oso trusts it, and is told the description above as this session's \
words, not yours. It may start workers in the repository's worktrees, asking you first unless \
your config.toml lets it, and it asks for every one when this space goes without asking. One \
oso does not trust stays restricted until you trust it with trust-project. space-close closes \
the space.";

/// How one more space stands against the limits.
#[derive(Clone, Copy, Debug, Default)]
pub struct Room {
    /// The open spaces agents made.
    pub open_made: usize,
    /// When the caller's oldest space of the window leaves it, if it made [`SPACES_AN_HOUR`].
    pub wait: Option<Duration>,
    /// As many spaces are kept as the file keeps.
    pub full: bool,
}

/// When each session made its spaces of the last [`WINDOW`], oldest first; at most
/// [`SPACES_AN_HOUR`] each. Memory only: a restart forgets it.
#[derive(Debug, Default)]
pub struct Made {
    by: HashMap<SessionId, VecDeque<Instant>>,
}

/// The sessions whose spaces are kept before those with none in the window go.
const MAX_MAKERS: usize = 256;

impl Made {
    /// How long `session` waits at `now` before it may make one more, if it must.
    pub fn wait(&self, session: &SessionId, now: Instant) -> Option<Duration> {
        let made = self.by.get(session)?;
        let within: Vec<&Instant> = (made.iter())
            .filter(|at| now.saturating_duration_since(**at) < WINDOW)
            .collect();
        if within.len() < SPACES_AN_HOUR {
            return None;
        }
        let oldest = within.first()?;
        Some(WINDOW.saturating_sub(now.saturating_duration_since(**oldest)))
    }

    /// `session` made a space at `now`.
    pub fn made(&mut self, session: &SessionId, now: Instant) {
        let within = |at: &Instant| now.saturating_duration_since(*at) < WINDOW;
        if self.by.len() >= MAX_MAKERS && !self.by.contains_key(session) {
            self.by.retain(|_, made| made.back().is_some_and(within));
        }
        let made = self.by.entry(session.clone()).or_default();
        while made.front().is_some_and(|at| !within(at)) || made.len() >= SPACES_AN_HOUR {
            made.pop_front();
        }
        made.push_back(now);
    }
}

/// Whether one more space may be made, or why not.
///
/// # Errors
///
/// Why not, for the agent.
pub fn makeable(making: Room) -> Result<(), String> {
    if making.full {
        return Err("oso keeps no more spaces; the person closes or removes one first".into());
    }
    if making.open_made >= MOST_OPEN {
        return Err(format!(
            "{MOST_OPEN} spaces agents made are open; one must be closed first"
        ));
    }
    if let Some(wait) = making.wait {
        let minutes = wait.as_secs().div_ceil(60).max(1);
        return Err(format!(
            "this session made {SPACES_AN_HOUR} spaces in the last hour; wait {minutes} min and \
             try again; do not make one another way meanwhile"
        ));
    }
    Ok(())
}

/// Whether `description` may be a space's description: something left once cleaned, and no
/// control or invisible character, which the cleaning would drop unseen.
///
/// # Errors
///
/// Why not, for the agent.
pub fn description_ok(description: &str) -> Result<(), &'static str> {
    if description.trim().is_empty() {
        return Err("the description is blank");
    }
    let plain = |c: char| c == ' ' || crate::sessions::spaces::stored::is_plain(c);
    if !description.chars().all(plain) {
        return Err("the description holds a control or invisible character, or a line break");
    }
    Ok(())
}

/// The question of `space_new`: `caller` makes space `space` over the repository at `path`;
/// one oso does not trust says it joins restricted.
pub fn new_space_question(caller: &str, space: &str, path: &str, trusted: bool) -> String {
    let restricted = if trusted {
        ""
    } else {
        " oso does not trust it: it joins restricted, with no worktrees, workers or --add-dir \
         until you trust it."
    };
    format!(
        "let session {} make space {} over repository {} and start its orchestrator there?\
         {restricted}",
        quoted(caller),
        quoted(space),
        quoted(path)
    )
}

/// What the echo area says once `caller` made `space` over `path`, `unasked` when it went
/// with no question.
pub fn new_space_said(caller: &str, space: &str, path: &str, unasked: bool) -> String {
    let how = if unasked { ", without asking" } else { "" };
    format!(
        "session {} made space {} over repository {}{how}; its orchestrator starts",
        quoted(caller),
        quoted(space),
        quoted(path)
    )
}

/// What the reply tells the agent once the space's orchestrator started.
pub fn made_note(orchestrator: &str, driver: Driver, trusted: bool) -> String {
    let tool = match driver {
        Driver::Claude => "SendMessage",
        Driver::Opencode => "session_message",
    };
    let trust = if trusted {
        ""
    } else {
        " oso does not trust the repository yet: the orchestrator cannot read it or start \
         workers there until the person trusts it with trust-project."
    };
    format!(
        "Hand the work over with {tool} to {orchestrator}: it was told the description as \
         your words, and weighs your messages as a worker's. The person sees the space in \
         *Spaces* and enters it when they choose.{trust}"
    )
}

#[cfg(test)]
mod tests;
