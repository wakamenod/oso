//! What one hook of a worker in Claude Code's own interface tells the worker's record (ADR 0352, section 5).
//!
//! Must not depend on: JSON, sockets, files, threads or the app; it changes a value.
//!
//! - Nothing waits for these hooks, so an end may come before its start, and a later call before an earlier
//!   one. A call's two are joined by its id, and the calls stand in the order of the hooks' own times.
//! - Either of a call's two is enough for its command's text.

use super::{Entry, MAX_COMMANDS, Record};
use crate::sessions::driver::event::command::{Command, End};

/// The longest id of a call, and the longest directory, that a hook tells, in bytes.
pub const MAX_ID: usize = 128;
pub const MAX_DIRECTORY: usize = 1024;

/// What one hook tells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    /// When the hook ran, in milliseconds since 1970.
    pub at: u64,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// A command began, or with an `end`, ended.
    Command {
        call: String,
        command: Command,
        by_subagent: bool,
        end: Option<End>,
    },
    /// A tool edited a file.
    Edited,
    /// The hook could not read what it was given.
    Unread,
}

impl Record {
    /// Keeps what a hook told.
    pub fn told(&mut self, told: Told) {
        self.heard = true;
        let at = told.at;
        match told.what {
            What::Command {
                call,
                command,
                by_subagent,
                end,
            } => self.told_command(at, call, command, by_subagent, end),
            What::Edited => self.edited_at = self.edited_at.max(Some(at)),
            What::Unread => self.gap = true,
        }
    }

    pub(super) fn told_command(
        &mut self,
        at: u64,
        call: String,
        command: Command,
        by_subagent: bool,
        end: Option<End>,
    ) {
        let known = (self.commands.iter()).rposition(|entry| entry.call == call);
        let mut entry = match known {
            // Its other hook came first.
            Some(index) if at < self.commands[index].at => {
                let Some(entry) = self.commands.remove(index) else {
                    return;
                };
                entry
            }
            Some(index) => {
                let entry = &mut self.commands[index];
                if entry.end.is_none() {
                    entry.ends(end);
                }
                return;
            }
            None => {
                if self.commands.len() >= MAX_COMMANDS {
                    self.commands.pop_front();
                }
                self.count += 1;
                Entry {
                    number: self.count,
                    call,
                    command,
                    by_subagent,
                    end: None,
                    error: false,
                    at,
                }
            }
        };
        if entry.end.is_none() {
            entry.ends(end);
        }
        entry.at = at;
        self.place(entry);
    }

    /// Puts `entry`, whose number is that of its place until now, where its time says. Those after it move up
    /// by one.
    fn place(&mut self, mut entry: Entry) {
        let index = (self.commands.iter()).rposition(|other| other.at <= entry.at);
        let index = index.map_or(0, |before| before + 1);
        let last = entry.number;
        entry.number = self.count - self.commands.len() as u64 + index as u64;
        for later in self.commands.range_mut(index..) {
            if later.number < last {
                later.number += 1;
            }
        }
        self.commands.insert(index, entry);
    }
}

impl Entry {
    pub(super) fn ends(&mut self, end: Option<End>) {
        self.error = matches!(&end, Some(End::Error | End::Signal(_)))
            || matches!(end, Some(End::Status(status)) if status != 0);
        self.end = end;
    }
}

#[cfg(test)]
#[path = "told_tests.rs"]
mod tests;
