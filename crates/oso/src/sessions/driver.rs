//! The backends a native session can run on, a driver each (ADR 0341): `claude` reads and
//! writes the lines of Claude Code's `claude -p`, `acp` those of the Agent Client Protocol
//! alone, and `opencode` what is opencode's on top. `event` holds what they all give,
//! `request` what oso asks of them, and `features` what each can do.
//!
//! Must not depend on: `app`, `dispatch`, threads or the UI; plain functions over lines.
//!
//! [`Driver`] says which of them a session runs on. A session's stream reads and writes every
//! line through its [`talk::Talk`], which also holds what a driver remembers between lines, but
//! for a side question's, which `native::side` makes. [`Lines`] is a driver that remembers
//! nothing between them: only its lines are read back from a host's log or a restart's state, so
//! no other driver's can be given there.
//!
//! [`Driver::reads_command`] is the one place that says whether a text would run as a command.
//! Each way text oso composed goes to a session asks there, of the text as it goes in: what the person
//! then makes of a draft and sends is theirs.

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "opencode's sessions start in ADR 0341's step 6")
)]
pub mod acp;
pub mod claude;
pub mod event;
pub mod features;
mod hidden;
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "opencode's sessions start in ADR 0341's step 6")
)]
pub mod opencode;
pub mod request;
pub mod talk;
#[cfg(test)]
mod tests;

/// What Claude Code gives a hook, read (ADR 0352).
pub use claude::wire::hooks;

use claude::wire;
use claude::wire::remote::{Asked, Enable};
use event::Event;
use event::ask::Reply;
use features::Features;
use request::Request;
use serde_json::Value;

/// The driver a session runs on: what makes and reads each of its lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Driver {
    /// Claude Code's `claude -p`.
    #[default]
    Claude,
    /// opencode's `opencode acp`.
    Opencode,
}

/// Which of the processes above a session's bridge is the one oso started (ADR 0341, section 7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Its parent: the agent starts its MCP servers itself.
    Parent,
    /// Its parent's parent: a server of the agent's own starts them.
    Grandparent,
}

/// What a line oso wrote is, as far as a session taken over needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wrote {
    /// A message of the person's.
    Message,
    /// An answer to the agent's request of this id.
    Answer(String),
    /// A request of oso's, by its number.
    Request(u64),
    Other,
}

impl Driver {
    const ALL: [Self; 2] = [Self::Claude, Self::Opencode];

    /// Its name, as a session's record names it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Opencode => "opencode",
        }
    }

    /// The driver `named` says, the value of a session's `driver` as it was read: Claude's where
    /// it says none, and `None` for one this oso does not know, whose session it leaves alone.
    pub fn of(named: Option<&Value>) -> Option<Self> {
        match named {
            None | Some(Value::Null) => Some(Self::Claude),
            Some(name) => Self::named(name.as_str()?),
        }
    }

    /// The driver of this name.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|driver| driver.name() == name)
    }

    /// What it can do.
    pub fn features(self) -> &'static Features {
        match self {
            Self::Claude => &features::CLAUDE,
            Self::Opencode => &features::OPENCODE,
        }
    }

    /// Whether its agent may run a command when it is given `text`, not escaped, as a message.
    pub fn reads_command(self, text: &str) -> bool {
        match self {
            Self::Claude => crate::sessions::send::starts_command(text.chars()),
            Self::Opencode => opencode::lines::reads_command(text),
        }
    }

    /// Why `text`, which oso composed, does not go to its agent as a message, if it does not:
    /// Claude Code takes the escape of `sessions::send` for one, and opencode has none.
    pub fn refuses_composed(self, text: &str) -> Option<&'static str> {
        match self {
            Self::Claude => None,
            Self::Opencode => (self.reads_command(text)).then_some(opencode::lines::MAY_RUN),
        }
    }

    /// Which process above its bridge is the one oso started.
    pub fn bridge(self) -> Place {
        match self {
            Self::Claude => Place::Parent,
            Self::Opencode => Place::Grandparent,
        }
    }

    /// What reads and writes its lines, where it remembers nothing between them.
    pub fn lines(self) -> Option<Lines> {
        match self {
            Self::Claude => Some(Lines::Claude),
            Self::Opencode => None,
        }
    }
}

/// What makes and reads each line of a driver that remembers nothing between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lines {
    /// Claude Code's `claude -p`.
    Claude,
}

impl Lines {
    /// What `line`, one of the agent's, says.
    pub fn parse(self, line: &[u8]) -> Event {
        match self {
            Self::Claude => wire::parse(line),
        }
    }

    /// What `line`, one oso wrote, is.
    #[cfg_attr(not(unix), allow(dead_code, reason = "hosts run on Unix only"))]
    pub fn wrote(self, line: &[u8]) -> Wrote {
        match self {
            Self::Claude => wire::wrote(line),
        }
    }

    /// The text of `line`, a message oso wrote, as the agent's replay of it would say it.
    #[cfg_attr(not(unix), allow(dead_code, reason = "hosts run on Unix only"))]
    pub fn text(self, line: &[u8]) -> Option<String> {
        match self.parse(line) {
            Event::User { message, .. } => message.text,
            _ => None,
        }
    }

    /// The text and the id of `line`, if oso wrote it into the turn under way (ADR 0303).
    #[cfg_attr(not(unix), allow(dead_code, reason = "hosts run on Unix only"))]
    pub fn steered(self, line: &[u8]) -> Option<(String, String)> {
        match self {
            Self::Claude => wire::steered(line),
        }
    }

    /// The line written first, as the process starts, ending in `\n`.
    pub fn first(self) -> String {
        match self {
            Self::Claude => self.request(wire::control::INITIALIZE, Request::Initialize),
        }
    }

    /// Whether `event` is the answer to [`Lines::first`].
    pub fn answers_first(self, event: &Event) -> bool {
        match (self, event) {
            (Self::Claude, Event::Claude(wire::Own::Answer(answer))) => {
                answer.id == Some(wire::control::INITIALIZE)
            }
            _ => false,
        }
    }

    /// The line of the person's message `text`, ending in `\n`.
    pub fn message(self, text: &str) -> String {
        match self {
            Self::Claude => wire::user_message(text),
        }
    }

    /// The line of the person's message `text`, with id `id`, for the turn under way, ending in
    /// `\n`.
    pub fn steer(self, text: &str, id: &str) -> String {
        match self {
            Self::Claude => wire::steering_message(text, id),
        }
    }

    /// The line of oso's request `request`, with id `id`, ending in `\n`.
    pub fn request(self, id: u64, request: Request) -> String {
        match self {
            Self::Claude => wire::control::request(id, request),
        }
    }

    /// The line of the request `asked`, which connects the session to claude.ai as `enable`
    /// says, ending in `\n` (ADR 0181).
    pub fn enable(self, asked: &Asked, enable: &Enable<'_>) -> String {
        match self {
            Self::Claude => wire::control::enable(asked, enable),
        }
    }

    /// The line that answers the agent's request `request_id` with `reply`, ending in `\n`: an
    /// allow is what lets a call run.
    pub fn answer(self, request_id: &str, reply: Reply) -> String {
        match self {
            Self::Claude => wire::permission::answer(request_id, reply),
        }
    }
}
