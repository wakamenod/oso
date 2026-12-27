//! The person's messages that joined a turn on opencode (ADR 0341, step 8.4): which of them may be unread, and the
//! line under one that a turn's end left so.
//!
//! Must not depend on: threads, files or the UI; methods of [`Rows`] over its own state.

use super::{RowChange, Rows};
use crate::sessions::driver::event::Steer;

/// What is known of a message that joined a turn, once that turn ended with nothing that read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// opencode has it, and gives it to the model with the next message.
    Waits,
    /// It may have been read, or not.
    Unsure,
}

impl Unread {
    /// What the line under it says.
    pub fn words(self) -> &'static str {
        match self {
            Self::Waits => "opencode reads this with your next message",
            Self::Unsure => "opencode may not have read this yet",
        }
    }
}

impl Rows {
    /// What `steer` says of a message sent into a turn. One that no turn took stays as sent until its text went
    /// elsewhere.
    pub(super) fn steer(&mut self, steer: &Steer) -> Vec<RowChange> {
        match steer {
            Steer::Joined(id) => {
                let changes = self.took(std::slice::from_ref(id));
                if let Some(RowChange::Added(row)) = changes.last() {
                    self.joined.push((id.clone(), *row));
                }
                changes
            }
            Steer::Read(id) => {
                let Some(at) = self.joined.iter().position(|(its, _)| its == id) else {
                    return Vec::new();
                };
                let (_, row) = self.joined.remove(at);
                self.mark(row, None).into_iter().collect()
            }
            Steer::Unread { id, sure } => {
                let unread = if *sure { Unread::Waits } else { Unread::Unsure };
                let row = self.joined.iter().find(|(its, _)| its == id);
                let row = row.map(|(_, row)| *row);
                row.and_then(|row| self.mark(row, Some(unread)))
                    .into_iter()
                    .collect()
            }
            Steer::Unsaid(id) => {
                self.steer_unsaid(id);
                Vec::new()
            }
            Steer::NotTaken { .. } => Vec::new(),
        }
    }

    /// opencode was asked to read what joined: no line says that it waits.
    pub fn read_on(&mut self) -> Vec<RowChange> {
        self.mark_all(None)
    }

    /// The process ended with them, and says nothing of them any more.
    pub(super) fn joined_ended(&mut self) -> Vec<RowChange> {
        let changes = self.mark_all(Some(Unread::Unsure));
        self.joined.clear();
        changes
    }

    fn mark_all(&mut self, unread: Option<Unread>) -> Vec<RowChange> {
        let rows: Vec<usize> = self.joined.iter().map(|(_, row)| *row).collect();
        (rows.into_iter())
            .filter_map(|row| self.mark(row, unread))
            .collect()
    }

    fn mark(&mut self, row: usize, unread: Option<Unread>) -> Option<RowChange> {
        let marked = &mut self.rows.get_mut(row)?.unread;
        (std::mem::replace(marked, unread) != unread).then_some(RowChange::Changed(row))
    }
}
