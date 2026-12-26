//! The classes of libraries that a server's answers lead to (ADR 0356, step 7; ADR 0359, step 6),
//! on the UI thread: `M-.` shows a class's text in a read-only buffer, and the asks about such a
//! buffer go to the server that gave it.
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server or
//! opens a file.
//!
//! - A class's buffer is one of oso's own with no path, as a review's side is, so it is never
//!   saved, watched, handed over or opened with a server. A class has one buffer, shown again by
//!   its next jump.
//! - The agent channel reads none (the author, 2026-12-25), and an agent's `M-.` that leads to a
//!   class says so and shows nothing.
//! - A server that ended leaves the text; an ask there then says that it is gone.
//! - The name and the text are the server's: the name comes cut and on one line, and the text's
//!   control and invisible characters are drawn boxed, as a file's are.

use std::path::PathBuf;

use oso_core::buffer::{BufferId, Mode, ServerMark};
use oso_core::editor::AskAt;
use oso_lsp::server::{AskKind, Class};

use super::super::App;
use super::Running;
use super::asks::Asker;
use crate::channel::Connection;

/// The most classes with a buffer: as many as a session knows. The one gone to longest ago that
/// no window shows goes first.
const KEPT_MAX: usize = oso_lsp::limits::CLASSES_MAX;

/// What an ask of another kind says in a class's buffer.
const ONLY_READ: &str = "A library's class is only read: there is nothing to change or complete";

/// The classes that have a buffer, the one gone to last at the end.
#[derive(Debug, Default)]
pub(super) struct Classes {
    kept: Vec<Kept>,
}

/// A class's buffer, and which class of which server's it is.
#[derive(Debug)]
struct Kept {
    buffer: BufferId,
    root: PathBuf,
    server: String,
    /// The session's, which its restarts keep, by [`Running::session`], and the class's in it.
    session: usize,
    number: u64,
}

impl Kept {
    /// Whether it is of `running`'s server, or of one it replaced.
    fn is_of(&self, running: &Running) -> bool {
        self.root == running.root && self.server == running.entry.name
    }
}

impl Classes {
    fn of(&self, buffer: BufferId) -> Option<&Kept> {
        self.kept.iter().find(|kept| kept.buffer == buffer)
    }

    /// The class's number in its session, if `buffer` is one's.
    pub(super) fn number(&self, buffer: BufferId) -> Option<u64> {
        self.of(buffer).map(|kept| kept.number)
    }
}

/// The mode of a class whose server says its text is in `language`.
fn mode_of(language: &str) -> Mode {
    match language {
        "java" => Mode::Java,
        "kotlin" => Mode::Kotlin,
        _ => Mode::Fundamental,
    }
}

impl App {
    /// The server to ask for `kind` at `at` in a class's buffer, for the person alone, or why
    /// there is none, said; `None` for a buffer of no class.
    pub(super) fn class_server(
        &mut self,
        at: AskAt,
        kind: AskKind,
        agent: Option<Connection>,
    ) -> Option<Option<usize>> {
        let kept = self.servers.classes.of(at.buffer)?;
        let running = &self.servers.running;
        let index = (running.iter()).position(|running| running.session == kept.session);
        let why = if agent.is_some() || at.agent {
            "A library's class is the person's alone".to_owned()
        } else if !matches!(
            kind,
            AskKind::Definition | AskKind::References | AskKind::Implementation | AskKind::Hover
        ) {
            ONLY_READ.to_owned()
        } else if let Some(index) = index {
            match super::asks::cannot_ask(&running[index]) {
                None => return Some(Some(index)),
                Some(why) => why,
            }
        } else {
            format!(
                "The {} that gave this class has ended: go to the class again from a file",
                kept.server
            )
        };
        self.editor.message(why);
        Some(None)
    }

    /// Why no server follows `buffer`, if it is a class's.
    pub(super) fn class_has_no_server(&self, buffer: BufferId) -> Option<String> {
        self.servers.classes.of(buffer)?;
        Some(ONLY_READ.to_owned())
    }

    /// Goes to `class`, which server `index` answered a definition with, if whoever asked is
    /// still there.
    pub(super) fn class_answered(
        &mut self,
        index: usize,
        taken: Option<(BufferId, Asker)>,
        class: Class,
    ) {
        let here = taken.filter(|(asked, asker)| self.still_there(*asked, asker));
        if let Some((_, asker)) = here {
            if asker.agent().is_some() {
                self.agent_log("lsp-find-definition: refused, it is in a library's class");
                self.editor
                    .message("The definition is in a library's class, which agents do not read");
            } else {
                let buffer = self.class_buffer(index, &class);
                self.editor.xref_to_place(buffer, class.offset);
                self.mark_servers();
                self.buffers_changed();
            }
            self.request_redraw();
        }
        self.freer.free(class);
    }

    /// The buffer of `class` of server `index`: the one it has, by its name and text, whichever
    /// run of the server gave them, or a new one.
    fn class_buffer(&mut self, index: usize, class: &Class) -> BufferId {
        let running = &self.servers.running[index];
        let editor = &self.editor;
        let same = |kept: &Kept| {
            kept.is_of(running)
                && editor.buffer(kept.buffer).is_some_and(|buffer| {
                    buffer.name() == class.name
                        && buffer.text().len() == class.text.len()
                        && buffer.text().to_string() == class.text
                })
        };
        let session = running.session;
        let kept = self.servers.classes.kept.iter().position(same);
        let kept = if let Some(at) = kept {
            let kept = self.servers.classes.kept.remove(at);
            Kept {
                session,
                number: class.number,
                ..kept
            }
        } else {
            let (root, server) = (running.root.clone(), running.entry.name.clone());
            let buffer = self
                .editor
                .add_side_buffer(class.name.as_str(), mode_of(&class.language));
            self.editor.set_internal_text(buffer, &class.text);
            if let Some(buffer) = self.editor.buffer_mut(buffer) {
                buffer.withhold_from_agents();
            }
            Kept {
                buffer,
                root,
                server,
                session,
                number: class.number,
            }
        };
        let buffer = kept.buffer;
        self.servers.classes.kept.push(kept);
        self.drop_old_classes();
        buffer
    }

    /// Lets go of the classes past [`KEPT_MAX`] that no window shows, but the last gone to, freed
    /// off the UI thread.
    fn drop_old_classes(&mut self) {
        let mut over = self.servers.classes.kept.len().saturating_sub(KEPT_MAX);
        if over == 0 {
            return;
        }
        let mut shown = Vec::new();
        self.editor.shown_ranges(&mut shown);
        let mut all = std::mem::take(&mut self.servers.classes.kept);
        let last = all.pop();
        all.retain(|kept| {
            if over == 0 || shown.iter().any(|(id, _)| *id == kept.buffer) {
                return true;
            }
            over -= 1;
            if let Some(gone) = self.editor.remove_internal_buffer(kept.buffer) {
                self.freer.free(gone);
            }
            false
        });
        all.extend(last);
        self.servers.classes.kept = all;
    }

    /// The marks of the classes' buffers that changed: each has its server's, so that the server's
    /// keys work in it, and none once that ended.
    pub(super) fn class_marks(&self) -> Vec<(BufferId, Option<ServerMark>)> {
        let mark = |kept: &Kept| {
            let running = &self.servers.running;
            let of = (running.iter()).find(|running| running.session == kept.session);
            of.and_then(|running| super::mark(running.state))
        };
        (self.servers.classes.kept.iter())
            .map(|kept| (kept.buffer, mark(kept)))
            .filter(|(id, mark)| {
                (self.editor.buffer(*id)).is_some_and(|buffer| buffer.server() != *mark)
            })
            .collect()
    }
}
