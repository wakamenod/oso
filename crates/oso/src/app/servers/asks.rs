//! The asks of a server about a buffer (ADR 0138, steps 8, 9, 10, 13 and 14), on the UI thread: each
//! sent after the event's edits went to the server, who asked and where kept until its answer,
//! and each answer routed by its kind: places to their jump or list (`places`, `xrefs`),
//! completions to the popup (`complete`), a description to its float (`hover`), code actions to
//! their list and their edits (`actions`), a rename's check, edit and failure to it
//! (`rename`), and a format's edit and failure to it (`format`, ADR 0192, step 5).
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server.
//!
//! - An answer goes only while nothing moved since the ask: the window that asked is selected,
//!   shows the buffer asked about at the same revision with the primary cursor where it was,
//!   and no prompt or isearch is open. A person who moved on is not moved back.
//! - An answer to an earlier ask, which a newer of its kind replaced, is no one's.
//! - An agent's ask whose connection is not known never passes as the person's, and its
//!   answer is dropped once the connection or the channel is gone.

use oso_core::buffer::BufferId;
use oso_core::editor::AskAt;
use oso_core::window::WindowId;
use oso_lsp::server::{Answer, Answered, Ask, AskContext, AskKind, Location, State};

use super::super::App;
use super::Running;
use crate::channel::Connection;

/// Who asked, and where, kept until the answer, which must bring its serial back.
#[derive(Debug, Clone, Copy)]
pub(super) struct Asker {
    serial: u64,
    window: WindowId,
    revision: u64,
    offset: usize,
    who: Who,
}

/// Who asked: the person, the agent's connection whose command ran, or the host by itself, for
/// the person's typing, of which nothing is said when it finds nothing or fails (step 9b).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Who {
    Person,
    Agent(Connection),
    Host,
}

/// Why `running`'s server cannot be asked now, if it cannot.
pub(super) fn cannot_ask(running: &Running) -> Option<String> {
    let why = match running.state {
        State::Ready | State::Working(_) => return None,
        State::Starting | State::Waiting => "is starting",
        State::NotStarted if running.entry.off.is_some() => "is off",
        State::Stopped | State::NotStarted | State::Ended => "does not run",
    };
    Some(format!("{} {why}", running.entry.name))
}

impl Asker {
    /// Whether an agent's command asked.
    pub(super) fn is_an_agent_s(&self) -> bool {
        matches!(self.who, Who::Agent(_))
    }

    /// The person's ask at the start of a buffer `window` shows, for a test.
    #[cfg(test)]
    pub(super) fn of_the_person(window: WindowId) -> Self {
        Self {
            serial: 0,
            window,
            revision: 0,
            offset: 0,
            who: Who::Person,
        }
    }

    /// The ask's serial, which numbers the list of its places too.
    pub(super) fn serial(&self) -> u64 {
        self.serial
    }

    /// Whether the host asked by itself, so that nothing is said of no answer.
    pub(super) fn quiet(&self) -> bool {
        self.who == Who::Host
    }

    /// The agent's connection whose command asked, if the agent's did.
    pub(super) fn agent(&self) -> Option<Connection> {
        match self.who {
            Who::Agent(connection) => Some(connection),
            Who::Person | Who::Host => None,
        }
    }

    /// Where it asked about `asked`, as the editor judges an answer against it.
    pub(super) fn at(&self, asked: BufferId) -> AskAt {
        AskAt {
            buffer: asked,
            revision: self.revision,
            offset: self.offset,
            agent: matches!(self.who, Who::Agent(_)),
        }
    }
}

impl App {
    /// Asks the server following `at`'s buffer for `kind` there, or says why not. `agent` is
    /// the connection whose command asked, if the agent's did.
    pub(super) fn lsp_ask(&mut self, at: AskAt, kind: AskKind, agent: Option<Connection>) {
        // An agent's ask whose connection is not known never passes as the person's.
        if at.agent && agent.is_none() {
            return;
        }
        let index = match self.class_server(at, kind, agent) {
            Some(of_the_class) => of_the_class,
            // With no server to ask, the list has the person's own snippets (ADR 0383).
            None if kind == AskKind::Completion
                && agent.is_none()
                && self
                    .asked_server(at.buffer, self.running_for(at.buffer))
                    .is_err()
                && self.complete_own(at, false) =>
            {
                return;
            }
            None => self.server_to_ask(at.buffer),
        };
        let Some(index) = index else {
            return;
        };
        let who = agent.map_or(Who::Person, Who::Agent);
        // The person's `C-M-i` invokes completions; places take no context.
        let context = match kind {
            AskKind::Completion => AskContext::Completion(oso_lsp::protocol::Invoked::Invoked),
            // Code actions and inlay hints are asked with their range; this never asks them.
            AskKind::Definition
            | AskKind::References
            | AskKind::Implementation
            | AskKind::Resolve
            | AskKind::Hover
            | AskKind::CodeAction
            | AskKind::ResolveAction
            | AskKind::ExecuteCommand
            | AskKind::PrepareRename
            | AskKind::Rename
            | AskKind::Format
            | AskKind::Hints => AskContext::None,
        };
        self.send_ask(index, (at, kind, context), who);
    }

    /// Sends server `index` the ask of `kind` at `at` with `context`, and keeps `who` asked.
    pub(super) fn send_ask(
        &mut self,
        index: usize,
        (at, kind, context): (AskAt, AskKind, AskContext),
        who: Who,
    ) {
        self.send_ask_named(index, (at, kind, context), who, None);
    }

    /// [`App::send_ask`], with a rename's new name (step 14). A completion where none is asked for
    /// goes nowhere.
    pub(super) fn send_ask_named(
        &mut self,
        index: usize,
        (at, kind, context): (AskAt, AskKind, AskContext),
        who: Who,
        name: Option<Box<str>>,
    ) {
        // The one place every ask goes through, so that none is missed (ADR 0349).
        if kind == AskKind::Completion && self.completion_withheld(at, who == Who::Host) {
            return;
        }
        // A newer ask for places stops the list that waits for its rows (step 8b).
        if matches!(
            kind,
            AskKind::Definition | AskKind::References | AskKind::Implementation
        ) {
            if let Some(old) = self.servers.xrefs.stop_waiting() {
                self.freer.free(old);
            }
            // And an `M-.` that would go on (ADR 0365).
            self.stop_going_on();
        }
        self.servers.serial += 1;
        let serial = self.servers.serial;
        let running = &self.servers.running[index];
        let ask = Ask {
            serial,
            document: at.buffer.get(),
            kind,
            revision: at.revision,
            offset: at.offset,
            context,
        };
        match name {
            Some(name) => running.server.rename(ask, name),
            None => match self.servers.classes.number(at.buffer) {
                Some(class) => {
                    let text = self
                        .editor
                        .buffer(at.buffer)
                        .map(|shown| shown.text().clone());
                    (running.server).ask_class(ask, class, text.unwrap_or_default());
                }
                None => running.server.ask(ask),
            },
        }
        let asker = Asker {
            serial,
            window: self.editor.window().id(),
            revision: at.revision,
            offset: at.offset,
            who,
        };
        self.servers.running[index]
            .asked
            .insert((at.buffer, kind), asker);
    }

    /// The server to ask about `buffer`: its mode's own, if it follows it and runs. Otherwise the
    /// echo area says why not, and `None`.
    pub(super) fn server_to_ask(&mut self, buffer: BufferId) -> Option<usize> {
        self.or_say_why(buffer, self.running_for(buffer))
    }

    /// The server to ask to format `buffer`, as [`App::server_to_ask`] gives its mode's own.
    pub(super) fn formatter_to_ask(&mut self, buffer: BufferId) -> Option<usize> {
        self.or_say_why(buffer, self.formatter_for(buffer))
    }

    /// The server that formats `buffer`: the one beside its mode's own, unless it never started,
    /// as one not installed (ADR 0347, step 6), else its mode's own.
    pub(super) fn formatter_for(&self, buffer: BufferId) -> Option<usize> {
        let all = self.all_running_for(buffer);
        let running = &self.servers.running;
        (all.iter().copied())
            .find(|&index| running[index].entry.beside && running[index].state != State::NotStarted)
            .or(all.first().copied())
    }

    /// Server `index`, if it can be asked about `buffer`. Otherwise the echo area says why not,
    /// and `None`.
    fn or_say_why(&mut self, buffer: BufferId, index: Option<usize>) -> Option<usize> {
        if let Some(why) = self.editor.buffer(buffer)?.why_withheld() {
            self.editor
                .message(why.says("No server for a buffer that may hold secrets"));
            return None;
        }
        let why = match self.asked_server(buffer, index) {
            Ok(index) => return Some(index),
            Err(Some(why)) => why,
            // A review's side says which version it is, and how to reach the file (ADR 0321).
            Err(None) => (self.side_has_no_server(buffer))
                .or_else(|| self.class_has_no_server(buffer))
                .unwrap_or_else(|| "No language server follows this buffer".to_owned()),
        };
        self.editor.message(why);
        None
    }

    /// Server `index`, if it follows `buffer` and runs, or why it cannot be asked: `None` for no
    /// server that follows it.
    pub(super) fn asked_server(
        &self,
        buffer: BufferId,
        index: Option<usize>,
    ) -> Result<usize, Option<String>> {
        let followed = index.filter(|index| {
            self.servers.running[*index]
                .documents
                .get(&buffer)
                .is_some_and(|open| open.closed.is_none())
        });
        let index = followed.ok_or(None)?;
        cannot_ask(&self.servers.running[index]).map_or(Ok(index), |why| Err(Some(why)))
    }

    /// What server `index` answered. The places go to the freeing thread, as up to 1000 paths
    /// are many to free on the UI thread.
    pub(super) fn lsp_answered(&mut self, index: usize, answer: Answer) {
        let Answer {
            serial,
            document,
            kind,
            outcome,
            ..
        } = answer;
        let taken = self.take_asker(index, serial, document, kind);
        // A description goes to its float (step 10).
        if kind == AskKind::Hover {
            self.lsp_described(index, taken, outcome);
            return;
        }
        // A format's edit or failure goes to it (ADR 0192, step 5).
        if kind == AskKind::Format {
            self.format_answered(index, taken, outcome);
            return;
        }
        // A list of code actions waits for its failure too (ADR 0347, step 6).
        if kind == AskKind::CodeAction {
            self.code_actions_answered(index, taken, outcome);
            return;
        }
        // Inlay hints show, and a failure says nothing (ADR 0369).
        if kind == AskKind::Hints {
            self.inlay_hints_answered(index, taken, outcome);
            return;
        }
        let places = match outcome {
            Ok(Answered::Places(places)) => places,
            Ok(Answered::Completion(completions)) => {
                match taken {
                    Some(taken) => self.completed(index, taken, completions),
                    None => self.freer.free(completions),
                }
                return;
            }
            Ok(Answered::Resolved(resolved)) => {
                if taken.is_some() {
                    self.resolved(resolved);
                }
                return;
            }
            Ok(Answered::ActionResolved(resolved)) => {
                self.code_action_resolved(index, taken, resolved);
                return;
            }
            // Its edits came while it waited (step 13b).
            Ok(Answered::Executed) => return,
            Ok(Answered::Prepared(prepared)) => {
                self.rename_checked(index, taken, prepared);
                self.step_rename();
                return;
            }
            Ok(Answered::Renamed(edit)) => {
                self.renamed(index, taken, edit);
                self.step_rename();
                return;
            }
            Ok(Answered::Class(class)) => return self.class_answered(index, taken, class),
            // A kind a later step asks for.
            Ok(_) => return,
            // A rename's failure ends it, wherever the person is now (step 14).
            Err(why) if matches!(kind, AskKind::PrepareRename | AskKind::Rename) => {
                self.rename_failed(index, taken, kind, &why);
                self.step_rename();
                return;
            }
            Err(_) if kind == AskKind::Resolve => return self.unresolved(taken),
            // A trigger character's failed ask asks once more (step 9b).
            Err(_) if kind == AskKind::Completion && self.trigger_failed(index, taken) => return,
            // An `M-.` that asked for the implementations goes to the definition (ADR 0365).
            Err(_) if self.onward_failed(index, kind, taken) => return,
            Err(why) => {
                if let Some((asked, asker)) = taken
                    && !asker.quiet()
                    && self.still_there(asked, &asker)
                {
                    let name = self.servers.running[index].entry.name.clone();
                    // The server's text may quote what it read: shown, not logged.
                    self.editor
                        .message_unlogged(super::places::failed(&name, kind, &why));
                    self.request_redraw();
                }
                return;
            }
        };
        self.places_answered(index, kind, taken, places);
    }

    /// The `places` server `index` answered to an ask of `kind`, which `taken` made: gone to or
    /// listed, unless an `M-.` goes on from them (ADR 0365) or the person moved on.
    fn places_answered(
        &mut self,
        index: usize,
        kind: AskKind,
        taken: Option<(BufferId, Asker)>,
        places: Vec<Location>,
    ) {
        let here = taken.filter(|(asked, asker)| self.still_there(*asked, asker));
        let Some((asked, asker)) = here else {
            self.freer.free(places);
            return;
        };
        let Some(places) = self.went_on(index, (kind, asked, asker), places) else {
            return;
        };
        self.go_to_answer(index, (kind, asked, asker), &places);
        self.request_redraw();
        self.freer.free(places);
    }

    /// Takes who asked server `index` the ask `kind` of the document `document`, if `serial`
    /// is that ask's: an answer to an earlier one, which a newer replaced, is no one's.
    fn take_asker(
        &mut self,
        index: usize,
        serial: u64,
        document: u64,
        kind: AskKind,
    ) -> Option<(BufferId, Asker)> {
        let running = self.servers.running.get_mut(index)?;
        let asked = running
            .asked
            .keys()
            .map(|(id, _)| *id)
            .find(|id| id.get() == document)?;
        let key = (asked, kind);
        if running.asked.get(&key)?.serial != serial {
            return None;
        }
        Some((asked, running.asked.remove(&key)?))
    }

    /// Whether nothing moved since `asker` asked about `asked`, and an agent's connection is
    /// still let in.
    pub(super) fn still_there(&self, asked: BufferId, asker: &Asker) -> bool {
        let (window, buffer) = self.editor.current();
        window.id() == asker.window
            && window.buffer() == asked
            && buffer.revision() == asker.revision
            && window.selections.primary().cursor == asker.offset
            && self.editor.prompt().is_none()
            && self.editor.isearch().is_none()
            && asker
                .agent()
                .is_none_or(|connection| self.agent_connected(connection))
    }
}
