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
use crate::sessions::driver::claude::wire::Event;
use crate::sessions::driver::event::Block;
use crate::sessions::driver::event::call::{Kind, ToolInput};
use crate::sessions::native::rows::Rows;
use crate::sessions::spaces::pulls::runs_pr_create;
use crate::sessions::worker::SessionKey;

impl App {
    /// Reads the pull requests of native session `key`'s worktree's repository, as a call that
    /// ran `gh pr create` has its result ([`created`]), before the events are folded in.
    pub(super) fn native_pull_created(&mut self, key: SessionKey) {
        let Some(session) = self.hosting.table().get(key) else {
            return;
        };
        let place = session.directory.clone();
        self.read_after_pull_create(&place);
    }
}

/// Whether a result in `events` is of a `Bash` call that runs `gh pr create`: one `rows` holds,
/// or one an earlier event of `events` made, as a batch may hold a call and its result.
pub(super) fn created(rows: &Rows, events: &[Event]) -> bool {
    let mut made: Vec<&str> = Vec::new();
    for event in events {
        match event {
            Event::Message(message) => {
                for block in &message.blocks {
                    if let Block::ToolUse { call, input } = block
                        && creates(call.kind, input)
                    {
                        made.push(&call.id);
                    }
                }
            }
            Event::User { message: user, .. } => {
                let of_create = |id: &str| {
                    made.contains(&id) || rows.call(id).is_some_and(|c| creates(c.kind, &c.input))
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

/// Whether a call of a tool of `kind` with `input` runs `gh pr create`.
fn creates(kind: Kind, input: &ToolInput) -> bool {
    kind == Kind::Run && input.text.as_deref().is_some_and(runs_pr_create)
}

#[cfg(test)]
mod tests;
