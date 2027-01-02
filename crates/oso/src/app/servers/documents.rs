//! The documents the app keeps in step with each language server (ADR 0138, Document sync,
//! step 4), on the UI thread: which buffer may be opened with its server, opening it, handing
//! over each batch of edits after an event, closing it when its buffer goes or no longer fits,
//! and the person's saves. A batch is handed over as the text last sent, the text now, both
//! O(1) clones, and the splices between them from the buffer's log; the session thread works
//! out the protocol's changes.
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, BufferId, Mode, ReadOnly};
use oso_core::editor::Editor;
use oso_core::rope::Rope;
use oso_lsp::server::{Change, Closed, Document, Server};

use super::{App, Running};

/// A document the app opened with a server.
#[derive(Debug)]
pub(super) struct Open {
    /// The file it is, as it was opened: a buffer written elsewhere is another document.
    path: PathBuf,
    mode: Mode,
    /// The language it was opened as: SQL's is the buffer's dialect, which can change.
    language: &'static str,
    /// The revision and text last handed over.
    revision: u64,
    text: Rope,
    /// Kept from the server, and why, as its thread reported.
    pub(super) closed: Option<Closed>,
}

impl Open {
    /// Closes the document at `server` and opens it again as `language`, with `buffer`'s text: the
    /// protocol has no other way to say it. The server had the file already, so nothing is asked
    /// of who changed the dialect.
    fn again(&mut self, server: &Server, id: BufferId, buffer: &Buffer, language: &'static str) {
        let Some(uri) = oso_lsp::uri::from_path(&self.path) else {
            return;
        };
        server.close(id.get());
        self.language = language;
        self.text = buffer.text().clone();
        self.revision = buffer.revision();
        server.open(Document {
            id: id.get(),
            uri,
            language_id: language.to_owned(),
            mode: self.mode,
            text: self.text.clone(),
            revision: self.revision,
        });
    }
}

/// The language `buffer`, visiting `path`, holds, as a server is told: its dialect's name in SQL
/// with one said (ADR 0348), else its mode's.
fn language_of(editor: &Editor, buffer: &Buffer, path: &std::path::Path) -> &'static str {
    match editor.sql_dialect(buffer) {
        Some(dialect) => dialect.name(),
        None => language_id(buffer.mode(), path),
    }
}

/// The language a buffer of `mode` visiting `path` holds, as the protocol names it: JSX is
/// JavaScript's mode, and JSON with comments JSON's, each named by its file. A match with no
/// wildcard, so that a new mode says.
#[expect(
    clippy::too_many_lines,
    reason = "an arm for each mode, with no wildcard, so that a new mode says"
)]
fn language_id(mode: Mode, path: &std::path::Path) -> &'static str {
    let is = |known: &str| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(known))
    };
    match mode {
        Mode::JavaScript if is("jsx") => "javascriptreact",
        Mode::JavaScript => "javascript",
        Mode::Json if is("jsonc") => "jsonc",
        Mode::Json => "json",
        Mode::Html => "html",
        Mode::Xml => "xml",
        Mode::Vue => "vue",
        Mode::Php => "php",
        Mode::Blade => "blade",
        Mode::Css => "css",
        Mode::Yaml => "yaml",
        Mode::Rust => "rust",
        Mode::Markdown => "markdown",
        Mode::Toml => "toml",
        Mode::Go => "go",
        Mode::TypeScript => "typescript",
        Mode::Tsx => "typescriptreact",
        Mode::Latex => "latex",
        Mode::Swift => "swift",
        Mode::C => "c",
        Mode::Cpp => "cpp",
        Mode::Ruby => "ruby",
        Mode::Bash => "shellscript",
        Mode::Dart => "dart",
        Mode::Python => "python",
        Mode::Java => "java",
        Mode::CSharp => "csharp",
        Mode::Kotlin => "kotlin",
        Mode::Groovy => "groovy",
        Mode::Cabal => "cabal",
        Mode::Dune => "dune",
        Mode::Opam => "opam",
        Mode::Dotenv => "dotenv",
        Mode::Scss => "scss",
        Mode::Terraform => "terraform",
        Mode::Graphql => "graphql",
        Mode::Perl => "perl",
        Mode::Ocamllex => "ocaml.ocamllex",
        Mode::Menhir => "ocaml.menhir",
        Mode::ObjectiveC if is("m") => "objective-c",
        Mode::ObjectiveC => "objective-cpp",
        Mode::Haskell => "haskell",
        Mode::LiterateHaskell => "literate haskell",
        Mode::Ocaml if is("mli") => "ocaml.interface",
        Mode::Ocaml => "ocaml",
        Mode::Makefile => "makefile",
        Mode::Dockerfile => "dockerfile",
        Mode::Just => "just",
        // With no dialect said.
        Mode::Sql => "sql",
        Mode::Fundamental
        | Mode::Org
        | Mode::Diff
        | Mode::Csv
        | Mode::EmacsLisp
        | Mode::Lua
        | Mode::CopyList
        | Mode::CopyView
        | Mode::Sessions
        | Mode::Brief
        | Mode::Composer
        | Mode::Worktrees
        | Mode::SpacePulls
        | Mode::SpaceFinish
        | Mode::SpaceDelete
        | Mode::SessionHosts
        | Mode::Report
        | Mode::PdfOutline
        | Mode::PdfOccur
        | Mode::SearchResults
        | Mode::Help
        | Mode::Review
        | Mode::ReviewFiles
        | Mode::ReviewCommits
        | Mode::Terminal
        | Mode::TerminalCopy
        | Mode::Page
        | Mode::PageText
        | Mode::Directory
        | Mode::GitStatus
        | Mode::GitGraph
        | Mode::GitBlame
        | Mode::GitPr
        | Mode::GitPrList
        | Mode::GitIssueList
        | Mode::GitIssue
        | Mode::GitCommit
        | Mode::GitPrMessage
        | Mode::ReviewMessage
        | Mode::GitLog
        | Mode::ShellOutput
        | Mode::Run
        | Mode::Tests
        | Mode::FlutterLog
        | Mode::DebugOutput
        | Mode::Debug
        | Mode::Device
        | Mode::Previews
        | Mode::Jejeje
        | Mode::Usage
        | Mode::SideQuestion
        | Mode::PageList
        | Mode::Tangle
        | Mode::Image(_)
        | Mode::Pdf
        | Mode::Conversation
        | Mode::RenamePreview
        | Mode::SessionMove
        | Mode::NativeSession
        | Mode::Request
        | Mode::Questions
        | Mode::Answer
        | Mode::Todo
        | Mode::Enghi
        | Mode::Plan
        | Mode::GitDiscarded => "plaintext",
    }
}

/// Whether `buffer` may be sent to a server at all: a file's buffer, loaded and judged, not one
/// that may hold secrets, not read-only for its bytes, not internal or a terminal. Its size is
/// the server's thread's to judge, which keeps it from the server and lets a save open it again.
fn may_be_sent(buffer: &Buffer) -> bool {
    buffer.path().is_some()
        && buffer.loading().is_none()
        && !buffer.is_secret()
        && !matches!(
            buffer.read_only(),
            Some(
                ReadOnly::Encoding
                    | ReadOnly::InvalidUtf8
                    | ReadOnly::Binary
                    | ReadOnly::Internal
                    | ReadOnly::Terminal
            )
        )
        && !buffer.is_internal()
        && !buffer.is_terminal()
}

/// The URI of `buffer`'s file, if a server may have it.
fn uri_to_send(buffer: &Buffer) -> Option<String> {
    oso_lsp::uri::from_path(buffer.path().filter(|_| may_be_sent(buffer))?)
}

/// The URI of `buffer`'s file, to be named to a server as the one that starts it: one that a
/// server may have, and that is on the disk, where the server reads it itself (ADR 0356).
pub(super) fn uri_to_start_from(buffer: &Buffer) -> Option<String> {
    let there = (buffer.baseline()).is_some_and(|baseline| baseline.file.is_some());
    uri_to_send(buffer).filter(|_| there)
}

/// Whether `buffer` may be opened with `running`'s server: it may be sent, is in the server's
/// project and mode, and is a file the server follows. Its URI, if so.
fn fits(id: BufferId, buffer: &Buffer, running: &Running) -> Option<String> {
    let fits = belongs(id, buffer, running) && follows(buffer, &running.entry);
    if !fits {
        return None;
    }
    uri_to_send(buffer)
}

/// Whether `buffer`, `id`, is the server's to have, by where its file is: in its project, or
/// outside any and joined to it by a jump (step 8).
fn belongs(id: BufferId, buffer: &Buffer, running: &Running) -> bool {
    buffer.project() == Some(running.project) || super::places::joins(id, buffer, running)
}

/// Whether `entry`'s server follows `buffer`'s mode and file: bash-language-server none of
/// zsh's (ADR 0192, Q5).
fn follows(buffer: &Buffer, entry: &crate::config::LspEntry) -> bool {
    buffer
        .path()
        .is_some_and(|path| entry.follows(buffer.mode(), path, || buffer.interpreter()))
}

/// Whether the agent opened `buffer`, and the person has not let its open go (ADR 0118): only
/// its own settling opens it with a server.
pub(super) fn the_agents(buffer: &Buffer) -> bool {
    buffer.opened_by_agent() && !buffer.open_let_go()
}

impl App {
    /// The servers running for `id`'s project and mode, or that it joined, by their places: the
    /// mode's own first, then the one beside it (ADR 0347, step 6).
    pub(super) fn all_running_for(&self, id: BufferId) -> Vec<usize> {
        let Some(buffer) = self.editor.buffer(id) else {
            return Vec::new();
        };
        let running = &self.servers.running;
        let mut found: Vec<usize> = (0..running.len())
            .filter(|&index| {
                belongs(id, buffer, &running[index]) && follows(buffer, &running[index].entry)
            })
            .collect();
        found.sort_by_key(|&index| running[index].entry.beside);
        found
    }

    /// The server running for `id`'s project and mode, or that it joined, by its place: the
    /// mode's own, or the one beside it when that alone runs.
    pub(super) fn running_for(&self, id: BufferId) -> Option<usize> {
        self.all_running_for(id).first().copied()
    }

    /// Whether opening `id` would open it with a server that runs or would start: it fits, and
    /// that server has it not yet.
    pub(in crate::app) fn would_open_document(&self, id: BufferId) -> bool {
        let Some(buffer) = self.editor.buffer(id) else {
            return false;
        };
        let with_one_that_runs = self.all_running_for(id).into_iter().any(|index| {
            let running = &self.servers.running[index];
            // A server that never started, as one not installed, holds nothing for the
            // person: `lsp-restart` opens what fits once it starts (step 5's Q2).
            !running.stopping
                && running.state != oso_lsp::server::State::NotStarted
                && !running.documents.contains_key(&id)
                && fits(id, buffer, running).is_some()
        });
        with_one_that_runs || (may_be_sent(buffer) && self.would_start_server(id))
    }

    /// Whether a save of `id` would tell a server: one has its document, or asks for changes to
    /// its file (ADR 0346).
    pub(in crate::app) fn would_tell_a_save(&self, id: BufferId) -> bool {
        (self.all_running_for(id).into_iter())
            .any(|index| self.servers.running[index].documents.contains_key(&id))
            || self.file_is_watched(id)
    }

    /// Opens `id` with each of its servers, if it fits and that server has it not.
    pub(in crate::app) fn open_document(&mut self, id: BufferId) {
        for index in self.all_running_for(id) {
            self.open_with(index, id);
        }
    }

    /// Opens with server `index` every buffer that fits, is not the agent's, and has the mode
    /// its file gives it, by its name or its shebang (ADR 0192), as when it starts: a mode set
    /// since, which the agent can do, opens nothing the person did not visit as such.
    pub(super) fn open_documents_of(&mut self, index: usize) {
        let ids: Vec<BufferId> = self
            .editor
            .buffers()
            .filter(|(_, buffer)| {
                !the_agents(buffer)
                    && buffer.open_waits().is_empty()
                    && buffer.path().is_some()
                    && buffer.file_mode() == buffer.mode()
            })
            .map(|(id, _)| id)
            .collect();
        for id in ids {
            self.open_with(index, id);
        }
    }

    fn open_with(&mut self, index: usize, id: BufferId) {
        let Some(running) = self.servers.running.get(index) else {
            return;
        };
        if running.stopping || running.documents.contains_key(&id) {
            return;
        }
        let Some(buffer) = self.editor.buffer(id) else {
            return;
        };
        let Some(uri) = fits(id, buffer, running) else {
            return;
        };
        let path = buffer.path().map(PathBuf::from).unwrap_or_default();
        let (mode, language) = (buffer.mode(), language_of(&self.editor, buffer, &path));
        let text = buffer.text().clone();
        let revision = buffer.revision();
        running.server.open(Document {
            id: id.get(),
            uri,
            language_id: language.to_owned(),
            mode,
            text: text.clone(),
            revision,
        });
        self.servers.running[index].documents.insert(
            id,
            Open {
                path,
                mode,
                language,
                revision,
                text,
                closed: None,
            },
        );
        if let Some(buffer) = self.editor.buffer_mut(id) {
            buffer.set_followed(true);
        }
    }

    /// The person's save of `id` reached the servers' threads' turn: `didSave`, or an open again
    /// of a document kept from the server whose reason went (step 4's Q2); and the file changed on
    /// disk, for the servers that ask (ADR 0346).
    pub(in crate::app) fn tell_a_save(&mut self, id: BufferId) {
        for index in self.all_running_for(id) {
            if self.servers.running[index].documents.contains_key(&id) {
                self.servers.running[index].server.save(id.get());
            }
        }
        self.tell_a_file_saved(id, false);
    }

    /// After each event: a document whose buffer went, or no longer fits, as once it may hold
    /// secrets or is set to another mode, is closed; one written to another file is closed and
    /// its open settled again, as a new visit's is; one whose dialect of SQL changed is closed and
    /// opened again at once (ADR 0348); each other whose text moved gets the batch since.
    /// One pass over the buffers for each server with documents. Returns whether a document
    /// closed, for the modeline.
    pub(super) fn sync_documents(&mut self) -> bool {
        let mut resettle = Vec::new();
        let mut unfollow = Vec::new();
        let mut reopened = Vec::new();
        let editor = &self.editor;
        for running in &mut self.servers.running {
            // A buffer that joined leaves with its document, or once killed (step 8).
            running.joined.retain(|id| editor.buffer(id).is_some());
            if running.documents.is_empty() {
                continue;
            }
            let mut gone = Vec::new();
            let mut seen = 0;
            for (id, buffer) in editor.buffers() {
                let Some(open) = running.documents.get_mut(&id) else {
                    continue;
                };
                seen += 1;
                let belongs = buffer.project() == Some(running.project)
                    || (buffer.project().is_none() && running.joined.has(id));
                if buffer.path() != Some(open.path.as_path()) {
                    // Another file, as after the person's `C-x C-w`: its open is settled again
                    // once its project is known, as a new visit's is.
                    gone.push(id);
                    resettle.push(id);
                    continue;
                }
                if buffer.mode() != open.mode {
                    // Another mode, which the agent can set: closed, and opened again only by
                    // a visit or `lsp-start`.
                    gone.push(id);
                    continue;
                }
                if no_longer_fits(buffer, belongs) || !follows(buffer, &running.entry) {
                    gone.push(id);
                    continue;
                }
                let language = language_of(editor, buffer, &open.path);
                if language != open.language {
                    open.again(&running.server, id, buffer, language);
                    reopened.push((running.entry.name.clone(), id));
                    continue;
                }
                if buffer.revision() == open.revision {
                    continue;
                }
                let after = buffer.text().clone();
                let splices = buffer.edits_since(open.revision);
                running.server.change(Change {
                    id: id.get(),
                    before: std::mem::replace(&mut open.text, after.clone()),
                    after,
                    splices,
                    revision: buffer.revision(),
                });
                open.revision = buffer.revision();
            }
            // Killed buffers, which the pass did not meet: looked for only when there are some.
            if seen < running.documents.len() {
                gone.extend(
                    running
                        .documents
                        .keys()
                        .filter(|id| editor.buffer(**id).is_none())
                        .copied(),
                );
            }
            for id in gone {
                running.documents.remove(&id);
                running.joined.forget(id);
                running.server.close(id.get());
                unfollow.push((running.entry.name.clone(), id));
            }
        }
        let closed = !unfollow.is_empty() || !reopened.is_empty();
        // What it reported was of the other dialect.
        for (server, id) in reopened {
            super::diagnostics::clear(&mut self.editor, id, &server);
        }
        for (server, id) in unfollow {
            self.unfollow(&server, [id]);
        }
        for id in resettle {
            self.unsettle_open(id);
        }
        closed
    }

    /// Stops following the buffers of `server`, which has them no longer: one that another server
    /// has still is followed on, without what `server` reported.
    pub(super) fn unfollow(&mut self, server: &str, documents: impl IntoIterator<Item = BufferId>) {
        for id in documents {
            let mut others = self.servers.running.iter();
            if others.any(|running| running.documents.contains_key(&id)) {
                super::diagnostics::clear(&mut self.editor, id, server);
            } else if let Some(buffer) = self.editor.buffer_mut(id) {
                buffer.set_followed(false);
            }
        }
    }
}

/// Whether `buffer`, whose document a server has, no longer fits it: it may hold secrets now,
/// is read-only for its bytes, or left the server's project, `belongs` false. Its size is the
/// server thread's to judge, as it grows and shrinks.
fn no_longer_fits(buffer: &Buffer, belongs: bool) -> bool {
    buffer.is_secret()
        || matches!(
            buffer.read_only(),
            Some(ReadOnly::Encoding | ReadOnly::InvalidUtf8 | ReadOnly::Binary)
        )
        || !belongs
}

#[cfg(test)]
mod tests;
