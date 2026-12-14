//! A native session's request in its conversation (ADR 0182): what a call or a question that
//! waits for the person shows, as text and faces, the line that says its keys, and what of it has
//! been read. Plans keep their cards until R3.
//!
//! Must not depend on: threads, the stream or the UI; the caller gives what the call says, the
//! widths, what its window shows and the times, and puts the text in the session's buffer.
//!
//! - `input`: what `RET` shows, a call's input as JSON.
//! - `body`: the text under the title, made once, off the UI thread, as a change is compared.
//! - `title`: the words on the title's band, the only text of a block drawn again.
//! - `line`: the text of the dock that says the keys.
//! - `reading`: what of the body was shown long enough, as ranges of its bytes.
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
mod title;

#[cfg(test)]
pub(crate) mod fuzz_tests;
#[cfg(test)]
pub(crate) mod measure_tests;
#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::ops::Range;
use std::time::{Duration, Instant};

use serde_json::Value;

use self::body::{Count, Hidden};
use self::reading::Reading;
use super::render::Rendered;
use super::wire::card::Asked;
use super::wire::request::{changes_a_file, parts};

/// How long a call's changes may be compared, all of them together, off the UI thread.
pub const COMPARE_WITHIN: Duration = Duration::from_millis(50);

/// Whether a request about `tool` is a call's: neither questions, which are shown by blocks of their
/// own, nor a plan, which has a card; both are denied unasked if they cannot be read.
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
        self.block.questions_asked().is_none() && self.reading.allows()
    }

    /// Whether `C-u y` may ask to allow its call unread, the wait aside: never a question's.
    pub fn may_ask_unread(&self) -> bool {
        self.block.questions_asked().is_none() && self.reading.may_ask()
    }
}

/// Where a call's block holds one of its questions, in bytes of its body: what the transcript
/// shows as the float's mark moves (ADR 0310).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    /// Its header and its text.
    pub question: Range<usize>,
    /// Each option's label and description.
    pub options: Vec<Range<usize>>,
}

/// What a block asks.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// To run a call, which changes a file or not.
    Call { changes: bool },
    /// A call's questions, all of them (ADR 0310), and where its block holds each.
    Questions { places: Box<[Places]> },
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
}

impl Block {
    /// The block of a call of `tool`, one that is neither a question nor a plan, with the `input`
    /// its request carries. What a change is compared by runs until `deadline`, past which it is shown
    /// as all of the old text, then all of the new: not for the UI thread.
    pub fn call(tool: &str, input: Option<&Value>, deadline: Instant) -> Self {
        let parts = input.and_then(|input| parts(tool, input));
        let whole = title::whole_name(tool);
        let name = (!title::known(tool)).then_some(whole.as_str());
        let (body, count, hidden) = match parts {
            Some(parts) => body::body(name, &parts, deadline),
            None => body::not_shown(name),
        };
        Self {
            tool: title::short(&whole),
            kind: Kind::Call {
                changes: changes_a_file(tool),
            },
            count,
            body,
            hidden,
        }
    }

    /// The block of a call's questions, `asked`, all of them (ADR 0310); `None` if it is over
    /// [`body::MAX_LINES`], as questions are shown whole or not asked.
    pub fn questions(asked: &[Asked]) -> Option<Self> {
        let (body, places) = body::questions(asked)?;
        Some(Self {
            tool: "Claude".to_owned(),
            kind: Kind::Questions {
                places: places.into_boxed_slice(),
            },
            count: None,
            body,
            hidden: Hidden::Nothing,
        })
    }

    /// Its text under the title and its faces: what is read and what keeps its place are counted
    /// in its bytes.
    pub fn body(&self) -> &Rendered {
        &self.body
    }

    /// The tool's name as oso's words say it.
    pub fn tool(&self) -> &str {
        &self.tool
    }

    /// How many questions it asks, if it is a call's questions' block.
    pub fn questions_asked(&self) -> Option<usize> {
        self.places().map(<[Places]>::len)
    }

    /// Where it holds each question and option, if it is a call's questions' block.
    pub fn places(&self) -> Option<&[Places]> {
        match &self.kind {
            Kind::Questions { places } => Some(places),
            Kind::Call { .. } => None,
        }
    }

    /// What of the call it does not show.
    #[cfg(test)]
    pub fn hidden(&self) -> Hidden {
        self.hidden
    }

    /// Its title, one row with its line break and no blank one before it, `width` cells wide, as request `place.0` of
    /// `place.1` that wait.
    pub fn title(&self, place: (usize, usize), width: usize) -> Rendered {
        title::title(self, place, width)
    }

    /// What it asks, in oso's words after the tool's name.
    fn asks(&self) -> Cow<'static, str> {
        match self.kind {
            Kind::Call { changes: true } => Cow::Borrowed("asks to change a file"),
            Kind::Call { changes: false } => Cow::Borrowed("asks to run"),
            Kind::Questions { ref places } if places.len() < 2 => Cow::Borrowed("asks"),
            Kind::Questions { ref places } => {
                Cow::Owned(format!("asks {} questions", places.len()))
            }
        }
    }
}
