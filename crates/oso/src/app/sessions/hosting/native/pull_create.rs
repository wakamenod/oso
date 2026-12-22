//! A native session's `gh pr create` (ADR 0243, "When 1 and 2 run"): once a `Bash` call whose
//! command runs it has its result, whatever the result, the repository of the space's worktree
//! the session runs in is read, as the person's `g` reads it, at most once a minute.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! The command and its output are the agent's words: they only start a read, and nothing of
//! them goes into the record. A session in no worktree a space holds starts none. A TUI
//! session's calls are not seen, so its `gh pr create` is found by the next read the person
//! causes.

use crate::app::App;
use crate::sessions::driver::claude::wire::{Block, Event, ToolInput};
use crate::sessions::native::rows::Rows;
use crate::sessions::spaces::pulls::runs_pr_create;
use crate::sessions::worker::SessionKey;

impl App {
    /// Reads the pull requests of native session `key`'s worktree's repository once a call of
    /// `events` that ran `gh pr create` has its result, before the events are folded in.
    pub(super) fn native_pull_created(&mut self, key: SessionKey, events: &[Event]) {
        let Some(native) = self.hosting.natives.map.get(&key) else {
            return;
        };
        if !created(&native.rows, events) {
            return;
        }
        let Some(session) = self.hosting.table().get(key) else {
            return;
        };
        let place = session.directory.clone();
        self.read_after_pull_create(&place);
    }
}

/// Whether a result in `events` is of a `Bash` call that runs `gh pr create`: one `rows` holds,
/// or one an earlier event of `events` made, as a batch may hold a call and its result.
fn created(rows: &Rows, events: &[Event]) -> bool {
    let mut made: Vec<&str> = Vec::new();
    for event in events {
        match event {
            Event::Assistant(message) => {
                for block in &message.blocks {
                    if let Block::ToolUse { id, name, input } = block
                        && creates(name, input)
                    {
                        made.push(id);
                    }
                }
            }
            Event::User(user) => {
                let of_create = |id: &str| {
                    made.contains(&id) || rows.call(id).is_some_and(|c| creates(&c.name, &c.input))
                };
                if user
                    .results
                    .iter()
                    .any(|result| of_create(&result.tool_use_id))
                {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// Whether a call of tool `name` with `input` runs `gh pr create`.
fn creates(name: &str, input: &ToolInput) -> bool {
    name == "Bash" && input.text.as_deref().is_some_and(runs_pr_create)
}

#[cfg(test)]
mod tests;
