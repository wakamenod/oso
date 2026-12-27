//! A native session's questions as requests (ADR 0182, "Questions"; ADR 0310): an
//! `AskUserQuestion`'s questions as `wire` reads them within a block's bounds, one block of all of
//! them, and the picks the person makes of them in their float.
//!
//! Must not depend on: threads, the stream or the UI; the caller gives the input and the keys'
//! meaning, and keeps the history in memory.

#[cfg(test)]
pub(crate) mod fuzz_tests;
#[cfg(test)]
pub(crate) mod tests;

use super::body::MAX_LINES;
use super::picks::Picks;
use super::{Block, Request};
use crate::sessions::driver::event::MAX_NAME;
use crate::sessions::driver::event::ask::{Choices, MAX_OPTIONS, MAX_QUESTIONS};
pub use crate::sessions::driver::event::ask::{MAX_ASKED, Unasked};
use crate::sessions::driver::event::call::MAX_INPUT;

impl Unasked {
    /// Why, in oso's words: the bounds of a block are a request's.
    pub fn words(self) -> String {
        match self {
            Self::Large => format!(
                "its input is over {} KiB, or cannot be read",
                MAX_INPUT >> 10
            ),
            Self::Unread => "oso could not read its questions".to_owned(),
            Self::Alike => {
                "two of its questions, or of a question's options, are the same".to_owned()
            }
            Self::Joined => {
                "a question that takes several has a label that holds \", \", which joins them"
                    .to_owned()
            }
            Self::Questions(count) => {
                format!("it asks {count} questions, more than {MAX_QUESTIONS}")
            }
            Self::Options(count) => {
                format!("a question offers {count} options, more than {MAX_OPTIONS}")
            }
            Self::NoOptions => "a question has no options to pick from".to_owned(),
            Self::Label => format!("an option's label is over {MAX_NAME} bytes"),
            Self::Long => format!("a question is over {} KiB", MAX_ASKED >> 10),
            Self::Tall => format!("a question is over {MAX_LINES} lines"),
        }
    }
}

/// The questions `asked`, none of them picked yet, and the block of all of them; or why they are not
/// asked.
pub fn made(asked: Vec<Choices>) -> Result<(Picks, Block), Unasked> {
    let block = Block::questions(&asked).ok_or(Unasked::Tall)?;
    Ok((Picks::new(asked), block))
}

/// The questions of an `AskUserQuestion`'s `input`, as Claude's driver reads them, [`made`].
#[cfg(test)]
pub fn read(input: Option<&serde_json::Value>) -> Result<(Picks, Block), Unasked> {
    use crate::sessions::driver::claude::wire::request::about;
    use crate::sessions::driver::event::ask::About;

    let About::Questions(asked) = about("AskUserQuestion", input) else {
        panic!("no questions");
    };
    made(asked?)
}

/// An `AskUserQuestion` asked as one request (ADR 0310): its questions and what the person picked
/// of them, answered together in one float, and the block of all of them and what of it was read.
#[derive(Debug)]
pub struct Asking {
    picks: Picks,
    request: Request,
}

impl Asking {
    /// `picks`, shown by `block`.
    pub fn new(picks: Picks, block: Block) -> Self {
        Self {
            picks,
            request: Request::new(block),
        }
    }

    /// The questions and what was picked of them.
    pub fn picks(&self) -> &Picks {
        &self.picks
    }

    pub fn picks_mut(&mut self) -> &mut Picks {
        &mut self.picks
    }

    /// The block of all the questions, and what of it was read.
    pub fn request(&self) -> &Request {
        &self.request
    }

    pub fn request_mut(&mut self) -> &mut Request {
        &mut self.request
    }
}
