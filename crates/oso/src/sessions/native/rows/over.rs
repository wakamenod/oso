//! What still streams or runs in a session's rows though nothing goes on there any more: closed as
//! soon as the stream says so, and not only as the turn ends, so that no row says that something
//! runs which does not.
//!
//! Must not depend on: threads, files or the UI; methods of [`Rows`] over its own state.
//!
//! - **A message that broke off,** as when its request failed and is tried again: what it left open
//!   is over as the same agent's next message starts.
//! - **An agent that is over:** as its call has its result, as the stream says that it ended, or,
//!   for one that ran on in the background, as nothing runs there any more. What it had open is
//!   over with it, and so is an agent of its own, but for one that runs on in the background.
//! - A call that ends so is unfinished: whether it did its work is not known. A result that still
//!   comes says it.

use std::collections::HashSet;

use super::{Kind, Open, RowChange, Rows, ToolState, ends};

impl Rows {
    /// A message of the agent that call `parent` started, or of the session's own, starts: what an
    /// earlier one left open broke off.
    pub(super) fn message_starts(&mut self, parent: Option<&str>) -> Vec<RowChange> {
        let (over, open) = std::mem::take(&mut self.open)
            .into_iter()
            .partition(|open| open.parent.as_deref() == parent);
        self.open = open;
        self.close_blocks(over)
    }

    /// What the agent that call `id` started had open is over.
    pub(super) fn agent_over(&mut self, id: &str) -> Vec<RowChange> {
        self.agents_over(HashSet::from([id.to_owned()]))
    }

    /// Nothing runs in the background: what is open there of an agent whose call has its result is
    /// over.
    pub(super) fn background_over(&mut self) -> Vec<RowChange> {
        let parents = (self.turn.iter()).filter_map(|id| self.call(id)?.parent.clone());
        let blocks = self.open.iter().filter_map(|open| open.parent.clone());
        let over = (parents.chain(blocks))
            .filter(|id| self.call(id).is_some_and(|agent| agent.result.is_some()))
            .collect();
        self.agents_over(over)
    }

    /// What the agents that the calls `over` started have open is over, and with an agent among
    /// that whose call had no result, what it has open itself. O(the turn's calls).
    fn agents_over(&mut self, mut over: HashSet<String>) -> Vec<RowChange> {
        if over.is_empty() {
            return Vec::new();
        }
        let of = |over: &HashSet<String>, parent: &Option<String>| {
            parent.as_ref().is_some_and(|parent| over.contains(parent))
        };
        let mut changes = Vec::new();
        // An agent's call comes before the agent's own.
        let turn = std::mem::take(&mut self.turn);
        for id in &turn {
            let its = self.call(id).is_some_and(|call| of(&over, &call.parent));
            if let Some(change) = its.then(|| self.unfinish(id)).flatten() {
                changes.push(change);
                over.insert(id.clone());
            }
        }
        self.turn = turn;
        let (closed, open) = std::mem::take(&mut self.open)
            .into_iter()
            .partition(|open| of(&over, &open.parent));
        self.open = open;
        changes.extend(self.close_blocks(closed));
        changes
    }

    /// The blocks `over` stream no more: the rows that changed.
    pub(super) fn close_blocks(&mut self, over: Vec<Open>) -> Vec<RowChange> {
        let mut changes = Vec::new();
        for open in over {
            let kind = &mut self.rows[open.row].kind;
            match kind {
                Kind::Reply {
                    text, streaming, ..
                } => {
                    *streaming = false;
                    changes.extend(ends(&open, text));
                }
                Kind::Tools(tools) => {
                    let id = tools.get(open.slot).map(|tool| tool.id.clone());
                    changes.extend(id.and_then(|id| self.unfinish(&id)));
                }
                _ => changes.extend(close(kind).then_some(RowChange::Changed(open.row))),
            }
        }
        changes
    }

    /// Call `id` is unfinished now, if it streams or runs: its row changed.
    pub(super) fn unfinish(&mut self, id: &str) -> Option<RowChange> {
        let state = &self.call(id)?.state;
        if !matches!(state, ToolState::Streaming | ToolState::Running) {
            return None;
        }
        self.update_call(id, |tool| tool.state = ToolState::Unfinished)
    }
}

/// Ends a row of thinking that streamed; whether it shows otherwise now.
fn close(kind: &mut Kind) -> bool {
    match kind {
        Kind::Thinking { streaming, .. } if *streaming => {
            *streaming = false;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
