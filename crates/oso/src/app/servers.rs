//! The language servers the app runs (ADR 0138, steps 3, 4, 6, 8, 8b, 9, 10, 13 and 14), on the UI thread: what the commands
//! ask (a buffer's servers are started and stopped in `starting`), what each server's thread reports, the modeline's marks, and the ends that trust, the
//! configuration and a quit bring. One server runs per root and entry. The UI thread never
//! reads, writes or waits on a server: each has its own threads in `oso-lsp`, and the gate
//! they run before each start checks the trust again and finds the program.
//!
//! Must not depend on: the window system or the drawing; this keeps the servers and tells the
//! editor what to show.

mod actions;
mod applying;
mod asks;
mod classes;
mod complete;
mod data;
#[cfg(target_os = "macos")]
pub(super) use data::hash_of;
mod diagnostics;
mod documents;
mod find;
#[cfg(target_os = "macos")]
pub(in crate::app) use find::developer_dir;
pub(in crate::app) use find::{go_bin, has_switch, has_venv, interpreter, of_package, of_switch};
mod format;
mod gate;
mod hints;
pub(in crate::app) mod hover;
mod importing;
mod onward;
mod own;
mod places;
mod recipes;
mod rename;
mod start_mark;
mod starting;
pub(in crate::app) mod watched;

pub(crate) use onward::look::Found;
pub(crate) use rename::PlacedEdits;
mod xrefs;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use oso_core::buffer::{BufferId, ServerMark};
use oso_core::editor::ServerRequest;
use oso_core::project::ProjectId;
use oso_lsp::server::{Server, State};

use super::App;
use super::flutter::near::Near;
use crate::config::LspEntry;
use crate::git::TrustedRoot;

/// The servers running, and what the person stopped.
#[derive(Debug, Default)]
pub(super) struct Servers {
    running: Vec<Running>,
    /// The roots and entries the person stopped with `lsp-shutdown`: a visit does not start
    /// them again until `lsp-start` or `lsp-restart` (step 3's Q2).
    shut_down: HashSet<(PathBuf, String)>,
    /// The projects trusted when the record was last read, to tell what trusting starts.
    trusted: HashSet<ProjectId>,
    /// The letters that light up while the selected window's server starts (ADR 0354).
    start_mark: start_mark::StartMark,
    /// The number the next server's threads are named with.
    next: usize,
    /// When the echo area says the diagnostic at point (step 6).
    at_point: diagnostics::AtPoint,
    /// The buffers project detection found in no project (step 8): a file an answer leads to
    /// joins its server only once it is known to be one.
    no_project: HashSet<BufferId>,
    /// The serial of the last ask of a server, which its answer brings back (step 8).
    serial: u64,
    /// The generation of `M-g d`'s newest list, which stops the build of an older one
    /// (step 6b).
    listing: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// The list of a server's places, built or shown (step 8b).
    xrefs: xrefs::Lists,
    /// The `M-.` that may go on to an implementation (ADR 0365).
    onward: onward::Onward,
    /// The person's own snippets in force (ADR 0383).
    own: crate::config::OwnSnippets,
    /// The file `new-snippet` opened, until it is known whether it was there.
    new_snippet: Option<own::NewSnippet>,
    /// Where the person's typing asks for completions once it has rested, and when (step 9b).
    typing_rest: Option<(oso_core::editor::AskAt, std::time::Instant)>,
    /// Where a trigger character asked by itself and which, until an empty or failed answer
    /// asks it once more (step 9b).
    trigger_again: Option<(oso_core::editor::AskAt, char)>,
    /// The buffers whose inlay hints are asked for (ADR 0369).
    hinting: hints::Hinting,
    /// The classes of libraries shown (ADR 0356).
    classes: classes::Classes,
    /// The code actions asked for, until each server answered or its time is up (ADR 0347).
    gathering: Option<actions::Gathering>,
    /// The code actions of the list open now, and the picked one while it resolves (step 13).
    actions: Option<actions::KeptActions>,
    resolving: Option<actions::Picked>,
    /// An edit waiting for the person's yes or its files' loads (step 13b).
    pending: Option<applying::PendingEdit>,
    /// The action whose edit applied, whose command is asked for at the next sync (13b).
    command_next: Option<actions::Picked>,
    /// The recipe whose question waits for the person's answer (ADR 0349).
    recipe: Option<recipes::Waiting>,
    /// The rename and the format under way (step 14, ADR 0192), and the rename's preview's.
    rename: Option<rename::Renaming>,
    format: Option<format::Formatting>,
    save_formats: format::SaveFormats,
    preview_generation: rename::Generation,
    /// What the gates have told each project once, such as a helper not installed (ADR 0192).
    said: gate::Said,
}

/// `path` in the form a server's URI of it reads back as, as the places and reports of servers
/// spell paths: on Windows its drive letter upper case and no `\\?\` prefix, however it was
/// written. `None` for a path no URI holds.
fn read_back(path: &std::path::Path) -> Option<PathBuf> {
    oso_lsp::uri::from_path(path).and_then(|uri| oso_lsp::uri::to_path(&uri))
}

/// One server, as the app knows it.
#[derive(Debug)]
struct Running {
    root: PathBuf,
    project: ProjectId,
    entry: LspEntry,
    trust: TrustedRoot,
    /// What its start knows of the buffer that asked for it (ADR 0343).
    near: Near,
    /// The URI of that buffer's file, if it is on the disk and a server may have it (ADR 0356).
    visited: Option<String>,
    server: Server,
    /// The number its first start had, which tells its session from any other.
    session: usize,
    state: State,
    /// Asked to stop, so that it is not started again before it has.
    stopping: bool,
    /// `lsp-start` or `lsp-restart` came while it stopped: once it has ended, this buffer's
    /// server starts again, as the ask cannot reach a thread that is ending.
    start_again: Option<BufferId>,
    /// The documents opened with it, by buffer (step 4).
    documents: HashMap<BufferId, documents::Open>,
    /// The asks waiting for an answer, by buffer and kind, and who asked (step 8).
    asked: HashMap<(BufferId, oso_lsp::server::AskKind), asks::Asker>,
    /// The buffers outside any project its answers led to, which join it (step 8).
    joined: places::Joined,
    /// The reports of files no document open with it holds, for `M-g d` (step 6b).
    files: diagnostics::Files,
    /// What it said of its completions once initialized (step 9b).
    completing: Option<oso_lsp::protocol::Completing>,
}

impl Running {
    /// Its name in `*LSP*`: the entry's and the project's.
    fn label(&self) -> String {
        let project = self.root.file_name().map(|name| name.to_string_lossy());
        format!("{} {}", self.entry.name, project.unwrap_or_default())
    }

    /// Its root as a URI reads back, which the places of its answers are spelled from.
    fn root_read_back(&self) -> PathBuf {
        read_back(&self.root).unwrap_or_else(|| self.root.clone())
    }

    /// The buffer of the document `document` open with it.
    fn buffer_of(&self, document: u64) -> Option<BufferId> {
        (self.documents.keys().copied()).find(|id| id.get() == document)
    }
}

impl Servers {
    fn find(&self, root: &std::path::Path, name: &str) -> Option<usize> {
        self.running
            .iter()
            .position(|running| running.root == root && running.entry.name == name)
    }
}

impl App {
    /// Carries out what `lsp-start`, `lsp-restart` and `lsp-shutdown` asked. After each event.
    pub(super) fn sync_servers(&mut self) {
        self.sync_servers_for(None);
    }

    /// [`App::sync_servers`], with the asks of the agent's `connection` if its command ran.
    pub(super) fn sync_servers_for(&mut self, agent: Option<crate::channel::Connection>) {
        self.stop_untrusted_servers();
        if self.sync_documents() {
            self.mark_servers();
        }
        // Once the edit before it went to the server (step 13b).
        self.run_command_next();
        for request in self.editor.take_server_requests() {
            match request {
                ServerRequest::Start(id) => self.lsp_start(id, false),
                ServerRequest::Restart(id) => self.lsp_start(id, true),
                ServerRequest::ShutDown(id) => self.lsp_shutdown(id),
                ServerRequest::Definition(at) => {
                    self.find_definition(at, agent);
                }
                ServerRequest::DefinitionAlone(at) => {
                    self.lsp_ask(at, oso_lsp::server::AskKind::Definition, agent);
                }
                ServerRequest::References(at) => {
                    self.lsp_ask(at, oso_lsp::server::AskKind::References, agent);
                }
                ServerRequest::Implementation(at) => {
                    self.lsp_ask(at, oso_lsp::server::AskKind::Implementation, agent);
                }
                // The person's only: the command is `Person` (step 10).
                ServerRequest::Describe(at) => {
                    self.lsp_ask(at, oso_lsp::server::AskKind::Hover, None);
                }
                ServerRequest::GoToXref => self.go_to_xref(),
                // The person's only: the commands are `Person` (step 13, Q9).
                ServerRequest::CodeActions { at, start, end } => {
                    self.lsp_code_actions(at, (start, end));
                }
                ServerRequest::CancelCodeActions => self.cancel_code_actions(),
                ServerRequest::ApplyCodeAction => self.apply_code_action(),
                ServerRequest::ConfirmCodeAction => self.confirm_server_edit(),
                ServerRequest::RunRecipe => self.run_recipe(),
                ServerRequest::Complete(at) => {
                    self.lsp_ask(at, oso_lsp::server::AskKind::Completion, agent);
                }
                // The person's only: the command is `Person` (ADR 0295).
                ServerRequest::ClearCompletionHistory => self.clear_completion_history(),
                // The person's only: the commands are `Person` (step 14, Q10).
                ServerRequest::Rename(at) => self.lsp_rename(at),
                ServerRequest::RenameTo(name) => self.rename_to(&name),
                ServerRequest::ApplyRename => self.apply_rename(),
                ServerRequest::CancelRename => self.cancel_rename(),
                ServerRequest::Format(id) => self.lsp_format(id),
                ServerRequest::FormatForSave(id) => self.format_for_save(id),
                ServerRequest::CancelFormat => self.cancel_format(),
                ServerRequest::Xcode(request) => self.xcode_asked(request),
                // The person's only: the command is `Person` (ADR 0356).
                ServerRequest::ImportAgain(id, mode) => self.import_again(id, mode),
                // The person's only: the command is `Person` (ADR 0383).
                ServerRequest::NewSnippet(word) => self.new_snippet(&word),
            }
        }
        self.step_save_formats();
        // A list of code actions whose second server is slow (ADR 0347, step 6).
        self.step_code_actions();
        // A recipe whose question closed with no `y` (ADR 0349).
        self.step_recipe();
        // A rename whose prompt closed with no name, or whose preview went (step 14).
        self.step_rename();
        // After the edits went to the server: what the person typed may ask by itself.
        self.complete_as_typed();
        // An edit waiting for its files' loads, or for a question that closed (step 13b).
        self.step_pending_edit();
    }

    /// What the servers' threads reported: their states, `*LSP*`'s lines, their messages and
    /// diagnostics.
    pub(super) fn servers_reported(&mut self) {
        let mut ended = Vec::new();
        let mut answers = Vec::new();
        let mut applies = Vec::new();
        let mut old_hints = Vec::new();
        let (mut changed, mut said, mut logged, mut diagnosed) = (false, false, false, false);
        for (index, running) in self.servers.running.iter_mut().enumerate() {
            let Some(report) = running.server.take_report() else {
                continue;
            };
            changed |= running.state != report.state;
            running.state = report.state;
            if !report.log.is_empty() {
                let label = running.label();
                // One edit for the whole report, however many lines it has.
                self.editor.server_log(
                    &label,
                    report.log.iter().map(String::as_str),
                    oso_lsp::limits::LOG_BYTES_MAX,
                );
                logged = true;
            }
            for (id, closed) in report.documents {
                if let Some((buffer, open)) = running
                    .documents
                    .iter_mut()
                    .find(|(buffer, _)| buffer.get() == id)
                {
                    open.closed = closed;
                    changed = true;
                    if closed.is_some() {
                        diagnosed |=
                            diagnostics::clear(&mut self.editor, *buffer, &running.entry.name);
                    }
                }
            }
            diagnosed |= diagnostics::take(
                &mut self.editor,
                (&running.documents, &mut running.files),
                report.diagnostics,
                &self.freer,
            );
            // One beside a mode's own that is not installed, or could not start, is said in `*LSP*`
            // alone: not everyone wants it (ADR 0347, step 6).
            let quiet = running.entry.beside && report.state == State::NotStarted;
            for shown in report.shown.into_iter().filter(|_| !quiet) {
                // The server's name first, so that no server passes as oso. Its text may
                // quote what it read, so the log gets only its size.
                log::info!(
                    "{}: a message of {} bytes",
                    running.entry.name,
                    shown.text.len()
                );
                self.editor
                    .message_unlogged(format!("{}: {}", running.entry.name, shown.text));
                said = true;
            }
            if report.build_changed {
                (self.editor).message(importing::build_changed(&running.entry));
                said = true;
            }
            old_hints.extend(report.hints_changed.then_some(running.session));
            answers.extend(report.answers.into_iter().map(|answer| (index, answer)));
            applies.extend(report.apply_edits.into_iter().map(|edit| (index, edit)));
            running.completing = report.completing.or(running.completing.take());
            if report.state == State::Ended {
                ended.push(index);
            }
        }
        for session in old_hints {
            self.inlay_hints_are_old(session);
        }
        // Before an ended server goes, so that each index still names its server.
        for (index, answer) in answers {
            self.lsp_answered(index, answer);
        }
        for (index, edit) in applies {
            self.server_applies_edit(index, edit);
        }
        self.servers_ended(ended);
        said |= self.tell_of_the_one_off();
        if changed {
            self.mark_servers();
        }
        if changed || said || diagnosed || (logged && self.editor.server_log_shown()) {
            self.request_redraw();
        }
    }

    /// Lets the servers at `ended` go, the last first so that each index still names its
    /// server, and starts again those a buffer waits on.
    fn servers_ended(&mut self, ended: Vec<usize>) {
        let mut again = Vec::new();
        for index in ended.into_iter().rev() {
            let mut running = self.servers.running.remove(index);
            self.freer.free(std::mem::take(&mut running.files));
            again.extend(running.start_again);
            let documents = running.documents.into_keys();
            self.unfollow(&running.entry.name, documents);
        }
        for id in again {
            self.start_server_for(id);
        }
    }

    /// Sets each buffer's modeline mark from the servers that have its document, open and not
    /// kept from them (step 4's Q3), the worse of two (ADR 0347, step 6): a buffer held for the person shows `waits: server` instead.
    pub(super) fn mark_servers(&mut self) {
        let running = &self.servers.running;
        let marks: Vec<(BufferId, Option<ServerMark>)> = self
            .editor
            .buffers()
            .filter_map(|(id, buffer)| {
                let mark = running
                    .iter()
                    .filter(|running| {
                        running
                            .documents
                            .get(&id)
                            .is_some_and(|open| open.closed.is_none())
                    })
                    .filter_map(|running| mark(running.state))
                    // Of two as bad, the first's.
                    .min_by_key(|mark| rank(*mark));
                (buffer.server() != mark).then_some((id, mark))
            })
            .collect();
        for (id, mark) in marks.into_iter().chain(self.class_marks()) {
            if let Some(buffer) = self.editor.buffer_mut(id) {
                buffer.set_server(mark);
            }
        }
    }

    /// Stops the servers of projects no longer trusted, at once, before the record of trusted
    /// projects is written and read back: a crashed server waiting to start again then finds
    /// its gate closed. After each event; a few servers, so it costs nothing.
    fn stop_untrusted_servers(&mut self) {
        let editor = &self.editor;
        for running in &mut self.servers.running {
            if !running.stopping && !editor.project_trusted(running.project) {
                running.trust.revoke();
                running.server.shut_down();
                running.stopping = true;
            }
        }
    }

    /// After the record of trusted projects was read: an untrusted project's servers stop, and
    /// a project trusted now settles its buffers' opens again, so that those the person visited
    /// start their servers (Q5).
    pub(super) fn servers_follow_trust(&mut self) {
        self.stop_untrusted_servers();
        let editor = &self.editor;
        let trusted: HashSet<ProjectId> = editor
            .buffers()
            .filter_map(|(_, buffer)| buffer.project())
            .filter(|id| editor.project_trusted(*id))
            .collect();
        let newly: Vec<ProjectId> = trusted.difference(&self.servers.trusted).copied().collect();
        self.servers.trusted = trusted;
        for project in newly {
            self.unsettle_opens_in(project);
        }
    }

    /// After the configuration changed: a server whose entry went is stopped, and one stopped
    /// for the session whose entry changed starts again, as it may be found now. A change to a
    /// running server applies at `lsp-restart`.
    pub(super) fn servers_follow_configuration(&mut self) {
        let lsp = self.configuration.lsp().clone();
        let mut again = Vec::new();
        for (index, running) in self.servers.running.iter_mut().enumerate() {
            let now = lsp
                .servers
                .iter()
                .find(|entry| entry.name == running.entry.name);
            match now {
                None if !running.stopping => {
                    running.trust.revoke();
                    running.server.shut_down();
                    running.stopping = true;
                }
                Some(entry)
                    if *entry != running.entry
                        && matches!(running.state, State::Stopped | State::NotStarted) =>
                {
                    running.entry = entry.clone();
                    again.push(index);
                }
                _ => {}
            }
        }
        for index in again {
            self.restart(index, false);
            self.open_documents_of(index);
        }
    }

    /// As oso quits: each server's group gets `SIGTERM`, with no wait, and one that still waits to
    /// start does not.
    pub(super) fn quit_servers(&self) {
        for running in &self.servers.running {
            running.trust.revoke();
            running.server.quit();
        }
    }
}

/// How bad `mark` is, the worst first: of a buffer's two servers the modeline shows the worse.
fn rank(mark: ServerMark) -> u8 {
    match mark {
        ServerMark::Stopped => 0,
        ServerMark::Starting => 1,
        ServerMark::Working(_) => 2,
        ServerMark::Ready => 3,
    }
}

/// What the modeline says of a server in `state`.
fn mark(state: State) -> Option<ServerMark> {
    match state {
        State::Starting | State::Waiting => Some(ServerMark::Starting),
        State::Ready => Some(ServerMark::Ready),
        State::Working(percent) => Some(ServerMark::Working(percent)),
        State::Stopped => Some(ServerMark::Stopped),
        // Said once that it is not installed, or could not start: the modeline says nothing of
        // it (step 5's Q2).
        State::Ended | State::NotStarted => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_two_servers_the_modeline_shows_the_worse() {
        // One that is not installed marks nothing, so the other's shows.
        let shown = |states: [State; 2]| {
            let marks = states.into_iter().filter_map(mark);
            marks.min_by_key(|mark| rank(*mark))
        };
        let working = State::Working(Some(40));
        for (states, expected) in [
            ([State::Ready, State::Ready], Some(ServerMark::Ready)),
            ([State::Ready, State::Stopped], Some(ServerMark::Stopped)),
            ([State::Starting, State::Ready], Some(ServerMark::Starting)),
            ([State::Ready, working], Some(ServerMark::Working(Some(40)))),
            ([State::Ready, State::NotStarted], Some(ServerMark::Ready)),
            ([State::NotStarted, State::NotStarted], None),
        ] {
            assert_eq!(shown(states), expected, "{states:?}");
        }
    }
}
