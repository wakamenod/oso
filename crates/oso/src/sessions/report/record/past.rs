//! A record from a conversation that was read again, as after a restart (ADR 0352, section 4).
//!
//! Must not depend on: files, threads, the UI or the app; the caller read the conversation.
//!
//! - **A load starts a new record.** What was heard before is in what was read, and an edit told twice would count as
//!   made after every command.
//! - It has a gap unless all of the conversation was read, or if a subagent ran: what that did is not in its file.

use super::{Block, Incoming, Kind, Message, Record};

/// What was read of a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    All,
    /// Not back to its start, or some of it did not read.
    Part,
    /// What followed what the record holds, and whether some of it is lost.
    Followed {
        lost: bool,
    },
    /// Nothing.
    None,
}

impl Record {
    /// The conversation was read again as `again` says; its messages follow.
    pub fn read_again(&mut self, again: Again) {
        match again {
            Again::All | Again::Part => {
                let home = std::mem::take(&mut self.home);
                *self = Self::new(self.from, home, again == Again::All);
            }
            Again::Followed { lost } => self.gap |= lost,
            Again::None => self.gap = true,
        }
    }

    /// Keeps what `message`, read from the conversation's file, says.
    pub fn past_message(&mut self, message: &Message) {
        let subagent = |block: &Block| matches!(block, Block::ToolUse { call, .. } if call.kind == Kind::Agent);
        self.gap |= message.blocks.iter().any(subagent);
        self.message(message);
    }

    /// Keeps the results that `message`, read from the conversation's file, holds.
    pub fn past_results(&mut self, message: &Incoming) {
        self.results(message);
    }
}
