//! A native session's request in its conversation (ADR 0182): what a call or a question that
//! waits for the person shows, as text and faces, the line that says its keys, and what of it has
//! been read. A plan's text is `native::plan`'s (ADR 0353).
//!
//! Must not depend on: threads, the stream or the UI; the caller gives what the call says, the
//! widths, what its window shows and the times, and puts the text in the session's buffer.
//!
//! - `input`: what `RET` shows, a call's input as JSON.
//! - `body`: the text under the title, made once, off the UI thread, as a change is compared.
//! - `title`: the words on the title's band, the only text of a block drawn again.
//! - `subagent`: what a block says of the subagent whose call it is.
//! - `line`: the text of the dock that says the keys.
//! - `reading`: what of the body a frame showed, as ranges of its bytes.
//! - `questions`: a call's questions read, their block, and the history of the person's own
//!   answers; `picks` and `float`: their answers as the person picks them, and the text of the
//!   float they are picked in (ADR 0310).

pub mod body;
pub mod float;
pub mod input;
pub mod line;
pub mod picks;
pub mod questions;
pub mod reading;
mod subagent;
mod title;

#[cfg(test)]
pub(crate) mod fuzz_tests;
#[cfg(test)]
pub(crate) mod measure_tests;
#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::time::{Duration, Instant};

#[cfg(test)]
use serde_json::Value;

use self::body::{Count, Hidden};
use self::reading::Reading;
pub use self::subagent::Subagent;
use super::render::Rendered;
use crate::sessions::driver::event::ask::{Choices, Inside, Part};
use crate::sessions::driver::event::call;

/// How long a call's changes may be compared, all of them together, off the UI thread.
pub const COMPARE_WITHIN: Duration = Duration::from_millis(50);

/// Whether a request about `tool` is a call's, by its name, as the orchestrator's rules judge it:
/// neither questions nor a plan, which are shown by blocks of their own and denied unasked if they
/// cannot be read.
pub fn is_call(tool: &str) -> bool {
    !matches!(tool, "AskUserQuestion" | "ExitPlanMode")
}

/// A call that waits for the person, or a question: its block, and what of it was read, which goes
/// with it.
#[derive(Debug)]
pub struct Request {
    pub block: Block,
    pub reading: Reading,
}

impl Request {
    /// `block`, nothing of it read.
    pub fn new(block: Block) -> Self {
        Self {
            reading: Reading::new(&block),
            block,
        }
    }

    /// Whether `y` allows its call, the wait aside: all of the call's block read, its last row in
    /// view. Never questions', which their float alone answers.
    pub fn allows_call(&self) -> bool {
        self.block.is_call() && self.reading.allows()
    }

    /// Whether `C-u y` may ask to allow its call unread, the wait aside: never a question's.
    pub fn may_ask_unread(&self) -> bool {
        self.block.is_call() && self.reading.may_ask()
    }
}

/// What a block asks.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// To run a call, which changes a file or not.
    Call { changes: bool },
    /// This many questions of a call (ADR 0310).
    Questions(usize),
    /// To approve a plan, whose text is no part of the block (ADR 0353), and what `RET` shows of it.
    Plan(Option<Other>),
}

/// How `RET` shows a plan next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Other {
    /// As its text is written.
    Written,
    /// As a reply is drawn.
    Drawn,
}

/// The block of a request that waits: its text under the title, which never changes, and what its
/// title and its line say of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    tool: String,
    kind: Kind,
    count: Option<Count>,
    body: Rendered,
    hidden: Hidden,
    /// It is a subagent's call.
    subagent: bool,
    /// What the call of a script asks for that it is about, if it is about one.
    script: Option<Asks>,
}

/// What a script's call asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asks {
    /// To run, or to change files, as the block's kind says.
    Tool,
    /// To reach a directory outside the project.
    Outside,
}

impl Block {
    /// The block of a call of `tool`, one that is neither a question nor a plan, that does what `does`
    /// says and asks for `parts`, `None` if they cannot be shown. What a change is compared by runs
    /// until `deadline`, past which it is shown as all of the old text, then all of the new: not for
    /// the UI thread.
    pub fn of_call(
        tool: &str,
        does: call::Kind,
        parts: Option<&[Part]>,
        deadline: Instant,
    ) -> Self {
        let inside = parts.and_then(|parts| match parts.first() {
            Some(Part::Inside(inside)) => Some((inside, parts)),
            _ => None,
        });
        if let Some((inside, parts)) = inside {
            return Self::inside(inside, parts, deadline);
        }
        Self::with(tool, does, |name| match parts {
            Some(parts) => body::body(name, parts, deadline),
            None => body::not_shown(name),
        })
    }

    /// The block of a script's call, which asks for `inside` as `parts` say (ADR 0341).
    fn inside(inside: &Inside, parts: &[Part], deadline: Instant) -> Self {
        let (tool, does) = match inside {
            Inside::Runs(tool) => (tool.as_str(), call::Kind::Other),
            Inside::Changes(tool) => (tool.as_str(), call::Kind::Edit),
            Inside::Outside => {
                let block =
                    Self::with("", call::Kind::Other, |_| body::body(None, parts, deadline));
                return Self {
                    tool: "A script".to_owned(),
                    script: Some(Asks::Outside),
                    ..block
                };
            }
        };
        // Any title but the narrowest says these whole.
        let short = matches!(tool, "shell" | "edit" | "webfetch");
        let made = |name: Option<&str>| body::body(name.filter(|_| !short), parts, deadline);
        Self {
            script: Some(Asks::Tool),
            ..Self::with(tool, does, made)
        }
    }

    /// The block of a call of `tool` whose request does not say what would run: only a denial
    /// answers it.
    pub fn ungiven(tool: &str, does: call::Kind) -> Self {
        Self::with(tool, does, body::ungiven)
    }

    /// The block of a call of `tool`, with the body `made` makes under the tool's name, which it is
    /// given if the title does not say it whole.
    fn with(
        tool: &str,
        does: call::Kind,
        made: impl FnOnce(Option<&str>) -> (Rendered, Option<Count>, Hidden),
    ) -> Self {
        let whole = title::whole_name(tool);
        let (body, count, hidden) = made((!title::known(tool)).then_some(whole.as_str()));
        Self {
            tool: title::short(&whole),
            kind: Kind::Call {
                changes: does == call::Kind::Edit,
            },
            count,
            body: body::unended(body),
            hidden,
            subagent: false,
            script: None,
        }
    }

    /// It, as the block of a call of `subagent`'s.
    pub fn of_subagent(mut self, subagent: &Subagent) -> Self {
        self.subagent = true;
        if let Some(mut body) = subagent.task.as_deref().and_then(body::task) {
            let under = body.text.len();
            body.text.push_str(&self.body.text);
            let faces = self.body.faces.into_iter();
            (body.faces)
                .extend(faces.map(|(range, face)| (range.start + under..range.end + under, face)));
            self.body = body;
        }
        self
    }

    /// The block of a call's questions, `asked` (ADR 0310, as amended): its title alone, as their text
    /// is in their float; `None` if they are over [`body::MAX_LINES`], as questions are shown whole or
    /// not asked.
    pub fn questions(asked: &[Choices]) -> Option<Self> {
        body::fits(asked).then(|| Self {
            tool: "Claude".to_owned(),
            kind: Kind::Questions(asked.len()),
            count: None,
            body: Rendered::default(),
            hidden: Hidden::Nothing,
            subagent: false,
            script: None,
        })
    }

    /// It, as `agent` asks it: Claude does, unless this says another.
    pub fn asked_by(&mut self, agent: &str) {
        agent.clone_into(&mut self.tool);
    }

    /// The block of a plan of `lines` lines, which `RET` shows as `other` (ADR 0353): its title alone, as
    /// its text, drawn anew as its window's width changes, is a [`Plan`](super::plan::Plan)'s.
    pub fn plan(lines: usize, other: Option<Other>) -> Self {
        Self {
            tool: "Claude".to_owned(),
            kind: Kind::Plan(other),
            count: Some(Count::Plan(lines)),
            body: Rendered::default(),
            hidden: Hidden::Nothing,
            subagent: false,
            script: None,
        }
    }

    /// `RET` shows the plan as `other` now.
    pub fn set_other(&mut self, other: Option<Other>) {
        if let Kind::Plan(now) = &mut self.kind {
            *now = other;
        }
    }

    /// Whether anything is under its title.
    fn has_body(&self) -> bool {
        matches!(self.kind, Kind::Plan(_)) || !self.body.text.is_empty()
    }

    /// Its text under the title and its faces: what is read and what keeps its place are counted
    /// in its bytes. Its last line has no break, unless it is empty.
    pub fn body(&self) -> &Rendered {
        &self.body
    }

    /// The tool's name as oso's words say it.
    pub fn tool(&self) -> &str {
        &self.tool
    }

    /// How many questions it asks, if it is a call's questions' block.
    pub fn questions_asked(&self) -> Option<usize> {
        match self.kind {
            Kind::Questions(asked) => Some(asked),
            Kind::Call { .. } | Kind::Plan(_) => None,
        }
    }

    /// Whether it is a call's, which `y` allows: no questions' and no plan's.
    pub fn is_call(&self) -> bool {
        matches!(self.kind, Kind::Call { .. })
    }

    /// What of the call it does not show.
    #[cfg(test)]
    pub fn hidden(&self) -> Hidden {
        self.hidden
    }

    /// Its title, one row and no blank one before it, with its line break if it has a body, `width` cells wide, as request `place.0` of
    /// `place.1` that wait.
    pub fn title(&self, place: (usize, usize), width: usize) -> Rendered {
        title::title(self, place, width)
    }

    /// The first row of the questions' float, at the mark of `picks`, cut to `width` cells: the words its
    /// title starts with, what asks and what for (ADR 0353), and where the mark is.
    pub fn titled(&self, picks: &picks::Picks, width: usize) -> String {
        title::titled(self, picks, width)
    }

    /// What it asks, in oso's words after the tool's name.
    fn asks(&self) -> Cow<'static, str> {
        match self.kind {
            Kind::Call { changes } if self.script.is_some() => {
                let outside = self.script == Some(Asks::Outside);
                Cow::Borrowed(match (outside, changes, self.subagent) {
                    (true, _, false) => "asks to reach outside the project",
                    (true, _, true) => "asks to reach outside the project, for a subagent",
                    (false, true, false) => "asks to change a file, in a script",
                    (false, true, true) => "asks to change a file, in a subagent's script",
                    (false, false, false) => "asks to run, in a script",
                    (false, false, true) => "asks to run, in a subagent's script",
                })
            }
            Kind::Call { changes } if self.subagent => Cow::Borrowed(match changes {
                true => "asks to change a file, for a subagent",
                false => "asks to run, for a subagent",
            }),
            Kind::Call { changes: true } => Cow::Borrowed("asks to change a file"),
            Kind::Call { changes: false } => Cow::Borrowed("asks to run"),
            Kind::Plan(_) => Cow::Borrowed("asks to approve a plan"),
            Kind::Questions(0 | 1) => Cow::Borrowed("asks"),
            Kind::Questions(asked) => Cow::Owned(format!("asks {asked} questions")),
        }
    }
}

#[cfg(test)]
impl Block {
    /// The block of a call of `tool` with `input`, as Claude's driver reads them.
    pub fn call(tool: &str, input: Option<&Value>, deadline: Instant) -> Self {
        use crate::sessions::driver::claude::wire::request::about;
        use crate::sessions::driver::event::ask::About;

        let About::Call { kind, parts } = about(tool, input) else {
            panic!("{tool} is no call's");
        };
        Self::of_call(tool, kind, parts.as_deref(), deadline)
    }
}
