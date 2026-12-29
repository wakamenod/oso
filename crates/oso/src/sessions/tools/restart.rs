//! `restart`'s rules (ADR 0230): whether an agent's restart of oso is refused, asks the person
//! or goes without asking, and what the question, the echo area and the reply say. The restart
//! itself is `oso-restart`'s (ADR 0133), with its refusals, its checks of the binary and what
//! it carries: [`decide`] takes them from a [`Host`], which the app is and a test fakes.
//!
//! Must not depend on: `app`, threads or the disk.

use oso_core::command::Reach;

use super::{Asks, QUESTION_WAITS, Tool, quoted};
use crate::sessions::identity::Origin;

/// The tool: hosted sessions only, asking unless the person's configuration lets the caller
/// restart without asking.
pub const TOOL: Tool = Tool {
    name: "restart",
    reach: Reach::Change,
    asks: Asks::UnlessRestartsAllowed,
    destructive: false,
    outside: false,
    starts: false,
};

/// What the reply's note tells the agent.
pub const NOTE: &str = "oso restarts once nothing holds it, as oso-restart does: a native \
     session's turn (yours too), git, or a file operation; end your turn now. This connection \
     then closes and your next call reaches the new oso. If the restart is refused or fails \
     after this reply, oso stays, says why in its echo area, and your next call reaches it \
     again.";

/// What `?` shows of the question.
pub const DETAILS: &str = "oso starts the build installed in its place, once that file and \
     every directory above it can be changed by no one but you and root, and hands it the \
     buffers, the windows, the kill ring, the histories and every terminal and session, as \
     oso-restart does. Native sessions stop and resume in the new oso. If the new oso does not \
     take over, everything stays here. While a native session has a turn under way, or git or \
     a file operation runs, the restart waits; C-g cancels it then.";

/// Whether a restart may go without asking.
#[derive(Clone, Copy, Debug)]
pub struct Standing<'a> {
    /// `[sessions] agents_restart_without_asking` at oso's start, and no `agent-restarts-ask`
    /// since.
    pub allowed: bool,
    /// How the calling session started.
    pub caller: Origin,
    /// A file other than the one this instance came from is in its binary's place.
    pub new_binary: bool,
    /// The settings that apply only from a start and widen what agents may do, that the
    /// restart would apply otherwise than this instance did, as `config.toml` spells them.
    pub changed: &'a [String],
    /// git's runs and native sessions' background work, which the restart would end, named:
    /// "git's run in *magit: x*, and background work in *claude: a*".
    pub ending: Option<&'a str>,
    /// What the restart would not keep, said whole (ADR 0374): "1 output that may hold a secret in
    /// *claude: a* is not kept". Only a question that is asked anyway says it.
    pub left: Option<&'a str>,
}

/// How an agent's restart goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goes {
    /// It asks the person.
    Asks,
    /// It goes without asking.
    Unasked,
    /// It is refused: it would go without asking, but would end work no one agreed to end.
    Refused,
}

/// How a restart from `standing` goes: without asking only as the person's configuration
/// allows, from a session the person started, into a new build, with no launch-only setting
/// changed; else it asks (ADR 0230). One that would go without asking, but would end git's
/// runs or background work, is refused rather than asked, as it would have gone unasked.
pub fn goes(standing: &Standing<'_>) -> Goes {
    let unasked = standing.allowed
        && standing.caller.by_the_person()
        && standing.new_binary
        && standing.changed.is_empty();
    match (unasked, standing.ending) {
        (false, _) => Goes::Asks,
        (true, None) => Goes::Unasked,
        (true, Some(_)) => Goes::Refused,
    }
}

/// The question: `caller` restarts oso, into a new build or the same one, ending what
/// `standing.ending` names, not keeping what `standing.left` says and applying what
/// `standing.changed` does.
pub fn question(caller: &str, standing: &Standing<'_>) -> String {
    let into = if standing.new_binary {
        "into the build installed in its place"
    } else {
        "with no new build installed"
    };
    let mut said = format!("let session {} restart oso {into}?", quoted(caller));
    if let Some(ending) = standing.ending {
        said.push_str(&format!(" It ends {ending}."));
    }
    if let Some(left) = standing.left {
        said.push_str(&format!(" {left}."));
    }
    if !standing.changed.is_empty() {
        said.push_str(&format!(
            " It applies config.toml's {}.",
            standing.changed.join(", ")
        ));
    }
    said
}

/// What a restart finds of oso when it is judged: the app gives it, a test fakes it.
pub trait Host {
    /// Why `oso-restart` would refuse to begin now, if it would, in its own words.
    fn refused(&self) -> Option<String>;
    /// What the restart would end that `oso-restart` asks about, named.
    fn would_end(&self) -> Option<String>;
    /// What the restart would not keep, as `oso-restart`'s question says it.
    fn would_leave(&self) -> Option<String>;
    /// Why the person is busy, if they are: a change an agent makes waits then.
    fn busy(&self) -> Option<String>;
    /// Whether another agent's question waits for the person.
    fn question_waits(&self) -> bool;
}

/// What the look at the installed binary and the configuration found.
#[derive(Clone, Copy, Debug)]
pub struct Found<'a> {
    /// Why `oso-restart` would refuse the binary, if it would.
    pub binary_refused: Option<&'a str>,
    /// A file other than the one this instance came from is in its place.
    pub new_binary: bool,
    /// The launch-only settings a start would apply otherwise, as `config.toml` spells them.
    pub changed: &'a [String],
}

/// What becomes of an agent's restart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// It is refused, saying why.
    Refused(String),
    /// The person is asked this.
    Asks(String),
    /// It goes without asking.
    Unasked,
}

/// What becomes of `caller`'s restart, a session that started as `origin`, with agents'
/// restarts `allowed` without asking, once `found` is known: every refusal of the host's, in its
/// own words, then the rules of [`goes`].
pub fn decide(
    host: &impl Host,
    (caller, origin): (&str, Origin),
    allowed: bool,
    found: Found<'_>,
) -> Decision {
    if let Some(why) = found.binary_refused {
        return Decision::Refused(format!("oso-restart would refuse it: {why}"));
    }
    if let Some(why) = host.refused() {
        return Decision::Refused(why);
    }
    let (ending, left) = (host.would_end(), host.would_leave());
    let standing = Standing {
        allowed,
        caller: origin,
        new_binary: found.new_binary,
        changed: found.changed,
        ending: ending.as_deref(),
        left: left.as_deref(),
    };
    match goes(&standing) {
        Goes::Refused => Decision::Refused(ending_refused(ending.as_deref().unwrap_or_default())),
        Goes::Unasked => host.busy().map_or(Decision::Unasked, Decision::Refused),
        Goes::Asks if host.question_waits() => Decision::Refused(QUESTION_WAITS.into()),
        Goes::Asks => Decision::Asks(question(caller, &standing)),
    }
}

/// What the call is refused with when it would go without asking but would end `ending`.
pub fn ending_refused(ending: &str) -> String {
    format!(
        "the restart would end {ending}, and one without asking ends nothing no one agreed to: \
         call again once it has ended"
    )
}

/// What the echo area says once the restart is agreed to, or goes `unasked`.
pub fn said(caller: &str, unasked: bool) -> String {
    let how = if unasked {
        ", without asking (agent-restarts-ask stops that)"
    } else {
        ""
    };
    format!(
        "session {} restarts oso once nothing holds it{how}; C-g cancels",
        quoted(caller)
    )
}

/// What the new instance says of the restart session `by` asked for.
pub fn restarted_said(by: &str) -> String {
    format!("Agent: restarted at session {}'s request", quoted(by))
}

#[cfg(test)]
mod tests;
