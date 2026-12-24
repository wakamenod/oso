//! A server's code actions on the UI thread (ADR 0138, step 13, as `eglot-code-actions`): the
//! person's ask over the region or the cursor's place, the list its answer opens, and the
//! picked action: its edit, resolved first if the server gives it only then, applied through
//! `applying`, then its command run.
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server.
//!
//! - Only the person asks (Q9): the commands are `Person`, so the agent channel never runs
//!   them, and the list is a float, which the agent never reads.
//! - A buffer with two servers asks both, and one list has what both gave, its mode's own server's
//!   first (ADR 0347, step 6). It opens once both answered, or [`SECOND_WAIT`] after the first
//!   that gave some; what comes later is dropped. `C-g` stops the wait.
//! - The answers' actions are kept, with their server named by its root and entry, until one is
//!   picked or a newer list opens; the picked one keeps only what its resolve and its command
//!   need. What is let go is freed off the UI thread.
//! - An edit applies whole or not at all, to buffers still at the text the server had (Q8). An
//!   action's command runs after its edit applied, only one the server declared (Q5), asked at
//!   the next sync, once the edit's text went to the server. The command that runs a recipe is
//!   never sent: `recipes` asks the person, and oso runs `just` itself (ADR 0349).
//! - An action's title is the server's text, with its bidi and invisible characters written out:
//!   the echo area shows it after what changed, and no log has it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::{AskAt, CodeActionItem};
use oso_lsp::server::{
    ActionResolved, Answered, AskContext, AskFailure, AskKind, CodeAction, CodeActions,
};

use super::super::App;
use super::applying::EditFrom;
use super::asks::{Asker, Who};

/// How long the list waits for the second server once the first gave some actions.
const SECOND_WAIT: Duration = Duration::from_secs(1);

/// A server asked for code actions: by its root and entry, and its ask's serial, which a resolve
/// names.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    server: (PathBuf, String),
    serial: u64,
}

/// What one server asked for code actions gave.
#[derive(Debug)]
enum Gave {
    /// Nothing yet.
    Waits,
    Actions(Vec<CodeAction>),
    /// No answer, and what the echo area says of it.
    Failed(String),
}

/// The code actions asked for: about which buffer and from where, and each server asked with what
/// it gave, the buffer's mode's own first.
#[derive(Debug)]
pub(super) struct Gathering {
    buffer: BufferId,
    /// Any of the asks: all were made at once.
    asker: Asker,
    of: Vec<(Asked, Gave)>,
    /// When the list opens without the servers that still wait.
    due: Option<Instant>,
}

impl Gathering {
    /// Keeps what server `from` gave at `now`, or gives it back if that server is not waited for.
    fn give(&mut self, from: &Asked, gave: Gave, now: Instant) -> Result<(), Gave> {
        let waits = |(asked, had): &&mut (Asked, Gave)| asked == from && matches!(had, Gave::Waits);
        let Some((_, had)) = self.of.iter_mut().find(waits) else {
            return Err(gave);
        };
        // An answer of none starts no time: there would be no list to open. The other server is
        // then waited for as one alone is, for `AskKind::wait` at most, after which it failed.
        if matches!(&gave, Gave::Actions(actions) if !actions.is_empty()) {
            self.due.get_or_insert(now + SECOND_WAIT);
        }
        *had = gave;
        Ok(())
    }

    /// The servers that gave nothing yet.
    fn waited_for(&self) -> impl Iterator<Item = &(PathBuf, String)> {
        (self.of.iter())
            .filter(|(_, gave)| matches!(gave, Gave::Waits))
            .map(|(asked, _)| &asked.server)
    }

    /// Whether the list opens at `now`: every server gave its answer, or the time is up.
    fn ready(&self, now: Instant) -> bool {
        self.due.is_some_and(|due| now >= due) || self.waited_for().next().is_none()
    }

    /// What is said when no server gave an action: of those that said so, else the first failure.
    fn none(&self) -> String {
        let said_none: Vec<&str> = (self.of.iter())
            .filter(|(_, gave)| matches!(gave, Gave::Actions(_)))
            .map(|(asked, _)| asked.server.1.as_str())
            .collect();
        let failed = self.of.iter().find_map(|(_, gave)| match gave {
            Gave::Failed(why) => Some(why.clone()),
            _ => None,
        });
        match failed {
            Some(why) if said_none.is_empty() => why,
            _ => format!("{}: no code actions here", said_none.join(", ")),
        }
    }
}

/// The actions of the list open now, in its order, each with which server gave it and its place
/// in that server's answer, and the buffer asked about and its revision.
#[derive(Debug)]
pub(super) struct KeptActions {
    of: Vec<Asked>,
    buffer: BufferId,
    revision: u64,
    actions: Vec<Kept>,
}

/// One action of a list: which of its servers gave it, and its place in that one's answer.
#[derive(Debug)]
struct Kept {
    from: usize,
    index: usize,
    action: CodeAction,
}

/// The action picked from a list, while it resolves or until its command runs: its server, the
/// buffer asked about, the action by its answer's serial and its place there, and its title.
#[derive(Debug, Clone)]
pub(super) struct Picked {
    pub(super) server: (PathBuf, String),
    buffer: BufferId,
    serial: u64,
    index: usize,
    pub(super) title: String,
}

/// What the echo area says of `title`, `server`'s action: `said`, then the title, last, so
/// that no title passes for what changed.
pub(super) fn said_of(server: &str, said: &str, title: &str) -> String {
    format!("{server}: {said}: \u{201c}{title}\u{201d}")
}

impl App {
    /// The person's `C-c C-r`: asks the servers following `at`'s buffer for the code actions
    /// from `start` to `end`, or says why none can be asked.
    pub(super) fn lsp_code_actions(&mut self, at: AskAt, (start, end): (usize, usize)) {
        // Never the agent's: the commands are `Person`.
        if at.agent {
            return;
        }
        let Some(servers) = self.code_action_servers(at.buffer) else {
            return;
        };
        let mut of = Vec::new();
        let mut asker = None;
        for index in servers {
            let context = AskContext::Range { start, end };
            self.send_ask(index, (at, AskKind::CodeAction, context), Who::Person);
            let running = &self.servers.running[index];
            asker = running
                .asked
                .get(&(at.buffer, AskKind::CodeAction))
                .copied();
            let asked = Asked {
                server: (running.root.clone(), running.entry.name.clone()),
                serial: self.servers.serial,
            };
            of.push((asked, Gave::Waits));
        }
        let Some(asker) = asker else {
            return;
        };
        let gathering = Gathering {
            buffer: at.buffer,
            asker,
            of,
            due: None,
        };
        if let Some(old) = self.servers.gathering.replace(gathering) {
            self.freer.free(old);
        }
    }

    /// The servers to ask for code actions about `buffer`, its mode's own first: those that can
    /// be asked. With none, the echo area says why of its mode's own, and `None`.
    fn code_action_servers(&mut self, buffer: BufferId) -> Option<Vec<usize>> {
        let mut servers = self.all_running_for(buffer);
        servers.retain(|&index| self.asked_server(buffer, Some(index)).is_ok());
        if servers.is_empty() || self.editor.buffer(buffer)?.is_secret() {
            return self.server_to_ask(buffer).map(|index| vec![index]);
        }
        Some(servers)
    }

    /// Server `index` gave `outcome` for who asked, `taken`: kept for the list, which opens once
    /// it has all it waits for.
    pub(super) fn code_actions_answered(
        &mut self,
        index: usize,
        taken: Option<(BufferId, Asker)>,
        outcome: Result<Answered, AskFailure>,
    ) {
        let running = &self.servers.running[index];
        let gave = match outcome {
            Ok(Answered::CodeActions(CodeActions { actions, .. })) => Gave::Actions(actions),
            Ok(other) => return self.freer.free(other),
            Err(why) => {
                let name = &running.entry.name;
                Gave::Failed(super::places::failed(name, AskKind::CodeAction, &why))
            }
        };
        let from = taken.map(|(_, asker)| Asked {
            server: (running.root.clone(), running.entry.name.clone()),
            serial: asker.serial(),
        });
        let kept = match (from, &mut self.servers.gathering) {
            (Some(from), Some(gathering)) => gathering.give(&from, gave, Instant::now()),
            _ => Err(gave),
        };
        match kept {
            Ok(()) => self.step_code_actions(),
            // An older ask's, or one that came after its list opened.
            Err(gave) => self.freer.free(gave),
        }
    }

    /// Opens the list of the code actions asked for, if it has all it waits for and nothing moved
    /// since the ask. After each event, for the time it waits; and the dispatcher hears whether it
    /// still does, for `C-g`.
    pub(super) fn step_code_actions(&mut self) {
        let ready = |gathering: &mut Gathering| gathering.ready(Instant::now());
        if let Some(gathering) = self.servers.gathering.take_if(ready) {
            if self.still_there(gathering.buffer, &gathering.asker) {
                self.list_code_actions(gathering);
            } else {
                self.freer.free(gathering);
            }
        }
        // Once something moved, no list would open: there is nothing to stop.
        let waits = (self.servers.gathering.as_ref())
            .is_some_and(|gathering| self.still_there(gathering.buffer, &gathering.asker));
        self.dispatcher.set_code_actions_wait(waits);
    }

    /// `C-g` while code actions are waited for: no list opens, and each server that did not
    /// answer is told.
    pub(super) fn cancel_code_actions(&mut self) {
        let Some(gathering) = self.servers.gathering.take() else {
            return;
        };
        let mut names = Vec::new();
        for (root, name) in gathering.waited_for() {
            if let Some(index) = self.servers.find(root, name) {
                let running = &mut self.servers.running[index];
                (running.server).cancel(gathering.buffer.get(), AskKind::CodeAction);
                running
                    .asked
                    .remove(&(gathering.buffer, AskKind::CodeAction));
            }
            names.push(name.as_str());
        }
        self.editor
            .message(format!("{}: code actions stopped", names.join(", ")));
        self.freer.free(gathering);
        self.request_redraw();
    }

    /// When the list opens without the server it still waits for, for the loop's wake.
    pub(in crate::app) fn code_actions_deadline(&self) -> Option<Instant> {
        self.servers.gathering.as_ref()?.due
    }

    /// Lists what `gathering` has, or says that there is nothing.
    fn list_code_actions(&mut self, gathering: Gathering) {
        self.request_redraw();
        let some = |(_, gave): &(Asked, Gave)| matches!(gave, Gave::Actions(actions) if !actions.is_empty());
        if !gathering.of.iter().any(some) {
            // The server's text may quote what it read: shown, not logged.
            return self.editor.message_unlogged(gathering.none());
        }
        let (mut of, mut actions) = (Vec::new(), Vec::new());
        for (from, (asked, gave)) in gathering.of.into_iter().enumerate() {
            of.push(asked);
            if let Gave::Actions(gave) = gave {
                actions.extend((gave.into_iter().enumerate()).map(|(index, action)| Kept {
                    from,
                    index,
                    action,
                }));
            }
        }
        let items: Vec<CodeActionItem> = (actions.iter())
            .map(|Kept { action, .. }| CodeActionItem {
                title: action.title.clone(),
                kind: action.kind.clone(),
                preferred: action.preferred,
                disabled: action.disabled.clone(),
            })
            .collect();
        let opened = self.dispatcher.list_code_actions(&mut self.editor, &items);
        if opened.is_none() {
            self.freer.free(actions);
            return;
        }
        let kept = KeptActions {
            of,
            buffer: gathering.buffer,
            revision: gathering.asker.at(gathering.buffer).revision,
            actions,
        };
        if let Some(old) = self.servers.actions.replace(kept) {
            self.freer.free(old);
        }
        self.servers.resolving = None;
    }

    /// `lsp-code-action-apply`: the action the list took, applied, or resolved first.
    pub(super) fn apply_code_action(&mut self) {
        let (Some(hit), Some(mut kept)) = (
            self.editor.take_code_action_hit(),
            self.servers.actions.take(),
        ) else {
            return;
        };
        if hit >= kept.actions.len() {
            self.freer.free(kept);
            return;
        }
        let Kept {
            from,
            index,
            action,
        } = kept.actions.swap_remove(hit);
        let Asked { server, serial } = kept.of.swap_remove(from);
        let picked = Picked {
            server,
            buffer: kept.buffer,
            serial,
            index,
            title: action.title,
        };
        let revision = kept.revision;
        self.freer.free(kept);
        let name = picked.server.1.clone();
        let then = action.command.is_some().then(|| picked.clone());
        let now = self
            .editor
            .buffer(picked.buffer)
            .map(oso_core::buffer::Buffer::revision);
        if now != Some(revision) {
            let said = said_of(
                &name,
                "the buffer changed since the list opened",
                &picked.title,
            );
            self.editor.message_unlogged(said);
            self.request_redraw();
            return;
        }
        if let Some(recipe) = action.recipe {
            let edits = action.edit.is_some();
            return self.ask_recipe((&name, &picked.title), picked.buffer, (recipe, edits));
        }
        // An edit goes first, then the command it runs, as the protocol orders them.
        match action.edit {
            Some(Ok(edit)) => {
                let (server, title) = (picked.server.clone(), picked.title.clone());
                self.apply_edit_of(&server, &title, edit, EditFrom::Action(then));
            }
            Some(Err(why)) => {
                self.editor
                    .message_unlogged(said_of(&name, &why, &picked.title));
            }
            None if action.resolves => self.resolve_action(picked),
            None => match then {
                Some(then) => self.servers.command_next = Some(then),
                None => {
                    self.editor
                        .message_unlogged(said_of(&name, "no edit", &picked.title));
                }
            },
        }
        self.request_redraw();
    }

    /// Asks `picked`'s server to resolve it, where the person is now.
    fn resolve_action(&mut self, picked: Picked) {
        let (Some(index), Some(shown)) = (
            self.servers.find(&picked.server.0, &picked.server.1),
            self.editor.buffer(picked.buffer),
        ) else {
            return;
        };
        let at = AskAt {
            buffer: picked.buffer,
            revision: shown.revision(),
            offset: self.editor.window().selections.primary().cursor,
            agent: false,
        };
        let context = AskContext::Item {
            answer: picked.serial,
            index: picked.index,
        };
        self.servers.resolving = Some(picked);
        self.send_ask(index, (at, AskKind::ResolveAction, context), Who::Person);
    }

    /// Server `index` resolved the picked action for who asked, `taken`: its edit applied, if
    /// nothing moved since, then its command run.
    pub(super) fn code_action_resolved(
        &mut self,
        index: usize,
        taken: Option<(BufferId, Asker)>,
        resolved: ActionResolved,
    ) {
        let running = &self.servers.running[index];
        let picked = (self.servers.resolving.take()).filter(|picked| {
            picked.server.0 == running.root
                && picked.server.1 == running.entry.name
                && (picked.serial, picked.index) == (resolved.answer, resolved.index)
        });
        let (Some(picked), Some((asked, asker))) = (picked, taken) else {
            self.freer.free(resolved);
            return;
        };
        if !self.still_there(asked, &asker) {
            self.freer.free(resolved);
            return;
        }
        let name = picked.server.1.clone();
        if let Some(recipe) = resolved.recipe {
            let edits = resolved.edit.is_some();
            return self.ask_recipe((&name, &picked.title), picked.buffer, (recipe, edits));
        }
        let then = resolved.command.is_some().then(|| picked.clone());
        match (resolved.edit, then) {
            (Some(Ok(edit)), then) => {
                let (server, title) = (picked.server.clone(), picked.title.clone());
                self.apply_edit_of(&server, &title, edit, EditFrom::Action(then));
            }
            (Some(Err(why)), _) => {
                self.editor
                    .message_unlogged(said_of(&name, &why, &picked.title));
            }
            (None, Some(then)) => self.servers.command_next = Some(then),
            (None, None) => {
                self.editor
                    .message_unlogged(said_of(&name, "no edit", &picked.title));
            }
        }
        self.request_redraw();
    }

    /// At each sync, once the event's edits went to the server: asks the server of the action
    /// whose edit applied to run its command, a command it declared (Q5); the command's edits
    /// come as `workspace/applyEdit` while it waits.
    pub(super) fn run_command_next(&mut self) {
        let Some(then) = self.servers.command_next.take() else {
            return;
        };
        let (Some(index), Some(shown)) = (
            self.servers.find(&then.server.0, &then.server.1),
            self.editor.buffer(then.buffer),
        ) else {
            return;
        };
        let at = AskAt {
            buffer: then.buffer,
            revision: shown.revision(),
            offset: self.editor.window().selections.primary().cursor,
            agent: false,
        };
        let context = AskContext::Item {
            answer: then.serial,
            index: then.index,
        };
        self.send_ask(index, (at, AskKind::ExecuteCommand, context), Who::Person);
    }
}

#[cfg(test)]
mod tests;
