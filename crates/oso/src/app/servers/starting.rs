//! Starting and stopping a buffer's language servers (ADR 0138, steps 3 and 5), on the UI thread:
//! its mode's own, and the one that stands beside it (ADR 0347, step 6), each by its root and
//! entry. A visit, `lsp-start`, `lsp-restart` and `lsp-shutdown` are for all of them.
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use oso_core::buffer::BufferId;
use oso_core::project::ProjectId;
use oso_lsp::server::{Server, State, Waits};

use super::super::flutter::near::Near;
use super::super::{App, UserEvent};
use super::documents::uri_to_start_from;
use super::gate::{gate, start_of};
use super::{Running, diagnostics, places};
use crate::config::{LspEntry, StartWhen};
use crate::git::TrustedRoot;

/// `names` as a sentence has them: `ty`, or `ty and ruff`.
fn listed(names: &[String]) -> String {
    names.join(" and ")
}

impl App {
    /// Whether opening `id` would start a server for the person: one of its mode's does not run
    /// for its project, the person did not stop it, and servers start on a visit.
    pub(in crate::app) fn would_start_server(&self, id: BufferId) -> bool {
        self.configuration.lsp().start == StartWhen::Trusted
            && self.server_keys(id).is_some_and(|(root, _, entries)| {
                (entries.iter()).any(|entry| self.may_start(root, &entry.name))
            })
    }

    /// Whether no server `name` runs for `root`, and the person did not stop it.
    fn may_start(&self, root: &Path, name: &str) -> bool {
        self.servers.find(root, name).is_none()
            && !(self.servers.shut_down.iter())
                .any(|(stopped, entry)| stopped == root && entry == name)
    }

    /// The root, project and entries of the servers `id` would have, if any, borrowed: its
    /// mode's own first.
    pub(super) fn server_keys(&self, id: BufferId) -> Option<(&Path, ProjectId, Vec<&LspEntry>)> {
        let buffer = self.editor.buffer(id)?;
        let path = buffer.path()?;
        if buffer.is_internal() || buffer.is_terminal() {
            return None;
        }
        let project = buffer.project()?;
        let root = self.editor.project(project)?.root();
        // The mode's servers, unless one skips the file, as bash-language-server zsh's.
        let lsp = self.configuration.lsp();
        let entries: Vec<_> = lsp
            .all_for_file(buffer.mode(), path, || buffer.interpreter())
            .collect();
        (!entries.is_empty()).then_some((root, project, entries))
    }

    /// As [`App::server_keys`], owned, for a start.
    fn servers_of(&self, id: BufferId) -> Option<(PathBuf, ProjectId, Vec<LspEntry>)> {
        let (root, project, entries) = self.server_keys(id)?;
        let entries = entries.into_iter().cloned().collect();
        Some((root.to_owned(), project, entries))
    }

    /// Starts the servers `id` would have, in a trusted project, but one that runs or that the
    /// person stopped.
    pub(in crate::app) fn start_server_for(&mut self, id: BufferId) {
        let Some((root, project, entries)) = self.servers_of(id) else {
            return;
        };
        for entry in entries {
            if self.may_start(&root, &entry.name) {
                self.start_entry(id, (&root, project), entry, false);
            }
        }
        self.mark_servers();
    }

    /// Starts `entry`'s server for `root`, for `id`, by a visit to it or, if `asked`, by the person's command.
    fn start_entry(
        &mut self,
        id: BufferId,
        (root, project): (&Path, ProjectId),
        entry: LspEntry,
        asked: bool,
    ) {
        let Some(trust) = TrustedRoot::of(&self.editor, project) else {
            return;
        };
        self.servers.next += 1;
        let number = self.servers.next;
        let waker = self.waker.clone();
        let near = Near::of(&self.editor, id);
        let visited = self.editor.buffer(id).and_then(uri_to_start_from);
        let started = Server::start(
            start_of(root, &entry, visited.as_deref(), number),
            gate(&trust, &entry, (root, &near), (&self.servers.said, asked)),
            Box::new(move || {
                waker.send(UserEvent::Servers);
            }),
            Waits::default(),
        );
        match started {
            Ok(server) => {
                self.servers.running.push(Running {
                    root: root.to_owned(),
                    project,
                    entry,
                    trust,
                    near,
                    visited,
                    server,
                    session: number,
                    state: State::Starting,
                    stopping: false,
                    start_again: None,
                    documents: HashMap::new(),
                    asked: HashMap::new(),
                    joined: places::Joined::default(),
                    files: diagnostics::Files::default(),
                    completing: None,
                });
                // Its project's buffers go to it, once it is ready, but the agent's
                // (ADR 0118).
                self.open_documents_of(self.servers.running.len() - 1);
            }
            Err(error) => self
                .editor
                .error(format!("{}: could not start: {error}", entry.name)),
        }
    }

    /// `lsp-start`, or `lsp-restart` if `again`.
    pub(super) fn lsp_start(&mut self, id: BufferId, again: bool) {
        let Some((root, project, entries)) = self.servers_of(id) else {
            self.editor
                .message("No language server for this buffer's mode and project");
            return;
        };
        if !self.editor.project_trusted(project) {
            self.editor.message(format!(
                "{} is restricted: trust-project lets its language server run",
                root.display()
            ));
            return;
        }
        // The person's ask lifts an `lsp-shutdown` (Q2).
        for entry in &entries {
            (self.servers.shut_down).remove(&(root.clone(), entry.name.clone()));
        }
        let mut run_already = Vec::new();
        let count = entries.len();
        for entry in entries {
            let Some(index) = self.servers.find(&root, &entry.name) else {
                self.start_entry(id, (&root, project), entry, true);
                continue;
            };
            let running = &mut self.servers.running[index];
            if running.stopping {
                running.start_again = Some(id);
            } else if !again && !matches!(running.state, State::Stopped | State::NotStarted) {
                run_already.push(entry.name);
            } else {
                self.start_again(index, id, entry);
            }
        }
        self.mark_servers();
        // Said only when there was nothing to start.
        if run_already.len() == count {
            let run = if count == 1 { "runs" } else { "run" };
            self.editor.message(format!(
                "{} already {run} for {}",
                listed(&run_already),
                root.display()
            ));
        }
    }

    /// Starts server `index` again for `id`, as the person asked, with `entry`, the configuration as it is now.
    fn start_again(&mut self, index: usize, id: BufferId, entry: LspEntry) {
        let running = &mut self.servers.running[index];
        let Some(trust) = TrustedRoot::of(&self.editor, running.project) else {
            return;
        };
        running.trust.revoke();
        running.trust = trust;
        running.near = Near::of(&self.editor, id);
        running.visited = self.editor.buffer(id).and_then(uri_to_start_from);
        running.entry = entry;
        self.restart(index, true);
        // One that never started had no documents: they go to it now, once it is ready.
        self.open_documents_of(index);
    }

    /// Starts server `index`'s run again, behind a gate made from what is kept of it; `asked` as for [`gate`].
    pub(super) fn restart(&mut self, index: usize, asked: bool) {
        self.servers.next += 1;
        let number = self.servers.next;
        let running = &self.servers.running[index];
        running.server.restart(
            start_of(
                &running.root,
                &running.entry,
                running.visited.as_deref(),
                number,
            ),
            gate(
                &running.trust,
                &running.entry,
                (&running.root, &running.near),
                (&self.servers.said, asked),
            ),
        );
    }

    /// Tells the person of the server that is off, where a gate found its program installed (ADR 0390), and whether it did.
    pub(super) fn tell_of_the_one_off(&mut self) -> bool {
        if !self.servers.said.tells_off() {
            return false;
        }
        // Turned on meanwhile, it is none.
        let told = (self.servers.running.iter())
            .find_map(|running| Some((running.label(), running.entry.off?)));
        let Some((label, off)) = told else {
            return false;
        };
        (self.editor).server_log(
            &label,
            off.more.iter().copied(),
            oso_lsp::limits::LOG_BYTES_MAX,
        );
        self.editor.message(off.says);
        true
    }

    /// `lsp-shutdown`.
    pub(super) fn lsp_shutdown(&mut self, id: BufferId) {
        let (root, entries) = self
            .servers_of(id)
            .map_or_else(Default::default, |(root, _, entries)| (root, entries));
        let (mut stop, mut never_ran) = (Vec::new(), Vec::new());
        for entry in entries {
            let Some(index) = self.servers.find(&root, &entry.name) else {
                continue;
            };
            let running = &mut self.servers.running[index];
            // One that is off follows nothing (ADR 0390).
            if running.entry.off.is_some() && running.state == State::NotStarted {
                continue;
            }
            // For a start that still waits: the next one has a trust of its own.
            running.trust.revoke();
            running.server.shut_down();
            running.stopping = true;
            let names = if running.state == State::NotStarted {
                &mut never_ran
            } else {
                &mut stop
            };
            names.push(entry.name.clone());
            (self.servers.shut_down).insert((root.clone(), entry.name));
        }
        // One that is not installed is named only when there is no other.
        let names = if stop.is_empty() { never_ran } else { stop };
        if names.is_empty() {
            self.editor
                .message("No language server follows this buffer");
            return;
        }
        let stops = if names.len() == 1 { "stops" } else { "stop" };
        self.editor
            .message(format!("{} {stops} for {}", listed(&names), root.display()));
    }
}
